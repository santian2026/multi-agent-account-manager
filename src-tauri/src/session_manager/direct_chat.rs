use super::*;

impl SessionManager {
  pub(super) fn uses_native_direct_stage(acc: &AccountRecord) -> bool {
    acc.provider_id.is_cue()
      || acc.provider_id.is_xiaodou()
      || (acc.provider_id.is_dot() && (!cfg!(desktop) || acc.lightweight_chat))
      || (acc.auth_state == AuthState::Authenticated
        && (acc.provider_id.is_hark() || acc.provider_id.is_muse())
        && acc.lightweight_chat)
  }

  pub(super) async fn read_protocol_cookie_header_for_key(
    &self,
    app: &AppHandle,
    key: &AccountKey,
  ) -> Result<String, String> {
    // WebView readback first; empty/error falls back to the on-disk
    // snapshot (import or last confirmed-online probe) for every
    // provider, so one empty readback never reads as logged out.
    match self.read_protocol_cookie_header_webview(app, key).await {
      Ok(header) if !header.trim().is_empty() => Ok(header),
      Ok(header) => Ok(self.load_cookie_fallback(key).await.unwrap_or(header)),
      Err(err) => match self.load_cookie_fallback(key).await {
        Some(saved) => Ok(saved),
        None => Err(err),
      },
    }
  }

  async fn read_protocol_cookie_header_webview(
    &self,
    app: &AppHandle,
    key: &AccountKey,
  ) -> Result<String, String> {
    if key.provider_id.is_cue() {
      return self.read_cue_cookie_header_for_key(app, key).await;
    }
    if key.provider_id.is_xiaodou() {
      return self.read_xiaodou_cookie_header_for_key(app, key).await;
    }
    let spec = resolve_provider(&key.provider_id).ok_or_else(|| "未找到对应的服务配置".to_string())?;
    #[cfg(target_os = "macos")]
    {
      let url = Url::parse(&spec.info.entry_url).map_err(|_| "服务入口地址无效".to_string())?;
      let parsed_uuid = Uuid::parse_str(&key.uuid).map_err(|_| "无效的账号 UUID".to_string())?;
      let (header, _) = platform::read_macos_cookies_for_url(app, parsed_uuid, url).await?;
      return Ok(header);
    }
    #[cfg(windows)]
    {
      let url = Url::parse(&spec.info.entry_url).map_err(|_| "服务入口地址无效".to_string())?;
      let in_warm_pool = {
        let locked = self.inner.lock().await;
        locked.warm_pool.contains_key(key)
      };
      if !in_warm_pool {
        let now = now_ms();
        if let Ok(cache) = self.windows_protocol_cookie_cache.lock() {
          if let Some((header, ts)) = cache.get(key) {
            if now.saturating_sub(*ts) < 300_000 && !header.trim().is_empty() {
              return Ok(header.clone());
            }
          }
        }
      }
      let (header, _) = self
        .read_windows_cookies_for_url(app, key, url)
        .await?;
      if !header.trim().is_empty() {
        if let Ok(mut cache) = self.windows_protocol_cookie_cache.lock() {
          cache.insert(key.clone(), (header.clone(), now_ms()));
        }
      }
      return Ok(header);
    }
    #[cfg(mobile)]
    {
      let urls = Self::collect_provider_cookie_urls(&spec)
        .into_iter()
        .map(|u| u.to_string())
        .collect::<Vec<_>>();
      let specs = platform::mobile::export_profile_cookies(app, &key.uuid, spec.cookie_hosts(), urls).await?;
      return Ok(
        specs
          .into_iter()
          .filter(|c| !c.name.trim().is_empty())
          .map(|c| format!("{}={}", c.name.trim(), c.value))
          .collect::<Vec<_>>()
          .join("; "),
      );
    }
    #[cfg(not(any(target_os = "macos", windows, mobile)))]
    {
      let _ = (app, spec);
      Err("当前平台暂不支持协议 Cookie 读取".to_string())
    }
  }

  pub(super) fn is_direct_thread_url(provider_id: &ProviderId, raw_url: &str) -> bool {
    let Ok(u) = Url::parse(raw_url.trim()) else {
      return false;
    };
    if u.scheme() != "https" {
      return false;
    }
    let host = u.host_str().unwrap_or("").to_ascii_lowercase();
    let path = u.path();
    if provider_id.is_hark() {
      return (host == "app.hark.com" || host.ends_with(".hark.com"))
        && path.starts_with("/chat/")
        && path.len() > 6;
    }
    if provider_id.is_muse() {
      return (host == "muse.ai" || host.ends_with(".muse.ai"))
        && ((path.starts_with("/c/") && path.len() > 3)
          || (path.starts_with("/chat/") && path.len() > 6)
          || (path.starts_with("/hatch/") && path.len() > 7));
    }
    if provider_id.is_cue() {
      return (host == "cue.im"
        || host.ends_with(".cue.im")
        || host == "manus.im"
        || host.ends_with(".manus.im"))
        && ((path.starts_with("/app/") && path.len() > 5)
          || (path.starts_with("/task/") && path.len() > 6)
          || (path.starts_with("/chat/") && path.len() > 6));
    }
    if provider_id.is_xiaodou() {
      return (host == "doubao.com" || host.ends_with(".doubao.com"))
        && path.starts_with("/chat/")
        && path.len() > 6;
    }
    if provider_id.is_dot() {
      return (host == "chatgpt.com" || host.ends_with(".chatgpt.com"))
        && ((path.starts_with("/dots/") && path.len() > 6)
          || (path.starts_with("/c/") && path.len() > 3));
    }
    false
  }

  pub(super) fn build_muse_direct_prompt(messages: &[GroupChatMessage], latest_user_content: &str) -> Option<String> {
    let history: Vec<String> = messages
      .iter()
      .rev()
      .filter(|m| m.status == GroupReplyStatus::Done && !m.content.trim().is_empty())
      .take(6)
      .collect::<Vec<_>>()
      .into_iter()
      .rev()
      .map(|m| {
        let speaker = if m.role == "user" { "用户" } else { "助手" };
        let snippet = m.content.trim().chars().take(600).collect::<String>();
        format!("{}: {}", speaker, snippet)
      })
      .collect();
    if history.is_empty() {
      None
    } else {
      Some(format!(
        "以下是同一会话中的近期上下文，请承接语境继续回复用户最新问题：\n{}\n\n用户最新问题：{}",
        history.join("\n"),
        latest_user_content
      ))
    }
  }

