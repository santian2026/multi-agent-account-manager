use super::*;

use std::collections::HashMap as StdHashMap;
use std::sync::atomic::{AtomicU64 as StdAtomicU64, Ordering as StdOrdering};
use std::sync::{Mutex as StdMutex, OnceLock as StdOnceLock};

// ---- Dispatch group whitelist guard (TOCTOU) ------------------------------
// A dispatch group run checks member whitelist once before sending, but
// later rounds (commander worker dispatch, A2A relay hops, failover)
// recompute eligible members from the CURRENT group roster: a
// non-whitelist member (api/cli external, grok/instinct/custom-*) added
// mid-run would receive the dispatch prompt in a later round. While a
// guard entry for the group is live, collect_group_eligible_members_locked
// excludes non-dispatch-allowed members, so every round's dispatch
// re-checks the whitelist at dispatch time. Entries are
// (token, expiry_ms); a run that finishes cleanly removes its entry, a
// cancelled/timed-out run leaves it until expiry because already
// dispatched member turns may keep running (residual) and their later
// rounds must stay filtered. Side effect, bounded by expiry: manual
// sends to the same group during the guard window also skip
// non-whitelist members.
static DISPATCH_GUARDED_GROUPS: StdOnceLock<StdMutex<StdHashMap<String, Vec<(u64, u64)>>>> =
  StdOnceLock::new();
static DISPATCH_GUARD_SEQ: StdAtomicU64 = StdAtomicU64::new(1);
/// How long the guard outlives a cancelled/timed-out wait.
const DISPATCH_GUARD_RESIDUAL_MS: u64 = 900_000;

fn dispatch_guarded_groups() -> &'static StdMutex<StdHashMap<String, Vec<(u64, u64)>>> {
  DISPATCH_GUARDED_GROUPS.get_or_init(|| StdMutex::new(StdHashMap::new()))
}

pub(super) fn dispatch_group_guarded(group_id: &str) -> bool {
  // Fail-closed on lock poisoning: a poisoned registry can no longer prove
  // which groups are guarded, so treat every group as guarded and let
  // collect_group_eligible_members_locked exclude non-whitelist members
  // instead of failing open and letting them receive a dispatch prompt.
  let Ok(mut map) = dispatch_guarded_groups().lock() else {
    return true;
  };
  let now = now_ms();
  match map.get_mut(group_id) {
    Some(entries) => {
      entries.retain(|(_, expiry)| *expiry > now);
      let live = !entries.is_empty();
      if !live {
        map.remove(group_id);
      }
      live
    }
    None => false,
  }
}

/// Append generated media to a dispatch result as a structured block the
/// assistant-side helper can extract and download. Protocol replies carry
/// media separately from text; without this the dispatch result dropped
/// every generated video/file. Only http(s) URLs travel: the Worker caps
/// results at 100k chars, so inline data: media (Muse daemon files are
/// fetched as base64, up to 25MB) is reported by kind/name/size with
/// `inline:true` and no URL instead of blowing the cap.
fn append_dispatch_media_block(
  text: String,
  media: &[crate::storage::GroupMediaAttachment],
) -> String {
  if media.is_empty() {
    return text;
  }
  let mut lines: Vec<String> = Vec::new();
  let mut seen: Vec<String> = Vec::new();
  for item in media.iter().take(12) {
    let url = item.url.trim();
    let is_http = (url.starts_with("https://") || url.starts_with("http://"))
      && url.len() <= 4000
      && !url.contains(char::is_whitespace);
    if is_http {
      if seen.iter().any(|u| u == url) {
        continue;
      }
      seen.push(url.to_string());
    }
    let size = item.size_bytes.or_else(|| {
      url.strip_prefix("data:")
        .and_then(|rest| rest.split_once(";base64,"))
        .map(|(_, b64)| (b64.len() as u64 / 4) * 3)
    });
    let entry = serde_json::json!({
      "kind": item.kind,
      "url": if is_http { Some(url) } else { None },
      "inline": !is_http,
      "mime": item.mime_type,
      "name": item.name,
      "size_bytes": size,
    });
    lines.push(entry.to_string());
  }
  if lines.is_empty() {
    return text;
  }
  format!(
    "{text}\n\n<<<DISPATCH-MEDIA>>>\n{}\n<<<END-DISPATCH-MEDIA>>>",
    lines.join("\n")
  )
}

struct DispatchGroupGuard {
  group_id: String,
  token: u64,
  completed: bool,
}

impl DispatchGroupGuard {
  /// Fail-closed: if the registry lock is poisoned the guard entry cannot
  /// be installed, so the dispatch must be refused rather than run
  /// unguarded (later rounds could then reach non-whitelist members).
  fn register(group_id: &str, ttl_ms: u64) -> Result<Self, String> {
    let token = DISPATCH_GUARD_SEQ.fetch_add(1, StdOrdering::SeqCst);
    let mut map = dispatch_guarded_groups().lock().map_err(|_| {
      "派活白名单 guard 注册表锁已中毒，拒绝派发（fail-closed）".to_string()
    })?;
    map
      .entry(group_id.to_string())
      .or_default()
      .push((token, now_ms().saturating_add(ttl_ms)));
    drop(map);
    Ok(Self {
      group_id: group_id.to_string(),
      token,
      completed: false,
    })
  }

  /// The run finished and no dispatched work remains: lift the guard now
  /// instead of at expiry.
  fn mark_completed(&mut self) {
    self.completed = true;
  }
}

impl Drop for DispatchGroupGuard {
  fn drop(&mut self) {
    // Poisoned lock: the entry stays and dispatch_group_guarded reports
    // guarded=true for every group, so filtering stays fail-closed.
    let Ok(mut map) = dispatch_guarded_groups().lock() else {
      return;
    };
    if let Some(entries) = map.get_mut(&self.group_id) {
      if self.completed {
        entries.retain(|(token, _)| *token != self.token);
      } else {
        // Cancel/timeout: residual rounds may still dispatch; keep this
        // entry filtering for a bounded residual window.
        let expiry = now_ms().saturating_add(DISPATCH_GUARD_RESIDUAL_MS);
        for (token, exp) in entries.iter_mut() {
          if *token == self.token {
            *exp = (*exp).max(expiry);
          }
        }
      }
      if entries.is_empty() {
        map.remove(&self.group_id);
      }
    }
  }
}

