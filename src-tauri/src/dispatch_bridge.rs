// dispatch_bridge.rs — 「三天直调派活」桌面端桥接
// 桌面端主动出站轮询用户自建的派活队列（Cloudflare Worker），领取任务后本地执行并回传结果。
// 模式仿 im_channel.rs 的 ImChannelRuntime：generation + watch 停机信号 + 状态表。
// 安全边界：只出站 HTTPS 轮询（不开入站端口）；只执行派活（单账号一轮/群分发）；
// 不碰电脑操控/MCP/远程控制；token 只进 Authorization 头，永不打日志。

use crate::providers::ProviderId;
use crate::session_manager::SessionManager;
use crate::storage::{DispatchBridgeConfig, DispatchBridgeStatus, ImChannelReplyMode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};
use tokio::sync::{oneshot, watch, Semaphore};

const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(60);
const TASK_TIMEOUT: Duration = Duration::from_secs(840); // < Worker 租约 900s
const MAX_CONCURRENT: usize = 2;
/// P0-3: result reports time out at 10s (was 20s); the outbox covers the rest.
const RESULT_TIMEOUT: Duration = Duration::from_secs(10);
/// P0-3: outbox entries older than this are abandoned (Worker lease long gone).
const OUTBOX_MAX_AGE_MS: u64 = 7 * 24 * 60 * 60 * 1000;
/// Watchdog restart backoff schedule; at most this many restarts per fault run.
const WATCHDOG_DELAYS_SECS: [u64; 5] = [2, 5, 15, 30, 60];
/// A worker run at least this long counts as stable and resets the counter.
const WATCHDOG_STABLE_SECS: u64 = 600;

// ---- process boot identity / exit marker (heartbeat status + prev_exit) ----
static BOOT_ID: OnceLock<String> = OnceLock::new();
static STARTED_AT_MS: OnceLock<u64> = OnceLock::new();
static PREV_EXIT: OnceLock<Value> = OnceLock::new();
static PENDING_EXIT_REASON: StdMutex<Option<String>> = StdMutex::new(None);
static WATCHDOG_RESTARTS: AtomicU64 = AtomicU64::new(0);
/// Unique key_epoch for legacy claims that carry no epoch, so a same-id
/// reclaim can never collide with (and clobber) the previous execution's
/// cancel sender. High bit keeps it disjoint from real Worker epochs.
static CANCEL_KEY_SEQ: AtomicU64 = AtomicU64::new(1);

/// Cancel registry key: (task_id, epoch, generation). Keying by task_id
/// alone let a same-id reclaim overwrite the old execution's sender
/// (dropping it = spurious cancel) and let the old execution's cleanup
/// delete the new execution's sender (cancel handle lost). Every cleanup
/// path removes only its own key.
type CancelKey = (String, u64, u64);

/// One uuid per process: poll `instance_id` and heartbeat `boot_id` share it.
fn boot_id() -> &'static str {
  BOOT_ID.get_or_init(|| uuid::Uuid::new_v4().to_string())
}

fn started_at_ms() -> u64 {
  *STARTED_AT_MS.get_or_init(now_ms)
}

/// Atomic JSON write: tmp file in the same dir + rename over the target.
fn write_json_atomic(path: &Path, value: &Value) -> std::io::Result<()> {
  if let Some(dir) = path.parent() {
    std::fs::create_dir_all(dir)?;
  }
  static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
  let seq = TMP_SEQ.fetch_add(1, Ordering::SeqCst);
  let tmp = path.with_extension(format!("tmp-{}-{seq}", std::process::id()));
  std::fs::write(&tmp, serde_json::to_string(value).unwrap_or_default())?;
  match std::fs::rename(&tmp, path) {
    Ok(()) => Ok(()),
    Err(e) => {
      let _ = std::fs::remove_file(&tmp);
      Err(e)
    }
  }
}

fn exit_marker_path(app_data_dir: &Path) -> PathBuf {
  app_data_dir.join("exit-marker.json")
}

/// Called once at startup (lib.rs setup, desktop): read the previous run's
/// exit marker into `prev_exit`, then stamp this run as "running" so a
/// crash/kill (no clean-exit write) is visible to the next boot.
pub fn init_boot_state(app_data_dir: &Path) {
  let _ = boot_id();
  let started = started_at_ms();
  let prev = match std::fs::read_to_string(exit_marker_path(app_data_dir)) {
    Ok(raw) => match serde_json::from_str::<Value>(&raw) {
      Ok(v) if v.get("reason").and_then(|r| r.as_str()) == Some("running") => json!({
        "reason": "crash_or_kill",
        "boot_id": v.get("boot_id").cloned().unwrap_or(Value::Null),
        "started_at_ms": v.get("started_at_ms").cloned().unwrap_or(Value::Null),
      }),
      Ok(v) => v,
      Err(_) => json!({ "reason": "marker_unreadable" }),
    },
    Err(_) => Value::Null, // first run (or marker deleted): unknown, say so
  };
  let _ = PREV_EXIT.set(prev);
  let _ = write_json_atomic(
    &exit_marker_path(app_data_dir),
    &json!({
      "reason": "running",
      "boot_id": boot_id(),
      "started_at_ms": started,
    }),
  );
}

/// Record why this process is about to exit (user_quit / update / ...);
/// the RunEvent::Exit handler persists it via write_exit_marker.
pub fn mark_pending_exit_reason(reason: &str) {
  if let Ok(mut slot) = PENDING_EXIT_REASON.lock() {
    *slot = Some(reason.to_string());
  }
}

pub fn write_exit_marker(app_data_dir: &Path) {
  let reason = PENDING_EXIT_REASON
    .lock()
    .ok()
    .and_then(|mut slot| slot.take())
    .unwrap_or_else(|| "normal_exit".to_string());
  let _ = write_json_atomic(
    &exit_marker_path(app_data_dir),
    &json!({
      "reason": reason,
      "boot_id": boot_id(),
      "started_at_ms": started_at_ms(),
      "exited_at_ms": now_ms(),
    }),
  );
}

fn now_ms() -> u64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_millis() as u64)
    .unwrap_or(0)
}

pub fn validate_dispatch_url(raw: &str) -> Result<String, String> {
  let clean = raw.trim().trim_end_matches('/').to_string();
  let url = url::Url::parse(&clean).map_err(|_| "派活服务器地址无效".to_string())?;
  let is_local = matches!(url.host_str(), Some("127.0.0.1") | Some("localhost"));
  if url.scheme() != "https" && !(is_local && url.scheme() == "http") {
    return Err("派活服务器必须用 https（本机调试可 http://127.0.0.1）".to_string());
  }
  Ok(clean)
}