  pub async fn refresh_lightweight_account_status(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    emit_notice: bool,
  ) -> Result<ManagerSnapshot, String> {
    let (proxy_url, profile_dir, bound_thread_url) = {
      let locked = self.inner.lock().await;
      let acc = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .ok_or_else(|| "未找到对应的账号记录".to_string())?
        .clone();
      let bound_thread_url = locked
        .store
        .cue_direct_chats
        .iter()
        .find(|c| {
          c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
            && c.account_uuid == key.uuid
        })
        .and_then(|c| c.thread_url.clone());
      (
        Self::resolve_account_effective_proxy(&locked.store, &acc)?,
        locked.app_data_dir.join("profiles").join(&key.uuid),
        bound_thread_url,
      )
    };
    let cookie_header = match self.read_protocol_cookie_header_for_key(app, &key).await {
      Ok(h) => h,
      Err(err) => {
        // 读取失败 != 未登录，保留原状态
        eprintln!("[login] cookie read failed provider={} err={err}", key.provider_id.as_str());
        let mut locked = self.inner.lock().await;
        if emit_notice {
          locked.notice = Some(format!("读取登录 Cookie 失败，未判定登出：{err}"));
        }
        let snap = Self::snapshot_from_locked(&locked);
        drop(locked);
        self.emit_snapshot(app, &snap);
        return Ok(snap);
      }
    };

    if key.provider_id.is_hark() {
      match crate::protocol_hark::fetch_account_status(proxy_url.as_ref(), &cookie_header).await {
        crate::protocol_client::ProtocolOutcome::Ok(st) => {
          self.snapshot_cookie_fallback(&key, &cookie_header).await;
          let resolved_id = st.email.or(st.name);
          let _ = self
            .apply_detected_metadata(
              app,
              key.clone(),
              0,
              resolved_id,
              None,
              None,
              st.quota_text,
              st.quota_percent,
              st.quota_detail,
            )
            .await;
          #[cfg(target_os = "macos")]
          self.refresh_account_cookie_expiry(app, key.clone(), emit_notice).await;
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some("已同步 Hark 轻量协议状态与额度".to_string());
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
        crate::protocol_client::ProtocolOutcome::NeedsAuth(msg) => {
          self.apply_logged_out_state(app, key, 0).await;
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some(msg);
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
        crate::protocol_client::ProtocolOutcome::FallbackWebView(err) => {
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some(err);
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
        crate::protocol_client::ProtocolOutcome::NeedsApproval { approval, .. } => {
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some(format!("登录状态刷新需要确认：{}", approval.summary));
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
      }
    } else if key.provider_id.is_muse() {
      match crate::protocol_muse::fetch_account_status(proxy_url.as_ref(), &cookie_header).await {
        crate::protocol_client::ProtocolOutcome::Ok(st) => {
          self.snapshot_cookie_fallback(&key, &cookie_header).await;
          let _ = self
            .apply_detected_metadata(
              app,
              key.clone(),
              0,
              None,
              None,
              None,
              st.quota_text,
              st.quota_percent,
              st.quota_detail,
            )
            .await;
          #[cfg(target_os = "macos")]
          self.refresh_account_cookie_expiry(app, key.clone(), emit_notice).await;
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some("已同步 Muse 轻量协议状态与额度".to_string());
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
        crate::protocol_client::ProtocolOutcome::NeedsAuth(msg) => {
          self.apply_logged_out_state(app, key, 0).await;
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some(msg);
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
        crate::protocol_client::ProtocolOutcome::FallbackWebView(err) => {
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some(err);
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
        crate::protocol_client::ProtocolOutcome::NeedsApproval { approval, .. } => {
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some(format!("登录状态刷新需要确认：{}", approval.summary));
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
      }
    } else if key.provider_id.is_xiaodou() {
      match crate::protocol_xiaodou::fetch_account_status(proxy_url.as_ref(), &cookie_header).await {
        crate::protocol_client::ProtocolOutcome::Ok(st) => {
          self.snapshot_cookie_fallback(&key, &cookie_header).await;
          let resolved_id = st.name.or(st.mobile);
          let _ = self
            .apply_detected_metadata(
              app,
              key.clone(),
              0,
              resolved_id,
              None,
              st.avatar_url,
              st.quota_text,
              st.quota_percent,
              st.quota_detail,
            )
            .await;
          #[cfg(target_os = "macos")]
          self.refresh_account_cookie_expiry(app, key.clone(), emit_notice).await;
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some("已同步小豆协议状态与额度".to_string());
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
        crate::protocol_client::ProtocolOutcome::NeedsAuth(msg) => {
          self.apply_logged_out_state(app, key, 0).await;
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some(msg);
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
        crate::protocol_client::ProtocolOutcome::FallbackWebView(err) => {
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some(err);
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
        crate::protocol_client::ProtocolOutcome::NeedsApproval { approval, .. } => {
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some(format!("登录状态刷新需要确认：{}", approval.summary));
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
      }
    } else if key.provider_id.is_dot() {
      match crate::protocol_dot::resolve_session_info(
        &profile_dir,
        proxy_url.as_ref(),
        &cookie_header,
      )
      .await
      {
        crate::protocol_client::ProtocolOutcome::Ok(st) => {
          self.snapshot_cookie_fallback(&key, &cookie_header).await;
          let (dot_avatar, dot_quota) = tokio::join!(
            crate::protocol_dot::fetch_dot_avatar_data_url(
              proxy_url.as_ref(),
              &st,
              bound_thread_url.as_deref(),
            ),
            crate::protocol_dot::fetch_dot_quota(proxy_url.as_ref(), &st),
          );
          let resolved_id = st.email.or(st.display_name);
          let _ = self
            .apply_detected_metadata(
              app,
              key.clone(),
              0,
              resolved_id,
              None,
              dot_avatar.or(st.avatar_url),
              dot_quota.summary,
              dot_quota.remaining_percent,
              dot_quota.detail,
            )
            .await;
          #[cfg(target_os = "macos")]
          self.refresh_account_cookie_expiry(app, key.clone(), emit_notice).await;
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some("已同步 ChatGPT Dot 协议状态与额度信息".to_string());
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
        crate::protocol_client::ProtocolOutcome::NeedsAuth(msg) => {
          self.apply_logged_out_state(app, key, 0).await;
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some(msg);
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
        crate::protocol_client::ProtocolOutcome::FallbackWebView(err) => {
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some(err);
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
        crate::protocol_client::ProtocolOutcome::NeedsApproval { approval, .. } => {
          let mut locked = self.inner.lock().await;
          if emit_notice {
            locked.notice = Some(format!("登录状态刷新需要确认：{}", approval.summary));
          }
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          Ok(snap)
        }
      }
    } else if key.provider_id.is_cue() {
      self.refresh_cue_account_status(app, &key.uuid).await
    } else {
      eprintln!("[login] lightweight refresh unsupported provider={}", key.provider_id.as_str());
      let mut locked = self.inner.lock().await;
      if emit_notice {
        locked.notice = Some("该服务不支持协议刷新登录态，请打开账号页面确认或重新导入 Cookie".to_string());
      }
      let snap = Self::snapshot_from_locked(&locked);
      drop(locked);
      self.emit_snapshot(app, &snap);
      Ok(snap)
    }
  }

  pub async fn set_account_lightweight_chat(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
    enabled: bool,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    if !provider_id.is_hark() && !provider_id.is_muse() && !provider_id.is_dot() {
      return Err("仅 Hark、Muse 与 Dot 账号支持切换原生轻量单聊模式".to_string());
    }
    if provider_id.is_dot() && !enabled && !cfg!(desktop) {
      return Err("Dot 网页模式仅支持桌面端".to_string());
    }
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };
    let (is_active, is_authed, snap) = {
      let mut locked = self.inner.lock().await;
      let idx = locked
        .store
        .accounts
        .iter()
        .position(|a| a.provider_id == provider_id && a.uuid == uuid)
        .ok_or_else(|| "未找到对应的账号记录".to_string())?;
      let changed = locked.store.accounts[idx].lightweight_chat != enabled;
      let mut store_dirty = false;
      if changed {
        locked.store.accounts[idx].lightweight_chat = enabled;
        store_dirty = true;
      }
      let is_active = locked
        .active_slot
        .as_ref()
        .is_some_and(|s| s.account_key == key);
      let is_authed = locked.store.accounts[idx].auth_state == AuthState::Authenticated;
      let alias = locked.store.accounts[idx].alias.clone();
      if enabled {
        #[cfg(desktop)]
        {
          if let Some(entry) = locked.warm_pool.remove(&key) {
            if let Some(wv) = app.get_webview(&entry.webview_label) {
              if let Ok(cur_url) = wv.url() {
                if Self::is_direct_thread_url(&provider_id, cur_url.as_str()) {
                  let url_str = cur_url.to_string();
                  if let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
                    c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &provider_id
                      && c.account_uuid == uuid
                  }) {
                    if chat.thread_url.as_deref() != Some(url_str.as_str()) {
                      chat.thread_url = Some(url_str);
                      store_dirty = true;
                    }
                  } else {
                    locked.store.cue_direct_chats.push(CueDirectChatRecord {
                      provider_id: Some(provider_id.clone()),
                      account_uuid: uuid.clone(),
                      thread_url: Some(url_str),
                      last_remote_event_id: None,
                      active_topic_id: None,
                      active_topic_title: None,
                      archived_topics: Vec::new(),
                      messages: Vec::new(),
                    });
                    store_dirty = true;
                  }
                }
              }
            }
            Self::close_warm_entry(app, entry);
          }
          if is_active {
            Self::apply_desktop_layout_locked(app, &locked);
          }
        }
        locked.pending_open_urls.remove(&key);
        if changed {
          locked.notice = Some(format!("已为「{}」开启原生轻量单聊，已释放网页视图", alias));
        }
      } else {
        if provider_id.is_dot() && locked.dot_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
          locked.dot_browser_waiting_uuid = None;
          locked.dot_oauth_authorize_url = None;
        }
        if let Some(thread_url) = locked
          .store
          .cue_direct_chats
          .iter()
          .find(|c| {
            c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &provider_id
              && c.account_uuid == uuid
          })
          .and_then(|c| c.thread_url.clone())
          .filter(|tu| Self::is_direct_thread_url(&provider_id, tu))
        {
          locked.pending_open_urls.insert(key.clone(), thread_url);
        }
        if changed {
          locked.notice = Some(format!("已将「{}」切换回网页端模式", alias));
        }
      }
      if store_dirty {
        locked.persist_metadata()?;
      }
      let snap = Self::snapshot_from_locked(&locked);
      (is_active, is_authed, snap)
    };
    if provider_id.is_dot() && !enabled {
      self.cancel_pending_dot_oauth_for_uuid(&uuid);
    }
    self.emit_snapshot(app, &snap);
    if !enabled && is_active {
      return self.switch_account_internal(app, key, true).await;
    }
    if enabled && (!is_authed || provider_id.is_dot()) {
      let _ = self.refresh_lightweight_account_status(app, key, false).await;
      return Ok(self.get_snapshot().await);
    }
    Ok(snap)
  }

  pub async fn batch_set_lightweight_chat(
    self: &Arc<Self>,
    app: &AppHandle,
    enabled: bool,
  ) -> Result<ManagerSnapshot, String> {
    let (changed_count, need_switch_key, snap) = {
      let mut locked = self.inner.lock().await;
      let mut target_keys: Vec<(ProviderId, String)> = Vec::new();
      let mut changed_count = 0usize;
      for acc in &mut locked.store.accounts {
        if !acc.provider_id.is_muse() && !acc.provider_id.is_hark() {
          continue;
        }
        target_keys.push((acc.provider_id.clone(), acc.uuid.clone()));
        if acc.lightweight_chat != enabled {
          acc.lightweight_chat = enabled;
          changed_count += 1;
        }
      }
      if enabled {
        for (provider_id, uuid) in &target_keys {
          let key = AccountKey {
            provider_id: provider_id.clone(),
            uuid: uuid.clone(),
          };
          locked.pending_open_urls.remove(&key);
          #[cfg(desktop)]
          if let Some(entry) = locked.warm_pool.remove(&key) {
            if let Some(wv) = app.get_webview(&entry.webview_label) {
              if let Ok(cur_url) = wv.url() {
                if Self::is_direct_thread_url(provider_id, cur_url.as_str()) {
                  let url_str = cur_url.to_string();
                  if let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
                    c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == provider_id
                      && c.account_uuid == *uuid
                  }) {
                    chat.thread_url = Some(url_str);
                  } else {
                    locked.store.cue_direct_chats.push(CueDirectChatRecord {
                      provider_id: Some(provider_id.clone()),
                      account_uuid: uuid.clone(),
                      thread_url: Some(url_str),
                      last_remote_event_id: None,
                      active_topic_id: None,
                      active_topic_title: None,
                      archived_topics: Vec::new(),
                      messages: Vec::new(),
                    });
                  }
                }
              }
            }
            Self::close_warm_entry(app, entry);
          }
        }
        #[cfg(desktop)]
        Self::apply_desktop_layout_locked(app, &locked);
      } else {
        for (provider_id, uuid) in &target_keys {
          let key = AccountKey {
            provider_id: provider_id.clone(),
            uuid: uuid.clone(),
          };
          if let Some(thread_url) = locked
            .store
            .cue_direct_chats
            .iter()
            .find(|c| {
              c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == provider_id
                && c.account_uuid == *uuid
            })
            .and_then(|c| c.thread_url.clone())
            .filter(|tu| Self::is_direct_thread_url(provider_id, tu))
          {
            locked.pending_open_urls.insert(key, thread_url);
          }
        }
      }
      if changed_count > 0 {
        locked.notice = Some(if enabled {
          format!("已将 {changed_count} 个账号切换为原生轻量模式")
        } else {
          format!("已将 {changed_count} 个账号切回网页端模式")
        });
        locked.persist_metadata()?;
        self.mark_store_dirty();
      } else {
        locked.notice = Some("当前没有需要切换的账号".to_string());
      }
      let need_switch_key = if !enabled {
        locked
          .active_slot
          .as_ref()
          .map(|s| s.account_key.clone())
          .filter(|k| k.provider_id.is_muse() || k.provider_id.is_hark())
      } else {
        None
      };
      (changed_count, need_switch_key, Self::snapshot_from_locked(&locked))
    };
    self.emit_snapshot(app, &snap);
    if let Some(active_key) = need_switch_key {
      if changed_count > 0 {
        return self.switch_account_internal(app, active_key, true).await;
      }
    }
    Ok(snap)
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn update_direct_reply(
    self: &Arc<Self>,
    app: &AppHandle,
    provider_id: &ProviderId,
    account_uuid: &str,
    msg_id: &str,
    status: GroupReplyStatus,
    content: Option<String>,
    error: Option<Option<String>>,
    media: Option<Vec<GroupMediaAttachment>>,
    thread_url: Option<String>,
    pending_approval: Option<Option<DirectApprovalRequest>>,
    persist: bool,
  ) {
    let (snap, notify_info) = {
      let mut locked = self.inner.lock().await;
      let display_alias = locked
        .store
        .accounts
        .iter()
        .find(|a| &a.provider_id == provider_id && a.uuid == account_uuid)
        .map(|a| a.alias.clone())
        .or_else(|| {
          locked
            .store
            .external_agents
            .iter()
            .find(|e| provider_id.is_external() && e.id == account_uuid)
            .map(|e| e.name.clone())
        })
        .unwrap_or_else(|| account_uuid.chars().take(6).collect());
      let provider_label = resolve_provider(provider_id)
        .map(|s| s.info.short_name)
        .unwrap_or_else(|| {
          if provider_id.is_external() {
            "外部 Agent".to_string()
          } else {
            provider_id.as_str().to_string()
          }
        });
      let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
        c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == provider_id
          && c.account_uuid == account_uuid
      }) else {
        return;
      };
      let new_thread_url = thread_url.filter(|s| !s.trim().is_empty());
      let crate::storage::CueDirectChatRecord {
        messages: active_messages,
        archived_topics,
        thread_url: active_thread_url,
        ..
      } = chat;
      let (msg, owner_thread_url): (&mut GroupChatMessage, &mut Option<String>) =
        if active_messages.iter().any(|m| m.id == msg_id) {
          let Some(m) = active_messages.iter_mut().find(|m| m.id == msg_id) else {
            return;
          };
          (m, active_thread_url)
        } else {
          let Some(topic) = archived_topics
            .iter_mut()
            .find(|t| t.messages.iter().any(|m| m.id == msg_id))
          else {
            return;
          };
          let crate::storage::DirectChatTopic {
            messages: topic_messages,
            thread_url: topic_thread_url,
            ..
          } = topic;
          let Some(m) = topic_messages.iter_mut().find(|m| m.id == msg_id) else {
            return;
          };
          (m, topic_thread_url)
        };
      let text_only = !persist && msg.status == GroupReplyStatus::Streaming && status == msg.status
        && !msg.content.trim().is_empty() && content.as_ref().is_some_and(|text| !text.trim().is_empty())
        && error.is_none() && media.is_none() && pending_approval.is_none()
        && new_thread_url.is_none() && msg.note_actions.is_empty();
      if let Some(tu) = new_thread_url {
        *owner_thread_url = Some(tu);
      }
      let prev_status = msg.status;
      msg.status = status;
      msg.stage_label = match status {
        GroupReplyStatus::Sending => Some("思考中…".to_string()),
        GroupReplyStatus::Streaming => Some("输入中…".to_string()),
        GroupReplyStatus::WaitingApproval => Some("等待授权…".to_string()),
        _ => None,
      };
      if let Some(txt) = content {
        msg.content = txt;
      }
      if let Some(err_opt) = error {
        msg.error = err_opt;
      }
      if let Some(items) = media {
        msg.media = items;
      }
      if let Some(ap_opt) = pending_approval {
        msg.pending_approval = ap_opt;
      }
      let has_content = !msg.content.trim().is_empty() || !msg.media.is_empty();
      let notify_info = if prev_status != GroupReplyStatus::Done
        && status == GroupReplyStatus::Done
        && msg.role == "assistant"
        && has_content
      {
        let preview = Self::format_notification_preview(
          &msg.content, !msg.media.is_empty(), self.ui_english.load(Ordering::Relaxed),
        );
        Some((format!("{provider_label} · {display_alias}"), preview))
      } else {
        None
      };
      let msg_id_copy = msg.id.clone();
      let stream_text = text_only.then(|| msg.content.clone());
      let thread_url_copy = owner_thread_url.clone();
      let need_snapshot_for_terminal = persist
        && matches!(
          status,
          GroupReplyStatus::Done
            | GroupReplyStatus::Error
            | GroupReplyStatus::NeedsAuth
            | GroupReplyStatus::WaitingApproval
        );
      let sync_candidate = if need_snapshot_for_terminal || status == GroupReplyStatus::Streaming {
        Some(Self::sanitize_sync_message_for_event(msg))
      } else {
        None
      };
      let direct_sync_item = if need_snapshot_for_terminal {
        locked.last_direct_stream_push_ms.remove(&msg_id_copy);
        sync_candidate.map(|m| (m, thread_url_copy, true))
      } else if status == GroupReplyStatus::Streaming
        && locked.store.settings.webdav.provider == CloudSyncProvider::SelfHosted
        && locked.store.settings.webdav.auto_sync_enabled
        && locked.store.settings.webdav.sync_realtime_enabled
        && locked.store.settings.computer_use.allow_remote_control
      {
        let now = now_ms();
        let last_ts = locked
          .last_direct_stream_push_ms
          .get(&msg_id_copy)
          .copied()
          .unwrap_or(0);
        if prev_status != GroupReplyStatus::Streaming || now.saturating_sub(last_ts) >= 1500 {
          if let Some(m) = sync_candidate {
            locked.last_direct_stream_push_ms.insert(msg_id_copy, now);
            Some((m, thread_url_copy, false))
          } else {
            None
          }
        } else {
          None
        }
      } else {
        None
      };
      if persist {
        if let Err(error) = locked.persist_message(msg_id) {
          let target = format!("{}:{account_uuid}", provider_id.as_str());
          if let Some(message) = Self::find_message_mut_locked(&mut locked.store, "direct", &target, msg_id) {
            message.status = GroupReplyStatus::Error;
            message.error = Some(error.clone());
          }
          locked.notice = Some(error);
          let snapshot = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snapshot);
          return;
        }
      }
      if let Some((sync_msg, tid, with_media)) = direct_sync_item {
        if persist {
          self.mark_store_dirty();
        }
        let media_dir = if with_media {
          Some(locked.app_data_dir.clone())
        } else {
          None
        };
        Self::spawn_self_hosted_event_push_with_media(
          app,
          &locked.store.settings.webdav,
          &self.self_hosted_rt,
          media_dir,
          "direct_message_upsert",
          format!("{}:{}:{}", provider_id.as_str(), account_uuid, sync_msg.id),
          crate::self_hosted_sync::SyncEventPayload::DirectMessageUpsert {
            provider_id: provider_id.clone(),
            account_uuid: account_uuid.to_string(),
            thread_url: tid,
            message: sync_msg,
          },
        );
      }
      if let Some(text) = stream_text {
        let key = format!("direct:{}:{account_uuid}", provider_id.as_str());
        if Self::emit_stream_text(app, &key, msg_id, &text) {
          return;
        }
      }
      (Self::snapshot_from_locked(&locked), notify_info)
    };
    self.emit_snapshot(app, &snap);
    if let Some((title, body)) = notify_info {
      self
        .notify_ai_reply(
          app,
          "direct",
          title,
          body,
          Some(provider_id.as_str().to_string()),
          Some(account_uuid.to_string()),
          None,
        )
        .await;
    }
  }

  pub async fn send_cue_direct_message(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
    raw_content: &str,
  ) -> Result<ManagerSnapshot, String> {
    self.send_direct_message(app, "cue", raw_uuid, raw_content, None).await
  }

  pub async fn send_direct_message(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
    raw_content: &str,
    attachments: Option<Vec<crate::protocol_client::DirectUploadAttachment>>,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    if !provider_id.is_cue()
      && !provider_id.is_hark()
      && !provider_id.is_muse()
      && !provider_id.is_xiaodou()
      && !provider_id.is_dot()
      && !provider_id.is_external()
    {
      return Err("该服务暂不支持原生协议单聊".to_string());
    }
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let content = raw_content.trim().chars().take(60000).collect::<String>();
    let atts = attachments.unwrap_or_default();
    if atts.len() > 6 {
      return Err("单次最多附加 6 个文件".to_string());
    }
    for att in &atts {
      if att.data_base64.trim().is_empty() && att.local_path.as_deref().is_some_and(|p| !p.trim().is_empty()) {
        continue;
      }
      if att.data_base64.len() > 70_000_000 {
        return Err(format!("文件「{}」体积超过 50MB 限制", att.name));
      }
    }
    if content.is_empty() && atts.is_empty() {
      return Err("请输入要发送的消息内容".to_string());
    }

    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };
    let (remote_target_device_id, proxy_url, timezone, external_agent, bound_thread_url, last_remote_event_id, context_prompt, user_msg_id, assistant_msg_id, snap) = {
      let mut locked = self.inner.lock().await;
      let (alias, proxy_url, timezone, external_agent, active_cue_agent, remote_target_dev) = if provider_id.is_external() {
        let ext = locked
          .store
          .external_agents
          .iter()
          .find(|e| e.account_key() == key)
          .ok_or_else(|| "未找到对应的 API / CLI 成员配置".to_string())?
          .clone();
        let target_dev = Self::resolve_remote_target_for_external(&locked, &ext);
        if let Some(ref target_id) = target_dev {
          let w = &locked.store.settings.webdav;
          if w.provider != CloudSyncProvider::SelfHosted
            || !w.auto_sync_enabled
            || w.auth_token.trim().is_empty()
            || !locked.self_hosted_sync_status.connected
          {
            return Err("请先登录并连接自建实时同步，再向远程电脑发送指令".to_string());
          }
          let now_check = now_ms();
          let Some(host) = locked.remote_hosts.get(target_id) else {
            return Err("目标电脑当前离线，请确认电脑端叠号已启动并连接同步".to_string());
          };
          if now_check.saturating_sub(host.last_seen_ms) > 120_000 {
            return Err("目标电脑心跳已超时，请确认电脑端叠号保持运行".to_string());
          }
          if !host.remote_control_enabled {
            return Err("目标电脑尚未在设置中开启「允许远程控制」".to_string());
          }
          if atts.iter().any(|a| {
            a.local_path
              .as_deref()
              .is_some_and(|p| !p.trim().is_empty())
          }) {
            return Err("远程控电脑任务暂不支持纯本地路径附件，请重新选择 50MB 以内的文件发送".to_string());
          }
          let total_b64: usize = atts.iter().map(|a| a.data_base64.len()).sum();
          if total_b64 > 1_200_000 {
            return Err("远程控电脑单次附件请控制在 900KB 以内".to_string());
          }
        }
        (ext.name.clone(), None, None, Some(ext), None, target_dev)
      } else {
        let spec = resolve_provider(&provider_id)
          .ok_or_else(|| "未找到对应的服务配置".to_string())?;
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
          acc.active_cue_agent_uid
            .as_deref()
            .and_then(|aid| acc.cue_agents.iter().find(|p| p.agent_uid == aid))
            .or_else(|| acc.cue_agents.first())
            .cloned()
        } else {
          None
        };
        (acc.alias, proxy_url, timezone, None, cue_prof, None)
      };

      let user_media = if atts.is_empty() {
        Vec::new()
      } else {
        Self::cache_user_upload_attachments(&locked.app_data_dir, &atts)?
      };
      #[cfg(desktop)]
      let cached_attach_note = if !user_media.is_empty() {
        Self::format_cached_attachment_paths(
          &locked.app_data_dir,
          &user_media,
          locked.store.settings.computer_use.enabled,
        )
      } else {
        None
      };
      let now = now_ms();
      let user_msg_id = Uuid::new_v4().hyphenated().to_string();
      let user_msg = GroupChatMessage {
        id: user_msg_id.clone(),
        role: "user".to_string(),
        sender: None,
        sender_name: "我".to_string(),
        content: content.clone(),
        created_at_ms: now,
        status: GroupReplyStatus::Done,
        targets: vec![key.clone()],
        error: None,
        stage_label: None,
        hop_depth: 0,
        auto_routed_channel: None,
        media: user_media,
        pending_approval: None,
        remote_id: None,
        note_actions: Vec::new(),
        reply_to_id: None,
        task: None,
      };
      let assistant_id = Uuid::new_v4().hyphenated().to_string();
      let assistant_msg = GroupChatMessage {
        id: assistant_id.clone(),
        role: "assistant".to_string(),
        sender: Some(key.clone()),
        sender_name: alias,
        content: String::new(),
        created_at_ms: now.saturating_add(1),
        status: GroupReplyStatus::Sending,
        targets: Vec::new(),
        error: None,
        stage_label: Some(if remote_target_dev.is_some() {
          "已发送至远程电脑执行…".to_string()
        } else {
          "思考中…".to_string()
        }),
        hop_depth: 0,
        auto_routed_channel: None,
        media: Vec::new(),
        pending_approval: None,
        remote_id: None,
        note_actions: Vec::new(),
        reply_to_id: None,
        task: None,
      };

      let pos = locked
        .store
        .cue_direct_chats
        .iter()
        .position(|c| {
          c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
            && c.account_uuid == uuid
        })
        .unwrap_or_else(|| {
          locked.store.cue_direct_chats.push(CueDirectChatRecord {
            provider_id: if key.provider_id.is_cue() {
              None
            } else {
              Some(key.provider_id.clone())
            },
            account_uuid: uuid.clone(),
            thread_url: None,
            last_remote_event_id: None,
            active_topic_id: None,
            active_topic_title: None,
            archived_topics: Vec::new(),
            messages: Vec::new(),
          });
          locked.store.cue_direct_chats.len() - 1
        });
      if key.provider_id.is_cue() {
        if let Some(ref prof) = active_cue_agent {
          let chat_ref = &mut locked.store.cue_direct_chats[pos];
          let role_topic_id = format!("cue-agent-{}", prof.agent_uid);
          let topic_mismatch = chat_ref
            .active_topic_id
            .as_deref()
            .is_some_and(|id| id.starts_with("cue-agent-") && id != role_topic_id);
          if topic_mismatch {
            Self::bind_cue_chat_to_role(chat_ref, prof);
          }
          if chat_ref.thread_url.is_none() && !prof.session_uid.is_empty() {
            chat_ref.thread_url = Some(format!("https://cue.im/chat/{}", prof.session_uid));
          }
          if chat_ref.active_topic_id.is_none() {
            chat_ref.active_topic_id = Some(format!("cue-agent-{}", prof.agent_uid));
            chat_ref.active_topic_title = Some(prof.name.clone());
          }
        }
      }
      let bound_thread = locked.store.cue_direct_chats[pos].thread_url.clone();
      let last_remote_event_id = locked.store.cue_direct_chats[pos].last_remote_event_id.clone();
      let mut ctx_prompt = if key.provider_id.is_muse() || key.provider_id.is_external() {
        let base_p = if content.is_empty() && !atts.is_empty() {
          "请查看并处理我上传的附件。"
        } else {
          content.as_str()
        };
        Self::build_muse_direct_prompt(&locked.store.cue_direct_chats[pos].messages, base_p)
          .or_else(|| {
            if content.is_empty() && !atts.is_empty() {
              Some(base_p.to_string())
            } else {
              None
            }
          })
      } else if key.provider_id.is_cue() {
        active_cue_agent
          .as_ref()
          .and_then(|prof| Self::format_cue_role_prompt(prof, &content))
      } else {
        None
      };
      if locked.store.settings.ai_note_access_enabled {
        let note_prefix = note_agent::build_note_index_prompt(&locked.store.notes);
        let base_user = ctx_prompt.take().unwrap_or_else(|| {
          if content.is_empty() && !atts.is_empty() {
            "请查看并处理我上传的附件。".to_string()
          } else {
            content.clone()
          }
        });
        ctx_prompt = Some(format!("{note_prefix}\n\n{base_user}"));
      }
      if !key.provider_id.is_external() {
        if let Some(cu_prefix) = Self::build_context_desktop_prompt(&locked) {
          let chat_key = format!("direct:{}:{}", key.provider_id.as_str(), uuid);
          crate::desktop_tools::reset_chat_desktop_session(&chat_key);
          let base_user = ctx_prompt.take().unwrap_or_else(|| {
            if content.is_empty() && !atts.is_empty() {
              "请查看并处理我上传的附件。".to_string()
            } else {
              content.clone()
            }
          });
          ctx_prompt = Some(format!("{cu_prefix}\n\n{base_user}"));
        }
      }
      #[cfg(desktop)]
      if let Some(ref attach_note) = cached_attach_note {
        let base_user = ctx_prompt.take().unwrap_or_else(|| {
          if content.is_empty() && !atts.is_empty() {
            "请查看并处理我上传的附件。".to_string()
          } else {
            content.clone()
          }
        });
        ctx_prompt = Some(format!("{base_user}\n\n{attach_note}"));
      }
      let sync_user_msg = Self::sanitize_sync_message_for_event(&user_msg);
      let msgs = &mut locked.store.cue_direct_chats[pos].messages;
      msgs.push(user_msg);
      msgs.push(assistant_msg);
      if let Err(error) = locked.persist_metadata() {
        let messages = &mut locked.store.cue_direct_chats[pos].messages;
        messages.truncate(messages.len() - 2);
        return Err(error);
      }
      if let Some(ref target_dev_id) = remote_target_dev {
        let local_dev_id = locked.store.settings.webdav.sync_device_id.clone();
        Self::spawn_self_hosted_event_push(
          app,
          &locked.store.settings.webdav,
          &self.self_hosted_rt,
          "remote_task_dispatch",
          format!("{}:{}:{}", target_dev_id, key.provider_id.as_str(), assistant_id),
          crate::self_hosted_sync::SyncEventPayload::RemoteTaskDispatch {
            target_device_id: target_dev_id.clone(),
            source_device_id: local_dev_id,
            provider_id: key.provider_id.clone(),
            account_uuid: uuid.clone(),
            user_msg_id: user_msg_id.clone(),
            assistant_msg_id: assistant_id.clone(),
            content: content.clone(),
            attachments: atts.clone(),
            created_at_ms: now,
          },
        );
      } else {
        Self::spawn_self_hosted_event_push_with_media(
          app,
          &locked.store.settings.webdav,
          &self.self_hosted_rt,
          Some(locked.app_data_dir.clone()),
          "direct_message_upsert",
          format!("{}:{}:{}", key.provider_id.as_str(), uuid, sync_user_msg.id),
          crate::self_hosted_sync::SyncEventPayload::DirectMessageUpsert {
            provider_id: key.provider_id.clone(),
            account_uuid: uuid.clone(),
            thread_url: bound_thread.clone(),
            message: sync_user_msg,
          },
        );
      }
      let snap = Self::snapshot_from_locked(&locked);
      (remote_target_dev, proxy_url, timezone, external_agent, bound_thread, last_remote_event_id, ctx_prompt, user_msg_id, assistant_id, snap)
    };
    if key.provider_id.is_cue() {
      self.cancel_group_cue_watcher_for_account(&key.uuid);
    } else if key.provider_id.is_dot() {
      self.cancel_dot_watchers_for_account(&key.uuid);
    }
    self.emit_snapshot(app, &snap);
    if remote_target_device_id.is_none() {
      self.dispatch_direct_turn(
        app,
        key,
        proxy_url,
        timezone,
        external_agent,
        content,
        atts,
        bound_thread_url,
        last_remote_event_id,
        context_prompt,
        Some(user_msg_id),
        assistant_msg_id,
        true,
      );
    }

    Ok(snap)
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) fn dispatch_direct_turn(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    proxy_url: Option<Url>,
    timezone: Option<String>,
    external_agent: Option<ExternalAgentRecord>,
    content: String,
    attachments: Vec<crate::protocol_client::DirectUploadAttachment>,
    bound_thread_url: Option<String>,
    last_remote_event_id: Option<String>,
    context_prompt: Option<String>,
    user_msg_id: Option<String>,
    assistant_msg_id: String,
    allow_read_followup: bool,
  ) {
    let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
    {
      if let Ok(mut map) = self.direct_inflight_cancels.lock() {
        map.insert((key.provider_id.clone(), key.uuid.clone(), assistant_msg_id.clone()), cancel_tx);
      }
    }

    let mgr = Arc::clone(self);
    let app_handle = app.clone();
    let orig_content = content.clone();
    tauri::async_runtime::spawn(async move {
      let cancel_key = (key.provider_id.clone(), key.uuid.clone(), assistant_msg_id.clone());
      if let Some(ext) = external_agent {
        let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let mgr_prog = Arc::clone(&mgr);
        let app_prog = app_handle.clone();
        let pid_prog = key.provider_id.clone();
        let uuid_prog = key.uuid.clone();
        let mid_prog = assistant_msg_id.clone();
        let fwd_handle = tauri::async_runtime::spawn(async move {
          while let Some(partial) = prog_rx.recv().await {
            mgr_prog
              .update_direct_reply(
                &app_prog,
                &pid_prog,
                &uuid_prog,
                &mid_prog,
                GroupReplyStatus::Streaming,
                Some(partial),
                None,
                None,
                None,
                None,
                false,
              )
              .await;
          }
        });

        let prompt_to_send = context_prompt.unwrap_or(content);
        #[cfg_attr(not(desktop), allow(unused_variables))]
        let (cu_settings, mcp_servers) = {
          let guard = mgr.inner.lock().await;
          (
            guard.store.settings.computer_use.clone(),
            guard.store.settings.mcp_servers.clone(),
          )
        };
        let ext_res = tokio::select! {
          _ = &mut cancel_rx => {
            crate::desktop_tools::trigger_emergency_stop();
            None
          }
          res = async {
            match ext.kind {
              ExternalAgentKind::OpenaiApi => {
                #[cfg(desktop)]
                if ext.enable_computer_use && cu_settings.enabled {
                  let app_prog_ev = app_handle.clone();
                  let ext_name_ev = ext.name.clone();
                  let prog_tx_loop = prog_tx.clone();
                  let mgr_ap = Arc::clone(&mgr);
                  let app_ap = app_handle.clone();
                  let pid_ap = key.provider_id.clone();
                  let uuid_ap = key.uuid.clone();
                  let mid_ap = assistant_msg_id.clone();
                  let loop_res = crate::group_transport::execute_openai_computer_use_loop(
                    &ext,
                    "你是运行在多智能体管理台中的直连单聊助手，可使用桌面工具协助用户操作电脑，并用清晰结构化的中文回复结果。",
                    &prompt_to_send,
                    &attachments,
                    &cu_settings,
                    &mcp_servers,
                    move |step, max_steps, action, partial| {
                      let _ = tauri::Emitter::emit(
                        &app_prog_ev,
                        "desktop-control-progress",
                        crate::desktop_tools::DesktopControlProgress {
                          active: true,
                          step,
                          max_steps,
                          action,
                          target_name: ext_name_ev.clone(),
                        },
                      );
                      if !partial.trim().is_empty() {
                        let _ = prog_tx_loop.send(partial);
                      }
                    },
                    move |req| {
                      let mgr_in = Arc::clone(&mgr_ap);
                      let app_in = app_ap.clone();
                      let pid_in = pid_ap.clone();
                      let uuid_in = uuid_ap.clone();
                      let mid_in = mid_ap.clone();
                      Box::pin(async move {
                        let rx = crate::desktop_tools::register_approval_waiter(
                          req.approval_id.clone(),
                        );
                        mgr_in
                          .update_direct_reply(
                            &app_in,
                            &pid_in,
                            &uuid_in,
                            &mid_in,
                            GroupReplyStatus::WaitingApproval,
                            None,
                            Some(None),
                            None,
                            None,
                            Some(Some(req)),
                            true,
                          )
                          .await;
                        Ok(rx.await.unwrap_or_else(|_| "deny".to_string()))
                      })
                    },
                  )
                  .await;
                  let _ = tauri::Emitter::emit(
                    &app_handle,
                    "desktop-control-progress",
                    crate::desktop_tools::DesktopControlProgress {
                      active: false,
                      step: 0,
                      max_steps: 0,
                      action: String::new(),
                      target_name: String::new(),
                    },
                  );
                  return loop_res;
                }
                crate::group_transport::execute_openai_api_turn_with_attachments(
                  &ext,
                  "你是运行在多智能体管理台中的直连单聊助手，请使用清晰结构化的中文或用户语言直接回复。",
                  &prompt_to_send,
                  &attachments,
                  |partial| {
                    let _ = prog_tx.send(partial);
                  },
                )
                .await
              }
              ExternalAgentKind::LocalCli => {
                #[cfg(desktop)]
                {
                  crate::group_transport::execute_local_cli_turn(&ext, &prompt_to_send, |partial| {
                    let _ = prog_tx.send(partial);
                  })
                  .await
                }
                #[cfg(not(desktop))]
                {
                  let _ = &prog_tx;
                  Err("移动端暂不支持执行本地 CLI 成员".to_string())
                }
              }
            }
          } => Some(res),
        };
        drop(prog_tx);
        if let Ok(mut map) = mgr.direct_inflight_cancels.lock() {
          map.remove(&cancel_key);
        }
        if ext_res.is_none() {
          fwd_handle.abort();
          let _ = mgr.finalize_cancelled_direct_reply(&app_handle, &key, &assistant_msg_id).await;
          return;
        }
        let _ = fwd_handle.await;
        match ext_res.unwrap() {
          Ok(final_text) => {
            let (clean_text, media) = mgr
              .process_reply_text_and_media(
                final_text,
                Vec::new(),
                &key.provider_id,
                proxy_url.as_ref(),
                "",
              )
              .await;
            let final_reply_copy = clean_text.clone();
            mgr
              .update_direct_reply(
                &app_handle,
                &key.provider_id,
                &key.uuid,
                &assistant_msg_id,
                GroupReplyStatus::Done,
                Some(clean_text),
                Some(None),
                if media.is_empty() { None } else { Some(media) },
                None,
                Some(None),
                true,
              )
              .await;
            mgr
              .handle_direct_reply_note_actions(
                &app_handle,
                &key,
                &proxy_url,
                &timezone,
                &Some(ext),
                &orig_content,
                &assistant_msg_id,
                &final_reply_copy,
                allow_read_followup,
              )
              .await;
          }
          Err(err_msg) => {
            mgr
              .update_direct_reply(
                &app_handle,
                &key.provider_id,
                &key.uuid,
                &assistant_msg_id,
                GroupReplyStatus::Error,
                None,
                Some(Some(err_msg)),
                None,
                None,
                Some(None),
                true,
              )
              .await;
          }
        }
        return;
      }

      let dot_profile_dir = {
        let locked = mgr.inner.lock().await;
        locked.app_data_dir.join("profiles").join(&key.uuid)
      };
      let cookie_header = mgr
        .read_protocol_cookie_header_for_key(&app_handle, &key)
        .await
        .unwrap_or_default();
      let has_dot_auth = key.provider_id.is_dot()
        && (crate::protocol_dot::has_oauth_credentials(&dot_profile_dir)
          || crate::protocol_dot::has_dot_auth_cookie(&cookie_header));
      let missing_auth = if key.provider_id.is_dot() {
        !has_dot_auth
      } else {
        cookie_header.trim().is_empty()
          || (key.provider_id.is_cue()
            && crate::protocol_cue::extract_cue_token(&cookie_header).is_none())
          || (key.provider_id.is_xiaodou()
            && crate::protocol_xiaodou::extract_xiaodou_session(&cookie_header).is_none())
      };
      if missing_auth {
        if let Ok(mut map) = mgr.direct_inflight_cancels.lock() {
          map.remove(&cancel_key);
        }
        let hint = if key.provider_id.is_cue() {
          "缺少 Cue 登录凭据，请重新授权".to_string()
        } else if key.provider_id.is_dot() {
          "请点击「打开系统浏览器登录」完成 OpenAI 授权".to_string()
        } else if key.provider_id.is_xiaodou() {
          "缺少小豆（豆包）登录 Cookie，请切回网页登录或导入 Cookie".to_string()
        } else {
          "未读取到登录 Cookie，请切回网页端刷新或重新登录".to_string()
        };
        mgr
          .update_direct_reply(
            &app_handle,
            &key.provider_id,
            &key.uuid,
            &assistant_msg_id,
            GroupReplyStatus::NeedsAuth,
            None,
            Some(Some(hint)),
            None,
            None,
            Some(None),
            true,
          )
          .await;
        return;
      }

      let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
      let mgr_prog = Arc::clone(&mgr);
      let app_prog = app_handle.clone();
      let pid_prog = key.provider_id.clone();
      let uuid_prog = key.uuid.clone();
      let mid_prog = assistant_msg_id.clone();
      let fwd_handle = tauri::async_runtime::spawn(async move {
        let mut last_emit = std::time::Instant::now()
          .checked_sub(std::time::Duration::from_secs(1))
          .unwrap_or_else(std::time::Instant::now);
        let mut latest_text: Option<String> = None;
        while let Some(partial) = prog_rx.recv().await {
          latest_text = Some(partial);
          if last_emit.elapsed() >= std::time::Duration::from_millis(120) {
            if let Some(txt) = latest_text.take() {
              last_emit = std::time::Instant::now();
              mgr_prog
                .update_direct_reply(
                  &app_prog,
                  &pid_prog,
                  &uuid_prog,
                  &mid_prog,
                  GroupReplyStatus::Streaming,
                  Some(txt),
                  None,
                  None,
                  None,
                  None,
                  false,
                )
                .await;
            }
          }
        }
        if let Some(txt) = latest_text {
          mgr_prog
            .update_direct_reply(
              &app_prog,
              &pid_prog,
              &uuid_prog,
              &mid_prog,
              GroupReplyStatus::Streaming,
              Some(txt),
              None,
              None,
              None,
              None,
              false,
            )
            .await;
        }
      });

      let mut cue_meta: Option<(Option<String>, Option<String>, Option<String>)> = None;
      let mut dot_followup_meta: Option<crate::protocol_dot::DotFollowupMeta> = None;
      let outcome_opt = tokio::select! {
        _ = &mut cancel_rx => None,
        res = async {
          let initial_outcome = if key.provider_id.is_hark() {
            let hark_prompt = context_prompt.as_deref().unwrap_or(&content);
            crate::protocol_hark::send_and_poll_reply(
              proxy_url.as_ref(),
              &cookie_header,
              timezone.as_deref(),
              hark_prompt,
              &attachments,
              bound_thread_url.as_deref(),
              Some(prog_tx.clone()),
              None,
            )
            .await
          } else if key.provider_id.is_muse() {
            let prompt_to_send = context_prompt.as_deref().unwrap_or(&content);
            mgr
              .send_muse_protocol_with_tracking(
                &key,
                proxy_url.as_ref(),
                &cookie_header,
                prompt_to_send,
                &attachments,
                Some(prog_tx.clone()),
                None,
                false,
              )
              .await
          } else if key.provider_id.is_xiaodou() {
            let clear_ctx = {
              let mut locked = mgr.inner.lock().await;
              locked.xiaodou_pending_clear.remove(&key)
            };
            let xd_prompt = context_prompt.as_deref().unwrap_or(&content);
            crate::protocol_xiaodou::send_and_stream_reply(
              proxy_url.as_ref(),
              &cookie_header,
              xd_prompt,
              clear_ctx,
              Some(prog_tx.clone()),
              None,
            )
            .await
          } else if key.provider_id.is_dot() {
            let dot_prompt = context_prompt.as_deref().unwrap_or(&content);
            match crate::protocol_dot::send_and_stream_reply_with_meta(
              &dot_profile_dir,
              proxy_url.as_ref(),
              &cookie_header,
              dot_prompt,
              bound_thread_url.as_deref(),
              Some(prog_tx.clone()),
              None,
              false,
            )
            .await
            {
              crate::protocol_client::ProtocolOutcome::Ok(res) => {
                dot_followup_meta = res.followup_meta;
                crate::protocol_client::ProtocolOutcome::Ok(res.reply)
              }
              crate::protocol_client::ProtocolOutcome::NeedsAuth(m) => {
                crate::protocol_client::ProtocolOutcome::NeedsAuth(m)
              }
              crate::protocol_client::ProtocolOutcome::FallbackWebView(m) => {
                crate::protocol_client::ProtocolOutcome::FallbackWebView(m)
              }
              crate::protocol_client::ProtocolOutcome::NeedsApproval {
                partial_text,
                thread_url,
                approval,
              } => crate::protocol_client::ProtocolOutcome::NeedsApproval {
                partial_text,
                thread_url,
                approval,
              },
            }
          } else {
            let cue_prompt = context_prompt.as_deref().unwrap_or(&content);
            match crate::protocol_cue::send_and_stream_reply_with_meta(
              proxy_url.as_ref(),
              &cookie_header,
              timezone.as_deref(),
              cue_prompt,
              bound_thread_url.as_deref(),
              last_remote_event_id.as_deref(),
              Some(prog_tx.clone()),
              None,
            )
            .await
            {
              crate::protocol_client::ProtocolOutcome::Ok(res) => {
                cue_meta = Some((res.last_event_id, res.user_remote_id, res.assistant_remote_id));
                crate::protocol_client::ProtocolOutcome::Ok(res.reply)
              }
              crate::protocol_client::ProtocolOutcome::NeedsAuth(m) => {
                crate::protocol_client::ProtocolOutcome::NeedsAuth(m)
              }
              crate::protocol_client::ProtocolOutcome::FallbackWebView(m) => {
                crate::protocol_client::ProtocolOutcome::FallbackWebView(m)
              }
              crate::protocol_client::ProtocolOutcome::NeedsApproval {
                partial_text,
                thread_url,
                approval,
              } => crate::protocol_client::ProtocolOutcome::NeedsApproval {
                partial_text,
                thread_url,
                approval,
              },
            }
          };
          auto_resolve_protocol_approvals(
            &key.provider_id,
            proxy_url.as_ref(),
            &cookie_header,
            bound_thread_url.as_deref(),
            &mgr.auto_approve,
            true,
            initial_outcome,
            Some(prog_tx),
          )
          .await
        } => Some(res),
      };

      if let Ok(mut map) = mgr.direct_inflight_cancels.lock() {
        map.remove(&cancel_key);
      }
      if outcome_opt.is_none() {
        fwd_handle.abort();
        let _ = mgr.finalize_cancelled_direct_reply(&app_handle, &key, &assistant_msg_id).await;
        return;
      }
      let _ = fwd_handle.await;

      match outcome_opt.unwrap() {
        crate::protocol_client::ProtocolOutcome::Ok(mut reply) => {
          let (clean_text, cached_media) = mgr
            .process_reply_text_and_media(
              std::mem::take(&mut reply.text),
              reply.media,
              &key.provider_id,
              proxy_url.as_ref(),
              &cookie_header,
            )
            .await;
          reply.text = clean_text;
          let media = if cached_media.is_empty() {
            None
          } else {
            Some(cached_media)
          };
          if let Some((last_ev_id, user_rid, asst_rid)) = cue_meta {
            let mut locked = mgr.inner.lock().await;
            if let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
              c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
                && c.account_uuid == key.uuid
            }) {
              let in_active_topic = chat.messages.iter().any(|m| m.id == assistant_msg_id);
              if let Some(eid) = last_ev_id {
                if in_active_topic {
                  chat.last_remote_event_id = Some(eid);
                } else if let Some(topic) = chat
                  .archived_topics
                  .iter_mut()
                  .find(|t| t.messages.iter().any(|m| m.id == assistant_msg_id))
                {
                  topic.last_remote_event_id = Some(eid);
                }
              }
              if let Some(ref urid) = user_rid {
                if let Some(uid) = user_msg_id.as_deref() {
                  if let Some(um) = chat.messages.iter_mut().find(|m| m.id == uid) {
                    um.remote_id = Some(urid.clone());
                  } else {
                    for topic in &mut chat.archived_topics {
                      if let Some(um) = topic.messages.iter_mut().find(|m| m.id == uid) {
                        um.remote_id = Some(urid.clone());
                        break;
                      }
                    }
                  }
                }
              }
              if let Some(rid) = asst_rid {
                if let Some(m) = chat.messages.iter_mut().find(|m| m.id == assistant_msg_id) {
                  m.remote_id = Some(rid);
                } else {
                  for topic in &mut chat.archived_topics {
                    if let Some(m) = topic.messages.iter_mut().find(|m| m.id == assistant_msg_id) {
                      m.remote_id = Some(rid);
                      break;
                    }
                  }
                }
              }
            }
          }
          if let Some(ref dmeta) = dot_followup_meta {
            if dmeta.initial_remote_ids.len() == 1 {
              let mut locked = mgr.inner.lock().await;
              if let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
                c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
                  && c.account_uuid == key.uuid
              }) {
                if let Some(m) = chat.messages.iter_mut().find(|m| m.id == assistant_msg_id) {
                  m.remote_id = Some(dmeta.initial_remote_ids[0].clone());
                } else {
                  for topic in &mut chat.archived_topics {
                    if let Some(m) = topic.messages.iter_mut().find(|m| m.id == assistant_msg_id) {
                      m.remote_id = Some(dmeta.initial_remote_ids[0].clone());
                      break;
                    }
                  }
                }
              }
            }
          }
          let final_reply_copy = reply.text.clone();
          mgr
            .update_direct_reply(
              &app_handle,
              &key.provider_id,
              &key.uuid,
              &assistant_msg_id,
              GroupReplyStatus::Done,
              Some(reply.text),
              Some(None),
              media,
              reply.thread_url,
              Some(None),
              true,
            )
            .await;
          let has_desktop_actions =
            !crate::desktop_tools::parse_desktop_action_blocks(&final_reply_copy).is_empty();
          if let Some(dmeta) = dot_followup_meta {
            if !has_desktop_actions {
              mgr.spawn_direct_dot_followup_watcher(
                &app_handle,
                key.clone(),
                assistant_msg_id.clone(),
                dot_profile_dir.clone(),
                proxy_url.clone(),
                cookie_header.clone(),
                timezone.clone(),
                orig_content.clone(),
                dmeta,
              );
            }
          }
          mgr
            .handle_direct_reply_note_actions(
              &app_handle,
              &key,
              &proxy_url,
              &timezone,
              &None,
              &orig_content,
              &assistant_msg_id,
              &final_reply_copy,
              allow_read_followup && !has_desktop_actions,
            )
            .await;
          mgr
            .handle_direct_reply_desktop_actions(
              &app_handle,
              &key,
              &proxy_url,
              &timezone,
              &orig_content,
              &assistant_msg_id,
              &final_reply_copy,
            )
            .await;
          let mgr_q = Arc::clone(&mgr);
          let app_q = app_handle.clone();
          let key_q = key.clone();
          tauri::async_runtime::spawn(async move {
            if key_q.provider_id.is_cue() {
              let _ = mgr_q.refresh_cue_account_status(&app_q, &key_q.uuid).await;
            } else {
              let _ = mgr_q.refresh_lightweight_account_status(&app_q, key_q, false).await;
            }
          });
        }
        crate::protocol_client::ProtocolOutcome::NeedsAuth(msg) => {
          mgr.invalidate_windows_protocol_cookie_cache(&base_account_key(&key));
          if key.provider_id.is_cue() {
            mgr.stop_cue_realtime_listener(&key.uuid);
          }
          mgr
            .update_direct_reply(
              &app_handle,
              &key.provider_id,
              &key.uuid,
              &assistant_msg_id,
              GroupReplyStatus::NeedsAuth,
              None,
              Some(Some(msg)),
              None,
              None,
              Some(None),
              true,
            )
            .await;
        }
        crate::protocol_client::ProtocolOutcome::NeedsApproval {
          partial_text,
          thread_url,
          approval,
        } => {
          let partial_opt = if partial_text.trim().is_empty() {
            None
          } else {
            Some(partial_text)
          };
          mgr
            .update_direct_reply(
              &app_handle,
              &key.provider_id,
              &key.uuid,
              &assistant_msg_id,
              GroupReplyStatus::WaitingApproval,
              partial_opt,
              Some(None),
              None,
              thread_url,
              Some(Some(approval)),
              true,
            )
            .await;
        }
        crate::protocol_client::ProtocolOutcome::FallbackWebView(msg) => {
          mgr
            .update_direct_reply(
              &app_handle,
              &key.provider_id,
              &key.uuid,
              &assistant_msg_id,
              GroupReplyStatus::Error,
              None,
              Some(Some(msg)),
              None,
              None,
              Some(None),
              true,
            )
            .await;
          if key.provider_id.is_cue() {
            let is_custom = {
              let locked = mgr.inner.lock().await;
              locked
                .store
                .accounts
                .iter()
                .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
                .is_some_and(Self::is_active_cue_role_custom)
            };
            if !is_custom {
              mgr.sync_cue_direct_messages(&app_handle, &key.uuid).await;
              mgr.ensure_cue_realtime_listener(&app_handle, key.uuid.clone());
            }
          }
        }
      }
    });
  }

  pub(super) async fn finalize_cancelled_direct_reply(
    self: &Arc<Self>,
    app: &AppHandle,
    key: &AccountKey,
    msg_id: &str,
  ) -> ManagerSnapshot {
    let snap = {
      let mut locked = self.inner.lock().await;
      let mut sync_cancel_msg: Option<(crate::storage::GroupChatMessage, Option<String>)> = None;
      if let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
        c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
          && c.account_uuid == key.uuid
      }) {
        if let Some(msg) = chat.messages.iter_mut().find(|m| m.id == msg_id) {
          if matches!(
            msg.status,
            GroupReplyStatus::Queued
              | GroupReplyStatus::Sending
              | GroupReplyStatus::Streaming
              | GroupReplyStatus::WaitingApproval
          ) {
            msg.stage_label = None;
            msg.pending_approval = None;
            if msg.content.trim().is_empty() {
              msg.status = GroupReplyStatus::Error;
              msg.error = Some("已手动停止生成".to_string());
            } else {
              msg.status = GroupReplyStatus::Done;
              msg.error = None;
            }
            sync_cancel_msg = Some((
              Self::sanitize_sync_message_for_event(msg),
              chat.thread_url.clone(),
            ));
          }
        }
      }
      if let Some((sync_msg, tid)) = sync_cancel_msg {
        locked.last_direct_stream_push_ms.remove(&sync_msg.id);
        locked.persist_or_notify(MessageWrites::Only(msg_id));
        Self::spawn_self_hosted_event_push_with_media(
          app,
          &locked.store.settings.webdav,
          &self.self_hosted_rt,
          Some(locked.app_data_dir.clone()),
          "direct_message_upsert",
          format!("{}:{}:{}", key.provider_id.as_str(), key.uuid, sync_msg.id),
          crate::self_hosted_sync::SyncEventPayload::DirectMessageUpsert {
            provider_id: key.provider_id.clone(),
            account_uuid: key.uuid.clone(),
            thread_url: tid,
            message: sync_msg,
          },
        );
      }
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    snap
  }