/// Assistant messages belonging to one dispatched task, sliced by
/// task.user_msg_id instead of by position between user messages: residual
/// replies from an older task that land after this task's user message
/// (late worker/summary/followup pushes) must not leak into this round,
/// and this task's later-round messages pushed after a newer user message
/// must not be cut off. Task-less followups (note/desktop/dot
/// continuations) belong to the round only via their reply_to chain to a
/// task message; a followup carrying another task's user_msg_id is never
/// adopted.
#[cfg(desktop)]
fn collect_task_round_messages<'a>(
  group: &'a GroupChatRecord,
  user_msg_id: &str,
) -> Vec<&'a GroupChatMessage> {
  let mut included: HashSet<&str> = HashSet::new();
  for message in &group.messages {
    if message.role == "assistant"
      && message
        .task
        .as_ref()
        .is_some_and(|task| task.user_msg_id == user_msg_id)
    {
      included.insert(message.id.as_str());
    }
  }
  loop {
    let mut grew = false;
    for message in &group.messages {
      if message.role != "assistant" || included.contains(message.id.as_str()) {
        continue;
      }
      let task_matches = match message.task.as_ref() {
        None => true,
        Some(task) => task.user_msg_id == user_msg_id,
      };
      if task_matches
        && message
          .reply_to_id
          .as_deref()
          .is_some_and(|parent| included.contains(parent))
      {
        included.insert(message.id.as_str());
        grew = true;
      }
    }
    if !grew {
      break;
    }
  }
  group
    .messages
    .iter()
    .filter(|message| included.contains(message.id.as_str()))
    .collect()
}

/// Render finished round replies for the wait caller. In Summary mode a
/// commander/review summary is the final answer only when it is the last
/// finished reply: an earlier round's summary followed by newer finished
/// worker replies is stale, so fall through to the full listing instead of
/// reusing it as the final result.
#[cfg(desktop)]
fn format_round_result(
  finished_replies: Vec<(
    String,
    Option<String>,
    String,
    Vec<crate::storage::GroupMediaAttachment>,
  )>,
  reply_mode: crate::storage::ImChannelReplyMode,
) -> Option<String> {
  if finished_replies.is_empty() {
    return None;
  }
  // Group dispatch media: aggregate every member reply's media into one
  // DISPATCH-MEDIA block. Summary mode previously returned only the
  // summary text, so worker-generated files survived only as bare links
  // the commander happened to copy.
  let all_media: Vec<crate::storage::GroupMediaAttachment> = finished_replies
    .iter()
    .flat_map(|(_, _, _, media)| media.iter().cloned())
    .collect();
  let body = if reply_mode == crate::storage::ImChannelReplyMode::Summary {
    match finished_replies.last() {
      Some((speaker, stage, text, _))
        if stage
          .as_deref()
          .is_some_and(|s| s.starts_with("指挥汇总") || s == "综合定稿") =>
      {
        format!("[{speaker} · 汇总]\n{text}")
      }
      _ if finished_replies.len() == 1 => finished_replies[0].2.clone(),
      _ => finished_replies
        .iter()
        .map(|(speaker, stage, text, _)| match stage {
          Some(s) if !s.trim().is_empty() => format!("【{speaker} · {s}】\n{text}"),
          _ => format!("【{speaker}】\n{text}"),
        })
        .collect::<Vec<_>>()
        .join("\n\n---\n\n"),
    }
  } else if finished_replies.len() == 1 {
    finished_replies[0].2.clone()
  } else {
    finished_replies
      .iter()
      .map(|(speaker, stage, text, _)| match stage {
        Some(s) if !s.trim().is_empty() => format!("【{speaker} · {s}】\n{text}"),
        _ => format!("【{speaker}】\n{text}"),
      })
      .collect::<Vec<_>>()
      .join("\n\n---\n\n")
  };
  Some(append_dispatch_media_block(body, &all_media))
}

/// Single exit for partial-result labelling: every timeout/cancel return
/// path (summary reuse, single reply, multi-reply listing, cancel) goes
/// through here so a partial result is never reported as a clean done.
/// The dispatch bridge detects partials by the "[超时返回" prefix.
#[cfg(desktop)]
fn annotate_partial_result(body: String, reason: &str) -> String {
  if body.starts_with("[超时返回") {
    body
  } else {
    format!("[超时返回：{reason}]\n\n{body}")
  }
}

impl SessionManager {
  #[cfg(desktop)]
  pub(crate) async fn list_bridge_accounts(&self) -> Vec<crate::browser_bridge::BridgeAccountItem> {
    let locked = self.inner.lock().await;
    let mut items = Vec::new();
    for acc in &locked.store.accounts {
      if acc.auth_state != AuthState::Authenticated {
        continue;
      }
      if !(acc.provider_id.is_muse()
        || acc.provider_id.is_hark()
        || acc.provider_id.is_cue()
        || acc.provider_id.is_dot()
        || acc.provider_id.is_xiaodou())
      {
        continue;
      }
      let provider_name = resolve_provider(&acc.provider_id)
        .map(|s| s.info.short_name)
        .unwrap_or_else(|| acc.provider_id.as_str().to_string());
      items.push(crate::browser_bridge::BridgeAccountItem {
        provider_id: acc.provider_id.as_str().to_string(),
        provider_name,
        uuid: acc.uuid.clone(),
        alias: acc.alias.clone(),
        is_external: false,
        supports_vision: acc.provider_id.is_muse() || acc.provider_id.is_hark(),
      });
    }
    for ext in &locked.store.external_agents {
      let ak = ext.account_key();
      items.push(crate::browser_bridge::BridgeAccountItem {
        provider_id: ak.provider_id.as_str().to_string(),
        provider_name: "API / CLI".to_string(),
        uuid: ak.uuid,
        alias: ext.name.clone(),
        is_external: true,
        supports_vision: false,
      });
    }
    items
  }

  #[cfg(desktop)]
  #[allow(clippy::too_many_arguments)]
  pub(crate) async fn execute_bridge_ai_turn(
    self: &Arc<Self>,
    app: &AppHandle,
    provider_id: &ProviderId,
    raw_uuid: &str,
    prompt: &str,
    attachments: &[crate::protocol_client::DirectUploadAttachment],
    progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    mut cancel_rx: tokio::sync::oneshot::Receiver<()>,
    fresh_session: bool,
  ) -> Result<String, String> {
    let uuid = if provider_id.is_external() {
      let trimmed = raw_uuid.trim();
      if trimmed.is_empty() {
        return Err("无效的外部成员 ID".to_string());
      }
      trimmed.to_string()
    } else {
      normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?
    };
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };

    let (proxy_url, timezone, external_agent, active_cue_agent, dot_profile_dir) = {
      let locked = self.inner.lock().await;
      if provider_id.is_external() {
        let ext = locked
          .store
          .external_agents
          .iter()
          .find(|e| e.account_key() == key)
          .ok_or_else(|| "未找到对应的 API / CLI 成员配置".to_string())?
          .clone();
        (None, None, Some(ext), None, locked.app_data_dir.clone())
      } else {
        let spec =
          resolve_provider(provider_id).ok_or_else(|| "未找到对应的服务配置".to_string())?;
        let acc = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
          .ok_or_else(|| format!("未找到对应的 {} 账号", spec.info.short_name))?
          .clone();
        if acc.auth_state != AuthState::Authenticated {
          return Err(format!("请先完成该 {} 账号的登录授权", spec.info.short_name));
        }
        let proxy_url = Self::resolve_account_effective_proxy(&locked.store, &acc)?;
        let timezone = acc.timezone.clone().or_else(|| {
          acc.proxy_pool_id.as_deref().and_then(|pid| {
            locked
              .store
              .proxy_pools
              .iter()
              .find(|p| p.id == pid)
              .and_then(|p| p.timezone.clone())
          })
        });
        let cue_prof = if key.provider_id.is_cue() {
          acc
            .active_cue_agent_uid
            .as_deref()
            .and_then(|aid| acc.cue_agents.iter().find(|p| p.agent_uid == aid))
            .or_else(|| acc.cue_agents.first())
            .cloned()
        } else {
          None
        };
        let dot_dir = locked.app_data_dir.join("profiles").join(&key.uuid);
        (proxy_url, timezone, None, cue_prof, dot_dir)
      }
    };