pub struct DispatchBridgeRuntime {
  status: StdMutex<DispatchBridgeStatus>,
  stop_tx: StdMutex<Option<watch::Sender<bool>>>,
  generation: AtomicU64,
  // (task_id, epoch, gen) -> cancel sender for claimed tasks. Registered
  // BEFORE ack so running_ids already contains ack-phase tasks and a
  // cancel_ids arriving during ack is delivered instead of dropped.
  cancels: Arc<StdMutex<HashMap<CancelKey, oneshot::Sender<()>>>>,
  // P0-3: single-flight guard for outbox flush passes.
  outbox_flushing: Arc<AtomicBool>,
  // Acked (or possibly-acked, response lost) tasks dropped without
  // executing: (task_id, epoch) to release via the next poll so they do
  // not lock the lease. Cleared when the Worker confirms ack_released_ids.
  pending_ack_releases: StdMutex<Vec<(String, u64)>>,
}

impl DispatchBridgeRuntime {
  pub fn new() -> Arc<Self> {
    Arc::new(Self {
      status: StdMutex::new(DispatchBridgeStatus::default()),
      stop_tx: StdMutex::new(None),
      generation: AtomicU64::new(0),
      cancels: Arc::new(StdMutex::new(HashMap::new())),
      outbox_flushing: Arc::new(AtomicBool::new(false)),
      pending_ack_releases: StdMutex::new(Vec::new()),
    })
  }

  pub fn status(&self) -> DispatchBridgeStatus {
    self.status.lock().map(|s| s.clone()).unwrap_or_default()
  }

  /// Remove only this execution's own cancel sender (never a same-id
  /// reclaim's). Returns it so callers that must fire it can.
  fn take_cancel(&self, key: &CancelKey) -> Option<oneshot::Sender<()>> {
    self.cancels.lock().ok()?.remove(key)
  }

  fn set_status(&self, gen_id: u64, f: impl FnOnce(&mut DispatchBridgeStatus)) {
    if self.generation.load(Ordering::SeqCst) != gen_id {
      return;
    }
    if let Ok(mut s) = self.status.lock() {
      f(&mut s);
    }
  }

  pub fn stop(&self) {
    self.generation.fetch_add(1, Ordering::SeqCst);
    // Fire in-flight task cancels so disabling/changing config does not
    // leave tasks running to the 840s timeout reporting to the old server.
    if let Ok(mut map) = self.cancels.lock() {
      for (_, tx) in map.drain() {
        let _ = tx.send(());
      }
    }
    if let Ok(mut tx) = self.stop_tx.lock() {
      if let Some(tx) = tx.take() {
        let _ = tx.send(true);
      }
    }
    if let Ok(mut s) = self.status.lock() {
      s.running = false;
      s.connected = false;
      s.state_label = "已停止".to_string();
    }
  }

  pub fn sync_with_config(
    self: &Arc<Self>,
    mgr: Arc<SessionManager>,
    app: AppHandle,
    cfg: DispatchBridgeConfig,
  ) {
    self.stop();
    if !cfg.enabled {
      if let Ok(mut s) = self.status.lock() {
        s.state_label = "未启用".to_string();
      }
      return;
    }
    let gen_id = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let (stop_tx, stop_rx) = watch::channel(false);
    if let Ok(mut tx) = self.stop_tx.lock() {
      *tx = Some(stop_tx);
    }
    self.set_status(gen_id, |s| {
      s.running = true;
      s.state_label = "正在连接派活服务器...".to_string();
      s.last_error = None;
    });
    let runtime_sup = Arc::clone(self);
    tauri::async_runtime::spawn(async move {
      // Watchdog: a panicked worker restarts with backoff 2/5/15/30/60s,
      // at most 5 restarts per fault run; a run stable >= 10min resets the
      // counter. Normal return (stop / reconfigure / invalid config) never
      // restarts. Status reports the fault honestly while backing off.
      let mut restarts: usize = 0;
      loop {
        let run_started = std::time::Instant::now();
        let join = tauri::async_runtime::spawn(run_dispatch_worker(
          Arc::clone(&runtime_sup),
          Arc::clone(&mgr),
          app.clone(),
          cfg.clone(),
          gen_id,
          stop_rx.clone(),
        ));
        let panic_msg = match join.await {
          Ok(()) => return, // clean stop / superseded generation
          Err(e) => format!("{e}"),
        };
        if runtime_sup.generation.load(Ordering::SeqCst) != gen_id || *stop_rx.borrow() {
          return; // stopped/reconfigured while panicking: not our restart
        }
        if run_started.elapsed() >= Duration::from_secs(WATCHDOG_STABLE_SECS) {
          restarts = 0;
        }
        if restarts >= WATCHDOG_DELAYS_SECS.len() {
          eprintln!("[dispatch] worker panicked gen={gen_id}, watchdog exhausted: {panic_msg}");
          runtime_sup.set_status(gen_id, |s| {
            s.running = false;
            s.connected = false;
            s.state_label = "派活桥接故障（自动重启已用尽，请重新保存配置）".to_string();
            s.last_error = Some(format!("worker panic: {panic_msg}"));
          });
          return;
        }
        let delay = WATCHDOG_DELAYS_SECS[restarts];
        restarts += 1;
        WATCHDOG_RESTARTS.fetch_add(1, Ordering::SeqCst);
        eprintln!(
          "[dispatch] worker panicked gen={gen_id}: {panic_msg}; watchdog restart {restarts}/{} in {delay}s",
          WATCHDOG_DELAYS_SECS.len()
        );
        runtime_sup.set_status(gen_id, |s| {
          s.running = true;
          s.connected = false;
          s.state_label = format!(
            "派活桥接故障，{delay} 秒后自动重启（第 {restarts}/{} 次）",
            WATCHDOG_DELAYS_SECS.len()
          );
          s.last_error = Some(format!("worker panic: {panic_msg}"));
        });
        // Interruptible backoff: stop()/reconfigure bumps generation.
        let deadline = std::time::Instant::now() + Duration::from_secs(delay);
        while std::time::Instant::now() < deadline {
          if runtime_sup.generation.load(Ordering::SeqCst) != gen_id || *stop_rx.borrow() {
            return;
          }
          tokio::time::sleep(Duration::from_millis(250)).await;
        }
      }
    });
  }
}

struct Client {
  http: reqwest::Client,
  base: String,
  token: String,
}

/// HTTP status carried in the error string prefix so callers can tell
/// 401 (bad desktop token) apart from transient failures.
fn is_auth_error(msg: &str) -> bool {
  msg.contains("派活服务器 401")
}