  pub async fn cancel_direct_message(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
    msg_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };
    if let Ok(mut map) = self.direct_inflight_cancels.lock() {
      if let Some(tx) = map.remove(&(provider_id.clone(), uuid.clone(), msg_id.to_string())) {
        let _ = tx.send(());
      }
    }
    if provider_id.is_external() {
      let locked = self.inner.lock().await;
      if let Some(target_device_id) = locked
        .store
        .external_agents
        .iter()
        .find(|e| e.account_key() == key)
        .and_then(|e| Self::resolve_remote_target_for_external(&locked, e))
      {
        Self::spawn_self_hosted_event_push(
          app,
          &locked.store.settings.webdav,
          &self.self_hosted_rt,
          "remote_task_cancel",
          format!("{}:{}:{}", target_device_id, provider_id.as_str(), msg_id),
          crate::self_hosted_sync::SyncEventPayload::RemoteTaskCancel {
            target_device_id,
            provider_id,
            account_uuid: uuid,
            msg_id: msg_id.to_string(),
          },
        );
      }
    }
    Ok(self.finalize_cancelled_direct_reply(app, &key, msg_id).await)
  }

  pub async fn retry_direct_message(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
    msg_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    if !provider_id.is_cue()
      && !provider_id.is_hark()
      && !provider_id.is_muse()
      && !provider_id.is_xiaodou()
      && !provider_id.is_dot()
      && !provider_id.is_external()
    {
      return Err("该服务暂不支持原生协议单聊".to_string());
    }
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };
    let (remote_target_device_id, proxy_url, timezone, external_agent, content, retry_atts, bound_thread_url, last_remote_event_id, context_prompt, retry_user_id, snap) = {
      let mut locked = self.inner.lock().await;
      let (proxy_url, timezone, external_agent, remote_target_dev) = if provider_id.is_external() {
        let ext = locked
          .store
          .external_agents
          .iter()
          .find(|e| e.account_key() == key)
          .ok_or_else(|| "未找到对应的 API / CLI 成员配置".to_string())?
          .clone();
        let target_dev = Self::resolve_remote_target_for_external(&locked, &ext);
        if let Some(ref target_id) = target_dev {
          let w = &locked.store.settings.webdav;
          if w.provider != CloudSyncProvider::SelfHosted
            || !w.auto_sync_enabled
            || w.auth_token.trim().is_empty()
            || !locked.self_hosted_sync_status.connected
          {
            return Err("请先登录并连接自建实时同步，再向远程电脑发送指令".to_string());
          }
          let now_check = now_ms();
          let Some(host) = locked.remote_hosts.get(target_id) else {
            return Err("目标电脑当前离线，请确认电脑端叠号已启动并连接同步".to_string());
          };
          if now_check.saturating_sub(host.last_seen_ms) > 120_000 {
            return Err("目标电脑心跳已超时，请确认电脑端叠号保持运行".to_string());
          }
          if !host.remote_control_enabled {
            return Err("目标电脑尚未在设置中开启「允许远程控制」".to_string());
          }
        }
        (None, None, Some(ext), target_dev)
      } else {
        let spec = resolve_provider(&provider_id)
          .ok_or_else(|| "未找到对应的服务配置".to_string())?;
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
        (proxy_url, timezone, None, None)
      };
      let cue_role_prof = if key.provider_id.is_cue() {
        locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
          .and_then(|acc| {
            acc
              .active_cue_agent_uid
              .as_deref()
              .and_then(|aid| acc.cue_agents.iter().find(|p| p.agent_uid == aid))
              .or_else(|| acc.cue_agents.first())
              .cloned()
          })
      } else {
        None
      };
      let pos = locked
        .store
        .cue_direct_chats
        .iter()
        .position(|c| {
          c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
            && c.account_uuid == uuid
        })
        .ok_or_else(|| "未找到对应的单聊会话记录".to_string())?;
      let msg_idx = locked.store.cue_direct_chats[pos]
        .messages
        .iter()
        .position(|m| m.id == msg_id && m.role == "assistant")
        .ok_or_else(|| "未找到可重试的回复消息".to_string())?;
      if !matches!(
        locked.store.cue_direct_chats[pos].messages[msg_idx].status,
        GroupReplyStatus::Error | GroupReplyStatus::NeedsAuth
      ) {
        return Err("仅支持对失败或待授权的消息点击重试".to_string());
      }
      let user_msg = locked.store.cue_direct_chats[pos].messages[..msg_idx]
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .ok_or_else(|| "找不到该回复对应的用户消息".to_string())?;
      let retry_user_id = user_msg.id.clone();
      let retry_user_media = user_msg.media.clone();
      let retry_atts: Vec<crate::protocol_client::DirectUploadAttachment> =
        Self::load_cached_attachments_from_media(&locked.app_data_dir, &retry_user_media)
          .into_iter()
          .map(|(att, _)| att)
          .collect();
      let prompt = user_msg.content.trim().chars().take(60000).collect::<String>();
      if prompt.is_empty() && retry_atts.is_empty() {
        return Err("纯附件消息缓存已失效，请重新选择附件发送".to_string());
      }
      #[cfg(desktop)]
      let retry_cached_attach_note = if !retry_user_media.is_empty() {
        Self::format_cached_attachment_paths(
          &locked.app_data_dir,
          &retry_user_media,
          locked.store.settings.computer_use.enabled,
        )
      } else {
        None
      };
      let mut ctx_prompt = if key.provider_id.is_muse() || key.provider_id.is_external() {
        let base_p = if prompt.is_empty() && !retry_atts.is_empty() {
          "请查看并处理我上传的附件。"
        } else {
          prompt.as_str()
        };
        Self::build_muse_direct_prompt(&locked.store.cue_direct_chats[pos].messages[..msg_idx], base_p)
          .or_else(|| {
            if prompt.is_empty() && !retry_atts.is_empty() {
              Some(base_p.to_string())
            } else {
              None
            }
          })
      } else if key.provider_id.is_cue() {
        cue_role_prof
          .as_ref()
          .and_then(|prof| Self::format_cue_role_prompt(prof, &prompt))
      } else {
        None
      };
      if locked.store.settings.ai_note_access_enabled {
        let note_prefix = note_agent::build_note_index_prompt(&locked.store.notes);
        let base_user = ctx_prompt.take().unwrap_or_else(|| {
          if prompt.is_empty() && !retry_atts.is_empty() {
            "请查看并处理我上传的附件。".to_string()
          } else {
            prompt.clone()
          }
        });
        ctx_prompt = Some(format!("{note_prefix}\n\n{base_user}"));
      }
      if !key.provider_id.is_external() {
        if let Some(cu_prefix) = Self::build_context_desktop_prompt(&locked) {
          let chat_key = format!("direct:{}:{}", key.provider_id.as_str(), uuid);
          crate::desktop_tools::reset_chat_desktop_session(&chat_key);
          let base_user = ctx_prompt.take().unwrap_or_else(|| {
            if prompt.is_empty() && !retry_atts.is_empty() {
              "请查看并处理我上传的附件。".to_string()
            } else {
              prompt.clone()
            }
          });
          ctx_prompt = Some(format!("{cu_prefix}\n\n{base_user}"));
        }
      }
      #[cfg(desktop)]
      if let Some(ref attach_note) = retry_cached_attach_note {
        let base_user = ctx_prompt.take().unwrap_or_else(|| {
          if prompt.is_empty() && !retry_atts.is_empty() {
            "请查看并处理我上传的附件。".to_string()
          } else {
            prompt.clone()
          }
        });
        ctx_prompt = Some(format!("{base_user}\n\n{attach_note}"));
      }
      if remote_target_dev.is_some() {
        if retry_atts.iter().any(|a| a.data_base64.trim().is_empty()) {
          return Err("远程控电脑任务暂不支持纯本地路径附件，请重新选择 50MB 以内的文件发送".to_string());
        }
        let total_b64: usize = retry_atts.iter().map(|a| a.data_base64.len()).sum();
        if total_b64 > 1_200_000 {
          return Err("远程控电脑单次附件请控制在 900KB 以内".to_string());
        }
      }
      let bound_thread = locked.store.cue_direct_chats[pos].thread_url.clone();
      let last_remote_event_id = locked.store.cue_direct_chats[pos].last_remote_event_id.clone();
      let target_msg = &mut locked.store.cue_direct_chats[pos].messages[msg_idx];
      target_msg.status = GroupReplyStatus::Sending;
      target_msg.content.clear();
      target_msg.error = None;
      target_msg.stage_label = Some("思考中…".to_string());
      target_msg.media.clear();
      target_msg.pending_approval = None;
      locked.persist()?;
      if let Some(ref target_dev_id) = remote_target_dev {
        let local_dev_id = locked.store.settings.webdav.sync_device_id.clone();
        Self::spawn_self_hosted_event_push(
          app,
          &locked.store.settings.webdav,
          &self.self_hosted_rt,
          "remote_task_dispatch",
          format!("{}:{}:{}", target_dev_id, key.provider_id.as_str(), msg_id),
          crate::self_hosted_sync::SyncEventPayload::RemoteTaskDispatch {
            target_device_id: target_dev_id.clone(),
            source_device_id: local_dev_id,
            provider_id: key.provider_id.clone(),
            account_uuid: uuid.clone(),
            user_msg_id: retry_user_id.clone(),
            assistant_msg_id: msg_id.to_string(),
            content: prompt.clone(),
            attachments: retry_atts
              .iter()
              .map(|a| crate::protocol_client::DirectUploadAttachment {
                local_path: None,
                ..a.clone()
              })
              .collect(),
            created_at_ms: now_ms(),
          },
        );
      }
      let snap = Self::snapshot_from_locked(&locked);
      (remote_target_dev, proxy_url, timezone, external_agent, prompt, retry_atts, bound_thread, last_remote_event_id, ctx_prompt, retry_user_id, snap)
    };
    if key.provider_id.is_cue() {
      self.cancel_group_cue_watcher_for_account(&key.uuid);
    } else if key.provider_id.is_dot() {
      self.cancel_dot_watchers_for_account(&key.uuid);
    }
    self.emit_snapshot(app, &snap);
    if remote_target_device_id.is_none() {
      self.dispatch_direct_turn(
        app,
        key,
        proxy_url,
        timezone,
        external_agent,
        content,
        retry_atts,
        bound_thread_url,
        last_remote_event_id,
        context_prompt,
        Some(retry_user_id),
        msg_id.to_string(),
        true,
      );
    }
    Ok(snap)
  }

  pub async fn resolve_direct_approval(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
    msg_id: &str,
    decision: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let clean_decision = decision.trim().to_string();
    if clean_decision.is_empty() {
      return Err("审批决策参数不能为空".to_string());
    }
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };

    let (is_desktop_approval, desktop_approval_id, desktop_snap_opt, remote_target_opt) = {
      let mut locked = self.inner.lock().await;
      let remote_target = if provider_id.is_external() {
        locked
          .store
          .external_agents
          .iter()
          .find(|e| e.account_key() == key)
          .and_then(|e| Self::resolve_remote_target_for_external(&locked, e))
      } else {
        None
      };
      if let Some(pos) = locked.store.cue_direct_chats.iter().position(|c| {
        c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
          && c.account_uuid == uuid
      }) {
        if let Some(msg_idx) = locked.store.cue_direct_chats[pos]
          .messages
          .iter()
          .position(|m| m.id == msg_id && m.role == "assistant")
        {
          if locked.store.cue_direct_chats[pos].messages[msg_idx]
            .pending_approval
            .as_ref()
            .is_some_and(|ap| ap.provider == "desktop")
          {
            let approval = locked.store.cue_direct_chats[pos].messages[msg_idx]
              .pending_approval
              .take()
              .unwrap();
            let msg_mut = &mut locked.store.cue_direct_chats[pos].messages[msg_idx];
            msg_mut.status = GroupReplyStatus::Streaming;
            msg_mut.error = None;
            msg_mut.stage_label = Some(if clean_decision.to_ascii_lowercase().contains("deny") {
              "已拒绝，继续处理…".to_string()
            } else {
              "已授权，继续执行…".to_string()
            });
            locked.persist()?;
            if let Some(ref target_device_id) = remote_target {
              Self::spawn_self_hosted_event_push(
                app,
                &locked.store.settings.webdav,
                &self.self_hosted_rt,
                "remote_approval_decision",
                format!("{}:{}:{}", target_device_id, approval.approval_id, clean_decision),
                crate::self_hosted_sync::SyncEventPayload::RemoteApprovalDecision {
                  target_device_id: target_device_id.clone(),
                  provider_id: key.provider_id.clone(),
                  account_uuid: uuid.clone(),
                  msg_id: msg_id.to_string(),
                  approval_id: approval.approval_id.clone(),
                  decision: clean_decision.clone(),
                },
              );
            }
            let snap = Self::snapshot_from_locked(&locked);
            (true, Some(approval.approval_id), Some(snap), remote_target)
          } else {
            (false, None, None, None)
          }
        } else {
          (false, None, None, None)
        }
      } else {
        (false, None, None, None)
      }
    };
    if is_desktop_approval {
      if let Some(snap) = desktop_snap_opt {
        self.emit_snapshot(app, &snap);
      }
      if remote_target_opt.is_none() {
        if let Some(ap_id) = desktop_approval_id {
          crate::desktop_tools::resolve_pending_desktop_approval(&ap_id, &clean_decision);
        }
      }
      return Ok(self.get_snapshot().await);
    }

    let (proxy_url, timezone, orig_content, bound_thread_url, approval, base_text, snap) = {
      let mut locked = self.inner.lock().await;
      let spec = resolve_provider(&provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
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
      let timezone = acc.timezone.clone();
      let pos = locked
        .store
        .cue_direct_chats
        .iter()
        .position(|c| {
          c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
            && c.account_uuid == uuid
        })
        .ok_or_else(|| "未找到对应的单聊会话记录".to_string())?;
      let bound_thread = locked.store.cue_direct_chats[pos].thread_url.clone();
      let msg_idx = locked.store.cue_direct_chats[pos]
        .messages
        .iter()
        .position(|m| m.id == msg_id && m.role == "assistant")
        .ok_or_else(|| "未找到对应的授权消息".to_string())?;
      let orig_content = locked.store.cue_direct_chats[pos]
        .messages[..msg_idx]
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.content.clone())
        .unwrap_or_default();
      let approval = locked.store.cue_direct_chats[pos].messages[msg_idx]
        .pending_approval
        .take()
        .ok_or_else(|| "当前消息没有待处理的授权请求".to_string())?;
      let base_text = locked.store.cue_direct_chats[pos].messages[msg_idx]
        .content
        .clone();
      let msg_mut = &mut locked.store.cue_direct_chats[pos].messages[msg_idx];
      msg_mut.status = GroupReplyStatus::Streaming;
      msg_mut.error = None;
      msg_mut.stage_label = Some(if clean_decision.to_ascii_lowercase().contains("deny") {
        "已拒绝，等待回复…".to_string()
      } else {
        "已授权，继续执行…".to_string()
      });
      locked.persist()?;
      let snap = Self::snapshot_from_locked(&locked);
      (proxy_url, timezone, orig_content, bound_thread, approval, base_text, snap)
    };
    self.emit_snapshot(app, &snap);

    let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
    {
      if let Ok(mut map) = self.direct_inflight_cancels.lock() {
        map.insert((key.provider_id.clone(), key.uuid.clone(), msg_id.to_string()), cancel_tx);
      }
    }

    let mgr = Arc::clone(self);
    let app_handle = app.clone();
    let mid = msg_id.to_string();
    tauri::async_runtime::spawn(async move {
      let cancel_key = (key.provider_id.clone(), key.uuid.clone(), mid.clone());
      let cookie_header = mgr
        .read_protocol_cookie_header_for_key(&app_handle, &key)
        .await
        .unwrap_or_default();
      if cookie_header.trim().is_empty() {
        if let Ok(mut map) = mgr.direct_inflight_cancels.lock() {
          map.remove(&cancel_key);
        }
        mgr
          .update_direct_reply(
            &app_handle,
            &key.provider_id,
            &key.uuid,
            &mid,
            GroupReplyStatus::NeedsAuth,
            None,
            Some(Some("未读取到登录 Cookie，请切回网页端刷新或重新登录".to_string())),
            None,
            None,
            Some(None),
            true,
          )
          .await;
        return;
      }

      let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
      let mgr_prog = Arc::clone(&mgr);
      let app_prog = app_handle.clone();
      let pid_prog = key.provider_id.clone();
      let uuid_prog = key.uuid.clone();
      let mid_prog = mid.clone();
      let base_prog = base_text.clone();
      let fwd_handle = tauri::async_runtime::spawn(async move {
        let mut last_emit = std::time::Instant::now()
          .checked_sub(std::time::Duration::from_secs(1))
          .unwrap_or_else(std::time::Instant::now);
        let mut latest_text: Option<String> = None;
        while let Some(partial) = prog_rx.recv().await {
          let merged = merge_protocol_reply_text(&base_prog, &partial);
          latest_text = Some(merged);
          if last_emit.elapsed() >= std::time::Duration::from_millis(120) {
            if let Some(txt) = latest_text.take() {
              last_emit = std::time::Instant::now();
              mgr_prog
                .update_direct_reply(
                  &app_prog,
                  &pid_prog,
                  &uuid_prog,
                  &mid_prog,
                  GroupReplyStatus::Streaming,
                  Some(txt),
                  None,
                  None,
                  None,
                  None,
                  false,
                )
                .await;
            }
          }
        }
        if let Some(txt) = latest_text {
          mgr_prog
            .update_direct_reply(
              &app_prog,
              &pid_prog,
              &uuid_prog,
              &mid_prog,
              GroupReplyStatus::Streaming,
              Some(txt),
              None,
              None,
              None,
              None,
              false,
            )
            .await;
        }
      });

      let outcome_opt = tokio::select! {
        _ = &mut cancel_rx => None,
        res = async {
          let initial_outcome = if key.provider_id.is_hark() {
            let cid = approval
              .conversation_id
              .as_deref()
              .filter(|s| !s.trim().is_empty())
              .map(ToString::to_string)
              .or_else(|| bound_thread_url.as_deref().and_then(crate::protocol_hark::parse_hark_cid_from_thread_url))
              .unwrap_or_default();
            let did = approval.dispatch_id.as_deref().unwrap_or("");
            crate::protocol_hark::resolve_approval_and_resume(
              proxy_url.as_ref(),
              &cookie_header,
              &cid,
              did,
              &approval.approval_id,
              &clean_decision,
              Some(prog_tx.clone()),
            )
            .await
          } else if key.provider_id.is_muse() {
            crate::protocol_muse::resolve_approval_and_resume(
              proxy_url.as_ref(),
              &cookie_header,
              &approval.approval_id,
              &clean_decision,
              approval.message_revision,
              approval.allow_always_scope.as_deref(),
              Some(prog_tx.clone()),
            )
            .await
          } else {
            crate::protocol_client::ProtocolOutcome::FallbackWebView("该服务暂不支持原地授权确认".to_string())
          };
          auto_resolve_protocol_approvals(
            &key.provider_id,
            proxy_url.as_ref(),
            &cookie_header,
            bound_thread_url.as_deref(),
            &mgr.auto_approve,
            !clean_decision.contains("deny"),
            initial_outcome,
            Some(prog_tx),
          )
          .await
        } => Some(res),
      };

      if let Ok(mut map) = mgr.direct_inflight_cancels.lock() {
        map.remove(&cancel_key);
      }
      if outcome_opt.is_none() {
        fwd_handle.abort();
        let _ = mgr.finalize_cancelled_direct_reply(&app_handle, &key, &mid).await;
        return;
      }
      let _ = fwd_handle.await;

      match outcome_opt.unwrap() {
        crate::protocol_client::ProtocolOutcome::Ok(reply) => {
          let final_text = merge_protocol_reply_text(&base_text, &reply.text);
          let media = if reply.media.is_empty() {
            None
          } else {
            Some(reply.media)
          };
          mgr
            .update_direct_reply(
              &app_handle,
              &key.provider_id,
              &key.uuid,
              &mid,
              GroupReplyStatus::Done,
              Some(final_text.clone()),
              Some(None),
              media,
              reply.thread_url,
              Some(None),
              true,
            )
            .await;
          let has_desktop_actions =
            !crate::desktop_tools::parse_desktop_action_blocks(&final_text).is_empty();
          mgr
            .handle_direct_reply_note_actions(
              &app_handle,
              &key,
              &proxy_url,
              &timezone,
              &None,
              &orig_content,
              &mid,
              &final_text,
              !has_desktop_actions,
            )
            .await;
          mgr
            .handle_direct_reply_desktop_actions(
              &app_handle,
              &key,
              &proxy_url,
              &timezone,
              &orig_content,
              &mid,
              &final_text,
            )
            .await;
          let mgr_q = Arc::clone(&mgr);
          let app_q = app_handle.clone();
          let key_q = key.clone();
          tauri::async_runtime::spawn(async move {
            let _ = mgr_q.refresh_lightweight_account_status(&app_q, key_q, false).await;
          });
        }
        crate::protocol_client::ProtocolOutcome::NeedsAuth(msg) => {
          mgr.invalidate_windows_protocol_cookie_cache(&base_account_key(&key));
          mgr
            .update_direct_reply(
              &app_handle,
              &key.provider_id,
              &key.uuid,
              &mid,
              GroupReplyStatus::NeedsAuth,
              None,
              Some(Some(msg)),
              None,
              None,
              Some(None),
              true,
            )
            .await;
        }
        crate::protocol_client::ProtocolOutcome::NeedsApproval {
          partial_text,
          thread_url,
          approval: next_ap,
        } => {
          let merged = merge_protocol_reply_text(&base_text, &partial_text);
          let partial_opt = if merged.trim().is_empty() {
            None
          } else {
            Some(merged)
          };
          mgr
            .update_direct_reply(
              &app_handle,
              &key.provider_id,
              &key.uuid,
              &mid,
              GroupReplyStatus::WaitingApproval,
              partial_opt,
              Some(None),
              None,
              thread_url,
              Some(Some(next_ap)),
              true,
            )
            .await;
        }
        crate::protocol_client::ProtocolOutcome::FallbackWebView(msg) => {
          mgr
            .update_direct_reply(
              &app_handle,
              &key.provider_id,
              &key.uuid,
              &mid,
              GroupReplyStatus::Error,
              None,
              Some(Some(msg)),
              None,
              None,
              Some(None),
              true,
            )
            .await;
        }
      }
    });

    Ok(snap)
  }

  pub async fn resolve_group_approval(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: String,
    msg_id: String,
    decision: String,
    input_text: Option<String>,
  ) -> Result<ManagerSnapshot, String> {
    let clean_decision = decision.trim().to_string();
    if clean_decision.is_empty() {
      return Err("审批决策参数不能为空".to_string());
    }

    let (
      approval,
      member_key,
      base_text,
      bound_thread_url,
      proxy_url,
      app_data_dir,
      msg_hop_depth,
      last_user_msg_id,
      last_user_content,
      snap,
    ) = {
      let mut locked = self.inner.lock().await;
      let g_idx = locked
        .store
        .group_chats
        .iter()
        .position(|g| g.id == group_id)
        .ok_or_else(|| "未找到对应的群聊".to_string())?;
      let msg_idx = locked.store.group_chats[g_idx]
        .messages
        .iter()
        .position(|m| m.id == msg_id && m.role == "assistant")
        .ok_or_else(|| "未找到对应的群聊消息".to_string())?;
      let msg_hop_depth = locked.store.group_chats[g_idx].messages[msg_idx].hop_depth;
      let group = &locked.store.group_chats[g_idx];
      let (last_user_msg_id, last_user_content) = group.messages[msg_idx].task.as_ref()
        .map(|task| (task.user_msg_id.clone(), task.prompt.clone()))
        .or_else(|| group.messages[..msg_idx].iter().rev().find(|m| m.role == "user")
          .map(|m| (m.id.clone(), m.content.clone())))
        .unwrap_or_default();
      let pending_ref = locked.store.group_chats[g_idx].messages[msg_idx]
        .pending_approval
        .as_ref()
        .ok_or_else(|| "当前消息没有待处理的交互或授权请求".to_string())?;
      let member_key = locked.store.group_chats[g_idx].messages[msg_idx]
        .sender
        .clone()
        .ok_or_else(|| "找不到该消息对应的成员".to_string())?;
      let is_webview_bridge =
        pending_ref.provider == "webview_input" || pending_ref.provider == "webview_click";
      let is_desktop_control = pending_ref.provider == "desktop";
      let proxy_url = if is_webview_bridge || is_desktop_control {
        None
      } else {
        let acc = Self::find_group_member_account_locked(&locked, &member_key)
          .ok_or_else(|| "未找到该成员对应的账号记录".to_string())?
          .clone();
        if acc.auth_state != AuthState::Authenticated {
          return Err("请先完成该账号的登录授权".to_string());
        }
        Self::resolve_account_effective_proxy(&locked.store, &acc)?
      };
      let approval = locked.store.group_chats[g_idx].messages[msg_idx]
        .pending_approval
        .take()
        .ok_or_else(|| "当前消息没有待处理的交互或授权请求".to_string())?;
      let base_text = locked.store.group_chats[g_idx].messages[msg_idx]
        .content
        .clone();
      let bound_thread = locked.store.group_chats[g_idx]
        .thread_bindings
        .iter()
        .find(|tb| tb.member == member_key)
        .map(|tb| tb.thread_url.clone());

      let msg_mut = &mut locked.store.group_chats[g_idx].messages[msg_idx];
      msg_mut.status = GroupReplyStatus::Streaming;
      msg_mut.error = None;
      locked.persist()?;
      let snap = Self::snapshot_from_locked(&locked);
      (
        approval,
        member_key,
        base_text,
        bound_thread,
        proxy_url,
        locked.app_data_dir.clone(),
        msg_hop_depth,
        last_user_msg_id,
        last_user_content,
        snap,
      )
    };
    self.emit_snapshot(app, &snap);

    if approval.provider == "webview_input" || approval.provider == "webview_click" {
      let sender_opt = self
        .group_webview_interactions
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&msg_id));
      let Some(tx) = sender_opt else {
        let err_msg = "交互会话已失效，请点击重试或切回网页端处理".to_string();
        self
          .update_group_message_state(
            app,
            &group_id,
            &msg_id,
            GroupReplyStatus::Error,
            None,
            Some(Some(err_msg.clone())),
            true,
          )
          .await;
        return Err(err_msg);
      };
      let _ = tx.send((clean_decision, input_text));
      return Ok(self.get_snapshot().await);
    }

    if approval.provider == "desktop" {
      crate::desktop_tools::resolve_pending_desktop_approval(
        &approval.approval_id,
        &clean_decision,
      );
      return Ok(self.get_snapshot().await);
    }

    let mgr = Arc::clone(self);
    let app_handle = app.clone();
    let gid = group_id.clone();
    let mid = msg_id.clone();
    tauri::async_runtime::spawn(async move {
      let base_key = base_account_key(&member_key);
      let cookie_header = mgr
        .read_protocol_cookie_header_for_key(&app_handle, &base_key)
        .await
        .unwrap_or_default();
      if cookie_header.trim().is_empty() {
        mgr
          .update_group_message_state(
            &app_handle,
            &gid,
            &mid,
            GroupReplyStatus::NeedsAuth,
            None,
            Some(Some("未读取到登录 Cookie，请切回网页端刷新或重新登录".to_string())),
            true,
          )
          .await;
        return;
      }

      let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
      let mgr_prog = Arc::clone(&mgr);
      let app_prog = app_handle.clone();
      let gid_prog = gid.clone();
      let mid_prog = mid.clone();
      let base_prog = base_text.clone();
      let fwd_handle = tauri::async_runtime::spawn(async move {
        let mut last_emit = std::time::Instant::now()
          .checked_sub(std::time::Duration::from_secs(1))
          .unwrap_or_else(std::time::Instant::now);
        let mut latest_text: Option<String> = None;
        while let Some(partial) = prog_rx.recv().await {
          latest_text = Some(merge_protocol_reply_text(&base_prog, &partial));
          if last_emit.elapsed() >= std::time::Duration::from_millis(120) {
            if let Some(txt) = latest_text.take() {
              last_emit = std::time::Instant::now();
              let _ = mgr_prog
                .update_group_message_state(
                  &app_prog,
                  &gid_prog,
                  &mid_prog,
                  GroupReplyStatus::Streaming,
                  Some(txt),
                  None,
                  false,
                )
                .await;
            }
          }
        }
        if let Some(txt) = latest_text {
          let _ = mgr_prog
            .update_group_message_state(
              &app_prog,
              &gid_prog,
              &mid_prog,
              GroupReplyStatus::Streaming,
              Some(txt),
              None,
              false,
            )
            .await;
        }
      });

      let initial_outcome = if member_key.provider_id.is_hark() {
        let cid = approval
          .conversation_id
          .as_deref()
          .filter(|s| !s.trim().is_empty())
          .map(ToString::to_string)
          .or_else(|| bound_thread_url.as_deref().and_then(crate::protocol_hark::parse_hark_cid_from_thread_url))
          .unwrap_or_default();
        let did = approval.dispatch_id.as_deref().unwrap_or("");
        crate::protocol_hark::resolve_approval_and_resume(
          proxy_url.as_ref(),
          &cookie_header,
          &cid,
          did,
          &approval.approval_id,
          &clean_decision,
          Some(prog_tx.clone()),
        )
        .await
      } else if member_key.provider_id.is_muse() {
        crate::protocol_muse::resolve_approval_and_resume(
          proxy_url.as_ref(),
          &cookie_header,
          &approval.approval_id,
          &clean_decision,
          approval.message_revision,
          approval.allow_always_scope.as_deref(),
          Some(prog_tx.clone()),
        )
        .await
      } else {
        crate::protocol_client::ProtocolOutcome::FallbackWebView("该服务暂不支持原地授权确认".to_string())
      };

      let outcome = auto_resolve_protocol_approvals(
        &member_key.provider_id,
        proxy_url.as_ref(),
        &cookie_header,
        bound_thread_url.as_deref(),
        &mgr.auto_approve,
        !clean_decision.contains("deny"),
        initial_outcome,
        Some(prog_tx),
      )
      .await;
      let _ = fwd_handle.await;

      match outcome {
        crate::protocol_client::ProtocolOutcome::Ok(reply) => {
          if let Some(new_thread) = reply.thread_url {
            mgr
              .save_group_thread_url_binding(&app_handle, &gid, &member_key, new_thread)
              .await;
          }
          if !reply.media.is_empty() {
            let cached = Self::cache_group_media_attachments(
              &app_data_dir,
              &member_key.provider_id,
              proxy_url.as_ref(),
              &cookie_header,
              reply.media,
            )
            .await;
            mgr
              .update_group_message_media(&app_handle, &gid, &mid, cached)
              .await;
          }
          let final_text = merge_protocol_reply_text(&base_text, &reply.text);
          mgr
            .update_group_message_state(
              &app_handle,
              &gid,
              &mid,
              GroupReplyStatus::Done,
              Some(final_text.clone()),
              Some(None),
              true,
            )
            .await;
          if !member_key.provider_id.is_external() {
            if let Some((followup_prompt, followup_atts, aborted)) = mgr
              .process_desktop_actions_for_group(&app_handle, &gid, &member_key, &mid, &final_text)
              .await
            {
              if aborted {
                let combined = format!("{final_text}\n\n---\n{followup_prompt}");
                mgr
                  .update_group_message_state(
                    &app_handle,
                    &gid,
                    &mid,
                    GroupReplyStatus::Done,
                    Some(combined),
                    Some(None),
                    true,
                  )
                  .await;
              } else if let Some(followup_msg_id) = mgr
                .append_group_desktop_followup_message(
                  &app_handle,
                  &gid,
                  &mid,
                  &member_key,
                  msg_hop_depth,
                  "已执行桌面操作，等待继续…",
                )
                .await
              {
                crate::desktop_tools::push_group_followup_attachments(
                  followup_msg_id.clone(),
                  followup_atts,
                );
                let _ = Box::pin(mgr.run_group_member_turn_inner(
                  &app_handle,
                  &gid,
                  &member_key,
                  &followup_msg_id,
                  &last_user_msg_id,
                  &last_user_content,
                  Some(followup_prompt.as_str()),
                  None,
                  None,
                  msg_hop_depth,
                  false,
                ))
                .await;
              }
            }
          }
          mgr.resume_group_workflow_after_recovery(&app_handle, &gid, &mid).await;
        }
        crate::protocol_client::ProtocolOutcome::NeedsAuth(msg) => {
          mgr.invalidate_windows_protocol_cookie_cache(&base_account_key(&member_key));
          mgr
            .update_group_message_state(
              &app_handle,
              &gid,
              &mid,
              GroupReplyStatus::NeedsAuth,
              None,
              Some(Some(msg)),
              true,
            )
            .await;
        }
        crate::protocol_client::ProtocolOutcome::NeedsApproval {
          partial_text,
          thread_url,
          approval: next_ap,
        } => {
          if let Some(new_thread) = thread_url {
            mgr
              .save_group_thread_url_binding(&app_handle, &gid, &member_key, new_thread)
              .await;
          }
          let merged = merge_protocol_reply_text(&base_text, &partial_text);
          let partial_opt = if merged.trim().is_empty() {
            None
          } else {
            Some(merged)
          };
          mgr
            .update_group_message_approval_state(
              &app_handle,
              &gid,
              &mid,
              GroupReplyStatus::WaitingApproval,
              partial_opt,
              Some(None),
              Some(Some(next_ap)),
              true,
            )
            .await;
        }
        crate::protocol_client::ProtocolOutcome::FallbackWebView(msg) => {
          mgr
            .update_group_message_state(
              &app_handle,
              &gid,
              &mid,
              GroupReplyStatus::Error,
              None,
              Some(Some(msg)),
              true,
            )
            .await;
        }
      }
    });

    Ok(snap)
  }

  pub async fn clear_cue_direct_chat(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    self.clear_direct_chat(app, "cue", raw_uuid).await
  }

  pub(super) fn build_topic_title_from_messages(messages: &[crate::storage::GroupChatMessage]) -> String {
    let first_user = messages
      .iter()
      .find(|m| m.role == "user" && !m.content.trim().is_empty())
      .or_else(|| messages.iter().find(|m| !m.content.trim().is_empty()))
      .map(|m| m.content.split_whitespace().collect::<Vec<_>>().join(" "));
    match first_user {
      Some(txt) if !txt.trim().is_empty() => {
        let mut chars = txt.trim().chars();
        let head: String = chars.by_ref().take(24).collect();
        if chars.next().is_some() {
          format!("{head}…")
        } else {
          head
        }
      }
      _ => "历史话题".to_string(),
    }
  }

  pub(super) fn bind_cue_chat_to_role(chat: &mut CueDirectChatRecord, prof: &crate::storage::CueAgentProfile) {
    let target_topic_id = format!("cue-agent-{}", prof.agent_uid);
    if chat.active_topic_id.as_deref() != Some(target_topic_id.as_str()) {
      Self::archive_current_direct_topic(chat);
      if let Some(pos) = chat.archived_topics.iter().position(|t| t.id == target_topic_id) {
        let restored = chat.archived_topics.remove(pos);
        chat.active_topic_id = Some(restored.id);
        chat.active_topic_title = Some(prof.name.clone());
        chat.thread_url = restored
          .thread_url
          .or_else(|| Some(format!("https://cue.im/chat/{}", prof.session_uid)));
        chat.last_remote_event_id = restored.last_remote_event_id;
        chat.messages = restored.messages;
      } else {
        chat.active_topic_id = Some(target_topic_id);
        chat.active_topic_title = Some(prof.name.clone());
        chat.thread_url = Some(format!("https://cue.im/chat/{}", prof.session_uid));
        chat.last_remote_event_id = None;
        chat.messages.clear();
      }
    } else if chat.thread_url.is_none() {
      chat.thread_url = Some(format!("https://cue.im/chat/{}", prof.session_uid));
    }
  }

  pub(super) fn archive_current_direct_topic(chat: &mut CueDirectChatRecord) {
    if chat.messages.is_empty() {
      return;
    }
    let topic_id = chat
      .active_topic_id
      .take()
      .filter(|s| !s.trim().is_empty())
      .unwrap_or_else(|| format!("topic-{}", Uuid::new_v4().simple()));
    let title = chat
      .active_topic_title
      .take()
      .filter(|s| !s.trim().is_empty())
      .unwrap_or_else(|| Self::build_topic_title_from_messages(&chat.messages));
    let archived = DirectChatTopic {
      id: topic_id.clone(),
      title,
      thread_url: chat.thread_url.take(),
      last_remote_event_id: chat.last_remote_event_id.take(),
      updated_at_ms: now_ms(),
      messages: std::mem::take(&mut chat.messages),
    };
    chat.archived_topics.retain(|t| t.id != topic_id);
    chat.archived_topics.insert(0, archived);
    if chat.archived_topics.len() > 30 {
      chat.archived_topics.truncate(30);
    }
  }

  pub async fn clear_direct_chat(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    if provider_id.is_cue() {
      self.stop_cue_realtime_listener(&uuid);
    }
    if provider_id.is_dot() {
      self.cancel_dot_watcher(&format!("direct:{uuid}"));
    }
    let snap = {
      let mut locked = self.inner.lock().await;
      let display_label = if provider_id.is_external() {
        locked
          .store
          .external_agents
          .iter()
          .find(|e| e.account_key() == AccountKey { provider_id: provider_id.clone(), uuid: uuid.clone() })
          .map(|e| e.name.clone())
          .unwrap_or_else(|| "API / CLI".to_string())
      } else {
        resolve_provider(&provider_id)
          .ok_or_else(|| "未找到对应的服务配置".to_string())?
          .info
          .short_name
      };
      if let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
        c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &provider_id
          && c.account_uuid == uuid
      }) {
        Self::archive_current_direct_topic(chat);
        chat.active_topic_id = Some(format!("topic-{}", Uuid::new_v4().simple()));
        chat.active_topic_title = None;
        chat.thread_url = None;
        chat.last_remote_event_id = None;
        chat.messages.clear();
      }
      if provider_id.is_xiaodou() {
        locked.xiaodou_pending_clear.insert(AccountKey {
          provider_id: provider_id.clone(),
          uuid: uuid.clone(),
        });
      }
      locked.persist_metadata()?;
      self.mark_store_dirty();
      locked.notice = Some(format!("已归档并开启新的 {} 对话", display_label));
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn switch_direct_chat_topic(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
    topic_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    if provider_id.is_cue() {
      self.stop_cue_realtime_listener(&uuid);
    }
    if provider_id.is_dot() {
      self.cancel_dot_watcher(&format!("direct:{uuid}"));
    }
    let snap = {
      let mut locked = self.inner.lock().await;
      let chat = locked
        .store
        .cue_direct_chats
        .iter_mut()
        .find(|c| {
          c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &provider_id
            && c.account_uuid == uuid
        })
        .ok_or_else(|| "未找到对应的直聊记录".to_string())?;
      let pos = chat
        .archived_topics
        .iter()
        .position(|t| t.id == topic_id)
        .ok_or_else(|| "未找到目标历史话题".to_string())?;
      let target = chat.archived_topics.remove(pos);
      Self::archive_current_direct_topic(chat);
      let switched_title = target.title.clone();
      let role_agent_uid = target.id.strip_prefix("cue-agent-").map(str::to_string);
      chat.active_topic_id = Some(target.id);
      chat.active_topic_title = Some(target.title);
      chat.thread_url = target.thread_url;
      chat.last_remote_event_id = target.last_remote_event_id;
      chat.messages = target.messages;
      if provider_id.is_cue() {
        if let Some(agent_uid) = role_agent_uid {
          if let Some(acc) = locked
            .store
            .accounts
            .iter_mut()
            .find(|a| a.provider_id.is_cue() && a.uuid == uuid)
          {
            if acc.cue_agents.iter().any(|p| p.agent_uid == agent_uid) {
              acc.active_cue_agent_uid = Some(agent_uid);
            }
          }
        }
      }
      locked.persist_metadata()?;
      self.mark_store_dirty();
      locked.notice = Some(format!("已切换到话题：{}", switched_title));
      Self::snapshot_from_locked(&locked)
    };
    if provider_id.is_cue() {
      self.ensure_cue_realtime_listener(app, uuid);
    }
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn delete_direct_chat_topic(
    &self,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
    topic_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let snap = {
      let mut locked = self.inner.lock().await;
      if let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
        c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &provider_id
          && c.account_uuid == uuid
      }) {
        if topic_id == "__current__" {
          chat.messages.clear();
          chat.thread_url = None;
          chat.last_remote_event_id = None;
          chat.active_topic_id = None;
          chat.active_topic_title = None;
        } else {
          chat.archived_topics.retain(|t| t.id != topic_id);
        }
        locked.persist_metadata()?;
        self.mark_store_dirty();
      }
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn save_prompt_template(
    &self,
    app: &AppHandle,
    id: Option<&str>,
    raw_shortcut: &str,
    raw_title: &str,
    raw_content: &str,
  ) -> Result<ManagerSnapshot, String> {
    let shortcut = raw_shortcut
      .trim()
      .trim_start_matches('/')
      .chars()
      .filter(|c| !c.is_whitespace())
      .take(24)
      .collect::<String>()
      .to_ascii_lowercase();
    let title = raw_title.trim().chars().take(40).collect::<String>();
    let content = raw_content.trim().chars().take(4000).collect::<String>();
    if shortcut.is_empty() {
      return Err("快捷命令不能为空".to_string());
    }
    if title.is_empty() {
      return Err("模板名称不能为空".to_string());
    }
    if content.is_empty() {
      return Err("模板内容不能为空".to_string());
    }
    let clean_id = id.map(str::trim).filter(|s| !s.is_empty());
    let snap = {
      let mut locked = self.inner.lock().await;
      if locked.store.prompt_templates.iter().any(|t| {
        t.shortcut.eq_ignore_ascii_case(&shortcut) && clean_id.is_none_or(|cid| t.id != cid)
      }) {
        return Err(format!("快捷指令 /{shortcut} 已存在"));
      }
      if let Some(target_id) = clean_id {
        if let Some(existing) = locked
          .store
          .prompt_templates
          .iter_mut()
          .find(|t| t.id == target_id)
        {
          existing.shortcut = shortcut;
          existing.title = title;
          existing.content = content;
        } else {
          locked.store.prompt_templates.push(PromptTemplate {
            id: target_id.to_string(),
            shortcut,
            title,
            content,
          });
        }
      } else {
        locked.store.prompt_templates.push(PromptTemplate {
          id: format!("tpl-{}", Uuid::new_v4().simple()),
          shortcut,
          title,
          content,
        });
      }
      locked.persist_metadata()?;
      self.mark_store_dirty();
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn delete_prompt_template(
    &self,
    app: &AppHandle,
    id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let clean_id = id.trim();
    let snap = {
      let mut locked = self.inner.lock().await;
      let before = locked.store.prompt_templates.len();
      locked.store.prompt_templates.retain(|t| t.id != clean_id);
      if locked.store.prompt_templates.len() != before {
        locked.persist_metadata()?;
        self.mark_store_dirty();
      }
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }
}
