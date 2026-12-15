// dispatch_bridge.rs — 「三天直调派活」桌面端桥接
// 桌面端主动出站轮询用户自建的派活队列（Cloudflare Worker），领取任务后本地执行并回传结果。
// 模式仿 im_channel.rs 的 ImChannelRuntime：generation + watch 停机信号 + 状态表。
// 安全边界：只出站 HTTPS 轮询（不开入站端口）；只执行派活（单账号一轮/群分发）；
// 不碰电脑操控/MCP/远程控制；token 只进 Authorization 头，永不打日志。

use crate::providers::ProviderId;
use crate::session_manager::SessionManager;
use crate::storage::{DispatchBridgeConfig, DispatchBridgeStatus, ImChannelReplyMode};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::AppHandle;
use tokio::sync::{oneshot, watch, Semaphore};

const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(60);
const TASK_TIMEOUT: Duration = Duration::from_secs(840); // < Worker 租约 900s
const MAX_CONCURRENT: usize = 2;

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
  // task_id -> cancel sender for in-flight tasks (filled by worker, fired on cancel_ids)
  cancels: Arc<StdMutex<HashMap<String, oneshot::Sender<()>>>>,
}

impl DispatchBridgeRuntime {
  pub fn new() -> Arc<Self> {
    Arc::new(Self {
      status: StdMutex::new(DispatchBridgeStatus::default()),
      stop_tx: StdMutex::new(None),
      generation: AtomicU64::new(0),
      cancels: Arc::new(StdMutex::new(HashMap::new())),
    })
  }

  pub fn status(&self) -> DispatchBridgeStatus {
    self.status.lock().map(|s| s.clone()).unwrap_or_default()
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
    let runtime = Arc::clone(self);
    tauri::async_runtime::spawn(async move {
      run_dispatch_worker(runtime, mgr, app, cfg, gen_id, stop_rx).await;
    });
  }
}

struct Client {
  http: reqwest::Client,
  base: String,
  token: String,
}

impl Client {
  async fn post(&self, path: &str, body: Value) -> Result<Value, String> {
    let resp = self
      .http
      .post(format!("{}{}", self.base, path))
      .bearer_auth(&self.token)
      .json(&body)
      .timeout(Duration::from_secs(20))
      .send()
      .await
      .map_err(|e| format!("派活服务器请求失败: {e}"))?;
    let status = resp.status();
    let value: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
      let msg = value
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown error");
      return Err(format!("派活服务器 {status}: {msg}"));
    }
    Ok(value)
  }
}

async fn heartbeat(client: &Client, mgr: &Arc<SessionManager>) -> Result<(), String> {
  let accounts: Vec<Value> = mgr
    .list_bridge_accounts()
    .await
    .iter()
    // External API/CLI members are never dispatch targets (command boundary).
    .filter(|a| !a.is_external)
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
  let groups: Vec<Value> = mgr
    .list_im_group_summaries()
    .await
    .iter()
    .map(|(id, name, mode)| json!({ "id": id, "name": name, "mode": mode }))
    .collect();
  client
    .post(
      "/v1/desktop/heartbeat",
      json!({
        "app_version": env!("CARGO_PKG_VERSION"),
        "accounts": accounts,
        "groups": groups,
      }),
    )
    .await?;
  Ok(())
}

fn classify_error(msg: &str) -> &'static str {
  // Permanent: retrying the same task cannot succeed (bad target, logged
  // out, external member). Everything else may have executed: unknown.
  const PERMANENT: &[&str] = &[
    "未找到", "重新登录", "登录态", "未知 provider", "缺 group_id",
    "外部成员", "无效", "已被删除", "高危操作确认",
  ];
  if PERMANENT.iter().any(|m| msg.contains(m)) {
    "permanent"
  } else {
    "unknown"
  }
}