fn http_status_of(msg: &str) -> Option<u16> {
  let rest = msg.strip_prefix("派活服务器 ")?;
  rest.get(..3)?.parse().ok()
}

impl Client {
  async fn post(&self, path: &str, body: Value) -> Result<Value, String> {
    self.post_timeout(path, body, Duration::from_secs(20)).await
  }

  async fn post_timeout(
    &self,
    path: &str,
    body: Value,
    timeout: Duration,
  ) -> Result<Value, String> {
    let resp = self
      .http
      .post(format!("{}{}", self.base, path))
      .bearer_auth(&self.token)
      .json(&body)
      .timeout(timeout)
      .send()
      .await
      .map_err(|e| format!("派活服务器请求失败: {e}"))?;
    let status = resp.status();
    let text = resp
      .text()
      .await
      .map_err(|e| format!("派活服务器响应读取失败: {e}"))?;
    // Status first, JSON second: a 401 must read as a bad desktop token
    // (口令错误提示 + 60s 退避) even when the body is not JSON, e.g. a
    // Cloudflare edge error page in front of the Worker.
    if status.as_u16() == 401 {
      let msg = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| {
          v.get("message")
            .and_then(|m| m.as_str())
            .map(str::to_string)
        })
        .unwrap_or_else(|| "valid token required".to_string());
      return Err(format!("派活服务器 {status}: {msg}"));
    }
    let value: Value = serde_json::from_str(&text).map_err(|e| {
      if status.is_success() {
        format!("派活服务器响应不是有效 JSON（地址可能填错）: {e}")
      } else {
        format!("派活服务器 {status}: 响应不是有效 JSON（地址可能填错）")
      }
    })?;
    if !value.is_object() {
      return Err("派活服务器响应结构异常（地址可能填错）".to_string());
    }
    if !status.is_success() {
      let msg = value
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown error");
      // Carry the machine error code (e.g. route_not_found vs
      // task_not_found) so callers can distinguish a missing route
      // (old Worker / wrong address) from a missing task.
      let code = value.get("error").and_then(|v| v.as_str()).unwrap_or("");
      return Err(format!("派活服务器 {status} [{code}]: {msg}"));
    }
    Ok(value)
  }
}

async fn heartbeat(
  runtime: &Arc<DispatchBridgeRuntime>,
  client: &Client,
  mgr: &Arc<SessionManager>,
) -> Result<(), String> {
  let accounts: Vec<Value> = mgr
    .list_bridge_accounts()
    .await
    .iter()
    // External API/CLI members are never dispatch targets (command boundary).
    // Whitelist only: non-allowlisted providers must not even be listed
    // as dispatch targets (cookie-leak fallthrough, see providers.rs).
    .filter(|a| !a.is_external && ProviderId::parse(&a.provider_id).is_some_and(|p| p.is_dispatch_allowed()))
    .map(|a| {
      json!({
        "provider_id": a.provider_id,
        "uuid": a.uuid,
        "alias": a.alias,
        "provider_name": a.provider_name,
        "is_external": a.is_external,
      })
    })
    .collect();
  // Same boundary as execution: groups containing any non-whitelist /
  // external (api/cli) member are rejected at run time, so do not even
  // advertise them as dispatch targets in the heartbeat.
  let groups: Vec<Value> = mgr
    .list_dispatchable_group_summaries()
    .await
    .iter()
    .map(|(id, name, mode)| json!({ "id": id, "name": name, "mode": mode }))
    .collect();
  let st = runtime.status();
  let resp = client
    .post(
      "/v1/desktop/heartbeat",
      json!({
        "app_version": env!("CARGO_PKG_VERSION"),
        "accounts": accounts,
        "groups": groups,
        "status": {
          "boot_id": boot_id(),
          "started_at_ms": started_at_ms(),
          "dispatch": {
            "running": st.running,
            "connected": st.connected,
            "state_label": st.state_label,
            "handled_count": st.handled_count,
            "last_poll_at_ms": st.last_poll_at_ms,
          },
          "prev_exit": PREV_EXIT.get().cloned().unwrap_or(Value::Null),
          "watchdog_restarts": WATCHDOG_RESTARTS.load(Ordering::SeqCst),
        },
      }),
    )
    .await?;
  if resp.get("ok").and_then(|v| v.as_bool()) != Some(true) {
    return Err("派活服务器心跳响应结构异常（地址可能填错）".to_string());
  }
  Ok(())
}

fn classify_error(msg: &str) -> &'static str {
  // Permanent: retrying the same task cannot succeed (bad target, logged
  // out, external member). Everything else may have executed: unknown.
  const PERMANENT: &[&str] = &[
    "未找到", "重新登录", "登录态", "未知 provider", "缺 group_id",
    "外部成员", "非白名单", "无效", "已被删除", "高危操作确认",
  ];
  if PERMANENT.iter().any(|m| msg.contains(m)) {
    "permanent"
  } else {
    "unknown"
  }
}

/// Append one line to <app_data_dir>/dispatch-bridge.log. Best-effort:
/// any IO failure is swallowed so logging can never crash the bridge.
/// Never includes token or prompt.
fn append_dispatch_log(
  log_dir: Option<&std::path::Path>,
  task_id: &str,
  status: &str,
  epoch: u64,
  error: &str,
) {
  let Some(dir) = log_dir else { return };
  let clean: String = error
    .chars()
    .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
    .take(500)
    .collect();
  let line = format!(
    "{} task={} status={} epoch={} error={}\n",
    now_ms(),
    task_id,
    status,
    epoch,
    clean
  );
  crate::error_log::append(
    dir,
    "派活",
    &format!("任务 {task_id} 状态 {status}：{clean}"),
  );
  let _ = std::fs::create_dir_all(dir);
  use std::io::Write;
  if let Ok(mut f) = std::fs::OpenOptions::new()
    .create(true)
    .append(true)
    .open(dir.join("dispatch-bridge.log"))
  {
    let _ = f.write_all(line.as_bytes());
  }
}

// ---- P0-3 result outbox -------------------------------------------------
// A finished task's report is written to <app-data>/dispatch-outbox/ first
// (one file per task, tmp+rename), then sent; the file is deleted only when
// the Worker definitively settles it (applied, or a terminal reason:
// stale/already_terminal/late_window_expired/not_running/not_found).
// The worker loop flushes leftovers single-flight, including at startup, so
// a crash/network outage after execution no longer strands the result until
// lease expiry. Entries never contain the token: the current config's token
// is used at send time. Entries for a different base_url are never sent.

