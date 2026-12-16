use super::*;

impl SessionManager {
  pub(super) async fn read_multi_host_cookie_header(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    hosts: Vec<String>,
  ) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
      let parsed_uuid = Uuid::parse_str(&key.uuid).map_err(|_| "无效的账号 UUID".to_string())?;
      let specs = platform::read_macos_cookie_specs_for_hosts(app, parsed_uuid, hosts).await?;
      return Ok(
        specs
          .into_iter()
          .filter(|c| !c.name.trim().is_empty())
          .map(|c| format!("{}={}", c.name.trim(), c.value))
          .collect::<Vec<_>>()
          .join("; "),
      );
    }
    #[cfg(windows)]
    {
      let specs = self
        .read_windows_cookie_specs_for_hosts(app, key, hosts)
        .await?;
      return Ok(
        specs
          .into_iter()
          .filter(|c| !c.name.trim().is_empty())
          .map(|c| format!("{}={}", c.name.trim(), c.value))
          .collect::<Vec<_>>()
          .join("; "),
      );
    }
    #[cfg(mobile)]
    {
      let _ = hosts;
      let spec = resolve_provider(&key.provider_id).ok_or_else(|| "未找到对应的服务配置".to_string())?;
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
      let _ = (app, key, hosts);
      Ok(String::new())
    }
  }

  pub(super) async fn read_cue_cookie_header_for_key(&self, app: &AppHandle, key: &AccountKey) -> Result<String, String> {
    let base_key = base_account_key(key);
    let header = self
      .read_multi_host_cookie_header(
        app,
        &base_key,
        vec![
          "cue.im".to_string(),
          "manus.im".to_string(),
          "api.manus.im".to_string(),
        ],
      )
      .await
      .unwrap_or_default();
    if crate::protocol_cue::extract_cue_token(&header).is_some() {
      return Ok(header);
    }
    // Cue 与豆包同病：WebView 写入没落盘时回读为空、刚导入就掉线
    // （0.8.9 实测）。导入时兜底落盘的那份在这里接上。
    let profile_dir = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.join("profiles").join(&base_key.uuid)
    };
    if let Some(saved) = Self::load_cookie_header_file(&profile_dir, "cue-cookies.json") {
      return Ok(saved);
    }
    Ok(header)
  }

  /// Cookie 兜底落盘（全部 provider）：WebView2 重启/更新后回读为空
  /// 会把在线账号误判失效（0.8.10 实测除豆包外全掉）。导入时存
  /// specs，探活确认在线时存 header 快照（带时间戳）；读取优先
  /// WebView、回读为空/无会话才用兜底。app-data 本就是本地明文区，
  /// 与 WebView Cookie 同级，绝不能开云同步备份。
  pub(super) fn cookie_fallback_file_name(provider_id: &ProviderId) -> String {
    format!("{}-cookies.json", provider_id.as_str())
  }

  pub(super) fn save_cookie_specs_file(
    profile_dir: &Path,
    file_name: &str,
    specs: &[platform::ImportedCookieSpec],
  ) {
    if std::fs::create_dir_all(profile_dir).is_err() {
      return;
    }
    let header = specs
      .iter()
      .filter(|c| !c.name.trim().is_empty())
      .map(|c| format!("{}={}", c.name.trim(), c.value))
      .collect::<Vec<_>>()
      .join("; ");
    Self::save_cookie_header_snapshot(profile_dir, file_name, &header);
  }

  pub(super) fn save_cookie_header_snapshot(profile_dir: &Path, file_name: &str, header: &str) {
    if header.trim().is_empty() || std::fs::create_dir_all(profile_dir).is_err() {
      return;
    }
    let payload = serde_json::json!({
      "saved_at_ms": now_ms(),
      "header": header,
    });
    let _ = std::fs::write(profile_dir.join(file_name), payload.to_string());
  }

  fn load_cookie_header_file(profile_dir: &Path, file_name: &str) -> Option<String> {
    let text = std::fs::read_to_string(profile_dir.join(file_name)).ok()?;
    // Current format: {"saved_at_ms":..., "header":"..."}; snapshots
    // older than 30 days are treated as expired, not used to revive.
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
      if let Some(header) = val.get("header").and_then(|v| v.as_str()) {
        let saved_at = val.get("saved_at_ms").and_then(|v| v.as_u64()).unwrap_or(0);
        if saved_at > 0 && now_ms().saturating_sub(saved_at) > 30 * 24 * 3600 * 1000 {
          return None;
        }
        let header = header.trim().to_string();
        return if header.is_empty() { None } else { Some(header) };
      }
    }
    // Legacy format: bare specs array (xiaodou/cue imports before 0.8.11).
    let specs: Vec<platform::ImportedCookieSpec> = serde_json::from_str(&text).ok()?;
    let header = specs
      .into_iter()
      .filter(|c| !c.name.trim().is_empty())
      .map(|c| format!("{}={}", c.name.trim(), c.value))
      .collect::<Vec<_>>()
      .join("; ");
    if header.trim().is_empty() {
      None
    } else {
      Some(header)
    }
  }

  async fn cookie_profile_dir(&self, key: &AccountKey) -> std::path::PathBuf {
    let locked = self.inner.lock().await;
    locked.app_data_dir.join("profiles").join(&key.uuid)
  }

  /// Snapshot after a successful liveness probe only, so a stale header
  /// never overwrites a fresher login.
  pub(super) async fn snapshot_cookie_fallback(&self, key: &AccountKey, header: &str) {
    if header.trim().is_empty() {
      return;
    }
    let profile_dir = self.cookie_profile_dir(key).await;
    Self::save_cookie_header_snapshot(
      &profile_dir,
      &Self::cookie_fallback_file_name(&key.provider_id),
      header,
    );
  }

  pub(super) async fn load_cookie_fallback(&self, key: &AccountKey) -> Option<String> {
    let profile_dir = self.cookie_profile_dir(key).await;
    Self::load_cookie_header_file(
      &profile_dir,
      &Self::cookie_fallback_file_name(&key.provider_id),
    )
  }

  pub(super) async fn delete_cookie_fallback(&self, key: &AccountKey) {
    let profile_dir = self.cookie_profile_dir(key).await;
    if let Ok(entries) = std::fs::read_dir(&profile_dir) {
      for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with("-cookies.json") {
          let _ = std::fs::remove_file(entry.path());
        }
      }
    }
  }

  pub(super) async fn read_xiaodou_cookie_header_for_key(&self, app: &AppHandle, key: &AccountKey) -> Result<String, String> {
    let header = self
      .read_multi_host_cookie_header(
        app,
        key,
        vec![
          "doubao.com".to_string(),
          "www.doubao.com".to_string(),
          "api-normal.doubao.com".to_string(),
        ],
      )
      .await
      .unwrap_or_default();
    if crate::protocol_xiaodou::extract_xiaodou_session(&header).is_some() {
      return Ok(header);
    }
    let profile_dir = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.join("profiles").join(&key.uuid)
    };
    if let Some(saved) = Self::load_cookie_header_file(&profile_dir, "xiaodou-cookies.json") {
      return Ok(saved);
    }
    Ok(header)
  }

  pub(super) fn clear_pending_cue_login(&self, uuid: &str) {
    #[cfg(any(desktop, target_os = "android"))]
    if let Ok(mut state) = self.cue_login_state.lock() {
      state.nonces.retain(|_, pending| pending.uuid != uuid);
    }
    #[cfg(not(any(desktop, target_os = "android")))]
    {
      let _ = uuid;
    }
  }

  pub(super) fn clear_pending_hark_login(&self, uuid: &str) {
    if let Ok(mut state) = self.hark_login_state.lock() {
      state.nonces.retain(|_, pending| pending.uuid != uuid);
    }
  }

  pub(super) async fn apply_cue_token_and_verify(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
    token: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: ProviderId::cue(),
      uuid: uuid.clone(),
    };
    let clean_tok = token.trim();
    if clean_tok.is_empty() {
      return Err("Cue 登录 Token 为空".to_string());
    }

    let (proxy_url, proxy_raw, profile_dir) = {
      let locked = self.inner.lock().await;
      let acc = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .ok_or_else(|| "未找到对应的 Cue 账号".to_string())?;
      let proxy_url = Self::resolve_account_effective_proxy(&locked.store, acc)?;
      (
        proxy_url,
        acc.proxy_url.clone().unwrap_or_default(),
        locked.app_data_dir.join("profiles").join(&key.uuid),
      )
    };

    let cookie_header = format!("cue_session_id={clean_tok}; session_id={clean_tok}");
    let identity = match crate::protocol_cue::check_session(proxy_url.as_ref(), &cookie_header).await {
      crate::protocol_client::ProtocolOutcome::Ok(id) => id,
      crate::protocol_client::ProtocolOutcome::NeedsAuth(msg)
      | crate::protocol_client::ProtocolOutcome::FallbackWebView(msg) => {
        return Err(msg);
      }
      crate::protocol_client::ProtocolOutcome::NeedsApproval { approval, .. } => {
        return Err(approval.summary);
      }
    };

    self.clear_pending_cue_login(&uuid);
    let entry_url = Url::parse("https://cue.im/").map_err(|_| "Cue 入口地址无效".to_string())?;
    let specs = crate::protocol_cue::build_cue_cookie_specs(clean_tok);
    self
      .write_imported_cookies_to_store(app, &key, &entry_url, &proxy_raw, &profile_dir, &specs)
      .await?;

    let resolved_id = identity.email.or(identity.name);
    let _ = self
      .apply_detected_metadata(
        app,
        key.clone(),
        0,
        resolved_id,
        None,
        identity.avatar,
        Some(identity.quota_text.unwrap_or_else(|| "协议已连接".to_string())),
        identity.quota_percent,
        identity.quota_detail,
      )
      .await;
    #[cfg(target_os = "macos")]
    self.refresh_account_cookie_expiry(app, key.clone(), true).await;

    let snap = {
      let mut locked = self.inner.lock().await;
      #[cfg(not(target_os = "macos"))]
      if let Some(target) = locked
        .store
        .accounts
        .iter_mut()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
      {
        target.cookie_expires_at_ms = Some(now_ms() + 90 * 86_400 * 1000);
        target.cookie_session_only = false;
        locked.persist_or_notify(MessageWrites::Unchanged);
      }
      if locked.cue_browser_waiting_uuid.as_deref() == Some(key.uuid.as_str()) {
        locked.cue_browser_waiting_uuid = None;
      }
      #[cfg(desktop)]
      if let Some(entry) = locked.warm_pool.remove(&key) {
        Self::close_warm_entry(app, entry);
      }
      #[cfg(desktop)]
      Self::apply_desktop_layout_locked(app, &locked);
      locked.account_page_errors.remove(&key);
      locked.notice = Some("Cue 登录成功，已接入原生协议通道".to_string());
      Self::snapshot_from_locked(&locked)
    };
    #[cfg(mobile)]
    {
      let next_seq = self.current_seq.load(Ordering::SeqCst);
      let _ = crate::platform::mobile::close_active_session(app, next_seq).await;
    }
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  #[cfg(desktop)]
  pub(super) async fn ensure_cue_listener(self: &Arc<Self>, app: &AppHandle) -> Result<(), String> {
    let app_data_dir = { self.inner.lock().await.app_data_dir.clone() };
    let mgr = Arc::clone(self);
    let app_handle = app.clone();
    platform::ensure_cue_callback_listener(&app_data_dir, move |callback_url| {
      let mgr_inner = Arc::clone(&mgr);
      let app_inner = app_handle.clone();
      async move {
        mgr_inner.handle_cue_desktop_callback(&app_inner, &callback_url).await;
      }
    })
    .await
  }

  #[cfg(any(desktop, target_os = "android"))]
  pub(super) async fn handle_cue_desktop_callback(self: &Arc<Self>, app: &AppHandle, callback_url: &str) {
    let Ok(url) = Url::parse(callback_url.trim()) else {
      eprintln!("[cue-login] callback url parse failed");
      self.notice_hark_callback_issue(app, "Cue 授权回调地址无效，请重新登录".to_string()).await;
      return;
    };
    if !matches!(url.scheme(), "cue" | "cuedev") {
      eprintln!("[cue-login] callback scheme mismatch");
      self.notice_hark_callback_issue(app, "Cue 授权回调类型不匹配，请重新登录".to_string()).await;
      return;
    }
    let Some((_, nonce)) = url.query_pairs().find(|(key, _)| key == "nonce") else {
      eprintln!("[cue-login] callback without nonce");
      self.notice_hark_callback_issue(app, "Cue 授权回调缺少校验参数（可能重复点击或授权页过期），请重新点一次登录".to_string()).await;
      return;
    };
    let pending = self.cue_login_state.lock().unwrap().nonces.remove(nonce.as_ref());
    let Some(pending) = pending else {
      eprintln!("[cue-login] callback nonce unmatched");
      self.notice_hark_callback_issue(app, "Cue 授权已收到但与本次登录不匹配（可能重复点击或授权页过期），请重新点一次登录".to_string()).await;
      return;
    };

    let res = if pending.expires_at <= std::time::Instant::now() {
      Err("等待浏览器授权超过 10 分钟，请重新登录".to_string())
    } else {
      match crate::protocol_cue::extract_cue_callback_token(callback_url, Some(nonce.as_ref())) {
        Ok(token) => self.apply_cue_token_and_verify(app, &pending.uuid, &token).await,
        Err(err) => Err(err),
      }
    };
    #[cfg(desktop)]
    platform::focus_main_window(app);

    if let Err(ref err_msg) = res {
      let key = AccountKey {
        provider_id: ProviderId::cue(),
        uuid: pending.uuid.clone(),
      };
      let snap = {
        let mut locked = self.inner.lock().await;
        if locked.cue_browser_waiting_uuid.as_deref() == Some(pending.uuid.as_str()) {
          locked.cue_browser_waiting_uuid = None;
        }
        locked.account_page_errors.insert(key, err_msg.clone());
        locked.notice = Some(err_msg.clone());
        #[cfg(desktop)]
        Self::apply_desktop_layout_locked(app, &locked);
        Self::snapshot_from_locked(&locked)
      };
      self.emit_snapshot(app, &snap);
    }

    let _ = pending.waiter.send(res);
  }

  pub async fn cancel_cue_browser_waiting(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    #[cfg(any(desktop, target_os = "android"))]
    {
      let mut state = self.cue_login_state.lock().unwrap();
      state.nonces.retain(|_, pending| pending.uuid != uuid);
    }
    let snap = {
      let mut locked = self.inner.lock().await;
      if locked.cue_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
        locked.cue_browser_waiting_uuid = None;
      }
      locked.notice = None;
      #[cfg(desktop)]
      Self::apply_desktop_layout_locked(app, &locked);
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub(super) async fn handle_hark_oauth_callback(
    self: &Arc<Self>,
    app: &AppHandle,
    payload: platform::HarkOAuthCallbackPayload,
  ) {
    let has_code = payload.code.as_deref().map(str::trim).is_some_and(|v| !v.is_empty());
    let has_cookie = payload.cookie.as_deref().map(str::trim).is_some_and(|v| !v.is_empty());
    let has_error = payload.error.as_deref().map(str::trim).is_some_and(|v| !v.is_empty());
    if !has_code && !has_cookie && !has_error {
      eprintln!("[hark-login] callback without code/cookie/error nonce_present={}", payload.nonce.is_some());
      self.notice_hark_callback_issue(app, "Hark 授权回调缺少有效内容，请重新登录".to_string()).await;
      return;
    }
    // nonce 命中才消费；未命中不消费任何 pending 并明确提示（旧版静默丢弃）。
    // nonce 缺失但有 code/cookie 且只有一个未过期 pending 时认领（对齐 iOS 兜底），
    // 用该 pending 自己的 verifier redeem，绝不拿新 verifier 换旧 code。
    let entry = {
      let mut state = self.hark_login_state.lock().unwrap();
      let now = std::time::Instant::now();
      let nonce = payload.nonce.as_deref().map(str::trim).filter(|s| !s.is_empty());
      let taken = match nonce {
        Some(nonce) => state.nonces.remove(nonce),
        None => {
          state.nonces.retain(|_, pending| pending.expires_at > now);
          if state.nonces.len() == 1 {
            let key = state.nonces.keys().next().cloned().unwrap();
            state.nonces.remove(&key)
          } else { None }
        }
      };
      // 清理其他过期 pending（本次命中的已取出，过期走下方 finish 清 waiting）
      state.nonces.retain(|_, pending| pending.expires_at > now);
      taken
    };
    let Some(PendingHarkLogin { uuid, verifier, region, expires_at, .. }) = entry else {
      eprintln!("[hark-login] callback nonce unmatched nonce_present={} has_code={} has_cookie={}", payload.nonce.is_some(), has_code, has_cookie);
      self.notice_hark_callback_issue(app, "Hark 授权已收到但与本次登录不匹配（可能重复点击或授权页过期），请重新点一次登录".to_string()).await;
      return;
    };
    if expires_at <= std::time::Instant::now() {
      self.finish_hark_oauth_error(app, &uuid, "等待浏览器授权超过 10 分钟，请重新登录".to_string()).await;
      return;
    }

    if let Some(code) = payload.code.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
      let proxy_result = {
        let locked = self.inner.lock().await;
        locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id.is_hark() && a.uuid == uuid)
          .map(|acc| Self::resolve_account_effective_proxy(&locked.store, acc))
          .transpose()
      };
      let proxy_url = match proxy_result {
        Ok(proxy) => proxy.flatten(),
        Err(err) => {
          self.finish_hark_oauth_error(app, &uuid, err).await;
          return;
        }
      };
      let region = region.as_deref().or(payload.region.as_deref());
      match crate::protocol_hark::redeem_hark_desktop_code(
        proxy_url.as_ref(),
        code,
        &verifier,
        region,
      )
      .await
      {
        Ok(cookies_json) => {
          match self
            .import_account_cookies(app, "hark", &uuid, &cookies_json)
            .await
          {
            Ok(_) => {
              let snap = {
                let mut locked = self.inner.lock().await;
                if locked.hark_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
                  locked.hark_browser_waiting_uuid = None;
                }
                #[cfg(desktop)]
                {
                  locked.notice = None;
                  Self::apply_desktop_layout_locked(app, &locked);
                }
                #[cfg(mobile)]
                {
                  locked.notice = Some("Hark Google 登录成功，正在打开账号…".to_string());
                }
                Self::snapshot_from_locked(&locked)
              };
              self.emit_snapshot(app, &snap);
              #[cfg(desktop)]
              platform::focus_main_window(app);
              #[cfg(mobile)]
              {
                let _ = self
                  .switch_account_internal(
                    app,
                    AccountKey {
                      provider_id: ProviderId::hark(),
                      uuid,
                    },
                    false,
                  )
                  .await;
              }
            }
            Err(err) => self.finish_hark_oauth_error(app, &uuid, err).await,
          }
        }
        Err(err) => self.finish_hark_oauth_error(app, &uuid, err).await,
      }
      return;
    }

    if let Some(raw_cookie) = payload.cookie.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
      match self
        .import_account_cookies(app, "hark", &uuid, raw_cookie)
        .await
      {
        Ok(_) => {
          #[cfg(desktop)]
          {
            let snap = {
              let mut locked = self.inner.lock().await;
              if locked.hark_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
                locked.hark_browser_waiting_uuid = None;
                Self::apply_desktop_layout_locked(app, &locked);
              }
              locked.notice = Some("Hark 登录成功".to_string());
              Self::snapshot_from_locked(&locked)
            };
            self.emit_snapshot(app, &snap);
            platform::focus_main_window(app);
          }
          #[cfg(mobile)]
          {
            let snap = {
              let mut locked = self.inner.lock().await;
              if locked.hark_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
                locked.hark_browser_waiting_uuid = None;
              }
              locked.notice = Some("Hark Google 登录成功，正在打开账号…".to_string());
              Self::snapshot_from_locked(&locked)
            };
            self.emit_snapshot(app, &snap);
            let _ = self
              .switch_account_internal(
                app,
                AccountKey {
                  provider_id: ProviderId::hark(),
                  uuid,
                },
                false,
              )
              .await;
          }
        }
        Err(err) => self.finish_hark_oauth_error(app, &uuid, err).await,
      }
      return;
    }

    if let Some(err) = payload.error {
      self
        .finish_hark_oauth_error(app, &uuid, format!("Hark 授权失败: {err}"))
        .await;
    } else {
      eprintln!("[hark-login] callback fell through without code/cookie/error");
      self.finish_hark_oauth_error(app, &uuid, "Hark 授权回调内容不完整，请重新登录".to_string()).await;
    }
  }

  pub(super) async fn notice_hark_callback_issue(&self, app: &AppHandle, msg: String) {
    let snap = {
      let mut locked = self.inner.lock().await;
      locked.notice = Some(msg);
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    #[cfg(desktop)]
    platform::focus_main_window(app);
  }

  pub(super) async fn finish_hark_oauth_error(&self, app: &AppHandle, uuid: &str, msg: String) {
    let snap = {
      let mut locked = self.inner.lock().await;
      if locked.hark_browser_waiting_uuid.as_deref() == Some(uuid) {
        locked.hark_browser_waiting_uuid = None;
        #[cfg(desktop)]
        Self::apply_desktop_layout_locked(app, &locked);
      }
      locked.notice = Some(msg);
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    #[cfg(desktop)]
    platform::focus_main_window(app);
  }

  #[cfg(desktop)]
  pub(super) async fn trigger_hark_browser_login_from_webview(
    self: &Arc<Self>,
    app: &AppHandle,
    uuid: &str,
    oauth_url: &str,
  ) {
    let debounced = {
      let mut state = self.hark_login_state.lock().unwrap();
      let now = std::time::Instant::now();
      state.last_trigger.retain(|_, t| now.duration_since(*t) < std::time::Duration::from_secs(60));
      if state.last_trigger.get(uuid).is_some_and(|t| now.duration_since(*t) < std::time::Duration::from_millis(2500)) {
        true
      } else {
        state.last_trigger.insert(uuid.to_string(), now);
        false
      }
    };
    if debounced {
      eprintln!("[hark-login] trigger debounced");
      self.notice_hark_callback_issue(app, "Hark 登录已在打开中，请勿重复点击".to_string()).await;
      return;
    }
    let provider = url::Url::parse(oauth_url)
      .ok()
      .and_then(|u| {
        u.query_pairs()
          .find(|(k, _)| k == "provider")
          .map(|(_, v)| v.to_string())
      })
      .unwrap_or_else(|| "google".to_string());

    let proxy_url = {
      let locked = self.inner.lock().await;
      let Some(acc) = locked.store.accounts.iter().find(|a| a.provider_id.is_hark() && a.uuid == uuid) else {
        drop(locked);
        self.finish_hark_oauth_error(app, uuid, "未找到对应的 Hark 账号，请刷新后重试".to_string()).await;
        return;
      };
      match Self::resolve_account_effective_proxy(&locked.store, acc) {
        Ok(p) => p,
        Err(err) => {
          drop(locked);
          self.finish_hark_oauth_error(app, uuid, format!("Hark 代理解析失败，已取消登录（不会直连）：{err}")).await;
          return;
        }
      }
    };

    let mgr_cb = Arc::clone(self);
    let app_cb = app.clone();
    let port = match platform::ensure_hark_callback_listener(move |payload| {
      let mgr = Arc::clone(&mgr_cb);
      let app_inner = app_cb.clone();
      async move {
        mgr.handle_hark_oauth_callback(&app_inner, payload).await;
      }
    })
    .await
    {
      Ok(p) => p,
      Err(err) => {
        self.hark_login_state.lock().unwrap().last_trigger.remove(uuid);
        self.finish_hark_oauth_error(app, uuid, err).await;
        return;
      }
    };

    let started = match crate::protocol_hark::start_hark_desktop_oauth(
      proxy_url.as_ref(),
      &provider,
      Some(port),
    )
    .await
    {
      Ok(s) => s,
      Err(err) => {
        let snap = {
          let mut locked = self.inner.lock().await;
          if locked.hark_browser_waiting_uuid.as_deref() == Some(uuid) {
            locked.hark_browser_waiting_uuid = None;
            Self::apply_desktop_layout_locked(app, &locked);
          }
          locked.notice = Some(err);
          Self::snapshot_from_locked(&locked)
        };
        self.emit_snapshot(app, &snap);
        return;
      }
    };

    let (nonce, browser_url) = self.hark_login_state.lock().unwrap().register(uuid, started);

    {
      let mut locked = self.inner.lock().await;
      locked.hark_browser_waiting_uuid = Some(uuid.to_string());
      locked.notice = None;
      Self::apply_desktop_layout_locked(app, &locked);
      let snap = Self::snapshot_from_locked(&locked);
      drop(locked);
      self.emit_snapshot(app, &snap);
    }

    let res = tokio::task::spawn_blocking(move || platform::open_external_browser(&browser_url))
      .await
      .map_err(|e| format!("拉起系统浏览器失败: {e}"))
      .and_then(|r| r);
    if let Err(err) = res {
      self.hark_login_state.lock().unwrap().nonces.remove(&nonce);
      self.finish_hark_oauth_error(app, uuid, err).await;
    }
  }

  pub async fn reopen_hark_browser_login(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    #[cfg(any(desktop, target_os = "android"))]
    let url = self
      .hark_login_state
      .lock()
      .unwrap()
      .browser_url(&uuid)
      .ok_or_else(|| "Hark 授权已失效，请返回登录页重试".to_string())?;
    #[cfg(desktop)]
    {
      let _ = app;
      tokio::task::spawn_blocking(move || platform::open_external_browser(&url))
        .await
        .map_err(|e| format!("拉起系统浏览器失败: {e}"))??;
    }
    #[cfg(target_os = "android")]
    platform::mobile::open_auth_tab(app, &url).await?;
    #[cfg(target_os = "ios")]
    {
      let proxy = {
        let locked = self.inner.lock().await;
        let account = locked.store.accounts.iter()
          .find(|account| account.provider_id.is_hark() && account.uuid == uuid)
          .ok_or_else(|| "未找到对应的 Hark 账号".to_string())?;
        Self::resolve_account_effective_proxy(&locked.store, account)?
      };
      self.authenticate_hark_on_ios(app, &uuid, "google", proxy.as_ref()).await;
    }
    Ok(self.get_snapshot().await)
  }

  pub async fn cancel_hark_browser_waiting(
    &self,
    app: &AppHandle,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    {
      let mut state = self.hark_login_state.lock().unwrap();
      state.nonces.retain(|_, pending| pending.uuid != uuid);
    }
    let snap = {
      let mut locked = self.inner.lock().await;
      if locked.hark_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
        locked.hark_browser_waiting_uuid = None;
      }
      locked.notice = None;
      #[cfg(desktop)]
      Self::apply_desktop_layout_locked(app, &locked);
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  #[cfg(desktop)]
  pub(super) async fn handle_external_google_oauth(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    oauth_url: String,
  ) {
    if key.provider_id.is_hark() {
      self
        .trigger_hark_browser_login_from_webview(app, &key.uuid, &oauth_url)
        .await;
    } else if key.provider_id.is_muse() {
      self
        .trigger_muse_external_google_oauth(app, key, view_instance_id, oauth_url)
        .await;
    } else {
      eprintln!("[login] google oauth no auto-callback provider={}", key.provider_id.as_str());
      self.open_account_login_in_browser(app, &key, view_instance_id).await;
      let pname = key.provider_id.as_str().to_string();
      self.notice_hark_callback_issue(app, format!("{pname} Google 登录不支持自动回流：请在系统浏览器登录后导出 Cookie，再回叠号导入 Cookie")).await;
    }
  }

  #[cfg(desktop)]
  pub(super) async fn trigger_muse_external_google_oauth(
    &self,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    oauth_url: String,
  ) {
    let valid_https = Url::parse(&oauth_url)
      .map(|u| {
        u.scheme() == "https"
          && u.host_str().is_some_and(|h| {
            h == "accounts.google.com"
              || h.ends_with(".google.com")
              || h == "muse.ai"
              || h.ends_with(".muse.ai")
              || h.ends_with(".meta.com")
              || h.ends_with(".facebook.com")
          })
      })
      .unwrap_or(false);
    if !valid_https {
      self.open_account_login_in_browser(app, &key, view_instance_id).await;
      return;
    }

    {
      let locked = self.inner.lock().await;
      let matches = locked
        .active_slot
        .as_ref()
        .map(|s| s.account_key == key && s.view_instance_id == view_instance_id)
        .unwrap_or(false);
      if !matches {
        eprintln!("[muse-login] google oauth active slot mismatch");
        drop(locked);
        self
          .notice_hark_callback_issue(app, "Muse 登录页已切换，请回到该账号重新点 Google 登录".to_string())
          .await;
        return;
      }
    }

    let open_url = oauth_url.clone();
    let open_res = tokio::task::spawn_blocking(move || platform::open_external_browser(&open_url))
      .await
      .map_err(|e| format!("拉起系统浏览器任务异常: {e}"))
      .and_then(|r| r);

    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let matches = locked
        .active_slot
        .as_ref()
        .map(|s| s.account_key == key && s.view_instance_id == view_instance_id)
        .unwrap_or(false);
      if !matches {
        locked.notice = Some(match open_res {
          Ok(()) => "已在系统浏览器打开 Google 授权页，完成授权后回叠号刷新账号确认".to_string(),
          Err(err) => format!("拉起系统浏览器完成 Google 授权失败：{err}"),
        });
        Some(Self::snapshot_from_locked(&locked))
      } else {
        locked.notice = Some(match open_res {
          Ok(()) => "已在系统浏览器打开 Google 授权页；完成授权后本页连接器状态会自动同步（如回调页提示登录，请在系统浏览器登录同一 Muse 账号）".to_string(),
          Err(err) => format!("拉起系统浏览器完成 Google 授权失败：{err}"),
        });
        Some(Self::snapshot_from_locked(&locked))
      }
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
  }

  pub async fn start_cue_browser_login(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    {
      let locked = self.inner.lock().await;
      if !locked
        .store
        .accounts
        .iter()
        .any(|a| a.provider_id.is_cue() && a.uuid == uuid)
      {
        return Err("未找到对应的 Cue 账号".to_string());
      }
    }

    let nonce = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());

    #[cfg(any(target_os = "macos", windows, target_os = "ios", target_os = "android"))]
    let auth_url = {
      let scheme = if cfg!(desktop) { "cuedev" } else { "cue" };
      format!(
        "https://cue.im/login?from=desktop&type=signIn&desktopAgents=1&nonce={nonce}&redirectUrl=https%3A%2F%2Fcue.im%2Flogin-success%3FdesktopAgents%3D1%26agentsScheme%3D{scheme}%26nonce%3D{nonce}"
      )
    };

    #[cfg(target_os = "ios")]
    {
      let callback_url = platform::mobile::authenticate_web_session(app, &auth_url, "cue", false).await?;
      let token = crate::protocol_cue::extract_cue_callback_token(&callback_url, Some(&nonce))?;
      return self.apply_cue_token_and_verify(app, &uuid, &token).await;
    }

    #[cfg(any(target_os = "macos", windows, target_os = "android"))]
    {
      #[cfg(desktop)]
      self.ensure_cue_listener(app).await?;
      let (waiter, receiver) = tokio::sync::oneshot::channel();
      {
        let mut state = self.cue_login_state.lock().unwrap();
        let now = std::time::Instant::now();
        state.nonces.retain(|_, pending| pending.expires_at > now);
        if state.nonces.values().any(|pending| pending.uuid == uuid) {
          return Err("已在等待当前 Cue 账号的浏览器授权".to_string());
        }
        state.nonces.insert(nonce.clone(), PendingCueLogin {
          uuid: uuid.clone(),
          expires_at: now + BROWSER_LOGIN_TIMEOUT,
          waiter,
        });
      }
      #[cfg(desktop)]
      let open_res = tokio::task::spawn_blocking(move || platform::open_external_browser(&auth_url))
        .await
        .map_err(|err| format!("拉起系统浏览器失败: {err}"))
        .and_then(|r| r);
      #[cfg(target_os = "android")]
      let open_res = platform::mobile::open_auth_tab(app, &auth_url).await;
      if let Err(err) = open_res {
        self.cue_login_state.lock().unwrap().nonces.remove(&nonce);
        return Err(err);
      }
      let snap = {
        let mut locked = self.inner.lock().await;
        locked.cue_browser_waiting_uuid = Some(uuid.clone());
        locked.notice = None;
        #[cfg(desktop)]
        Self::apply_desktop_layout_locked(app, &locked);
        Self::snapshot_from_locked(&locked)
      };
      self.emit_snapshot(app, &snap);

      let mgr_bg = Arc::clone(self);
      let app_bg = app.clone();
      let uuid_bg = uuid.clone();
      let nonce_bg = nonce.clone();
      tauri::async_runtime::spawn(async move {
        // 只有真超时才提示超时；sender 被 drop（取消/导入/登出）不误报。
        let timed_out = matches!(
          tokio::time::timeout(BROWSER_LOGIN_TIMEOUT, receiver).await,
          Err(_elapsed)
        );
        mgr_bg.cue_login_state.lock().unwrap().nonces.remove(&nonce_bg);
        if timed_out {
          let snap = {
            let mut locked = mgr_bg.inner.lock().await;
            if locked.cue_browser_waiting_uuid.as_deref() == Some(uuid_bg.as_str()) {
              locked.cue_browser_waiting_uuid = None;
              locked.notice = Some("等待浏览器授权超过 10 分钟，请重新登录".to_string());
              #[cfg(desktop)]
              Self::apply_desktop_layout_locked(&app_bg, &locked);
              Some(Self::snapshot_from_locked(&locked))
            } else {
              None
            }
          };
          if let Some(snap) = snap {
            mgr_bg.emit_snapshot(&app_bg, &snap);
          }
        }
      });
      return Ok(snap);
    }

    #[cfg(not(any(target_os = "macos", windows, target_os = "ios", target_os = "android")))]
    {
      let _ = (app, nonce);
      Err("当前平台请点击「打开系统浏览器登录」，登录后粘贴 Token 或 Cookie".to_string())
    }
  }

  pub async fn import_cue_token_or_cookies(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
    raw_input: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    if let Some(tok) = crate::protocol_cue::extract_cue_token_from_input(raw_input) {
      return self.apply_cue_token_and_verify(app, &uuid, &tok).await;
    }

    let key = AccountKey {
      provider_id: ProviderId::cue(),
      uuid: uuid.clone(),
    };
    let spec = resolve_provider(&ProviderId::cue()).ok_or_else(|| "未找到 Cue 配置".to_string())?;
    let specs = platform::parse_imported_cookies(
      raw_input,
      "cue.im",
      &spec.allowed_hosts,
      (now_ms() / 1000) as i64,
    )?;
    let token = specs
      .iter()
      .find(|c| {
        c.name.eq_ignore_ascii_case("cue_session_id")
          || c.name.eq_ignore_ascii_case("session_id")
      })
      .map(|c| c.value.clone())
      .filter(|s| !s.trim().is_empty())
      .ok_or_else(|| "未在导入内容中找到 Cue 的 cue_session_id / session_id".to_string())?;

    let _ = key;
    self.import_account_cookies(app, "cue", &uuid, raw_input).await?;
    self.apply_cue_token_and_verify(app, &uuid, &token).await
  }

  pub(crate) fn stop_cue_realtime_listener(&self, uuid: &str) {
    if let Ok(mut map) = self.cue_listeners.lock() {
      if let Some(tx) = map.remove(uuid) {
        let _ = tx.send(true);
      }
    }
  }

  pub(super) async fn merge_cue_remote_messages(
    self: &Arc<Self>,
    app: &AppHandle,
    uuid: &str,
    cookie_header: Option<&str>,
    proxy_url: Option<&url::Url>,
    thread_url: Option<String>,
    remote_msgs: Vec<crate::protocol_cue::CueRemoteMessage>,
    latest_event_id: Option<String>,
    only_assistant_push: bool,
  ) {
    let mut prepared = Vec::with_capacity(remote_msgs.len());
    for m in remote_msgs {
      let media = if !m.attachments.is_empty() {
        crate::protocol_cue::convert_attachments_to_media(
          proxy_url,
          cookie_header.unwrap_or_default(),
          &m.content,
          m.attachments.clone(),
        )
        .await
      } else {
        crate::protocol_client::extract_markdown_media(&m.content)
      };
      prepared.push((m, media));
    }

    let key = AccountKey {
      provider_id: ProviderId::cue(),
      uuid: uuid.to_string(),
    };
    let (snap_opt, notify_msg) = {
      let mut locked = self.inner.lock().await;
      let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
      else {
        return;
      };
      if acc.auth_state != AuthState::Authenticated {
        return;
      }
      if Self::is_active_cue_role_custom(acc) {
        return;
      }
      let alias = acc.alias.clone();

      let has_inflight = self
        .direct_inflight_cancels
        .lock()
        .map(|m| m.keys().any(|(p, u, _)| p.is_cue() && u == uuid))
        .unwrap_or(false);

      let pos = locked.store.cue_direct_chats.iter().position(|c| {
        c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
          && c.account_uuid == uuid
      });
      let pos = match pos {
        Some(p) => p,
        None => {
          if prepared.is_empty() && thread_url.is_none() && latest_event_id.is_none() {
            return;
          }
          locked.store.cue_direct_chats.push(CueDirectChatRecord {
            provider_id: None,
            account_uuid: uuid.to_string(),
            thread_url: None,
            last_remote_event_id: None,
            active_topic_id: None,
            active_topic_title: None,
            archived_topics: Vec::new(),
            messages: Vec::new(),
          });
          locked.store.cue_direct_chats.len() - 1
        }
      };

      let mut dirty = false;
      let mut notify_msg: Option<(String, String)> = None;
      let chat = &mut locked.store.cue_direct_chats[pos];
      if let Some(tu) = thread_url.filter(|s| !s.trim().is_empty()) {
        if chat.thread_url.as_deref() != Some(tu.as_str()) {
          chat.thread_url = Some(tu);
          dirty = true;
        }
      }
      if !has_inflight {
        if let Some(eid) = latest_event_id.filter(|s| !s.trim().is_empty()) {
          if chat.last_remote_event_id.as_deref() != Some(eid.as_str()) {
            chat.last_remote_event_id = Some(eid);
            dirty = true;
          }
        }
      }

      if !has_inflight && !prepared.is_empty() {
        let local_empty = chat.messages.is_empty();
        let min_local_ts = chat
          .messages
          .iter()
          .map(|m| m.created_at_ms)
          .filter(|t| *t > 0)
          .min();
        let other_topic_remote_ids: HashSet<String> = chat
          .archived_topics
          .iter()
          .filter(|t| Some(t.id.as_str()) != chat.active_topic_id.as_deref())
          .flat_map(|t| t.messages.iter())
          .filter_map(|lm| lm.remote_id.clone())
          .collect();
        let total = prepared.len();
        let start_idx = if local_empty && total > 30 { total - 30 } else { 0 };
        let mut skip_custom_role_reply = false;

        for (m, media) in prepared.into_iter().skip(start_idx) {
          let clean_text = m.content.trim().to_string();
          if m.role == "user" {
            let is_custom_tag = clean_text.starts_with("[角色设定]")
              || clean_text.starts_with("[角色设定：")
              || other_topic_remote_ids.contains(&m.id);
            skip_custom_role_reply = is_custom_tag;
            if is_custom_tag {
              continue;
            }
          } else if m.role == "assistant"
            && (other_topic_remote_ids.contains(&m.id) || skip_custom_role_reply)
          {
            continue;
          }
          if only_assistant_push && m.role != "assistant" {
            continue;
          }
          if clean_text.is_empty() && media.is_empty() {
            continue;
          }

          if let Some(existing) = chat
            .messages
            .iter_mut()
            .find(|lm| lm.remote_id.as_deref() == Some(m.id.as_str()))
          {
            if existing.status == GroupReplyStatus::Done
              && !clean_text.is_empty()
              && clean_text != existing.content.trim()
              && clean_text.len() >= existing.content.trim().len()
            {
              existing.content = clean_text;
              if !media.is_empty() {
                existing.media = media;
              }
              dirty = true;
            }
            continue;
          }

          if let Some(min_ts) = min_local_ts {
            if m.created_at_ms > 0 && m.created_at_ms + 60_000 < min_ts {
              continue;
            }
          }

          let matched_local = chat.messages.iter_mut().find(|lm| {
            if lm.remote_id.is_some() || lm.role != m.role {
              return false;
            }
            if m.created_at_ms > 0 && lm.created_at_ms.abs_diff(m.created_at_ms) > 180_000 {
              return false;
            }
            let lt = lm.content.trim();
            if lt.is_empty() {
              return false;
            }
            lt == clean_text
              || (lt.len() >= 12 && (clean_text.starts_with(lt) || lt.starts_with(&clean_text)))
          });
          if let Some(lm) = matched_local {
            lm.remote_id = Some(m.id);
            if lm.status == GroupReplyStatus::Done && clean_text.len() > lm.content.trim().len() {
              lm.content = clean_text;
            }
            if !media.is_empty() && lm.media.is_empty() {
              lm.media = media;
            }
            dirty = true;
            continue;
          }

          if m.role == "assistant" {
            if let Some(err_idx) = chat.messages.iter().rposition(|lm| {
              lm.role == "assistant"
                && lm.remote_id.is_none()
                && lm.status == GroupReplyStatus::Error
            }) {
              let prev_user_ts = chat.messages[..err_idx]
                .iter()
                .rev()
                .find(|u| u.role == "user")
                .map(|u| u.created_at_ms)
                .unwrap_or(0);
              if m.created_at_ms == 0 || m.created_at_ms + 5_000 >= prev_user_ts {
                let preview = Self::format_notification_preview(
                  &clean_text, !media.is_empty(), self.ui_english.load(Ordering::Relaxed),
                );
                if !clean_text.is_empty() || !media.is_empty() {
                  notify_msg = Some((format!("Cue · {alias}"), preview));
                }
                let target = &mut chat.messages[err_idx];
                target.status = GroupReplyStatus::Done;
                target.content = clean_text;
                target.error = None;
                target.stage_label = None;
                target.media = media;
                target.remote_id = Some(m.id);
                dirty = true;
                continue;
              }
            }
          }

          if only_assistant_push
            && m.role == "assistant"
            && (!clean_text.is_empty() || !media.is_empty())
          {
            let preview = Self::format_notification_preview(
              &clean_text, !media.is_empty(), self.ui_english.load(Ordering::Relaxed),
            );
            notify_msg = Some((format!("Cue · {alias}"), preview));
          }

          let created_at_ms = if m.created_at_ms > 0 { m.created_at_ms } else { now_ms() };
          chat.messages.push(GroupChatMessage {
            id: format!("cue-{}", m.id),
            role: m.role.clone(),
            sender: if m.role == "assistant" {
              Some(key.clone())
            } else {
              None
            },
            sender_name: if m.role == "assistant" {
              alias.clone()
            } else {
              "我".to_string()
            },
            content: clean_text,
            created_at_ms,
            status: GroupReplyStatus::Done,
            targets: if m.role == "user" {
              vec![key.clone()]
            } else {
              Vec::new()
            },
            error: None,
            stage_label: None,
            hop_depth: 0,
            auto_routed_channel: None,
            media,
            pending_approval: None,
            remote_id: Some(m.id),
            note_actions: Vec::new(),
            reply_to_id: None,
            task: None,
          });
          dirty = true;
        }

        if dirty {
          chat.messages.sort_by_key(|m| m.created_at_ms);
        }
      }

      if !dirty {
        return;
      }
      if locked.persist().is_err() {
        return;
      }
      self.mark_store_dirty();
      (Some(Self::snapshot_from_locked(&locked)), notify_msg)
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
      if let Some((title, body)) = notify_msg {
        self
          .notify_ai_reply(
            app,
            "direct",
            title,
            body,
            Some("cue".to_string()),
            Some(uuid.to_string()),
            None,
          )
          .await;
      }
    }
  }

  pub async fn sync_cue_direct_messages(self: &Arc<Self>, app: &AppHandle, raw_uuid: &str) {
    let Some(uuid) = normalize_uuid(raw_uuid) else {
      return;
    };
    let key = AccountKey {
      provider_id: ProviderId::cue(),
      uuid: uuid.clone(),
    };
    let (proxy_url, bound_thread_url) = {
      let locked = self.inner.lock().await;
      let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
      else {
        return;
      };
      if acc.auth_state != AuthState::Authenticated {
        return;
      }
      if Self::is_active_cue_role_custom(acc) {
        return;
      }
      let Ok(proxy) = Self::resolve_account_effective_proxy(&locked.store, acc) else {
        return;
      };
      let thread = locked
        .store
        .cue_direct_chats
        .iter()
        .find(|c| c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id && c.account_uuid == uuid)
        .and_then(|c| c.thread_url.clone());
      (proxy, thread)
    };
    let cookie_header = self.read_cue_cookie_header_for_key(app, &key).await.unwrap_or_default();
    if crate::protocol_cue::extract_cue_token(&cookie_header).is_none() {
      return;
    }
    match crate::protocol_cue::fetch_session_messages(
      proxy_url.as_ref(),
      &cookie_header,
      bound_thread_url.as_deref(),
    )
    .await
    {
      crate::protocol_client::ProtocolOutcome::Ok((_, thread_url, msgs, latest_id)) => {
        self
          .merge_cue_remote_messages(
            app,
            &uuid,
            Some(&cookie_header),
            proxy_url.as_ref(),
            Some(thread_url),
            msgs,
            latest_id,
            false,
          )
          .await;
      }
      crate::protocol_client::ProtocolOutcome::NeedsAuth(_) => {
        self.apply_logged_out_state(app, key, 0).await;
      }
      _ => {}
    }
  }

  pub(crate) fn ensure_cue_realtime_listener(self: &Arc<Self>, app: &AppHandle, uuid: String) {
    let cancel_rx = {
      let Ok(mut map) = self.cue_listeners.lock() else {
        return;
      };
      if let Some(existing) = map.get(&uuid) {
        if !existing.is_closed() && !*existing.borrow() {
          return;
        }
      }
      let (tx, rx) = tokio::sync::watch::channel(false);
      map.insert(uuid.clone(), tx);
      rx
    };

    let mgr = Arc::clone(self);
    let app_h = app.clone();
    tauri::async_runtime::spawn(async move {
      let backoffs = [3u64, 6, 15, 30];
      let mut fail_idx = 0usize;
      loop {
        if *cancel_rx.borrow() {
          break;
        }
        let key = AccountKey {
          provider_id: ProviderId::cue(),
          uuid: uuid.clone(),
        };
        let (proxy_url, timezone, bound_thread_url, last_remote_event_id) = {
          let locked = mgr.inner.lock().await;
          let Some(acc) = locked
            .store
            .accounts
            .iter()
            .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
          else {
            break;
          };
          if acc.auth_state != AuthState::Authenticated {
            break;
          }
          if Self::is_active_cue_role_custom(acc) {
            break;
          }
          let Ok(proxy) = Self::resolve_account_effective_proxy(&locked.store, acc) else {
            break;
          };
          let tz = acc.timezone.clone().or_else(|| {
            acc.proxy_pool_id.as_deref().and_then(|pid| {
              locked
                .store
                .proxy_pools
                .iter()
                .find(|p| p.id == pid)
                .and_then(|p| p.timezone.clone())
            })
          });
          let chat = locked.store.cue_direct_chats.iter().find(|c| {
            c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
              && c.account_uuid == uuid
          });
          (
            proxy,
            tz,
            chat.and_then(|c| c.thread_url.clone()),
            chat.and_then(|c| c.last_remote_event_id.clone()),
          )
        };

        let cookie_header = mgr.read_cue_cookie_header_for_key(&app_h, &key).await.unwrap_or_default();
        if crate::protocol_cue::extract_cue_token(&cookie_header).is_none() {
          break;
        }

        mgr.sync_cue_direct_messages(&app_h, &uuid).await;

        let (fresh_thread, fresh_last_id) = {
          let locked = mgr.inner.lock().await;
          let chat = locked.store.cue_direct_chats.iter().find(|c| {
            c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
              && c.account_uuid == uuid
          });
          (
            chat.and_then(|c| c.thread_url.clone()).or(bound_thread_url),
            chat.and_then(|c| c.last_remote_event_id.clone()).or(last_remote_event_id),
          )
        };

        let (ev_tx, mut ev_rx) = tokio::sync::mpsc::unbounded_channel();
        let mgr_ev = Arc::clone(&mgr);
        let app_ev = app_h.clone();
        let uuid_ev = uuid.clone();
        let ck_ev = cookie_header.clone();
        let px_ev = proxy_url.clone();
        let fwd_task = tauri::async_runtime::spawn(async move {
          while let Some((t_url, latest_id, batch)) = ev_rx.recv().await {
            mgr_ev
              .merge_cue_remote_messages(
                &app_ev,
                &uuid_ev,
                Some(&ck_ev),
                px_ev.as_ref(),
                Some(t_url),
                batch,
                latest_id,
                true,
              )
              .await;
          }
        });

        let outcome = crate::protocol_cue::run_cue_session_listener(
          proxy_url.as_ref(),
          &cookie_header,
          timezone.as_deref(),
          fresh_thread.as_deref(),
          fresh_last_id.as_deref(),
          cancel_rx.clone(),
          ev_tx,
        )
        .await;
        let _ = fwd_task.await;

        match outcome {
          crate::protocol_cue::CueListenerOutcome::Stopped => break,
          crate::protocol_cue::CueListenerOutcome::NeedsAuth(_) => {
            mgr.apply_logged_out_state(&app_h, key, 0).await;
            break;
          }
          crate::protocol_cue::CueListenerOutcome::Disconnected(_) => {
            let secs = backoffs[fail_idx.min(backoffs.len() - 1)];
            fail_idx = fail_idx.saturating_add(1);
            let mut rx_wait = cancel_rx.clone();
            tokio::select! {
              _ = tokio::time::sleep(std::time::Duration::from_secs(secs)) => {}
              _ = rx_wait.changed() => {
                if *rx_wait.borrow() {
                  break;
                }
              }
            }
          }
        }
      }
      if let Ok(mut map) = mgr.cue_listeners.lock() {
        if map.get(&uuid).is_some_and(|tx| *tx.borrow()) {
          map.remove(&uuid);
        }
      }
    });
  }

  pub async fn refresh_cue_account_status(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: ProviderId::cue(),
      uuid: uuid.clone(),
    };
    let proxy_url = {
      let locked = self.inner.lock().await;
      let acc = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .ok_or_else(|| "未找到对应的 Cue 账号".to_string())?;
      Self::resolve_account_effective_proxy(&locked.store, acc)?
    };
    let cookie_header = self.read_cue_cookie_header_for_key(app, &key).await.unwrap_or_default();
    if cookie_header.trim().is_empty()
      || crate::protocol_cue::extract_cue_token(&cookie_header).is_none()
    {
      self.apply_logged_out_state(app, key, 0).await;
      return Ok(self.get_snapshot().await);
    }

    match crate::protocol_cue::check_session(proxy_url.as_ref(), &cookie_header).await {
      crate::protocol_client::ProtocolOutcome::Ok(identity) => {
        self.snapshot_cookie_fallback(&key, &cookie_header).await;
        let resolved_id = identity.email.or(identity.name);
        let _ = self
          .apply_detected_metadata(
            app,
            key.clone(),
            0,
            resolved_id,
            None,
            identity.avatar,
            Some(identity.quota_text.unwrap_or_else(|| "协议已连接".to_string())),
            identity.quota_percent,
            identity.quota_detail,
          )
          .await;
        #[cfg(target_os = "macos")]
        self.refresh_account_cookie_expiry(app, key, true).await;
        #[cfg(not(target_os = "macos"))]
        let _ = &key;
        if let crate::protocol_client::ProtocolOutcome::Ok(remote_agents) =
          crate::protocol_cue::list_cue_agents(proxy_url.as_ref(), &cookie_header).await
        {
          self.apply_remote_cue_agents(app, &uuid, remote_agents).await;
        }
        self.ensure_cue_realtime_listener(app, uuid.clone());
        let mgr_sync = Arc::clone(self);
        let app_sync = app.clone();
        let uuid_sync = uuid.clone();
        tauri::async_runtime::spawn(async move {
          mgr_sync.sync_cue_direct_messages(&app_sync, &uuid_sync).await;
        });
      }
      crate::protocol_client::ProtocolOutcome::NeedsAuth(_) => {
        self.stop_cue_realtime_listener(&uuid);
        self.apply_logged_out_state(app, key, 0).await;
      }
      crate::protocol_client::ProtocolOutcome::FallbackWebView(err) => {
        let mut locked = self.inner.lock().await;
        locked.notice = Some(err);
        let snap = Self::snapshot_from_locked(&locked);
        drop(locked);
        self.emit_snapshot(app, &snap);
      }
      crate::protocol_client::ProtocolOutcome::NeedsApproval { approval, .. } => {
        let mut locked = self.inner.lock().await;
        locked.notice = Some(format!("Cue 登录需要确认：{}", approval.summary));
        let snap = Self::snapshot_from_locked(&locked);
        drop(locked);
        self.emit_snapshot(app, &snap);
      }
    }
    Ok(self.get_snapshot().await)
  }

  pub async fn logout_cue_account(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    self.clear_account_data(app, "cue", raw_uuid).await
  }

  pub(super) fn merge_remote_cue_agents(
    existing: &[crate::storage::CueAgentProfile],
    remote: Vec<crate::storage::CueAgentProfile>,
  ) -> Vec<crate::storage::CueAgentProfile> {
    let mut merged = Vec::with_capacity(remote.len() + existing.len());
    for mut item in remote {
      if let Some(prev) = existing.iter().find(|e| e.agent_uid == item.agent_uid) {
        if item.role_prompt.is_none() {
          item.role_prompt = prev.role_prompt.clone();
        }
      }
      merged.push(item);
    }
    for custom in existing.iter().filter(|e| e.is_custom) {
      if !merged.iter().any(|m| m.agent_uid == custom.agent_uid) {
        merged.push(custom.clone());
      }
    }
    merged
  }

  pub(super) fn is_active_cue_role_custom(acc: &AccountRecord) -> bool {
    acc
      .active_cue_agent_uid
      .as_deref()
      .and_then(|aid| acc.cue_agents.iter().find(|p| p.agent_uid == aid))
      .or_else(|| acc.cue_agents.first())
      .is_some_and(|p| p.is_custom)
  }

  pub(super) fn format_cue_role_prompt(
    prof: &crate::storage::CueAgentProfile,
    content: &str,
  ) -> Option<String> {
    let rp = prof.role_prompt.as_deref().map(str::trim).unwrap_or("");
    if prof.is_custom {
      if rp.is_empty() {
        Some(format!(
          "[角色设定：{}]\n请严格以「{}」身份独立回答以下消息。\n\n[用户消息]\n{content}",
          prof.name, prof.name
        ))
      } else {
        Some(format!("[角色设定：{}]\n{rp}\n\n[用户消息]\n{content}", prof.name))
      }
    } else if !rp.is_empty() {
      Some(format!("[角色设定]\n{rp}\n\n[用户消息]\n{content}"))
    } else {
      None
    }
  }

  pub(super) async fn apply_remote_cue_agents(
    &self,
    app: &AppHandle,
    uuid: &str,
    remote: Vec<crate::storage::CueAgentProfile>,
  ) {
    if remote.is_empty() {
      return;
    }
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let Some(acc) = locked
        .store
        .accounts
        .iter_mut()
        .find(|a| a.provider_id.is_cue() && a.uuid == uuid)
      else {
        return;
      };
      let next = Self::merge_remote_cue_agents(&acc.cue_agents, remote);
      let mut next_active = acc.active_cue_agent_uid.clone();
      if next_active
        .as_deref()
        .is_none_or(|aid| !next.iter().any(|p| p.agent_uid == aid))
      {
        next_active = next.first().map(|p| p.agent_uid.clone());
      }
      if acc.cue_agents == next && acc.active_cue_agent_uid == next_active {
        None
      } else {
        acc.cue_agents = next;
        acc.active_cue_agent_uid = next_active;
        locked.persist_or_notify(MessageWrites::Unchanged);
        self.mark_store_dirty();
        Some(Self::snapshot_from_locked(&locked))
      }
    };
    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
  }

  pub async fn sync_cue_agents(
    &self,
    app: &AppHandle,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: ProviderId::cue(),
      uuid: uuid.clone(),
    };
    let proxy_url = {
      let locked = self.inner.lock().await;
      let acc = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .ok_or_else(|| "未找到对应的 Cue 账号".to_string())?;
      Self::resolve_account_effective_proxy(&locked.store, acc)?
    };
    let cookie_header = self.read_cue_cookie_header_for_key(app, &key).await.unwrap_or_default();
    match crate::protocol_cue::list_cue_agents(proxy_url.as_ref(), &cookie_header).await {
      crate::protocol_client::ProtocolOutcome::Ok(remote) => {
        self.apply_remote_cue_agents(app, &uuid, remote).await;
        let snap = {
          let mut locked = self.inner.lock().await;
          let count = locked
            .store
            .accounts
            .iter()
            .find(|a| a.provider_id.is_cue() && a.uuid == uuid)
            .map(|a| a.cue_agents.len())
            .unwrap_or(0);
          locked.notice = Some(format!("已同步 Cue Agent/角色列表（共 {count} 个）"));
          Self::snapshot_from_locked(&locked)
        };
        self.emit_snapshot(app, &snap);
        Ok(snap)
      }
      crate::protocol_client::ProtocolOutcome::NeedsAuth(m) => {
        self.apply_logged_out_state(app, key, 0).await;
        Err(m)
      }
      crate::protocol_client::ProtocolOutcome::FallbackWebView(m) => Err(m),
      crate::protocol_client::ProtocolOutcome::NeedsApproval { .. } => {
        Err("Cue 需要授权确认".to_string())
      }
    }
  }

  pub async fn select_cue_agent(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
    raw_agent_uid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let agent_uid = raw_agent_uid.trim().to_string();
    if agent_uid.is_empty() {
      return Err("无效的 Cue Agent 标识".to_string());
    }
    self.stop_cue_realtime_listener(&uuid);

    let (is_custom_target, snap) = {
      let mut locked = self.inner.lock().await;
      let acc_idx = locked
        .store
        .accounts
        .iter()
        .position(|a| a.provider_id.is_cue() && a.uuid == uuid)
        .ok_or_else(|| "未找到对应的 Cue 账号".to_string())?;
      let target_agent = locked.store.accounts[acc_idx]
        .cue_agents
        .iter()
        .find(|p| p.agent_uid == agent_uid)
        .cloned()
        .ok_or_else(|| "未找到目标 Cue Agent / 角色".to_string())?;

      locked.store.accounts[acc_idx].active_cue_agent_uid = Some(target_agent.agent_uid.clone());

      let chat_pos = locked
        .store
        .cue_direct_chats
        .iter()
        .position(|c| {
          c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &ProviderId::cue()
            && c.account_uuid == uuid
        })
        .unwrap_or_else(|| {
          locked.store.cue_direct_chats.push(CueDirectChatRecord {
            provider_id: None,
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

      let chat = &mut locked.store.cue_direct_chats[chat_pos];
      Self::bind_cue_chat_to_role(chat, &target_agent);

      locked.persist_metadata()?;
      self.mark_store_dirty();
      locked.notice = Some(format!("已切换 Cue 角色：{}", target_agent.name));
      (target_agent.is_custom, Self::snapshot_from_locked(&locked))
    };

    if !is_custom_target {
      self.ensure_cue_realtime_listener(app, uuid.clone());
      let mgr_sync = Arc::clone(self);
      let app_sync = app.clone();
      tauri::async_runtime::spawn(async move {
        mgr_sync.sync_cue_direct_messages(&app_sync, &uuid).await;
      });
    }
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn save_cue_custom_role(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
    role_id: Option<&str>,
    raw_name: &str,
    raw_session_uid: Option<&str>,
    raw_role_prompt: Option<&str>,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let name: String = raw_name.trim().chars().take(48).collect();
    if name.is_empty() {
      return Err("角色名称不能为空".to_string());
    }
    let role_prompt = raw_role_prompt
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(|s| s.chars().take(2000).collect::<String>());
    let clean_role_id = role_id.map(str::trim).filter(|s| !s.is_empty());

    let resolved_agent_uid: String;
    let snap = {
      let mut locked = self.inner.lock().await;
      let fallback_session = locked
        .store
        .cue_direct_chats
        .iter()
        .find(|c| {
          c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &ProviderId::cue()
            && c.account_uuid == uuid
        })
        .and_then(|c| c.thread_url.as_deref())
        .and_then(crate::protocol_cue::extract_session_uid_from_url);

      let acc = locked
        .store
        .accounts
        .iter_mut()
        .find(|a| a.provider_id.is_cue() && a.uuid == uuid)
        .ok_or_else(|| "未找到对应的 Cue 账号".to_string())?;

      let target_uid = clean_role_id
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("custom-role-{}", Uuid::new_v4().simple()));
      resolved_agent_uid = target_uid.clone();

      let session_uid = raw_session_uid
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| crate::protocol_cue::extract_session_uid_from_url(s).or_else(|| Some(s.to_string())))
        .or_else(|| {
          acc.active_cue_agent_uid.as_deref().and_then(|aid| {
            acc.cue_agents
              .iter()
              .find(|p| p.agent_uid == aid)
              .map(|p| p.session_uid.clone())
          })
        })
        .or_else(|| acc.cue_agents.first().map(|p| p.session_uid.clone()))
        .or(fallback_session)
        .unwrap_or_default();

      if session_uid.is_empty() {
        return Err("请先同步 Cue Agent 或发送一条消息以绑定基础会话 ID".to_string());
      }

      if let Some(existing) = acc.cue_agents.iter_mut().find(|p| p.agent_uid == target_uid) {
        existing.name = name;
        existing.session_uid = session_uid;
        existing.role_prompt = role_prompt;
      } else {
        acc.cue_agents.push(crate::storage::CueAgentProfile {
          agent_uid: target_uid,
          session_uid,
          name,
          description: Some("自定义角色".to_string()),
          avatar_url: None,
          is_manus: false,
          is_custom: true,
          role_prompt,
        });
      }
      locked.persist_metadata()?;
      self.mark_store_dirty();
      Self::snapshot_from_locked(&locked)
    };
    let _ = snap;
    self.select_cue_agent(app, &uuid, &resolved_agent_uid).await
  }

  pub async fn delete_cue_custom_role(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
    raw_role_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let role_id = raw_role_id.trim();
    let deleted_topic_id = format!("cue-agent-{role_id}");
    let (next_active_to_select, snap) = {
      let mut locked = self.inner.lock().await;
      let acc = locked
        .store
        .accounts
        .iter_mut()
        .find(|a| a.provider_id.is_cue() && a.uuid == uuid)
        .ok_or_else(|| "未找到对应的 Cue 账号".to_string())?;
      let was_active = acc.active_cue_agent_uid.as_deref() == Some(role_id);
      acc.cue_agents.retain(|p| !(p.is_custom && p.agent_uid == role_id));
      let next_active = if was_active {
        acc.active_cue_agent_uid = acc.cue_agents.first().map(|p| p.agent_uid.clone());
        acc.active_cue_agent_uid.clone()
      } else {
        None
      };
      if let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
        c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &ProviderId::cue()
          && c.account_uuid == uuid
      }) {
        chat.archived_topics.retain(|t| t.id != deleted_topic_id);
        if was_active && chat.active_topic_id.as_deref() == Some(deleted_topic_id.as_str()) {
          chat.active_topic_id = None;
          chat.active_topic_title = None;
          chat.last_remote_event_id = None;
          chat.messages.clear();
        }
      }
      let removed_role_key = AccountKey {
        provider_id: ProviderId::cue(),
        uuid: format_cue_role_uuid(&uuid, role_id),
      };
      for group in &mut locked.store.group_chats {
        group.members.retain(|m| m != &removed_role_key);
        group.member_roles.retain(|mr| mr.member != removed_role_key);
        group.thread_bindings.retain(|tb| tb.member != removed_role_key);
        if group.commander.as_ref() == Some(&removed_role_key) {
          group.commander = group.members.first().cloned();
        }
      }
      locked.persist_metadata()?;
      self.mark_store_dirty();
      (next_active, Self::snapshot_from_locked(&locked))
    };
    if let Some(next_uid) = next_active_to_select {
      return self.select_cue_agent(app, &uuid, &next_uid).await;
    }
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn start_xiaodou_qr_login(
    &self,
    raw_uuid: &str,
  ) -> Result<XiaodouQrStartResult, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let proxy_url = {
      let locked = self.inner.lock().await;
      let acc = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id.is_xiaodou() && a.uuid == uuid)
        .ok_or_else(|| "未找到对应的小豆账号".to_string())?;
      Self::resolve_account_effective_proxy(&locked.store, acc)?
    };
    let qr = crate::protocol_xiaodou::create_qr_login(proxy_url.as_ref()).await?;
    {
      let mut locked = self.inner.lock().await;
      let now = now_ms();
      locked.xiaodou_qr_tokens.retain(|_, (_, exp)| *exp > now);
      locked.xiaodou_qr_tokens.insert(qr.token.clone(), (uuid, now + 600_000));
    }
    Ok(XiaodouQrStartResult {
      token: qr.token,
      qr_data_url: qr.qr_data_url,
      expire_time: qr.expire_time,
    })
  }

  pub async fn poll_xiaodou_qr_login(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
    token: &str,
  ) -> Result<XiaodouQrPollResult, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: ProviderId::xiaodou(),
      uuid: uuid.clone(),
    };
    let (proxy_url, proxy_raw, profile_dir) = {
      let locked = self.inner.lock().await;
      let acc = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id.is_xiaodou() && a.uuid == uuid)
        .ok_or_else(|| "未找到对应的小豆账号".to_string())?;
      let proxy_url = Self::resolve_account_effective_proxy(&locked.store, acc)?;
      (
        proxy_url,
        acc.proxy_url.clone().unwrap_or_default(),
        locked.app_data_dir.join("profiles").join(&uuid),
      )
    };
    {
      let mut locked = self.inner.lock().await;
      let now = now_ms();
      locked.xiaodou_qr_tokens.retain(|_, (_, exp)| *exp > now);
      match locked.xiaodou_qr_tokens.get(token) {
        Some((bound, _)) if bound == &uuid => {}
        _ => {
          return Ok(XiaodouQrPollResult {
            status: "error".to_string(),
            message: Some("二维码与当前账号不匹配或已过期，请刷新二维码重试".to_string()),
            snapshot: None,
          });
        }
      }
    }
    match crate::protocol_xiaodou::poll_qr_login(proxy_url.as_ref(), token).await {
      crate::protocol_xiaodou::XiaodouQrPollOutcome::New => Ok(XiaodouQrPollResult {
        status: "new".to_string(),
        message: None,
        snapshot: None,
      }),
      crate::protocol_xiaodou::XiaodouQrPollOutcome::Scanned => Ok(XiaodouQrPollResult {
        status: "scanned".to_string(),
        message: None,
        snapshot: None,
      }),
      crate::protocol_xiaodou::XiaodouQrPollOutcome::Expired => Ok(XiaodouQrPollResult {
        status: "expired".to_string(),
        message: Some("二维码已过期，请刷新后重试".to_string()),
        snapshot: None,
      }),
      crate::protocol_xiaodou::XiaodouQrPollOutcome::Refused => Ok(XiaodouQrPollResult {
        status: "refused".to_string(),
        message: Some("已在手机端取消本次扫码登录".to_string()),
        snapshot: None,
      }),
      crate::protocol_xiaodou::XiaodouQrPollOutcome::Error(err) => Ok(XiaodouQrPollResult {
        status: "error".to_string(),
        message: Some(err),
        snapshot: None,
      }),
      crate::protocol_xiaodou::XiaodouQrPollOutcome::Confirmed { cookies } => {
        self.inner.lock().await.xiaodou_qr_tokens.remove(token);
        let cookie_hdr = cookies
          .iter()
          .map(|c| format!("{}={}", c.name, c.value))
          .collect::<Vec<_>>()
          .join("; ");
        if crate::protocol_xiaodou::extract_xiaodou_session(&cookie_hdr).is_none() {
          return Ok(XiaodouQrPollResult {
            status: "error".to_string(),
            message: Some("扫码已确认，但未获取到有效小豆会话 Cookie，请重试或粘贴 Cookie".to_string()),
            snapshot: None,
          });
        }
        let entry_url =
          Url::parse("https://www.doubao.com/").map_err(|_| "小豆地址无效".to_string())?;
        let win_cold_summary = self
          .write_imported_cookies_to_store(app, &key, &entry_url, &proxy_raw, &profile_dir, &cookies)
          .await?;
        #[cfg(desktop)]
        if let Some(summary) = win_cold_summary {
          self.apply_cookie_expiry_summary(app, &key, summary).await;
        }
        #[cfg(not(desktop))]
        let _ = win_cold_summary;
        let snap = self.refresh_lightweight_account_status(app, key, true).await?;
        Ok(XiaodouQrPollResult {
          status: "confirmed".to_string(),
          message: None,
          snapshot: Some(snap),
        })
      }
    }
  }

  pub async fn logout_xiaodou_account(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    if let Some(uuid) = normalize_uuid(raw_uuid) {
      let mut locked = self.inner.lock().await;
      locked.xiaodou_sms_pre_cookies.remove(&uuid);
    }
    self.clear_account_data(app, "xiaodou", raw_uuid).await
  }

  pub async fn send_xiaodou_sms_code(
    &self,
    raw_uuid: &str,
    mobile: &str,
  ) -> Result<XiaodouSmsSendResponse, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let proxy_url = {
      let locked = self.inner.lock().await;
      let acc = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id.is_xiaodou() && a.uuid == uuid)
        .ok_or_else(|| "未找到对应的小豆账号".to_string())?;
      Self::resolve_account_effective_proxy(&locked.store, acc)?
    };
    let sent = crate::protocol_xiaodou::send_sms_code(proxy_url.as_ref(), mobile).await?;
    {
      let mut locked = self.inner.lock().await;
      if sent.session_cookies.is_empty() {
        locked.xiaodou_sms_pre_cookies.remove(&uuid);
      } else {
        locked
          .xiaodou_sms_pre_cookies
          .insert(uuid, sent.session_cookies);
      }
    }
    Ok(XiaodouSmsSendResponse {
      retry_after_secs: sent.retry_after_secs,
      message: "验证码已发送，请查收短信".to_string(),
    })
  }

  pub async fn login_xiaodou_sms_code(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
    mobile: &str,
    code: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: ProviderId::xiaodou(),
      uuid: uuid.clone(),
    };
    let (proxy_url, proxy_raw, profile_dir, pre_cookies) = {
      let locked = self.inner.lock().await;
      let acc = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id.is_xiaodou() && a.uuid == uuid)
        .ok_or_else(|| "未找到对应的小豆账号".to_string())?;
      let proxy_url = Self::resolve_account_effective_proxy(&locked.store, acc)?;
      let pre = locked
        .xiaodou_sms_pre_cookies
        .get(&uuid)
        .cloned()
        .unwrap_or_default();
      (
        proxy_url,
        acc.proxy_url.clone().unwrap_or_default(),
        locked.app_data_dir.join("profiles").join(&uuid),
        pre,
      )
    };
    let res = crate::protocol_xiaodou::verify_sms_login(
      proxy_url.as_ref(),
      mobile,
      code,
      &pre_cookies,
    )
    .await?;
    {
      let mut locked = self.inner.lock().await;
      locked.xiaodou_sms_pre_cookies.remove(&uuid);
    }
    let entry_url =
      Url::parse("https://www.doubao.com/").map_err(|_| "小豆地址无效".to_string())?;
    let win_cold_summary = self
      .write_imported_cookies_to_store(
        app,
        &key,
        &entry_url,
        &proxy_raw,
        &profile_dir,
        &res.cookies,
      )
      .await?;
    #[cfg(desktop)]
    if let Some(summary) = win_cold_summary {
      self.apply_cookie_expiry_summary(app, &key, summary).await;
    }
    #[cfg(not(desktop))]
    let _ = win_cold_summary;
    self.refresh_lightweight_account_status(app, key, true).await
  }

  pub async fn open_xiaodou_sso_login(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let parsed_uuid = Uuid::parse_str(&uuid).map_err(|err| format!("非法 UUID: {err}"))?;
    let key = AccountKey {
      provider_id: ProviderId::xiaodou(),
      uuid: uuid.clone(),
    };
    let sso_url =
      Url::parse("https://accounts.doubao.com/").map_err(|_| "小豆认证地址无效".to_string())?;
    let spec = resolve_provider(&key.provider_id)
      .ok_or_else(|| "未找到对应的服务配置".to_string())?;

    let (proxy_url, timezone, profile_dir, account) = {
      let locked = self.inner.lock().await;
      let acc = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .ok_or_else(|| "未找到对应的小豆账号".to_string())?
        .clone();
      let proxy_url = Self::resolve_account_effective_proxy(&locked.store, &acc)?;
      let profile_dir = locked.app_data_dir.join("profiles").join(&uuid);
      (proxy_url, acc.timezone.clone(), profile_dir, acc)
    };

    #[cfg(desktop)]
    {
      let _ = account;
      let label = format!("xiaodou-sso-{uuid}");
      if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.unminimize();
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(self.get_snapshot().await);
      }
      let _ = std::fs::create_dir_all(&profile_dir);

      let spec_nav = spec.clone();
      let mut builder = tauri::WebviewWindowBuilder::new(
        app,
        &label,
        tauri::WebviewUrl::External(sso_url),
      )
      .title("小豆 · 手机号验证码登录")
      .inner_size(460.0, 660.0)
      .resizable(true)
      .center()
      .disable_drag_drop_handler()
      .on_navigation(move |nav_url| {
        matches!(
          classify_top_level_url(&spec_nav, nav_url, true),
          NavigationDecision::AllowBlank | NavigationDecision::AllowHttps
        )
      });

      if let Some(ref tz) = timezone {
        builder = builder.initialization_script(platform::build_timezone_override_init_js(tz));
      }

      #[cfg(target_os = "macos")]
      {
        let _ = &profile_dir;
        builder = builder
          .data_store_identifier(*parsed_uuid.as_bytes())
          .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15");
      }

      #[cfg(not(target_os = "macos"))]
      {
        let _ = &parsed_uuid;
        builder = builder.data_directory(profile_dir.clone());
      }

      #[cfg(windows)]
      if let Some(ref upstream) = proxy_url {
        let effective = crate::proxy_bridge::resolve_local_http_proxy(upstream)?;
        builder = if effective.port().is_some() {
          builder.proxy_url(effective)
        } else {
          builder.additional_browser_args(&platform::windows_proxy_browser_args(&effective))
        };
      }

      let popup = builder
        .build()
        .map_err(|err| format!("打开小豆官方认证窗口失败: {err}"))?;
      let _ = popup.show();
      let _ = popup.set_focus();

      #[cfg(target_os = "macos")]
      if let Some(wv) = app.get_webview(&label) {
        let _ = platform::configure_desktop_proxy(&wv, proxy_url.clone()).await;
      }

      #[cfg(not(target_os = "macos"))]
      let _ = &proxy_url;

      let mgr = Arc::clone(self);
      let app_bg = app.clone();
      let label_bg = label.clone();
      let key_bg = key.clone();
      tauri::async_runtime::spawn(async move {
        for _ in 0..500 {
          tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
          if app_bg.get_webview_window(&label_bg).is_none() {
            break;
          }
          #[cfg(windows)]
          let cookie_hdr_opt = if let Some(wv) = app_bg.get_webview(&label_bg) {
            if let Ok(doubao_url) = Url::parse("https://www.doubao.com/") {
              Self::read_windows_webview_cookies(wv, doubao_url)
                .await
                .ok()
                .map(|(h, _)| h)
            } else {
              None
            }
          } else {
            mgr.read_xiaodou_cookie_header_for_key(&app_bg, &key_bg).await.ok()
          };
          #[cfg(not(windows))]
          let cookie_hdr_opt = mgr.read_xiaodou_cookie_header_for_key(&app_bg, &key_bg).await.ok();

          if let Some(hdr) = cookie_hdr_opt {
            if crate::protocol_xiaodou::extract_xiaodou_session(&hdr).is_some() {
              if let Some(w) = app_bg.get_webview_window(&label_bg) {
                let _ = w.close();
              }
              tokio::time::sleep(std::time::Duration::from_millis(150)).await;
              let _ = mgr.refresh_lightweight_account_status(&app_bg, key_bg.clone(), true).await;
              break;
            }
          }
        }
      });

      return Ok(self.get_snapshot().await);
    }

    #[cfg(mobile)]
    {
      let _ = (parsed_uuid, profile_dir);
      let caps = crate::platform::mobile::check_capabilities(app).await?;
      if !caps.multi_profile_supported {
        return Err("当前设备系统 WebView 不支持独立会话隔离".to_string());
      }
      let resolved_mobile_proxy = proxy_url
        .as_ref()
        .map(crate::proxy_bridge::resolve_local_http_proxy)
        .transpose()?
        .map(|url| platform::format_account_proxy(&url));
      let expected_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
      let view_instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
      let desktop_bridge_script = {
        let mut locked = self.inner.lock().await;
        locked.active_slot = Some(ActiveSessionSlot {
          account_key: key.clone(),
          view_instance_id,
          switch_seq: expected_seq,
          committed: false,
        });
        let remote_hosts = Self::collect_online_remote_control_hosts(&locked);
        if remote_hosts.is_empty() {
          None
        } else {
          Some(crate::desktop_tools::build_mobile_webview_desktop_bridge_js(&remote_hosts))
        }
      };
      let timezone_init_script = Self::build_mobile_session_init_script(
        timezone.as_deref(),
        self.auto_approve.load(Ordering::SeqCst),
      );
      let payload = crate::platform::mobile::OpenMobileAccountPayload {
        provider_id: account.provider_id.as_str().to_string(),
        provider_name: spec.info.short_name,
        uuid: account.uuid.clone(),
        alias: account.alias.clone(),
        auto_alias: account.auto_alias,
        entry_url: sso_url.to_string(),
        allowed_hosts: spec.allowed_hosts,
        proxy_url: resolved_mobile_proxy,
        timezone,
        timezone_init_script,
        desktop_bridge_script,
        switch_seq: expected_seq,
        view_instance_id,
        is_cold_start: false,
      };
      if let Err(err) = crate::platform::mobile::open_account_session(app, payload).await {
        let mut locked = self.inner.lock().await;
        if locked
          .active_slot
          .as_ref()
          .is_some_and(|s| s.switch_seq == expected_seq && s.view_instance_id == view_instance_id)
        {
          locked.active_slot = None;
        }
        return Err(format!("打开小豆官方认证页失败: {err}"));
      }

      let mgr = Arc::clone(self);
      let app_bg = app.clone();
      let key_bg = key.clone();
      tauri::async_runtime::spawn(async move {
        for _ in 0..400 {
          tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
          let still_active = {
            let locked = mgr.inner.lock().await;
            locked.active_slot.as_ref().is_some_and(|s| {
              s.switch_seq == expected_seq && s.view_instance_id == view_instance_id
            })
          };
          if !still_active {
            break;
          }
          if let Ok(hdr) = mgr.read_xiaodou_cookie_header_for_key(&app_bg, &key_bg).await {
            if crate::protocol_xiaodou::extract_xiaodou_session(&hdr).is_some() {
              let _ = crate::platform::mobile::close_active_session(&app_bg, expected_seq).await;
              tokio::time::sleep(std::time::Duration::from_millis(150)).await;
              let _ = mgr.refresh_lightweight_account_status(&app_bg, key_bg.clone(), true).await;
              break;
            }
          }
        }
      });

      return Ok(self.get_snapshot().await);
    }

    #[cfg(not(any(desktop, mobile)))]
    {
      let _ = (app, parsed_uuid, sso_url, spec, proxy_url, timezone, profile_dir, account);
      Err("当前平台不支持打开小豆认证窗口".to_string())
    }
  }

  pub async fn check_xiaodou_login_status(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: ProviderId::xiaodou(),
      uuid,
    };
    self.refresh_lightweight_account_status(app, key, true).await
  }

  pub(super) fn cancel_pending_dot_oauth_for_uuid(&self, uuid: &str) {
    let mut guard = self.dot_oauth_pending.lock().unwrap();
    if guard.as_ref().is_some_and(|p| p.uuid == uuid) {
      if let Some(mut pending) = guard.take() {
        if let Some(tx) = pending.cancel_tx.take() {
          let _ = tx.send(());
        }
      }
    }
  }

  pub(super) fn take_all_pending_dot_oauth(&self) {
    let mut guard = self.dot_oauth_pending.lock().unwrap();
    if let Some(mut pending) = guard.take() {
      if let Some(tx) = pending.cancel_tx.take() {
        let _ = tx.send(());
      }
    }
  }

  pub(super) async fn apply_dot_oauth_credentials(
    self: &Arc<Self>,
    app: &AppHandle,
    uuid: &str,
    creds: crate::protocol_dot::DotOAuthCredentials,
    notice_msg: &str,
  ) -> Result<ManagerSnapshot, String> {
    let key = AccountKey {
      provider_id: ProviderId::dot(),
      uuid: uuid.to_string(),
    };
    let (profile_dir, proxy_url, bound_thread_url) = {
      let locked = self.inner.lock().await;
      let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
      else {
        return Err("未找到对应的 ChatGPT Dot 账号".to_string());
      };
      let proxy_url = Self::resolve_account_effective_proxy(&locked.store, acc)?;
      let bound_thread_url = locked
        .store
        .cue_direct_chats
        .iter()
        .find(|c| {
          c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
            && c.account_uuid == uuid
        })
        .and_then(|c| c.thread_url.clone());
      (
        locked.app_data_dir.join("profiles").join(uuid),
        proxy_url,
        bound_thread_url,
      )
    };

    crate::protocol_dot::save_oauth_credentials(&profile_dir, &creds)?;
    let sess = creds.to_session_info();
    let (dot_avatar, dot_quota) = tokio::join!(
      crate::protocol_dot::fetch_dot_avatar_data_url(
        proxy_url.as_ref(),
        &sess,
        bound_thread_url.as_deref(),
      ),
      crate::protocol_dot::fetch_dot_quota(proxy_url.as_ref(), &sess),
    );
    let resolved_id = sess.email.or(sess.display_name);

    {
      let mut locked = self.inner.lock().await;
      if locked.dot_browser_waiting_uuid.as_deref() == Some(uuid) {
        locked.dot_browser_waiting_uuid = None;
        locked.dot_oauth_authorize_url = None;
      }
      if let Some(target) = locked
        .store
        .accounts
        .iter_mut()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
      {
        target.auth_updated_at_ms = now_ms();
      }
      locked.persist_or_notify(MessageWrites::Unchanged);
    }
    self.mark_store_dirty();
    self.schedule_auth_cloud_push(app);

    let _ = self
      .apply_detected_metadata(
        app,
        key,
        0,
        resolved_id,
        None,
        dot_avatar.or(sess.avatar_url),
        dot_quota.summary,
        dot_quota.remaining_percent,
        dot_quota.detail,
      )
      .await;

    let snap = {
      let mut locked = self.inner.lock().await;
      locked.notice = Some(notice_msg.to_string());
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub(super) fn format_dot_oauth_callback_html(ok: bool, title: &str, detail: &str) -> String {
    let accent = if ok { "#10a37f" } else { "#ef4444" };
    let safe_title = title
      .replace('&', "&amp;")
      .replace('<', "&lt;")
      .replace('>', "&gt;");
    let safe_detail = detail
      .replace('&', "&amp;")
      .replace('<', "&lt;")
      .replace('>', "&gt;");
    format!(
      "<!doctype html><html><head><meta charset=\"utf-8\"><title>{safe_title}</title><style>body{{font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;background:#f8fafc;color:#0f172a;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0;padding:20px}}.card{{background:#fff;border:1px solid #e2e8f0;border-radius:14px;padding:24px 28px;max-width:420px;box-shadow:0 10px 30px rgba(15,23,42,.08);text-align:center}}.dot{{width:12px;height:12px;border-radius:999px;background:{accent};display:inline-block;margin-bottom:10px}}h1{{font-size:18px;margin:0 0 8px}}p{{font-size:13.5px;color:#475569;line-height:1.5;margin:0}}</style></head><body><div class=\"card\"><span class=\"dot\"></span><h1>{safe_title}</h1><p>{safe_detail}</p></div></body></html>"
    )
  }

  pub async fn start_dot_browser_login(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let proxy_url = {
      let locked = self.inner.lock().await;
      let acc = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id.is_dot() && a.uuid == uuid)
        .ok_or_else(|| "未找到对应的 ChatGPT Dot 账号".to_string())?;
      Self::resolve_account_effective_proxy(&locked.store, acc)?
    };

    {
      let guard = self.dot_oauth_pending.lock().unwrap();
      if guard.as_ref().is_some_and(|p| p.uuid != uuid) {
        return Err("已有另一个 Dot 账号正在等待浏览器授权，请先取消或完成它再登录本账号".to_string());
      }
    }

    let mut listener_opt: Option<(tokio::net::TcpListener, u16)> = None;
    let mut last_bind_err = String::new();
    for port in crate::protocol_dot::DOT_OAUTH_PORTS {
      match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
        Ok(l) => {
          listener_opt = Some((l, port));
          break;
        }
        Err(e) => {
          last_bind_err = format!("127.0.0.1:{port}: {e}");
        }
      }
    }
    let (listener, port) = listener_opt.ok_or_else(|| {
      format!("无法监听本机 OAuth 回调端口 (1455/1457)，请先关闭占用端口的程序（如 Codex CLI）后重试：{last_bind_err}")
    })?;
    // bind 成功后才取消同账号旧流程，bind 失败不误杀
    self.cancel_pending_dot_oauth_for_uuid(&uuid);

    let redirect_uri = format!(
      "http://localhost:{port}{}",
      crate::protocol_dot::DOT_OAUTH_CALLBACK_PATH
    );
    let (code_verifier, code_challenge) = crate::protocol_dot::generate_pkce_pair();
    let oauth_state = crate::protocol_dot::generate_oauth_state();
    let auth_url =
      crate::protocol_dot::build_oauth_authorize_url(&redirect_uri, &code_challenge, &oauth_state);

    let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
    {
      let mut guard = self.dot_oauth_pending.lock().unwrap();
      *guard = Some(DotOAuthPending {
        uuid: uuid.clone(),
        state: oauth_state.clone(),
        code_verifier: code_verifier.clone(),
        redirect_uri: redirect_uri.clone(),
        auth_url: auth_url.clone(),
        cancel_tx: Some(cancel_tx),
      });
    }

    let snap = {
      let mut locked = self.inner.lock().await;
      locked.dot_browser_waiting_uuid = Some(uuid.clone());
      locked.dot_oauth_authorize_url = Some(auth_url.clone());
      locked.notice = None;
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);

    let mgr_task = Arc::clone(self);
    let app_task = app.clone();
    let uuid_task = uuid.clone();
    let expected_state = oauth_state.clone();
    let verifier_task = code_verifier.clone();
    let redirect_task = redirect_uri.clone();
    let proxy_task = proxy_url.clone();
    tauri::async_runtime::spawn(async move {
      use tokio::io::{AsyncReadExt, AsyncWriteExt};
      let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(600);
      loop {
        let accept_res = tokio::select! {
          _ = &mut cancel_rx => break,
          _ = tokio::time::sleep_until(deadline) => {
            {
              let mut guard = mgr_task.dot_oauth_pending.lock().unwrap();
              if guard.as_ref().is_some_and(|p| p.uuid == uuid_task && p.state == expected_state) {
                *guard = None;
              }
            }
            let mut locked = mgr_task.inner.lock().await;
            if locked.dot_browser_waiting_uuid.as_deref() == Some(uuid_task.as_str()) {
              locked.dot_browser_waiting_uuid = None;
              locked.dot_oauth_authorize_url = None;
              locked.notice = Some("OpenAI 浏览器授权等待超时（10 分钟），可重新点击登录".to_string());
              let s = Self::snapshot_from_locked(&locked);
              drop(locked);
              mgr_task.emit_snapshot(&app_task, &s);
            }
            break;
          }
          res = listener.accept() => res,
        };
        let Ok((mut stream, _)) = accept_res else {
          {
            let mut guard = mgr_task.dot_oauth_pending.lock().unwrap();
            if guard.as_ref().is_some_and(|p| p.uuid == uuid_task && p.state == expected_state) { *guard = None; }
          }
          let mut locked = mgr_task.inner.lock().await;
          if locked.dot_browser_waiting_uuid.as_deref() == Some(uuid_task.as_str()) {
            locked.dot_browser_waiting_uuid = None;
            locked.dot_oauth_authorize_url = None;
            locked.notice = Some("Dot 授权回调监听异常中断，请重新点击登录".to_string());
            let s = Self::snapshot_from_locked(&locked);
            drop(locked);
            mgr_task.emit_snapshot(&app_task, &s);
          }
          break;
        };
        let mut buf = [0u8; 8192];
        let read_res = tokio::time::timeout(std::time::Duration::from_secs(10), stream.read(&mut buf)).await;
        let Ok(Ok(n)) = read_res else {
          continue;
        };
        if n == 0 {
          continue;
        }
        let req_text = String::from_utf8_lossy(&buf[..n]);
        let first_line = req_text.lines().next().unwrap_or("");
        let req_target = first_line.split_whitespace().nth(1).unwrap_or("/");
        let Ok(parsed_req) = Url::parse(&format!("http://localhost:{port}{req_target}")) else {
          let _ = stream
            .write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\nBad Request")
            .await;
          continue;
        };
        if parsed_req.path() != crate::protocol_dot::DOT_OAUTH_CALLBACK_PATH {
          let _ = stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n")
            .await;
          continue;
        }

        let mut code_opt: Option<String> = None;
        let mut state_opt: Option<String> = None;
        let mut err_opt: Option<String> = None;
        for (k, v) in parsed_req.query_pairs() {
          if k == "code" && !v.trim().is_empty() {
            code_opt = Some(v.trim().to_string());
          } else if k == "state" && !v.trim().is_empty() {
            state_opt = Some(v.trim().to_string());
          } else if (k == "error_description" || k == "error") && !v.trim().is_empty() {
            err_opt = Some(v.trim().to_string());
          }
        }

        if let Some(err_msg) = err_opt.filter(|_| state_opt.as_deref() == Some(expected_state.as_str())) {
          let html = Self::format_dot_oauth_callback_html(
            false,
            "OpenAI 授权未完成",
            &err_msg,
          );
          let resp = format!(
            "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            html.len(),
            html
          );
          let _ = stream.write_all(resp.as_bytes()).await;
          let _ = stream.shutdown().await;
          let mut locked = mgr_task.inner.lock().await;
          if locked.dot_browser_waiting_uuid.as_deref() == Some(uuid_task.as_str()) {
            locked.dot_browser_waiting_uuid = None;
            locked.dot_oauth_authorize_url = None;
            locked.notice = Some(format!("OpenAI 授权失败: {err_msg}"));
            let s = Self::snapshot_from_locked(&locked);
            drop(locked);
            mgr_task.emit_snapshot(&app_task, &s);
          }
          {
            let mut guard = mgr_task.dot_oauth_pending.lock().unwrap();
            if guard.as_ref().is_some_and(|p| p.uuid == uuid_task && p.state == expected_state) { *guard = None; }
          }
          break;
        }

        let state_ok = state_opt.as_deref() == Some(expected_state.as_str());
        let Some(code) = code_opt.filter(|_| state_ok) else {
          let html = Self::format_dot_oauth_callback_html(
            false,
            "授权校验失败",
            "回调缺少授权码或 state 不匹配，请返回「叠号」重新发起登录。",
          );
          let resp = format!(
            "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            html.len(),
            html
          );
          let _ = stream.write_all(resp.as_bytes()).await;
          let _ = stream.shutdown().await;
          mgr_task.notice_hark_callback_issue(&app_task, "Dot 授权回调校验失败（state 不匹配或缺少授权码），本次等待仍在进行，请用最新打开的授权页完成".to_string()).await;
          continue;
        };

        let exchange_res = crate::protocol_dot::exchange_oauth_code(
          proxy_task.as_ref(),
          &code,
          &verifier_task,
          &redirect_task,
        )
        .await;
        match exchange_res {
          Ok(creds) => {
            {
              let mut guard = mgr_task.dot_oauth_pending.lock().unwrap();
              if guard.as_ref().is_some_and(|p| p.uuid == uuid_task && p.state == expected_state) {
                *guard = None;
              }
            }
            // 先落凭据再回成功页，失败明确报错不清假成功
            let apply_res = mgr_task
              .apply_dot_oauth_credentials(&app_task, &uuid_task, creds, "ChatGPT Dot 授权登录成功")
              .await;
            let (ok, title, detail) = match &apply_res {
              Ok(_) => (true, "授权成功，可关闭此标签页", "已完成 ChatGPT Dot 凭据同步，请返回「叠号」继续对话。".to_string()),
              Err(err) => (false, "凭据保存失败", format!("授权已完成但保存失败：{err}，请返回叠号重试登录")),
            };
            if let Err(err) = &apply_res {
              let mut locked = mgr_task.inner.lock().await;
              if locked.dot_browser_waiting_uuid.as_deref() == Some(uuid_task.as_str()) {
                locked.dot_browser_waiting_uuid = None;
                locked.dot_oauth_authorize_url = None;
              }
              locked.notice = Some(format!("Dot 授权凭据保存失败，请重新登录：{err}"));
              let s = Self::snapshot_from_locked(&locked);
              drop(locked);
              mgr_task.emit_snapshot(&app_task, &s);
            }
            let html = Self::format_dot_oauth_callback_html(ok, title, &detail);
            let resp = format!(
              "HTTP/1.1 {} \r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
              if ok { "200 OK" } else { "502 Bad Gateway" },
              html.len(),
              html
            );
            let _ = stream.write_all(resp.as_bytes()).await;
            let _ = stream.shutdown().await;
            break;
          }
          Err(err) => {
            let html = Self::format_dot_oauth_callback_html(
              false,
              "换取登录凭据失败",
              &err,
            );
            let resp = format!(
              "HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
              html.len(),
              html
            );
            let _ = stream.write_all(resp.as_bytes()).await;
            let _ = stream.shutdown().await;
            let mut locked = mgr_task.inner.lock().await;
            if locked.dot_browser_waiting_uuid.as_deref() == Some(uuid_task.as_str()) {
              locked.dot_browser_waiting_uuid = None;
              locked.dot_oauth_authorize_url = None;
              locked.notice = Some(err);
              let s = Self::snapshot_from_locked(&locked);
              drop(locked);
              mgr_task.emit_snapshot(&app_task, &s);
            }
            {
              let mut guard = mgr_task.dot_oauth_pending.lock().unwrap();
              if guard.as_ref().is_some_and(|p| p.uuid == uuid_task && p.state == expected_state) { *guard = None; }
            }
            break;
          }
        }
      }
    });

    #[cfg(desktop)]
    {
      let open_url = auth_url.clone();
      tokio::task::spawn_blocking(move || platform::open_external_browser(&open_url))
        .await
        .map_err(|e| format!("拉起系统浏览器失败: {e}"))??;
    }
    #[cfg(mobile)]
    {
      if let Err(err) = platform::mobile::open_external_url(app, &auth_url).await {
        return Err(err);
      }
    }

    Ok(self.get_snapshot().await)
  }

  pub async fn cancel_dot_browser_login(
    &self,
    app: &AppHandle,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    self.cancel_pending_dot_oauth_for_uuid(&uuid);
    let snap = {
      let mut locked = self.inner.lock().await;
      if locked.dot_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
        locked.dot_browser_waiting_uuid = None;
        locked.dot_oauth_authorize_url = None;
      }
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn complete_dot_oauth_callback(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
    raw_input: &str,
  ) -> Result<ManagerSnapshot, String> {
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let proxy_url = {
      let locked = self.inner.lock().await;
      let acc = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id.is_dot() && a.uuid == uuid)
        .ok_or_else(|| "未找到对应的 ChatGPT Dot 账号".to_string())?;
      Self::resolve_account_effective_proxy(&locked.store, acc)?
    };
    let parsed = crate::protocol_dot::parse_manual_callback_input(raw_input)?;
    let creds = match parsed {
      crate::protocol_dot::DotManualCallbackInput::AccessToken(token) => {
        crate::protocol_dot::credentials_from_tokens(token, None, None, None)
      }
      crate::protocol_dot::DotManualCallbackInput::AuthCode { code, state } => {
        let pending = {
          let guard = self.dot_oauth_pending.lock().unwrap();
          guard
            .as_ref()
            .filter(|p| p.uuid == uuid)
            .map(|p| (p.state.clone(), p.code_verifier.clone(), p.redirect_uri.clone()))
        }
        .ok_or_else(|| "当前没有进行中的 OAuth 授权会话，请先点击「打开系统浏览器登录」".to_string())?;
        match state.as_deref() {
          Some(st) if st == pending.0 => {}
          _ => return Err("回调链接缺少 state 或与当前授权会话不匹配，请使用本次打开的完整链接".to_string()),
        }
        self.cancel_pending_dot_oauth_for_uuid(&uuid);
        crate::protocol_dot::exchange_oauth_code(
          proxy_url.as_ref(),
          &code,
          &pending.1,
          &pending.2,
        )
        .await?
      }
    };
    self.cancel_pending_dot_oauth_for_uuid(&uuid);
    self
      .apply_dot_oauth_credentials(app, &uuid, creds, "已导入 ChatGPT Dot 授权凭据")
      .await
  }

  pub async fn logout_dot_account(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    if let Some(uuid) = normalize_uuid(raw_uuid) {
      self.cancel_pending_dot_oauth_for_uuid(&uuid);
    }
    self.clear_account_data(app, "dot", raw_uuid).await
  }
}