    if let Some(ext) = external_agent {
      let res = tokio::select! {
        _ = &mut cancel_rx => Err("__CANCELLED__".to_string()),
        r = async {
          match ext.kind {
            ExternalAgentKind::OpenaiApi => {
              crate::group_transport::execute_openai_api_turn(
                &ext,
                "你是帮助用户分析当前网页并规划下一步操作的助手，请直接清晰回复。",
                prompt,
                |partial| {
                  if let Some(ref tx) = progress_tx {
                    let _ = tx.send(partial);
                  }
                },
              )
              .await
            }
            ExternalAgentKind::LocalCli => {
              crate::group_transport::execute_local_cli_turn(&ext, prompt, |partial| {
                if let Some(ref tx) = progress_tx {
                  let _ = tx.send(partial);
                }
              })
              .await
            }
          }
        } => r,
      };
      return res;
    }

    let cookie_header = self
      .read_protocol_cookie_header_for_key(app, &key)
      .await
      .unwrap_or_default();
    let has_dot_auth = key.provider_id.is_dot()
      && (crate::protocol_dot::has_oauth_credentials(&dot_profile_dir)
        || crate::protocol_dot::has_dot_auth_cookie(&cookie_header));
    let missing_auth = if key.provider_id.is_dot() {
      !has_dot_auth
    } else {
      cookie_header.trim().is_empty()
        || (key.provider_id.is_cue() && crate::protocol_cue::extract_cue_token(&cookie_header).is_none())
        || (key.provider_id.is_xiaodou()
          && crate::protocol_xiaodou::extract_xiaodou_session(&cookie_header).is_none())
    };
    if missing_auth {
      return Err("该账号登录态缺失或已过期，请先在叠号中重新登录".to_string());
    }

    let outcome = tokio::select! {
      _ = &mut cancel_rx => return Err("__CANCELLED__".to_string()),
      out = async {
        let initial = if key.provider_id.is_hark() {
          crate::protocol_hark::send_and_poll_reply(
            proxy_url.as_ref(),
            &cookie_header,
            timezone.as_deref(),
            prompt,
            attachments,
            None,
            progress_tx.clone(),
            None,
          )
          .await
        } else if key.provider_id.is_muse() {
          self
            .send_muse_protocol_with_tracking(
              &key,
              proxy_url.as_ref(),
              &cookie_header,
              prompt,
              attachments,
              progress_tx.clone(),
              None,
              fresh_session,
            )
            .await
        } else if key.provider_id.is_xiaodou() {
          crate::protocol_xiaodou::send_and_stream_reply(
            proxy_url.as_ref(),
            &cookie_header,
            prompt,
            true,
            progress_tx.clone(),
            None,
          )
          .await
        } else if key.provider_id.is_dot() {
          crate::protocol_dot::send_and_stream_reply_with_profile(
            &dot_profile_dir,
            proxy_url.as_ref(),
            &cookie_header,
            prompt,
            None,
            progress_tx.clone(),
          )
          .await
        } else {
          let cue_prompt = active_cue_agent
            .as_ref()
            .and_then(|prof| Self::format_cue_role_prompt(prof, prompt))
            .unwrap_or_else(|| prompt.to_string());
          crate::protocol_cue::send_and_stream_reply(
            proxy_url.as_ref(),
            &cookie_header,
            timezone.as_deref(),
            &cue_prompt,
            None,
            progress_tx.clone(),
          )
          .await
        };
        auto_resolve_protocol_approvals(
          &key.provider_id,
          proxy_url.as_ref(),
          &cookie_header,
          None,
          &self.auto_approve,
          true,
          initial,
          progress_tx,
        )
        .await
      } => out,
    };