#[derive(Debug, Clone, Serialize, Deserialize)]
struct OutboxEntry {
  task_id: String,
  epoch: u64,
  status: String,
  result: Option<String>,
  error: Option<String>,
  error_kind: Option<String>,
  residual_possible: bool,
  base_url: String,
  created_at_ms: u64,
  // Kept locally for post-mortem only; never sent back to the Worker.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  prompt: Option<String>,
}

fn outbox_dir(app_data_dir: &Path) -> PathBuf {
  app_data_dir.join("dispatch-outbox")
}

fn outbox_file(app_data_dir: &Path, entry: &OutboxEntry) -> PathBuf {
  let safe: String = entry
    .task_id
    .chars()
    .map(|c| {
      if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
        c
      } else {
        '_'
      }
    })
    .collect();
  let safe = if safe.is_empty() { "task".to_string() } else { safe };
  outbox_dir(app_data_dir).join(format!("{safe}-{}.json", entry.epoch))
}

enum SendOutcome {
  /// Worker definitively settled the report: delete the outbox file.
  Settled,
  /// Not settled (transient or unrecognized rejection): keep for flush.
  Retry(String),
}

async fn send_result_once(client: &Client, entry: &OutboxEntry) -> SendOutcome {
  let body = json!({
    "status": entry.status, "result": entry.result, "error": entry.error,
    "epoch": entry.epoch, "error_kind": entry.error_kind,
    "residual_possible": entry.residual_possible,
  });
  let resp = client
    .post_timeout(
      &format!("/v1/desktop/tasks/{}/result", entry.task_id),
      body,
      RESULT_TIMEOUT,
    )
    .await;
  match resp {
    Ok(v) if v.get("ok").and_then(|x| x.as_bool()) == Some(true) => {
      match v.get("applied").and_then(|x| x.as_bool()) {
        // Old Worker without applied/reason: ok==true is the settle signal.
        None | Some(true) => SendOutcome::Settled,
        Some(false) => {
          let reason = v
            .get("reason")
            .and_then(|r| r.as_str())
            .unwrap_or("unknown")
            .to_string();
          if matches!(reason.as_str(), "stale" | "already_terminal" | "not_found" | "late_window_expired" | "not_running") {
            // Loud: our result was discarded (superseded epoch or the task
            // already reached a terminal state). Settled, do not resend.
            eprintln!(
              "[dispatch] RESULT DISCARDED task={} status={} epoch={} reason={reason} (applied=false, settled)",
              entry.task_id, entry.status, entry.epoch
            );
            SendOutcome::Settled
          } else {
            SendOutcome::Retry(format!("applied=false reason={reason}"))
          }
        }
      }
    }
    // A 200 without ok==true is a fake success (wrong server / edge page):
    // keep the entry instead of silently stranding the finished task.
    Ok(v) => SendOutcome::Retry(format!(
      "派活服务器回报响应 ok!=true（假成功，地址可能填错）ok={:?}",
      v.get("ok")
    )),
    Err(e) => match http_status_of(&e) {
      // Task definitively gone on the Worker (result route answers
      // [not_found]; ack route [task_not_found]): nothing left to settle.
      // A 404 [route_not_found] (old Worker / wrong address) or a codeless
      // 404 (non-Worker server, HTML error page) must NOT settle: keep the
      // outbox entry so the finished result survives until the address /
      // Worker is fixed (bounded by the 7d outbox expiry).
      Some(404) if e.contains("[not_found]") || e.contains("[task_not_found]") => {
        eprintln!(
          "[dispatch] RESULT DISCARDED task={} status={} epoch={} http={} (settled)",
          entry.task_id,
          entry.status,
          entry.epoch,
          http_status_of(&e).unwrap_or(0)
        );
        SendOutcome::Settled
      }
      Some(410) => {
        eprintln!(
          "[dispatch] RESULT DISCARDED task={} status={} epoch={} http=410 (settled)",
          entry.task_id, entry.status, entry.epoch
        );
        SendOutcome::Settled
      }
      _ => SendOutcome::Retry(e),
    },
  }
}

/// One flush pass over the outbox. Panic-free by construction (the
/// single-flight flag is cleared by the caller after this returns).
async fn flush_outbox(client: &Client, app_data_dir: &Path) {
  let dir = outbox_dir(app_data_dir);
  let Ok(read) = std::fs::read_dir(&dir) else {
    return;
  };
  let mut files: Vec<PathBuf> = read
    .flatten()
    .map(|e| e.path())
    .filter(|f| f.extension().is_some_and(|x| x == "json"))
    .collect();
  files.sort();
  for file in files {
    let entry: OutboxEntry = match std::fs::read_to_string(&file)
      .ok()
      .and_then(|raw| serde_json::from_str(&raw).ok())
    {
      Some(e) => e,
      None => {
        // Corrupt entry: quarantine as .bad, never crash the bridge.
        let bad = PathBuf::from(format!("{}.bad", file.display()));
        let bad = if bad.exists() {
          PathBuf::from(format!("{}.{}.bad", file.display(), now_ms()))
        } else {
          bad
        };
        eprintln!(
          "[dispatch] outbox corrupt file quarantined: {} -> {}",
          file.display(),
          bad.display()
        );
        let _ = std::fs::rename(&file, &bad);
        continue;
      }
    };
    if now_ms().saturating_sub(entry.created_at_ms) > OUTBOX_MAX_AGE_MS {
      eprintln!(
        "[dispatch] outbox entry expired (>7d), abandoning task={} epoch={}",
        entry.task_id, entry.epoch
      );
      let _ = std::fs::remove_file(&file);
      continue;
    }
    if entry.base_url != client.base {
      // Config now points elsewhere: never send another server's report
      // (it stays until config returns or it ages out).
      continue;
    }
    match send_result_once(client, &entry).await {
      SendOutcome::Settled => {
        let _ = std::fs::remove_file(&file);
      }
      SendOutcome::Retry(e) => {
        eprintln!(
          "[dispatch] outbox flush deferred task={} status={} epoch={}: {e}",
          entry.task_id, entry.status, entry.epoch
        );
      }
    }
  }
}

fn spawn_outbox_flush(
  runtime: &Arc<DispatchBridgeRuntime>,
  client: &Arc<Client>,
  app_data_dir: Option<PathBuf>,
) {
  let Some(dir) = app_data_dir else { return };
  if runtime.outbox_flushing.swap(true, Ordering::SeqCst) {
    return; // single-flight: a flush is already running
  }
  let flag = Arc::clone(&runtime.outbox_flushing);
  let client = Arc::clone(client);
  tauri::async_runtime::spawn(async move {
    flush_outbox(&client, &dir).await;
    flag.store(false, Ordering::SeqCst);
  });
}