async fn report_result(
  client: &Client,
  task_id: &str,
  epoch: u64,
  status: &str,
  result: Option<String>,
  error: Option<String>,
) {
  // Idempotent on the Worker side; retry a few times so a transient network
  // blip does not strand a finished task until lease expiry. Epoch fences
  // late results after redrive/reclaim.
  let error_kind = error.as_deref().map(classify_error);
  for attempt in 0..3 {
    let body = json!({
      "status": status, "result": result, "error": error,
      "epoch": epoch, "error_kind": error_kind,
    });
    match client
      .post(&format!("/v1/desktop/tasks/{task_id}/result"), body)
      .await
    {
      Ok(_) => return,
      Err(_) if attempt < 2 => tokio::time::sleep(Duration::from_secs(2 << attempt)).await,
      Err(_) => return,
    }
  }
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

  let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
  if let Ok(mut map) = runtime.cancels.lock() {
    map.insert(task_id.clone(), cancel_tx);
  }

  let mgr_exec = Arc::clone(&mgr);
  let app_exec = app.clone();
  let task_exec = task.clone();
  let mut join = tauri::async_runtime::spawn(async move {
    if kind == "group" {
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
      if provider_id.is_external() {
        return Err("直调派活拒绝 API/CLI 外部成员目标（安全边界）".to_string());
      }
      mgr_exec
        .execute_bridge_ai_turn(&app_exec, &provider_id, uuid, &prompt, &[], None, cancel_rx)
        .await
    }
  });

  let outcome = tokio::select! {
    joined = &mut join => match joined {
      Ok(Ok(text)) => ("done", Some(text), None),
      Ok(Err(e)) if e == "__CANCELLED__" || e.contains("已取消") => {
        ("cancelled", None, Some("cancelled".to_string()))
      }
      Ok(Err(e)) => ("error", None, Some(e)),
      Err(e) => ("error", None, Some(format!("执行任务异常结束: {e}"))),
    },
    _ = tokio::time::sleep(TASK_TIMEOUT) => {
      if let Ok(mut map) = runtime.cancels.lock() {
        if let Some(tx) = map.remove(&task_id) {
          let _ = tx.send(());
        }
      }
      let _ = tokio::time::timeout(Duration::from_secs(10), &mut join).await;
      ("error", None, Some("timeout: 超过 840 秒未完成".to_string()))
    }
  };

  if let Ok(mut map) = runtime.cancels.lock() {
    map.remove(&task_id);
  }
  let epoch = task.get("epoch").and_then(|v| v.as_u64()).unwrap_or(0);
  report_result(&client, &task_id, epoch, outcome.0, outcome.1, outcome.2).await;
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
  let client = Arc::new(Client {
    http: reqwest::Client::new(),
    base,
    token: cfg.token.trim().to_string(),
  });
  let poll_interval = Duration::from_secs(cfg.poll_interval_secs.clamp(3, 60) as u64);
  let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT));
  let mut last_heartbeat: Option<std::time::Instant> = None;
  let mut backoff = poll_interval;

  loop {
    if *stop_rx.borrow() || runtime.generation.load(Ordering::SeqCst) != gen_id {
      return;
    }

    if last_heartbeat.is_none_or(|t| t.elapsed() >= HEARTBEAT_INTERVAL) {
      match heartbeat(&client, &mgr).await {
        Ok(()) => {
          last_heartbeat = Some(std::time::Instant::now());
          runtime.set_status(gen_id, |s| {
            s.connected = true;
            s.state_label = "已连接，等待派活".to_string();
            s.last_error = None;
          });
        }
        Err(e) => {
          runtime.set_status(gen_id, |s| {
            s.connected = false;
            s.state_label = "连接失败，重试中".to_string();
            s.last_error = Some(e.chars().take(240).collect());
          });
        }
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
    let running_ids: Vec<String> = runtime
      .cancels
      .lock()
      .map(|m| m.keys().cloned().collect())
      .unwrap_or_default();
    let mut claimed_task = false;
    match client
      .post(
        "/v1/desktop/poll",
        json!({ "running_ids": running_ids, "claim": can_claim }),
      )
      .await
    {
      Ok(value) => {
        backoff = poll_interval;
        runtime.set_status(gen_id, |s| {
          s.connected = true;
          s.last_poll_at_ms = Some(now_ms());
          s.last_error = None;
        });
        if let Some(cancel_ids) = value.get("cancel_ids").and_then(|v| v.as_array()) {
          if let Ok(mut map) = runtime.cancels.lock() {
            for id in cancel_ids.iter().filter_map(|v| v.as_str()) {
              if let Some(tx) = map.remove(id) {
                let _ = tx.send(());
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
        runtime.set_status(gen_id, |s| {
          s.connected = false;
          s.state_label = "轮询失败，退避重试".to_string();
          s.last_error = Some(e.chars().take(240).collect());
        });
        backoff = (backoff * 2).min(Duration::from_secs(60));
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