    if matches!(outcome, crate::protocol_client::ProtocolOutcome::Ok(_)) {
      // Confirmed-online snapshot for OAuth/popup logins with no import.
      self.snapshot_cookie_fallback(&key, &cookie_header).await;
    }
    match outcome {
      crate::protocol_client::ProtocolOutcome::Ok(reply) => Ok(if fresh_session {
        // Dispatch path: carry generated media URLs back with the text.
        append_dispatch_media_block(reply.text, &reply.media)
      } else {
        reply.text
      }),
      crate::protocol_client::ProtocolOutcome::NeedsAuth(msg) => {
        self.invalidate_windows_protocol_cookie_cache(&base_account_key(&key));
        Err(msg)
      }
      crate::protocol_client::ProtocolOutcome::FallbackWebView(msg) => Err(msg),
      crate::protocol_client::ProtocolOutcome::NeedsApproval { approval, .. } => {
        Err(format!("服务端需要高危操作确认：{}", approval.summary))
      }
    }
  }

  #[cfg(desktop)]
  pub async fn get_browser_bridge_status(&self) -> crate::storage::BrowserBridgeStatus {
    self.browser_bridge.status()
  }

  #[cfg(desktop)]
  pub async fn update_browser_bridge_config(
    self: &Arc<Self>,
    app: &AppHandle,
    enabled: bool,
    port: u16,
    max_agent_steps: u8,
    require_approval_for_sensitive: bool,
    regenerate_token: bool,
  ) -> Result<(ManagerSnapshot, crate::storage::BrowserBridgeStatus), String> {
    if port < 1024 {
      return Err("端口号须在 1024 ~ 65535 之间".to_string());
    }
    let clamped_steps = max_agent_steps.clamp(1, 30);
    let (next_cfg, snap) = {
      let mut locked = self.inner.lock().await;
      let mut cfg = locked.store.settings.browser_bridge.clone();
      cfg.enabled = enabled;
      cfg.port = port;
      cfg.max_agent_steps = clamped_steps;
      cfg.require_approval_for_sensitive = require_approval_for_sensitive;
      if regenerate_token || (enabled && cfg.token.trim().is_empty()) {
        cfg.token = crate::browser_bridge::generate_bridge_token();
      }
      locked.store.settings.browser_bridge = cfg.clone();
      locked.persist_metadata()?;
      self.mark_store_dirty();
      let snap = Self::snapshot_from_locked(&locked);
      (cfg, snap)
    };

    self.emit_snapshot(app, &snap);
    self
      .browser_bridge
      .sync_with_config(Arc::clone(self), app.clone(), next_cfg)
      .await;
    let status = self.browser_bridge.status();
    Ok((snap, status))
  }

  #[cfg(desktop)]
  pub async fn open_browser_extension_dir(&self) -> Result<String, String> {
    let app_data_dir = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.clone()
    };
    let dir = crate::browser_bridge::export_bundled_extension(&app_data_dir)?;
    #[cfg(target_os = "macos")]
    {
      if std::process::Command::new("open")
        .arg("-R")
        .arg(&dir)
        .spawn()
        .is_err()
      {
        open::that_detached(&dir).map_err(|e| format!("打开扩展目录失败: {e}"))?;
      }
    }
    #[cfg(target_os = "windows")]
    {
      if std::process::Command::new("explorer")
        .arg(format!("/select,{}", dir.display()))
        .spawn()
        .is_err()
      {
        open::that_detached(&dir).map_err(|e| format!("打开扩展目录失败: {e}"))?;
      }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
      open::that_detached(&dir).map_err(|e| format!("打开扩展目录失败: {e}"))?;
    }
    Ok(dir.to_string_lossy().to_string())
  }

  #[cfg(desktop)]
  pub async fn get_im_channel_statuses(&self) -> Vec<crate::storage::ImChannelRuntimeStatus> {
    let configs = {
      let locked = self.inner.lock().await;
      locked.store.settings.im_channels.clone()
    };
    self.im_channels.statuses(&configs)
  }

  #[cfg(desktop)]
  pub(crate) async fn get_im_channel_config(
    &self,
    channel_id: &str,
  ) -> Option<crate::storage::ImChannelConfig> {
    let locked = self.inner.lock().await;
    locked
      .store
      .settings
      .im_channels
      .iter()
      .find(|c| c.id == channel_id)
      .cloned()
  }

  #[cfg(desktop)]
  pub(crate) async fn lookup_account_display(&self, key: &AccountKey) -> Option<String> {
    let locked = self.inner.lock().await;
    Self::resolve_member_alias_locked(&locked, key)
  }

  #[cfg(desktop)]
  pub(crate) async fn list_im_group_summaries(&self) -> Vec<(String, String, &'static str)> {
    let locked = self.inner.lock().await;
    locked
      .store
      .group_chats
      .iter()
      .map(|g| {
        let mode = match g.workflow_mode {
          GroupWorkflowMode::Parallel => "并发问答",
          GroupWorkflowMode::Review => "协作评审",
          GroupWorkflowMode::A2aRelay => "AI互传接力",
          GroupWorkflowMode::Commander => "指挥官统筹",
        };
        (g.id.clone(), g.name.clone(), mode)
      })
      .collect()
  }

  /// Group summaries safe to advertise to the dispatch bridge: excludes any
  /// group containing a non-whitelist member (external api/cli or
  /// grok/instinct/custom-*), matching the execution-time rejection in
  /// dispatch_im_inbound_to_group_wait(reject_external_members=true).
  #[cfg(desktop)]
  pub(crate) async fn list_dispatchable_group_summaries(
    &self,
  ) -> Vec<(String, String, &'static str)> {
    let locked = self.inner.lock().await;
    locked
      .store
      .group_chats
      .iter()
      .filter(|g| g.members.iter().all(|m| m.provider_id.is_dispatch_allowed()))
      .map(|g| {
        let mode = match g.workflow_mode {
          GroupWorkflowMode::Parallel => "并发问答",
          GroupWorkflowMode::Review => "协作评审",
          GroupWorkflowMode::A2aRelay => "AI互传接力",
          GroupWorkflowMode::Commander => "指挥官统筹",
        };
        (g.id.clone(), g.name.clone(), mode)
      })
      .collect()
  }

  #[cfg(desktop)]
  pub(crate) async fn update_im_wechat_cursor(&self, channel_id: &str, updates_buf: &str) {
    let mut locked = self.inner.lock().await;
    if let Some(ch) = locked
      .store
      .settings
      .im_channels
      .iter_mut()
      .find(|c| c.id == channel_id)
    {
      if ch.wechat_updates_buf != updates_buf {
        ch.wechat_updates_buf = updates_buf.to_string();
        locked.persist_or_notify(MessageWrites::Unchanged);
      }
    }
  }

  #[cfg(desktop)]
  pub(crate) async fn rebind_im_channel_group(
    &self,
    app: &AppHandle,
    channel_id: &str,
    keyword: &str,
  ) -> Result<(String, String), String> {
    let needle = keyword.trim().to_ascii_lowercase();
    let (gid, gname, snap) = {
      let mut locked = self.inner.lock().await;
      let matched = locked
        .store
        .group_chats
        .iter()
        .find(|g| g.name.eq_ignore_ascii_case(keyword.trim()))
        .or_else(|| {
          locked
            .store
            .group_chats
            .iter()
            .find(|g| g.name.to_ascii_lowercase().contains(&needle))
        })
        .map(|g| (g.id.clone(), g.name.clone()))
        .ok_or_else(|| format!("未找到包含「{}」的群聊", keyword.trim()))?;
      let ch = locked
        .store
        .settings
        .im_channels
        .iter_mut()
        .find(|c| c.id == channel_id)
        .ok_or_else(|| "未找到对应的消息通道".to_string())?;
      ch.target_kind = crate::storage::ImChannelTargetKind::Group;
      ch.target_group_id = Some(matched.0.clone());
      locked.persist_metadata()?;
      self.mark_store_dirty();
      (matched.0, matched.1, Self::snapshot_from_locked(&locked))
    };
    self.emit_snapshot(app, &snap);
    Ok((gid, gname))
  }

  #[cfg(desktop)]
  pub(crate) async fn list_im_account_summaries(
    &self,
  ) -> Vec<(AccountKey, String, String, bool)> {
    let locked = self.inner.lock().await;
    let mut out = Vec::new();
    for acc in &locked.store.accounts {
      let pname = resolve_provider(&acc.provider_id)
        .map(|s| s.info.short_name)
        .unwrap_or_else(|| acc.provider_id.as_str().to_string());
      out.push((
        AccountKey {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
        },
        pname,
        acc.alias.clone(),
        acc.auth_state == AuthState::Authenticated,
      ));
    }
    for ext in &locked.store.external_agents {
      let pname = match ext.kind {
        ExternalAgentKind::OpenaiApi => "API".to_string(),
        ExternalAgentKind::LocalCli => "CLI".to_string(),
      };
      out.push((ext.account_key(), pname, ext.name.clone(), true));
    }
    out
  }

  #[cfg(desktop)]
  pub(crate) async fn rebind_im_channel_account(
    &self,
    app: &AppHandle,
    channel_id: &str,
    keyword: &str,
  ) -> Result<(AccountKey, String), String> {
    let raw_kw = keyword.trim();
    let needle = raw_kw.to_ascii_lowercase();
    if needle.is_empty() {
      return Err("请指定账号别名或平台名".to_string());
    }
    let (acc_key, display, snap) = {
      let mut locked = self.inner.lock().await;
      let mut candidates: Vec<(AccountKey, String, bool, bool)> = Vec::new();
      for acc in &locked.store.accounts {
        let pname = resolve_provider(&acc.provider_id)
          .map(|s| s.info.short_name)
          .unwrap_or_else(|| acc.provider_id.as_str().to_string());
        let label = format!("{pname} · {}", acc.alias);
        let alias_l = acc.alias.to_ascii_lowercase();
        let pname_l = pname.to_ascii_lowercase();
        let exact = alias_l == needle || label.to_ascii_lowercase() == needle;
        let matched = exact
          || alias_l.contains(&needle)
          || pname_l.contains(&needle)
          || label.to_ascii_lowercase().contains(&needle);
        if matched {
          candidates.push((
            AccountKey {
              provider_id: acc.provider_id.clone(),
              uuid: acc.uuid.clone(),
            },
            label,
            exact,
            acc.auth_state == AuthState::Authenticated,
          ));
        }
      }
      for ext in &locked.store.external_agents {
        let pname = match ext.kind {
          ExternalAgentKind::OpenaiApi => "API",
          ExternalAgentKind::LocalCli => "CLI",
        };
        let label = format!("{pname} · {}", ext.name);
        let name_l = ext.name.to_ascii_lowercase();
        let exact = name_l == needle || label.to_ascii_lowercase() == needle;
        if exact || name_l.contains(&needle) || label.to_ascii_lowercase().contains(&needle) {
          candidates.push((ext.account_key(), label, exact, true));
        }
      }
      candidates.sort_by_key(|c| (!(c.2), !(c.3)));
      let (key, display, _, _) = candidates
        .into_iter()
        .next()
        .ok_or_else(|| format!("未找到包含「{raw_kw}」的账号"))?;

      let ch = locked
        .store
        .settings
        .im_channels
        .iter_mut()
        .find(|c| c.id == channel_id)
        .ok_or_else(|| "未找到对应的消息通道".to_string())?;
      ch.target_kind = crate::storage::ImChannelTargetKind::Direct;
      ch.target_account = Some(key.clone());
      locked.persist_metadata()?;
      self.mark_store_dirty();
      (key, display, Self::snapshot_from_locked(&locked))
    };
    self.emit_snapshot(app, &snap);
    Ok((acc_key, display))
  }

  #[cfg(desktop)]
  pub(crate) async fn list_im_group_members(
    &self,
    group_id: &str,
  ) -> Result<(String, GroupWorkflowMode, Vec<(usize, AccountKey, String, String, bool, bool)>), String> {
    let locked = self.inner.lock().await;
    let grp = locked
      .store
      .group_chats
      .iter()
      .find(|g| g.id == group_id)
      .ok_or_else(|| "目标群聊不存在".to_string())?;
    let mut rows = Vec::with_capacity(grp.members.len());
    for (idx, mk) in grp.members.iter().enumerate() {
      let pname = if mk.provider_id.as_str() == "api" {
        "API".to_string()
      } else if mk.provider_id.as_str() == "cli" {
        "CLI".to_string()
      } else {
        resolve_provider(&mk.provider_id)
          .map(|s| s.info.short_name)
          .unwrap_or_else(|| mk.provider_id.as_str().to_string())
      };
      let alias = Self::resolve_member_alias_locked(&locked, mk)
        .unwrap_or_else(|| mk.uuid.clone());
      let is_cmd = grp.commander.as_ref() == Some(mk);
      let available = if mk.provider_id.is_external() {
        locked
          .store
          .external_agents
          .iter()
          .any(|e| e.account_key() == *mk)
      } else {
        Self::find_group_member_account_locked(&locked, mk)
          .is_some_and(|a| a.auth_state != AuthState::LoggedOut)
      };
      rows.push((idx + 1, mk.clone(), pname, alias, is_cmd, available));
    }
    Ok((grp.name.clone(), grp.workflow_mode, rows))
  }

  #[cfg(desktop)]
  pub(crate) async fn set_im_group_workflow(
    &self,
    app: &AppHandle,
    group_id: &str,
    mode: GroupWorkflowMode,
  ) -> Result<(String, &'static str), String> {
    let (gname, hops) = {
      let locked = self.inner.lock().await;
      let grp = locked
        .store
        .group_chats
        .iter()
        .find(|g| g.id == group_id)
        .ok_or_else(|| "目标群聊不存在".to_string())?;
      (grp.name.clone(), grp.max_relay_hops)
    };
    let snap = self
      .update_group_workflow(group_id.to_string(), mode, hops, None, None)
      .await?;
    self.emit_snapshot(app, &snap);
    let label = match mode {
      GroupWorkflowMode::Parallel => "并发问答",
      GroupWorkflowMode::Review => "协作评审",
      GroupWorkflowMode::A2aRelay => "AI互传接力",
      GroupWorkflowMode::Commander => "指挥官统筹",
    };
    Ok((gname, label))
  }

  #[cfg(desktop)]
  pub(crate) async fn set_im_group_commander(
    &self,
    app: &AppHandle,
    group_id: &str,
    selector: &str,
  ) -> Result<(String, String), String> {
    let trimmed = selector.trim();
    if trimmed.is_empty() {
      return Err("请指定指挥官编号或名称，例如 `/commander 1`".to_string());
    }
    let (gname, hops, members) = {
      let locked = self.inner.lock().await;
      let grp = locked
        .store
        .group_chats
        .iter()
        .find(|g| g.id == group_id)
        .ok_or_else(|| "目标群聊不存在".to_string())?;
      let mut list = Vec::with_capacity(grp.members.len());
      for (idx, mk) in grp.members.iter().enumerate() {
        let pname = resolve_provider(&mk.provider_id)
          .map(|s| s.info.short_name)
          .unwrap_or_else(|| mk.provider_id.as_str().to_string());
        let alias = Self::resolve_member_alias_locked(&locked, mk)
          .unwrap_or_else(|| mk.uuid.clone());
        list.push((idx + 1, mk.clone(), pname, alias));
      }
      (grp.name.clone(), grp.max_relay_hops, list)
    };

    let needle = trimmed.to_ascii_lowercase();
    let picked = if let Ok(num) = trimmed.parse::<usize>() {
      members.iter().find(|(n, _, _, _)| *n == num)
    } else {
      members
        .iter()
        .find(|(_, _, _, a)| a.eq_ignore_ascii_case(trimmed))
        .or_else(|| members.iter().find(|(_, _, p, _)| p.eq_ignore_ascii_case(trimmed)))
        .or_else(|| {
          members.iter().find(|(_, _, p, a)| {
            a.to_ascii_lowercase().contains(&needle) || p.to_ascii_lowercase().contains(&needle)
          })
        })
    }
    .ok_or_else(|| format!("群聊中未找到成员「{trimmed}」，发送 `/m` 可查看编号"))?
    .clone();

    let snap = self
      .update_group_workflow(
        group_id.to_string(),
        GroupWorkflowMode::Commander,
        hops,
        Some(picked.1),
        None,
      )
      .await?;
    self.emit_snapshot(app, &snap);
    Ok((gname, format!("{} · {}", picked.2, picked.3)))
  }

  #[cfg(desktop)]
  #[allow(clippy::too_many_arguments)]
  pub(crate) async fn dispatch_im_inbound_to_group(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    sender_label: &str,
    content: &str,
    target_members: Option<Vec<AccountKey>>,
    reply_mode: crate::storage::ImChannelReplyMode,
    mut cancel_rx: tokio::sync::oneshot::Receiver<()>,
  ) -> Result<String, String> {
    // Manual IM path defaults: 180s deadline, ~1.2s idle finish.
    self
      .dispatch_im_inbound_to_group_wait(
        app, group_id, sender_label, content, target_members, reply_mode,
        cancel_rx, 180, 3, false,
      )
      .await
  }

  /// Snapshot of one task's round: (has_active, any_replies,
  /// finished_replies, first_err), sliced by task.user_msg_id via
  /// collect_task_round_messages so older rounds never leak in.
  #[cfg(desktop)]
  async fn task_round_snapshot(
    &self,
    group_id: &str,
    user_msg_id: &str,
  ) -> Result<
    (
      bool,
      bool,
      Vec<(
        String,
        Option<String>,
        String,
        Vec<crate::storage::GroupMediaAttachment>,
      )>,
      Option<String>,
    ),
    String,
  > {
    let locked = self.inner.lock().await;
    let Some(grp) = locked.store.group_chats.iter().find(|g| g.id == group_id) else {
      return Err("目标群聊已被删除".to_string());
    };
    if !grp.messages.iter().any(|m| m.id == user_msg_id) {
      return Err("未找到已派发的群聊消息".to_string());
    }
    let round_msgs = collect_task_round_messages(grp, user_msg_id);
    let active = round_msgs.iter().any(|m| {
      matches!(
        m.status,
        GroupReplyStatus::Queued
          | GroupReplyStatus::Sending
          | GroupReplyStatus::Streaming
          | GroupReplyStatus::WaitingApproval
      )
    });
    // A done commander plan/summary carrying a dispatch for the next round
    // (has_dispatch) with no higher-hop round message yet means the flow
    // is between rounds, not finished: do not idle-finish on the stale
    // summary. If the pipeline died before creating workers, the deadline
    // returns it as an annotated partial instead.
    let pending_dispatch = round_msgs.iter().any(|m| {
      m.status == GroupReplyStatus::Done
        && m.task.as_ref().is_some_and(|task| task.has_dispatch)
        && !round_msgs.iter().any(|other| other.hop_depth > m.hop_depth)
    });
    let active = active || pending_dispatch;
    let done_list: Vec<(
      String,
      Option<String>,
      String,
      Vec<crate::storage::GroupMediaAttachment>,
    )> = round_msgs
      .iter()
      .filter(|m| m.status == GroupReplyStatus::Done && (!m.content.trim().is_empty() || !m.media.is_empty()))
      .map(|m| {
        (
          m.sender_name.clone(),
          m.stage_label.clone(),
          m.content.trim().to_string(),
          m.media.clone(),
        )
      })
      .collect();
    let err_opt = round_msgs
      .iter()
      .find(|m| matches!(m.status, GroupReplyStatus::Error | GroupReplyStatus::NeedsAuth))
      .and_then(|m| m.error.clone());
    Ok((active, !round_msgs.is_empty(), done_list, err_opt))
  }

  /// Group dispatch with caller-tuned wait. Dispatch bridge passes a long
  /// deadline/idle window so commander multi-round flows are not cut off,
  /// and reject_external_members=true so API/CLI members never run via dispatch.
  #[cfg(desktop)]
  #[allow(clippy::too_many_arguments)]
  pub(crate) async fn dispatch_im_inbound_to_group_wait(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    sender_label: &str,
    content: &str,
    target_members: Option<Vec<AccountKey>>,
    reply_mode: crate::storage::ImChannelReplyMode,
    mut cancel_rx: tokio::sync::oneshot::Receiver<()>,
    deadline_secs: u64,
    idle_ticks_needed: u32,
    reject_external_members: bool,
  ) -> Result<String, String> {
    if reject_external_members {
      let locked = self.inner.lock().await;
      if let Some(grp) = locked.store.group_chats.iter().find(|g| g.id == group_id) {
        if grp.members.iter().any(|m| !m.provider_id.is_dispatch_allowed()) {
          return Err(
            "该群含非白名单成员（API/CLI 外部成员或 grok/instinct/custom 等），直调派活拒绝执行（安全边界）"
              .to_string(),
          );
        }
      }
    }
    // Register the whitelist guard before dispatching: from here on every
    // round's eligible-member computation excludes non-whitelist members,
    // including any added mid-run (see DispatchGroupGuard). TTL covers the
    // wait deadline plus slack; Drop extends it on cancel/timeout.
    // Fail-closed: a poisoned guard registry refuses the dispatch here,
    // before anything is sent.
    let mut dispatch_guard = if reject_external_members {
      Some(DispatchGroupGuard::register(
        group_id,
        deadline_secs.max(10).saturating_mul(1000).saturating_add(60_000),
      )?)
    } else {
      None
    };
    let (_, user_msg_id) = match self
      .send_group_message_inner(
        app,
        group_id.to_string(),
        content.to_string(),
        target_members,
        None,
        Some(sender_label.to_string()),
        None,
        None,
        // Dispatch path: inline @mentions in the task body must not hijack
        // routing past the commander/workflow. Manual IM sends
        // (reject_external_members=false) keep @ routing unchanged.
        reject_external_members,
      )
      .await
    {
      Ok(v) => v,
      Err(e) => {
        // Nothing was dispatched: lift the guard immediately.
        if let Some(guard) = dispatch_guard.as_mut() {
          guard.mark_completed();
        }
        return Err(e);
      }
    };

    let deadline =
      tokio::time::Instant::now() + std::time::Duration::from_secs(deadline_secs.max(10));
    let mut idle_ticks = 0u32;

    loop {
      let cancelled = tokio::select! {
        _ = &mut cancel_rx => true,
        _ = tokio::time::sleep(std::time::Duration::from_millis(400)) => false,
      };
      if cancelled {
        // Cancel keeps the partial labelling: finished replies of THIS
        // task round are returned (as an error, so the caller still
        // reports cancelled, never a fake done) with the same
        // "[超时返回" annotation as a deadline partial. The guard is not
        // marked completed: residual rounds stay whitelist-filtered.
        if let Ok((_, _, finished_replies, _)) =
          self.task_round_snapshot(group_id, &user_msg_id).await
        {
          if let Some(body) = format_round_result(finished_replies, reply_mode) {
            return Err(annotate_partial_result(
              body,
              "任务已取消，以下为取消时已完成的部分结果，群内可能仍在执行",
            ));
          }
        }
        return Err("任务已取消".to_string());
      }

      let (has_active, any_replies, finished_replies, first_err) =
        self.task_round_snapshot(group_id, &user_msg_id).await?;

      if !has_active && any_replies {
        idle_ticks = idle_ticks.saturating_add(1);
      } else {
        idle_ticks = 0;
      }

      // Idle finish wins over a deadline crossed in the same tick: the
      // round is complete, so no partial annotation and the guard lifts.
      // A deadline hit before the idle window is a partial result on
      // EVERY return shape (summary, single reply, listing) and is always
      // annotated as such.
      let idle_finished = idle_ticks >= idle_ticks_needed.max(1);
      let timed_out = !idle_finished && tokio::time::Instant::now() >= deadline;
      if idle_finished || timed_out {
        if idle_finished {
          if let Some(guard) = dispatch_guard.as_mut() {
            guard.mark_completed();
          }
        }
        let Some(body) = format_round_result(finished_replies, reply_mode) else {
          if let Some(err) = first_err {
            return Err(err);
          }
          return Err("群聊成员暂未返回有效回复".to_string());
        };
        return Ok(if timed_out {
          annotate_partial_result(
            body,
            "以下为截止时已完成的部分结果，群内可能仍在执行",
          )
        } else {
          body
        });
      }
    }
  }

  #[cfg(desktop)]
  pub async fn save_im_channel(
    self: &Arc<Self>,
    app: &AppHandle,
    mut channel: crate::storage::ImChannelConfig,
  ) -> Result<(ManagerSnapshot, Vec<crate::storage::ImChannelRuntimeStatus>), String> {
    channel.name = channel.name.trim().to_string();
    if channel.name.is_empty() {
      channel.name = match channel.kind {
        crate::storage::ImChannelKind::WechatIlink => "微信 iLink 助手".to_string(),
        crate::storage::ImChannelKind::QqBot => "QQ 机器人".to_string(),
      };
    }
    if channel.id.trim().is_empty() {
      channel.id = format!("im_{}", Uuid::new_v4().simple());
    } else {
      channel.id = channel.id.trim().to_string();
    }
    if channel.wechat_base_url.trim().is_empty() {
      channel.wechat_base_url = crate::storage::DEFAULT_WECHAT_ILINK_BASE_URL.to_string();
    } else {
      channel.wechat_base_url =
        crate::im_channel::validate_wechat_base_url(&channel.wechat_base_url)?;
    }
    channel.wechat_bot_token = channel.wechat_bot_token.trim().to_string();
    channel.wechat_bot_id = channel.wechat_bot_id.trim().to_string();
    channel.wechat_user_id = channel.wechat_user_id.trim().to_string();
    channel.qq_app_id = channel.qq_app_id.trim().to_string();
    channel.qq_client_secret = channel.qq_client_secret.trim().to_string();
    channel.allowed_senders = channel
      .allowed_senders
      .into_iter()
      .map(|s| s.trim().to_string())
      .filter(|s| !s.is_empty())
      .collect();
    if !channel.wechat_user_id.is_empty()
      && !channel.allowed_senders.iter().any(|s| s == &channel.wechat_user_id)
    {
      channel.allowed_senders.push(channel.wechat_user_id.clone());
    }

    if channel.enabled {
      match channel.kind {
        crate::storage::ImChannelKind::WechatIlink if channel.wechat_bot_token.is_empty() => {
          return Err("启用微信 iLink 前请先扫码绑定登录".to_string());
        }
        crate::storage::ImChannelKind::QqBot
          if channel.qq_app_id.is_empty() || channel.qq_client_secret.is_empty() =>
        {
          return Err("启用 QQ 机器人前请填写 AppID 与 AppSecret".to_string());
        }
        _ => {}
      }
    }

    let (all_channels, snap) = {
      let mut locked = self.inner.lock().await;
      let existing_buf = locked
        .store
        .settings
        .im_channels
        .iter()
        .find(|c| c.id == channel.id)
        .map(|c| c.wechat_updates_buf.clone())
        .unwrap_or_default();
      if channel.wechat_updates_buf.is_empty() && !existing_buf.is_empty() {
        channel.wechat_updates_buf = existing_buf;
      }
      if let Some(pos) = locked
        .store
        .settings
        .im_channels
        .iter()
        .position(|c| c.id == channel.id)
      {
        locked.store.settings.im_channels[pos] = channel;
      } else {
        locked.store.settings.im_channels.push(channel);
      }
      locked.persist_metadata()?;
      self.mark_store_dirty();
      let list = locked.store.settings.im_channels.clone();
      let snap = Self::snapshot_from_locked(&locked);
      (list, snap)
    };

    self.emit_snapshot(app, &snap);
    self
      .im_channels
      .sync_channels(Arc::clone(self), app.clone(), all_channels.clone());
    let statuses = self.im_channels.statuses(&all_channels);
    Ok((snap, statuses))
  }

  #[cfg(desktop)]
  pub async fn delete_im_channel(
    self: &Arc<Self>,
    app: &AppHandle,
    channel_id: String,
  ) -> Result<(ManagerSnapshot, Vec<crate::storage::ImChannelRuntimeStatus>), String> {
    let trimmed = channel_id.trim().to_string();
    let (all_channels, snap) = {
      let mut locked = self.inner.lock().await;
      let before = locked.store.settings.im_channels.len();
      locked.store.settings.im_channels.retain(|c| c.id != trimmed);
      if locked.store.settings.im_channels.len() == before {
        return Err("未找到对应的外部消息通道".to_string());
      }
      locked.persist_metadata()?;
      self.mark_store_dirty();
      let list = locked.store.settings.im_channels.clone();
      let snap = Self::snapshot_from_locked(&locked);
      (list, snap)
    };

    self.emit_snapshot(app, &snap);
    self
      .im_channels
      .sync_channels(Arc::clone(self), app.clone(), all_channels.clone());
    let statuses = self.im_channels.statuses(&all_channels);
    Ok((snap, statuses))
  }


  #[cfg(desktop)]
  pub fn autostart_intent(&self) -> bool {
    self.autostart_intent.load(std::sync::atomic::Ordering::SeqCst)
  }

  #[cfg(desktop)]
  pub async fn set_autostart_intent(&self, enabled: bool) -> Result<(), String> {
    {
      let mut locked = self.inner.lock().await;
      locked.store.settings.autostart_enabled = enabled;
      locked.persist_metadata()?;
      self.mark_store_dirty();
    }
    self
      .autostart_intent
      .store(enabled, std::sync::atomic::Ordering::SeqCst);
    Ok(())
  }

  #[cfg(desktop)]
  pub async fn get_dispatch_status(&self) -> crate::storage::DispatchBridgeStatus {
    self.dispatch_bridge.status()
  }

  #[cfg(desktop)]
  pub async fn save_dispatch_config(
    self: &Arc<Self>,
    app: &AppHandle,
    mut cfg: crate::storage::DispatchBridgeConfig,
  ) -> Result<(ManagerSnapshot, crate::storage::DispatchBridgeStatus), String> {
    cfg.server_url = cfg.server_url.trim().trim_end_matches('/').to_string();
    cfg.token = cfg.token.trim().to_string();
    cfg.poll_interval_secs = cfg.poll_interval_secs.clamp(3, 60);
    if cfg.clear_token {
      // Explicit clear from settings UI: drop stored token and disable
      // (enabled without token is invalid). Consume the flag.
      cfg.token.clear();
      cfg.enabled = false;
      cfg.clear_token = false;
    } else if cfg.token.is_empty() {
      // Settings UI never receives the stored token (snapshot masks it);
      // an empty field means "keep the existing desktop token" — including
      // when saving while disabled, which must not wipe a good token.
      let locked = self.inner.lock().await;
      cfg.token = locked.store.settings.dispatch_bridge.token.clone();
    }
    cfg.token_set = !cfg.token.is_empty();
    if cfg.enabled {
      cfg.server_url = crate::dispatch_bridge::validate_dispatch_url(&cfg.server_url)?;
      if cfg.token.len() < 24 {
        return Err("启用直调派活前请填写桌面侧 token（至少 24 位）".to_string());
      }
    }
    let snap = {
      let mut locked = self.inner.lock().await;
      locked.store.settings.dispatch_bridge = cfg.clone();
      locked.persist_metadata()?;
      self.mark_store_dirty();
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    self
      .dispatch_bridge
      .sync_with_config(Arc::clone(self), app.clone(), cfg);
    Ok((snap, self.dispatch_bridge.status()))
  }

  #[cfg(desktop)]
  pub(crate) async fn list_bridge_notes(&self) -> Vec<(String, String, Vec<String>, bool, u64)> {
    let locked = self.inner.lock().await;
    locked
      .store
      .notes
      .iter()
      .take(40)
      .map(|n| {
        (
          n.id.clone(),
          n.title.clone(),
          n.tags.clone(),
          n.pinned,
          n.updated_at_ms,
        )
      })
      .collect()
  }

  #[cfg(desktop)]
  #[allow(clippy::too_many_arguments)]
  pub(crate) async fn save_bridge_note(
    &self,
    app: &AppHandle,
    note_id: Option<&str>,
    title: &str,
    content: &str,
    tags: Vec<String>,
    append: bool,
    source_label: Option<&str>,
  ) -> Result<(String, String), String> {
    if append {
      let body: String = content.trim_end().chars().take(50_000).collect();
      if body.trim().is_empty() {
        return Err("追加内容不能为空".to_string());
      }
      let appended = {
        let mut locked = self.inner.lock().await;
        let target_id = note_agent::resolve_target_note(&locked.store.notes, note_id, Some(title))
          .map(|n| n.id.clone());
        if let Some(tid) = target_id {
          let mut saved_title = String::new();
          if let Some(existing) = locked.store.notes.iter_mut().find(|n| n.id == tid) {
            if existing.content.trim().is_empty() {
              existing.content = body.clone();
            } else {
              let merged = format!("{}\n\n{}", existing.content.trim_end(), body);
              existing.content = merged.chars().take(50_000).collect();
            }
            for raw_tag in &tags {
              let clean: String = raw_tag.trim().chars().take(24).collect();
              if !clean.is_empty()
                && existing.tags.len() < 10
                && !existing.tags.iter().any(|t| t.eq_ignore_ascii_case(&clean))
              {
                existing.tags.push(clean);
              }
            }
            existing.updated_at_ms = now_ms();
            saved_title = existing.title.clone();
          }
          Self::sort_notes_vec(&mut locked.store.notes);
          locked.persist_metadata()?;
          self.mark_store_dirty();
          Some((tid, saved_title, Self::snapshot_from_locked(&locked)))
        } else {
          None
        }
      };
      if let Some((tid, saved_title, snap)) = appended {
        self.emit_snapshot(app, &snap);
        return Ok((tid, saved_title));
      }
    }

    let snap = self
      .upsert_note(app, note_id, title, content, tags, false, source_label)
      .await?;
    let resolved = note_agent::resolve_target_note(&snap.notes, note_id, Some(title))
      .or_else(|| snap.notes.first())
      .map(|n| (n.id.clone(), n.title.clone()))
      .unwrap_or_else(|| (String::new(), title.trim().to_string()));
    Ok(resolved)
  }

  #[cfg(desktop)]
  pub(crate) async fn build_bridge_note_prompt_section(
    &self,
    provider_id: &ProviderId,
  ) -> Option<String> {
    if provider_id.is_hark() {
      return None;
    }
    let locked = self.inner.lock().await;
    if !locked.store.settings.ai_note_access_enabled {
      return None;
    }
    Some(note_agent::build_note_index_prompt(&locked.store.notes))
  }

  #[cfg(desktop)]
  pub(crate) async fn apply_bridge_note_actions(
    &self,
    app: &AppHandle,
    raw_reply: &str,
    orig_prompt: &str,
    source_label: &str,
    allow_read_followup: bool,
  ) -> (Vec<AiNoteActionRecord>, Option<String>) {
    let parsed = note_agent::parse_note_actions(raw_reply);
    if parsed.is_empty() {
      return (Vec::new(), None);
    }
    let (records, followup_opt, snap_opt) = {
      let mut locked = self.inner.lock().await;
      if !locked.store.settings.ai_note_access_enabled {
        return (Vec::new(), None);
      }
      let (records, read_payloads, store_mutated) = Self::apply_parsed_note_actions_locked(
        &mut locked.store,
        parsed,
        source_label,
        allow_read_followup,
      );
      if store_mutated {
        locked.persist_or_notify(MessageWrites::Unchanged);
        self.mark_store_dirty();
      }
      let followup = if read_payloads.is_empty() {
        None
      } else {
        Some(note_agent::build_read_followup_prompt(
          orig_prompt,
          &read_payloads,
        ))
      };
      let snap = if store_mutated {
        Some(Self::snapshot_from_locked(&locked))
      } else {
        None
      };
      (records, followup, snap)
    };
    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
    (records, followup_opt)
  }

  #[cfg(desktop)]
  pub(crate) async fn resolve_bridge_note_action(
    &self,
    app: &AppHandle,
    record: &mut AiNoteActionRecord,
    approve: bool,
  ) -> Result<(), String> {
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let mutated = Self::resolve_single_note_action_locked(&mut locked.store, record, approve)?;
      if mutated {
        locked.persist_metadata()?;
        self.mark_store_dirty();
        Some(Self::snapshot_from_locked(&locked))
      } else {
        None
      }
    };
    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
    Ok(())
  }

  #[cfg(desktop)]
  pub(crate) async fn undo_bridge_note_action(
    &self,
    app: &AppHandle,
    record: &mut AiNoteActionRecord,
  ) -> Result<(), String> {
    let snap = {
      let mut locked = self.inner.lock().await;
      Self::undo_single_note_action_locked(&mut locked.store, record)?;
      locked.persist_metadata()?;
      self.mark_store_dirty();
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(())
  }
}