#[allow(clippy::too_many_arguments)]
async fn report_result(
  client: &Client,
  app_data_dir: Option<&Path>,
  task_id: &str,
  epoch: u64,
  status: &str,
  result: Option<String>,
  error: Option<String>,
  residual_possible: bool,
  prompt: Option<&str>,
) {
  // Idempotent on the Worker side; epoch fences late results after
  // redrive/reclaim. Persist to the outbox BEFORE sending so a crash
  // between execution and a settled report is recoverable at next boot.
  if status == "error" {
    if let (Some(dir), Some(err)) = (app_data_dir, error.as_deref()) {
      crate::error_log::append(dir, "派活", &format!("任务 {task_id} 执行失败：{err}"));
    }
  }
  let entry = OutboxEntry {
    task_id: task_id.to_string(),
    epoch,
    status: status.to_string(),
    error_kind: error.as_deref().map(|e| classify_error(e).to_string()),
    result,
    error,
    residual_possible,
    base_url: client.base.clone(),
    created_at_ms: now_ms(),
    prompt: prompt.map(str::to_string),
  };
  let file = app_data_dir.map(|dir| outbox_file(dir, &entry));
  if let Some(file) = &file {
    let value = serde_json::to_value(&entry).unwrap_or(Value::Null);
    if let Err(e) = write_json_atomic(file, &value) {
      eprintln!("[dispatch] outbox write failed task={task_id}: {e} (sending direct)");
    }
  }
  for attempt in 0..3 {
    match send_result_once(client, &entry).await {
      SendOutcome::Settled => {
        if let Some(file) = &file {
          let _ = std::fs::remove_file(file);
        }
        return;
      }
      SendOutcome::Retry(_) if attempt < 2 => {
        tokio::time::sleep(Duration::from_secs(2 << attempt)).await
      }
      SendOutcome::Retry(e) => {
        // Entry stays in the outbox for the flush loop; keep a local trace
        // too. Never log token/prompt.
        eprintln!(
          "[dispatch] result report deferred to outbox task={task_id} status={status} epoch={epoch}: {e}"
        );
        append_dispatch_log(app_data_dir, task_id, status, epoch, &e);
        return;
      }
    }
  }
}

// ---- P0-1 two-phase claim (ack) ------------------------------------------

enum AckOutcome {
  Acked,
  /// Old Worker without the ack route (404 route_not_found only): legacy
  /// single-phase claim. A 404 task_not_found is NOT legacy: the task is
  /// gone (or the address points at another queue) and must not execute.
  Legacy,
  /// Ack definitively rejected (409/401/403/task_not_found): drop without
  /// executing and without reporting cancelled.
  Drop(String),
  /// Ack rejected because the task was cancelled server-side
  /// (409 cancel_requested): drop without executing and report cancelled
  /// so the task reaches a terminal state now instead of at lease expiry.
  DropCancelled(String),
  /// Ack outcome unknown (timeout/network after retries): the ack may
  /// have landed. Drop without executing, but queue an explicit release
  /// on the next poll; an acked-but-dropped task otherwise locks its
  /// lease because the unacked reclaim no longer applies.
  DropAmbiguous(String),
}

async fn ack_task(client: &Client, task_id: &str, epoch: u64) -> AckOutcome {
  // 3 attempts, total budget <= 18s (5s timeout each + 1s/2s sleeps).
  for attempt in 0..3 {
    let body = json!({ "epoch": epoch, "instance_id": boot_id() });
    let resp = client
      .post_timeout(
        &format!("/v1/desktop/tasks/{task_id}/ack"),
        body,
        Duration::from_secs(5),
      )
      .await;
    match resp {
      Ok(v) if v.get("ok").and_then(|x| x.as_bool()) == Some(true) => {
        return AckOutcome::Acked;
      }
      Ok(v) => {
        if attempt == 2 {
          // 200 without ok==true: cannot prove the ack landed.
          return AckOutcome::DropAmbiguous(format!(
            "ack 响应 ok!=true ok={:?}",
            v.get("ok")
          ));
        }
      }
      Err(e) => match http_status_of(&e) {
        // Only a missing ROUTE means old Worker. task_not_found means the
        // task is gone / wrong queue: never execute.
        Some(404) if e.contains("[route_not_found]") => return AckOutcome::Legacy,
        Some(404) => return AckOutcome::Drop(e),
        Some(409) if e.contains("[cancel_requested]") => {
          return AckOutcome::DropCancelled(e)
        }
        // Explicit rejection (stale epoch / already claimed / bad token):
        // retrying cannot succeed, drop now.
        Some(401) | Some(403) | Some(409) | Some(410) => return AckOutcome::Drop(e),
        // Timeout/network/5xx after retries: ack may have landed and the
        // idempotent re-ack (already_acked) never got through. Ambiguous.
        _ if attempt == 2 => return AckOutcome::DropAmbiguous(e),
        _ => {}
      },
    }
    tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
  }
  AckOutcome::DropAmbiguous("ack retries exhausted".to_string())
}

async fn execute_task(
  runtime: Arc<DispatchBridgeRuntime>,
  mgr: Arc<SessionManager>,
  app: AppHandle,
  client: Arc<Client>,
  task: Value,
  gen_id: u64,
  _permit: tokio::sync::OwnedSemaphorePermit,
) {
  let task_id = task
    .get("id")
    .and_then(|v| v.as_str())
    .unwrap_or_default()
    .to_string();
  let prompt = task
    .get("prompt")
    .and_then(|v| v.as_str())
    .unwrap_or_default()
    .to_string();
  let kind = task
    .get("target_kind")
    .and_then(|v| v.as_str())
    .unwrap_or_default()
    .to_string();

  let log_dir = app.path().app_data_dir().ok();
  let epoch_opt = task.get("epoch").and_then(|v| v.as_u64());
  let epoch = epoch_opt.unwrap_or(0);
  // Register the cancel sender BEFORE ack, keyed by (task_id, epoch, gen):
  // poll running_ids then already contains ack-phase tasks, so a
  // cancel_ids for a task still acking is delivered and honoured below
  // instead of being dropped (the task would otherwise execute despite
  // the cancel). Legacy claims without an epoch get a unique key_epoch
  // so a same-id reclaim never clobbers this execution's sender.
  let key_epoch = epoch_opt
    .unwrap_or_else(|| CANCEL_KEY_SEQ.fetch_add(1, Ordering::SeqCst) | (1u64 << 63));
  let cancel_key: CancelKey = (task_id.clone(), key_epoch, gen_id);
  let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
  if let Ok(mut map) = runtime.cancels.lock() {
    map.insert(cancel_key.clone(), cancel_tx);
  }
  if runtime.generation.load(Ordering::SeqCst) != gen_id {
    // Stale generation (disabled/reconfigured after claim), not yet acked:
    // drop silently (never report cancelled pre-ack) so the Worker
    // reclaims and requeues the task for the new generation.
    let _ = runtime.take_cancel(&cancel_key);
    eprintln!("[dispatch] task={task_id} dropped pre-ack: stale generation");
    return;
  }
  // P0-1: two-phase claim. Only an explicit ack success (or a legacy 404
  // from an old Worker) may proceed to execution. The ack wait races the
  // cancel receiver: a cancel landing mid-ack aborts before execution.
  match epoch_opt {
    Some(epoch) => {
      enum AckWait {
        Outcome(AckOutcome),
        Cancelled,
      }
      let ack_wait = tokio::select! {
        outcome = ack_task(&client, &task_id, epoch) => AckWait::Outcome(outcome),
        _ = &mut cancel_rx => AckWait::Cancelled,
      };
      match ack_wait {
        AckWait::Outcome(AckOutcome::Acked) => {}
        AckWait::Outcome(AckOutcome::Legacy) => {
          eprintln!("[dispatch] task={task_id} ack endpoint 404: legacy single-phase claim");
        }
        AckWait::Outcome(AckOutcome::Drop(e)) => {
          let _ = runtime.take_cancel(&cancel_key);
          eprintln!(
            "[dispatch] task={task_id} epoch={epoch} dropped: ack rejected ({e}); not executing"
          );
          return;
        }
        AckWait::Outcome(AckOutcome::DropAmbiguous(e)) => {
          let _ = runtime.take_cancel(&cancel_key);
          // Ack may have landed: release explicitly on the next poll so the
          // task requeues now instead of locking its lease.
          if let Ok(mut pending) = runtime.pending_ack_releases.lock() {
            pending.push((task_id.clone(), epoch));
          }
          eprintln!(
            "[dispatch] task={task_id} epoch={epoch} dropped: ack outcome unknown ({e}); release queued for next poll"
          );
          return;
        }
        AckWait::Outcome(AckOutcome::DropCancelled(e)) => {
          let _ = runtime.take_cancel(&cancel_key);
          if runtime.generation.load(Ordering::SeqCst) != gen_id {
            // Stale generation: release for requeue; the server turns a
            // cancel-requested release into cancelled without quarantine.
            if let Ok(mut pending) = runtime.pending_ack_releases.lock() {
              pending.push((task_id.clone(), epoch));
            }
            eprintln!(
              "[dispatch] task={task_id} epoch={epoch} ack rejected cancelled ({e}), stale generation; release queued"
            );
            return;
          }
          // Server refused the ack because the task was cancelled:
          // never executed, report cancelled (epoch-fenced) for a
          // prompt terminal state.
          eprintln!(
            "[dispatch] task={task_id} epoch={epoch} ack rejected cancelled ({e}); not executing"
          );
          report_result(
            &client,
            log_dir.as_deref(),
            &task_id,
            epoch,
            "cancelled",
            None,
            Some("cancelled".to_string()),
            false,
            Some(&prompt),
          )
          .await;
          runtime.set_status(gen_id, |s| {
            s.handled_count = s.handled_count.saturating_add(1);
          });
          return;
        }
        AckWait::Cancelled => {
          let _ = runtime.take_cancel(&cancel_key);
          if runtime.generation.load(Ordering::SeqCst) != gen_id {
            // stop()/reconfigure fired the cancel, not a user cancel: the
            // ack may have landed, so release for requeue instead of
            // reporting cancelled to the old server.
            if let Ok(mut pending) = runtime.pending_ack_releases.lock() {
              pending.push((task_id.clone(), epoch));
            }
            eprintln!(
              "[dispatch] task={task_id} epoch={epoch} dropped during ack: stale generation; release queued"
            );
            return;
          }
          // Genuine cancel during ack: never executed, so no residual.
          // The epoch fences this report if the ack never landed and the
          // task was already reclaimed under a newer epoch.
          eprintln!("[dispatch] task={task_id} epoch={epoch} cancelled during ack; not executing");
          report_result(
            &client,
            log_dir.as_deref(),
            &task_id,
            epoch,
            "cancelled",
            None,
            Some("cancelled".to_string()),
            false,
            Some(&prompt),
          )
          .await;
          runtime.set_status(gen_id, |s| {
            s.handled_count = s.handled_count.saturating_add(1);
          });
          return;
        }
      }
    }
    None => {
      // Poll task carried no epoch (old Worker): cannot ack or fence.
      // Execute legacy-style; Worker side must add epoch to the poll task.
      eprintln!("[dispatch] task={task_id} has no epoch in poll response: legacy execution");
    }
  }
  if runtime.generation.load(Ordering::SeqCst) != gen_id {
    // Stopped/reconfigured during ack: acked but not executed. The unacked
    // reclaim no longer applies, so queue an explicit release for the
    // next poll (new generation) instead of locking the lease.
    let _ = runtime.take_cancel(&cancel_key);
    if let Some(epoch) = epoch_opt {
      if let Ok(mut pending) = runtime.pending_ack_releases.lock() {
        pending.push((task_id.clone(), epoch));
      }
    }
    eprintln!("[dispatch] task={task_id} dropped post-ack: stale generation; release queued");
    return;
  }
  // Cancel that landed after ack completed but before execution starts
  // (select above already consumed the ack-phase race): honour it here
  // instead of letting the execution future race its first send.
  match cancel_rx.try_recv() {
    Ok(()) | Err(oneshot::error::TryRecvError::Closed) => {
      let _ = runtime.take_cancel(&cancel_key);
      eprintln!("[dispatch] task={task_id} epoch={epoch} cancelled before execute; not executing");
      report_result(
        &client,
        log_dir.as_deref(),
        &task_id,
        epoch,
        "cancelled",
        None,
        Some("cancelled".to_string()),
        false,
        Some(&prompt),
      )
      .await;
      runtime.set_status(gen_id, |s| {
        s.handled_count = s.handled_count.saturating_add(1);
      });
      return;
    }
    Err(oneshot::error::TryRecvError::Empty) => {}
  }
  let exec_started = std::time::Instant::now();

  let prompt_for_report = prompt.clone();
  // Compute before the move closure captures: `kind` itself must stay
  // usable after the spawn for the residual_possible decision below.
  let is_group = kind == "group";
  let mgr_exec = Arc::clone(&mgr);
  let app_exec = app.clone();
  let task_exec = task.clone();
  let mut join = tauri::async_runtime::spawn(async move {
    if is_group {
      let group_id = task_exec
        .get("group_id")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
      if group_id.is_empty() {
        return Err("任务缺 group_id".to_string());
      }
      // Summary = commander synthesis when present; 780s deadline (< 840s
      // task timeout < 900s lease), 50 idle ticks x 400ms = 20s idle finish
      // so commander inter-round gaps do not cut the flow off.
      mgr_exec
        .dispatch_im_inbound_to_group_wait(
          &app_exec,
          group_id,
          "三天派活",
          &prompt,
          None,
          ImChannelReplyMode::Summary,
          cancel_rx,
          780,
          50,
          true,
        )
        .await
    } else {
      let provider_raw = task_exec
        .get("provider_id")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
      let uuid = task_exec
        .get("account_uuid")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
      let Some(provider_id) = ProviderId::parse(provider_raw) else {
        return Err(format!("未知 provider_id: {provider_raw}"));
      };
      if !provider_id.is_dispatch_allowed() {
        return Err(format!(
          "直调派活拒绝非白名单 provider 目标: {provider_raw}（只允许 muse/hark/cue/dot/xiaodou）"
        ));
      }
      mgr_exec
        .execute_bridge_ai_turn(&app_exec, &provider_id, uuid, &prompt, &[], None, cancel_rx, true)
        .await
    }
  });

  let outcome = tokio::select! {
    joined = &mut join => match joined {
      Ok(Ok(text)) => ("done", Some(text), None),
      // Group cancel with finished replies carries the annotated partial
      // ("[超时返回：任务已取消…") as the error payload: keep it as the
      // result under a cancelled status so the partial labelling is
      // preserved and never upgraded to a clean done.
      Ok(Err(e)) if e.starts_with("[超时返回") => {
        ("cancelled", Some(e), Some("cancelled".to_string()))
      }
      Ok(Err(e)) if e == "__CANCELLED__" || e.contains("已取消") => {
        ("cancelled", None, Some("cancelled".to_string()))
      }
      Ok(Err(e)) => ("error", None, Some(e)),
      Err(e) => ("error", None, Some(format!("执行任务异常结束: {e}"))),
    },
    _ = tokio::time::sleep(TASK_TIMEOUT) => {
      if let Some(tx) = runtime.take_cancel(&cancel_key) {
        let _ = tx.send(());
      }
      // Preserve any annotated partial the cancelled wait returns instead
      // of discarding it; an unlabelled late text is labelled here so a
      // timeout never surfaces as an unmarked complete result.
      let partial_text = match tokio::time::timeout(Duration::from_secs(10), &mut join).await {
        // Annotated cancel partial from the group wait.
        Ok(Ok(Err(text))) if text.starts_with("[超时返回") => Some(text),
        // Late text racing the cancel: label it, never report it clean.
        Ok(Ok(Ok(text))) if !text.trim().is_empty() => Some(
          if text.starts_with("[超时返回") {
            text
          } else {
            format!("[超时返回：超过 840 秒未完成，以下为取消时已完成的部分结果，群内可能仍在执行]\n\n{text}")
          },
        ),
        _ => None,
      };
      ("error", partial_text, Some("timeout: 超过 840 秒未完成".to_string()))
    }
  };

  // Remove only our own (task_id, epoch, gen) entry: a same-id reclaim's
  // cancel sender must survive this execution's cleanup.
  let _ = runtime.take_cancel(&cancel_key);
  // P0-2: work may still be running on the account(s) after we report:
  // group runs at/after 770s or partial results, single-account
  // cancel/timeout. The Worker must not assume the account is idle.
  let elapsed_secs = exec_started.elapsed().as_secs();
  let partial = outcome
    .1
    .as_deref()
    .is_some_and(|t| t.starts_with("[超时返回"));
  let residual_possible = if is_group {
    // Group cancel only stops our wait; member turns / commander rounds
    // already dispatched may keep running on the accounts.
    outcome.0 == "cancelled" || elapsed_secs >= 770 || partial
  } else {
    outcome.0 == "cancelled"
      || outcome
        .2
        .as_deref()
        .is_some_and(|e| e.starts_with("timeout:"))
  };
  report_result(
    &client,
    log_dir.as_deref(),
    &task_id,
    epoch,
    outcome.0,
    outcome.1,
    outcome.2,
    residual_possible,
    Some(&prompt_for_report),
  )
  .await;
  runtime.set_status(gen_id, |s| {
    s.handled_count = s.handled_count.saturating_add(1);
  });
}

async fn run_dispatch_worker(
  runtime: Arc<DispatchBridgeRuntime>,
  mgr: Arc<SessionManager>,
  app: AppHandle,
  cfg: DispatchBridgeConfig,
  gen_id: u64,
  mut stop_rx: watch::Receiver<bool>,
) {
  let base = match validate_dispatch_url(&cfg.server_url) {
    Ok(v) => v,
    Err(e) => {
      runtime.set_status(gen_id, |s| {
        s.running = false;
        s.state_label = "配置无效".to_string();
        s.last_error = Some(e);
      });
      return;
    }
  };
  // Never follow redirects: a 3xx from a wrong/mitm address must not
  // bounce the bearer token + task payloads to another origin. A redirect
  // response surfaces as a non-2xx error instead.
  let http = match reqwest::Client::builder()
    .redirect(reqwest::redirect::Policy::none())
    .build()
  {
    Ok(c) => c,
    Err(e) => {
      runtime.set_status(gen_id, |s| {
        s.running = false;
        s.connected = false;
        s.state_label = "派活 HTTP 客户端初始化失败".to_string();
        s.last_error = Some(format!("{e}"));
      });
      return;
    }
  };
  let client = Arc::new(Client {
    http,
    base,
    token: cfg.token.trim().to_string(),
  });
  let poll_interval = Duration::from_secs(cfg.poll_interval_secs.clamp(3, 60) as u64);
  let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT));
  let mut last_heartbeat: Option<std::time::Instant> = None;
  let mut backoff = poll_interval;
  let app_data_dir = app.path().app_data_dir().ok();
  // P0-3: settle reports left over from a previous run before claiming new
  // work, then keep flushing periodically (single-flight).
  spawn_outbox_flush(&runtime, &client, app_data_dir.clone());
  let mut last_outbox_flush = std::time::Instant::now();

  loop {
    if *stop_rx.borrow() || runtime.generation.load(Ordering::SeqCst) != gen_id {
      return;
    }

    if last_outbox_flush.elapsed() >= Duration::from_secs(30) {
      last_outbox_flush = std::time::Instant::now();
      spawn_outbox_flush(&runtime, &client, app_data_dir.clone());
    }

    if last_heartbeat.is_none_or(|t| t.elapsed() >= HEARTBEAT_INTERVAL) {
      match heartbeat(&runtime, &client, &mgr).await {
        Ok(()) => {
          last_heartbeat = Some(std::time::Instant::now());
          runtime.set_status(gen_id, |s| {
            s.connected = true;
            s.state_label = "已连接，等待派活".to_string();
            s.last_error = None;
          });
        }
        Err(e) => {
          let auth = is_auth_error(&e);
          runtime.set_status(gen_id, |s| {
            s.connected = false;
            s.state_label = if auth {
              "桌面派活口令错误（401），请检查设置".to_string()
            } else {
              "连接失败，重试中".to_string()
            };
            s.last_error = Some(e.chars().take(240).collect());
          });
          if auth {
            // Bad token will not fix itself: back off hard instead of
            // hammering the queue every poll interval.
            tokio::select! {
              _ = tokio::time::sleep(Duration::from_secs(60)) => {}
              _ = stop_rx.changed() => {}
            }
            continue;
          }
        }
      }
      if *stop_rx.borrow() || runtime.generation.load(Ordering::SeqCst) != gen_id {
        return;
      }
    }

    // Claim only when a slot is free (claimed tasks never burn lease in a
    // local queue), but poll either way with claim=false so cancel_ids are
    // delivered even when both slots are busy.
    let permit = match Arc::clone(&semaphore).try_acquire_owned() {
      Ok(p) => Some(p),
      Err(_) => None,
    };
    let can_claim = permit.is_some();
    // Includes ack-phase tasks (registered before ack). Deduped: the same
    // id may have an old-epoch and a reclaimed execution in flight.
    let running_ids: Vec<String> = runtime
      .cancels
      .lock()
      .map(|m| {
        let mut seen = HashSet::new();
        m.keys()
          .filter(|k| seen.insert(k.0.clone()))
          .map(|k| k.0.clone())
          .collect()
      })
      .unwrap_or_default();
    // Snapshot exactly what this poll sends: confirmation clearing below
    // matches (id, epoch) pairs from this snapshot, so a newer-epoch
    // pending release for the same id queued while the poll was in
    // flight is never cleared by an older epoch's confirmation.
    let sent_ack_releases: Vec<(String, u64)> = runtime
      .pending_ack_releases
      .lock()
      .map(|v| v.clone())
      .unwrap_or_default();
    let ack_release_ids: Vec<Value> = sent_ack_releases
      .iter()
      .map(|(id, epoch)| json!({ "id": id, "epoch": epoch, "instance_id": boot_id() }))
      .collect();
    let mut claimed_task = false;
    match client
      .post(
        "/v1/desktop/poll",
        json!({
          "running_ids": running_ids,
          "claim": can_claim,
          "ack_required": true,
          "instance_id": boot_id(),
          "ack_release_ids": ack_release_ids,
        }),
      )
      .await
    {
      Ok(value) => {
        // Config changed / disabled while poll was in flight: drop the
        // result, never claim or execute from a stale generation.
        if *stop_rx.borrow() || runtime.generation.load(Ordering::SeqCst) != gen_id {
          return;
        }
        if !value.get("cancel_ids").is_some_and(|v| v.is_array())
          || value.get("task").is_none()
        {
          runtime.set_status(gen_id, |s| {
            s.connected = false;
            s.state_label = "派活服务器响应结构异常（地址可能填错）".to_string();
            s.last_error = Some("poll 响应缺 cancel_ids/task 字段".to_string());
          });
          backoff = (backoff * 2).min(Duration::from_secs(60));
          tokio::select! {
            _ = tokio::time::sleep(backoff) => {}
            _ = stop_rx.changed() => {}
          }
          continue;
        }
        backoff = poll_interval;
        runtime.set_status(gen_id, |s| {
          s.connected = true;
          s.last_poll_at_ms = Some(now_ms());
          s.last_error = None;
        });
        if let Some(released) = value.get("ack_released_ids").and_then(|v| v.as_array()) {
          let done: std::collections::HashSet<&str> =
            released.iter().filter_map(|v| v.as_str()).collect();
          if let Ok(mut pending) = runtime.pending_ack_releases.lock() {
            // Epoch-precise: only the (id, epoch) pairs this poll sent
            // and the Worker confirmed are cleared.
            pending.retain(|(id, epoch)| {
              !(done.contains(id.as_str())
                && sent_ack_releases
                  .iter()
                  .any(|(sent_id, sent_epoch)| sent_id == id && sent_epoch == epoch))
            });
          }
        }
        if let Some(cancel_ids) = value.get("cancel_ids").and_then(|v| v.as_array()) {
          if let Ok(mut map) = runtime.cancels.lock() {
            for id in cancel_ids.iter().filter_map(|v| v.as_str()) {
              // cancel_ids carries only the id: fire every in-flight
              // execution of it (ack-phase, current epoch, and any
              // superseded old-epoch run still executing locally).
              let keys: Vec<CancelKey> =
                map.keys().filter(|k| k.0 == id).cloned().collect();
              for key in keys {
                if let Some(tx) = map.remove(&key) {
                  let _ = tx.send(());
                }
              }
            }
          }
        }
        if let (Some(permit), Some(task)) = (permit, value.get("task")) {
          if !task.is_null() {
            let task = task.clone();
            let rt = Arc::clone(&runtime);
            let mgr2 = Arc::clone(&mgr);
            let app2 = app.clone();
            let client2 = Arc::clone(&client);
            tauri::async_runtime::spawn(async move {
              execute_task(rt, mgr2, app2, client2, task, gen_id, permit).await;
            });
            claimed_task = true;
          }
        }
      }
      Err(e) => {
        let auth = is_auth_error(&e);
        runtime.set_status(gen_id, |s| {
          s.connected = false;
          s.state_label = if auth {
            "桌面派活口令错误（401），请检查设置".to_string()
          } else {
            "轮询失败，退避重试".to_string()
          };
          s.last_error = Some(e.chars().take(240).collect());
        });
        backoff = if auth {
          Duration::from_secs(60)
        } else {
          (backoff * 2).min(Duration::from_secs(60))
        };
      }
    }
    if claimed_task {
      continue; // poll again immediately to fill the second slot
    }

    tokio::select! {
      _ = tokio::time::sleep(backoff) => {}
      _ = stop_rx.changed() => {}
    }
  }
}
