use super::*;

impl SessionManager {
  pub async fn set_modal_active(
    &self,
    app: &AppHandle,
    active: bool,
  ) -> Result<ManagerSnapshot, String> {
    let mut locked = self.inner.lock().await;
    locked.modal_active = active;
    #[cfg(desktop)]
    Self::apply_desktop_layout_locked(app, &locked);
    #[cfg(not(desktop))]
    let _ = app;
    Ok(Self::snapshot_from_locked(&locked))
  }

  pub fn ui_zoom_factor(&self) -> f64 {
    (normalize_ui_zoom_percent(self.ui_zoom_percent.load(Ordering::SeqCst)) as f64) / 100.0
  }

  pub(super) fn apply_ui_zoom_to_webviews(app: &AppHandle, zoom_percent: u16, warm_labels: &[String]) {
    let factor = (normalize_ui_zoom_percent(zoom_percent) as f64) / 100.0;
    #[cfg(desktop)]
    if let Some(mgr_wv) = app.get_webview("manager") {
      let _ = mgr_wv.set_zoom(factor);
    }
    #[cfg(target_os = "macos")]
    if let Some(win) = app.get_window("main") {
      platform::position_macos_traffic_lights(&win, 28.0 * factor, 39.0 * factor);
    }
    #[cfg(target_os = "ios")]
    {
      use tauri::Manager;
      if let Some(mgr_wv) = app.get_webview_window("manager") {
        let _ = mgr_wv.set_zoom(factor);
      }
    }
    #[cfg(target_os = "android")]
    let _ = (app, factor);
    #[cfg(desktop)]
    for label in warm_labels {
      if let Some(wv) = app.get_webview(label) {
        let _ = wv.set_zoom(factor);
      }
    }
    #[cfg(not(desktop))]
    let _ = warm_labels;
  }

  pub async fn set_ui_zoom(
    &self,
    app: &AppHandle,
    zoom_percent: u16,
    persist: bool,
  ) -> Result<ManagerSnapshot, String> {
    let next = normalize_ui_zoom_percent(zoom_percent);
    let (snap, warm_labels) = {
      let mut locked = self.inner.lock().await;
      #[cfg(desktop)]
      let labels = locked
        .warm_pool
        .values()
        .flat_map(|e| {
          std::iter::once(e.webview_label.clone()).chain(e.popup_label.clone().into_iter())
        })
        .collect::<Vec<_>>();
      #[cfg(not(desktop))]
      let labels: Vec<String> = Vec::new();
      if persist {
        let previous = locked.store.settings.clone();
        locked.store.settings.ui_zoom_percent = next;
        if let Err(err) = locked.persist_metadata() {
          locked.store.settings = previous;
          return Err(err);
        }
        self.ui_zoom_percent.store(next, Ordering::SeqCst);
        self.mark_store_dirty();
      }
      (Self::snapshot_from_locked(&locked), labels)
    };
    Self::apply_ui_zoom_to_webviews(app, next, &warm_labels);
    if persist {
      self.emit_snapshot(app, &snap);
    }
    Ok(snap)
  }

  pub async fn set_desktop_drawer_open(
    &self,
    app: &AppHandle,
    open: bool,
  ) -> Result<(), String> {
    let mut locked = self.inner.lock().await;
    locked.desktop_drawer_open = open;
    #[cfg(desktop)]
    Self::apply_desktop_layout_locked(app, &locked);
    #[cfg(not(desktop))]
    let _ = app;
    Ok(())
  }

  pub async fn set_desktop_left_pane_width(
    &self,
    app: &AppHandle,
    width: f64,
    top_offset: Option<f64>,
    right_inset: Option<f64>,
    bottom_inset: Option<f64>,
    viewport_width: Option<f64>,
    viewport_height: Option<f64>,
  ) -> Result<(), String> {
    let clamped_width = if width.is_finite() {
      width.clamp(0.0, 900.0)
    } else {
      LEFT_PANE_WIDTH
    };
    let clamped_top = top_offset.and_then(|v| {
      if v.is_finite() {
        Some(v.clamp(0.0, 200.0))
      } else {
        None
      }
    });
    let clamped_right = right_inset.and_then(|v| {
      if v.is_finite() {
        Some(v.clamp(0.0, 200.0))
      } else {
        None
      }
    });
    let clamped_bottom = bottom_inset.and_then(|v| {
      if v.is_finite() {
        Some(v.clamp(0.0, 200.0))
      } else {
        None
      }
    });

    #[cfg(desktop)]
    let (next_zoom_x, next_zoom_y) = {
      let win_dims = app.get_window("main").and_then(|main_win| {
        let phys = main_win.inner_size().ok()?;
        let scale = main_win.scale_factor().ok()?;
        if scale > 0.0 {
          Some(((phys.width as f64) / scale, (phys.height as f64) / scale))
        } else {
          None
        }
      });
      if let Some((win_w, win_h)) = win_dims {
        let zx = viewport_width
          .filter(|v| v.is_finite() && *v > 100.0)
          .map(|vw| (win_w / vw).clamp(0.5, 3.0));
        let zy = viewport_height
          .filter(|v| v.is_finite() && *v > 100.0)
          .map(|vh| (win_h / vh).clamp(0.5, 3.0));
        (zx, zy)
      } else {
        (None, None)
      }
    };
    #[cfg(not(desktop))]
    let (next_zoom_x, next_zoom_y): (Option<f64>, Option<f64>) = {
      let _ = (viewport_width, viewport_height);
      (None, None)
    };

    let mut locked = self.inner.lock().await;
    let mut changed = (locked.desktop_left_pane_width - clamped_width).abs() >= 0.25;
    locked.desktop_left_pane_width = clamped_width;

    if let Some(t) = clamped_top {
      if (locked.desktop_top_offset - t).abs() >= 0.25 {
        changed = true;
      }
      locked.desktop_top_offset = t;
    }
    if let Some(r) = clamped_right {
      if (locked.desktop_right_inset - r).abs() >= 0.25 {
        changed = true;
      }
      locked.desktop_right_inset = r;
    }
    if let Some(b) = clamped_bottom {
      if (locked.desktop_bottom_inset - b).abs() >= 0.25 {
        changed = true;
      }
      locked.desktop_bottom_inset = b;
    }
    if let Some(zx) = next_zoom_x {
      if (locked.desktop_css_zoom_x - zx).abs() >= 0.005 {
        changed = true;
      }
      locked.desktop_css_zoom_x = zx;
    }
    if let Some(zy) = next_zoom_y {
      if (locked.desktop_css_zoom_y - zy).abs() >= 0.005 {
        changed = true;
      }
      locked.desktop_css_zoom_y = zy;
    }

    if !changed {
      return Ok(());
    }
    #[cfg(desktop)]
    Self::apply_desktop_layout_locked(app, &locked);
    #[cfg(not(desktop))]
    let _ = app;
    Ok(())
  }

  pub async fn set_app_theme(
    &self,
    app: &AppHandle,
    mode: &str,
    effective_dark: bool,
  ) -> Result<(), String> {
    let _ = effective_dark;
    #[cfg(desktop)]
    {
      let theme = match mode.trim() {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
      };
      if let Some(main_win) = app.get_window("main") {
        let _ = main_win.set_theme(theme);
      }
    }
    #[cfg(not(desktop))]
    let _ = (app, mode);
    Ok(())
  }

  pub async fn open_official_site(
    &self,
    app: &AppHandle,
    raw_provider: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let homepage = {
      let locked = self.inner.lock().await;
      let _ = locked;
      resolve_provider(&provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?
        .info
        .homepage_url
    };

    #[cfg(desktop)]
    {
      let _ = app;
      platform::open_external_browser(&homepage)?;
    }
    #[cfg(mobile)]
    {
      crate::platform::mobile::open_external_url(app, &homepage).await?;
    }

    Ok(self.get_snapshot().await)
  }

  pub async fn resolve_uuid_conflict(
    &self,
    keep_provider_raw: &str,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let keep_provider =
      ProviderId::parse(keep_provider_raw).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;

    let mut locked = self.inner.lock().await;
    let mut kept_first = false;
    for acc in &mut locked.store.accounts {
      if acc.uuid == uuid {
        if acc.provider_id == keep_provider && !kept_first {
          kept_first = true;
        } else {
          acc.uuid = Uuid::new_v4().hyphenated().to_string();
        }
      }
    }
    locked.conflicts = detect_conflicts(&locked.store.accounts);
    if locked.conflicts.is_empty() {
      locked.notice = None;
    }
    locked.persist_metadata()?;
    Ok(Self::snapshot_from_locked(&locked))
  }

  pub async fn dismiss_notice(&self) -> ManagerSnapshot {
    let mut locked = self.inner.lock().await;
    locked.notice = None;
    Self::snapshot_from_locked(&locked)
  }

  pub async fn switch_account(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey { provider_id, uuid };
    self.switch_account_internal(app, key, false).await
  }

  pub async fn switch_account_by_index(
    self: &Arc<Self>,
    app: &AppHandle,
    index_1_based: u8,
  ) -> Result<ManagerSnapshot, String> {
    if index_1_based == 0 {
      return Ok(self.get_snapshot().await);
    }
    let (provider_id, target_uuid) = {
      let locked = self.inner.lock().await;
      let pid = locked.selected_provider_id.clone();
      let accounts: Vec<_> = locked
        .store
        .accounts
        .iter()
        .filter(|a| a.provider_id == pid)
        .collect();
      let idx = (index_1_based - 1) as usize;
      if let Some(acc) = accounts.get(idx) {
        (pid, acc.uuid.clone())
      } else {
        return Ok(Self::snapshot_from_locked(&locked));
      }
    };
    self.switch_account(app, provider_id.as_str(), &target_uuid).await
  }

  pub async fn trigger_silent_sync(self: &Arc<Self>, app: &AppHandle, force: bool) {
    let now = now_ms();
    let (isolate_same_proxy, interval_mins) = {
      let locked = self.inner.lock().await;
      (
        locked.store.settings.isolate_same_proxy_keep_alive,
        locked.store.settings.silent_sync_interval_mins,
      )
    };
    if !force {
      if interval_mins == 0 {
        return;
      }
      let cooldown_ms = (interval_mins as u64) * 60_000;
      let last = self.last_sync_timestamp.load(Ordering::SeqCst);
      if now > last && now - last < cooldown_ms {
        return;
      }
    }
    self.last_sync_timestamp.store(now, Ordering::SeqCst);

    #[cfg(not(desktop))]
    {
      let _ = isolate_same_proxy;
      let (cue_uuids, lw_keys): (Vec<String>, Vec<AccountKey>) = {
        let locked = self.inner.lock().await;
        let cues = locked
          .store
          .accounts
          .iter()
          .filter(|a| a.provider_id.is_cue() && a.auth_state == AuthState::Authenticated)
          .map(|a| a.uuid.clone())
          .collect();
        let lws = locked
          .store
          .accounts
          .iter()
          .filter(|a| {
            a.auth_state == AuthState::Authenticated
              && a.lightweight_chat
              && (a.provider_id.is_hark()
                || a.provider_id.is_muse()
                || a.provider_id.is_xiaodou()
                || a.provider_id.is_dot())
          })
          .map(|a| AccountKey {
            provider_id: a.provider_id.clone(),
            uuid: a.uuid.clone(),
          })
          .collect();
        (cues, lws)
      };
      for uuid in cue_uuids {
        let mgr_cue = Arc::clone(self);
        let app_cue = app.clone();
        tauri::async_runtime::spawn(async move {
          let _ = mgr_cue.refresh_cue_account_status(&app_cue, &uuid).await;
        });
      }
      for key in lw_keys {
        let mgr_lw = Arc::clone(self);
        let app_lw = app.clone();
        tauri::async_runtime::spawn(async move {
          let _ = mgr_lw.refresh_lightweight_account_status(&app_lw, key, false).await;
        });
      }
    }

    #[cfg(desktop)]
    {
      let warm_targets = {
        let mut locked = self.inner.lock().await;
        if force {
          locked.prewarm_failed.clear();
        }
        let active_key = locked.active_slot.as_ref().map(|s| s.account_key.clone());
        locked
          .warm_pool
          .iter()
          .filter(|(k, _)| force || !isolate_same_proxy || active_key.as_ref() == Some(*k))
          .map(|(k, v)| (k.clone(), v.webview_label.clone(), v.view_instance_id))
          .collect::<Vec<_>>()
      };

      #[cfg(target_os = "macos")]
      let warm_set: HashSet<AccountKey> = warm_targets.iter().map(|(k, _, _)| k.clone()).collect();

      for (idx, (key, wv_label, vid)) in warm_targets.into_iter().enumerate() {
        if idx > 0 {
          tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
        }
        if let Some(wv) = app.get_webview(&wv_label) {
          let _ = wv.eval(r#"(() => {
            try {
              if (typeof window.__maamVerifySession === 'function') {
                window.__maamVerifySession(true);
              }
              if (typeof window.__maamRefreshBackendQuota === 'function') {
                window.__maamRefreshBackendQuota(true);
              }
            } catch (_) {}
          })()"#);

          let mgr = Arc::clone(self);
          let app_handle = app.clone();
          tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(850)).await;
            if let Some(probe) = Self::eval_identity_probe(&wv).await {
              if probe.is_auth {
                let resolved_identity = if !probe.email.is_empty() {
                  Some(probe.email)
                } else if !probe.typed.is_empty() {
                  Some(probe.typed)
                } else {
                  let locked = mgr.inner.lock().await;
                  locked.cookie_identity_hints.get(&key).cloned()
                };
                let soft_identity = if resolved_identity.is_none() && !probe.display_name.is_empty() {
                  Some(probe.display_name)
                } else {
                  None
                };
                let (just_authenticated, _) = mgr
                  .apply_detected_metadata(
                    &app_handle,
                    key.clone(),
                    vid,
                    resolved_identity,
                    soft_identity,
                    if probe.avatar.is_empty() {
                      None
                    } else {
                      Some(probe.avatar)
                    },
                    if probe.quota_text.is_empty() {
                      None
                    } else {
                      Some(probe.quota_text)
                    },
                    probe.quota_pct,
                    probe.quota_detail,
                  )
                  .await;
                mgr
                  .refresh_account_cookie_expiry(&app_handle, key, force || just_authenticated)
                  .await;
              } else if probe.logged_out {
                let was_auth = {
                  let locked = mgr.inner.lock().await;
                  locked.store.accounts.iter().any(|a| {
                    a.provider_id == key.provider_id
                      && a.uuid == key.uuid
                      && a.auth_state == AuthState::Authenticated
                  })
                };
                mgr.apply_logged_out_state(&app_handle, key.clone(), vid).await;
                if probe.stale_session && was_auth && probe.typed.is_empty() {
                  if key.provider_id.is_muse() {
                    if let Ok(u) = Url::parse("https://muse.ai/api/logout") {
                      let _ = wv.navigate(u);
                    }
                  } else if key.provider_id.is_hark() {
                    if let Ok(u) = Url::parse("https://app.hark.com/login") {
                      let _ = wv.navigate(u);
                    }
                  } else if key.provider_id.is_cue() {
                    if let Ok(u) = Url::parse("https://cue.im/login?from=desktop&type=signIn&desktopAgents=1&redirectUrl=https%3A%2F%2Fcue.im%2Flogin-success%3FdesktopAgents%3D1%26agentsScheme%3Dcue") {
                      let _ = wv.navigate(u);
                    }
                  } else if key.provider_id.is_xiaodou() {
                    if let Ok(u) = Url::parse("https://www.doubao.com/") {
                      let _ = wv.navigate(u);
                    }
                  } else if key.provider_id.is_dot() {
                    if let Ok(u) = Url::parse("https://chatgpt.com/dots") {
                      let _ = wv.navigate(u);
                    }
                  }
                }
              } else if !probe.page_error.is_empty() {
                mgr
                  .apply_page_error_state(&app_handle, key, vid, probe.page_error)
                  .await;
              }
            }
          });
        }
      }

      #[cfg(target_os = "macos")]
      {
        let cold_auth_keys: Vec<AccountKey> = {
          let locked = self.inner.lock().await;
          locked
            .store
            .accounts
            .iter()
            .filter(|a| a.auth_state == AuthState::Authenticated && !a.provider_id.is_cue())
            .map(|a| AccountKey {
              provider_id: a.provider_id.clone(),
              uuid: a.uuid.clone(),
            })
            .filter(|k| !warm_set.contains(k))
            .collect()
        };
        for key in cold_auth_keys {
          let mgr_cold = Arc::clone(self);
          let app_cold = app.clone();
          tauri::async_runtime::spawn(async move {
            mgr_cold.refresh_account_cookie_expiry(&app_cold, key, force).await;
          });
        }
      }

      {
        let (cue_uuids, lw_keys): (Vec<String>, Vec<AccountKey>) = {
          let locked = self.inner.lock().await;
          let cues = locked
            .store
            .accounts
            .iter()
            .filter(|a| a.provider_id.is_cue() && a.auth_state == AuthState::Authenticated)
            .map(|a| a.uuid.clone())
            .collect();
          let lws = locked
            .store
            .accounts
            .iter()
            .filter(|a| {
              a.auth_state == AuthState::Authenticated
                && a.lightweight_chat
                && (a.provider_id.is_hark()
                  || a.provider_id.is_muse()
                  || a.provider_id.is_xiaodou()
                  || a.provider_id.is_dot())
            })
            .map(|a| AccountKey {
              provider_id: a.provider_id.clone(),
              uuid: a.uuid.clone(),
            })
            .collect();
          (cues, lws)
        };
        for uuid in cue_uuids {
          let mgr_cue = Arc::clone(self);
          let app_cue = app.clone();
          tauri::async_runtime::spawn(async move {
            let _ = mgr_cue.refresh_cue_account_status(&app_cue, &uuid).await;
          });
        }
        for key in lw_keys {
          let mgr_lw = Arc::clone(self);
          let app_lw = app.clone();
          tauri::async_runtime::spawn(async move {
            let _ = mgr_lw.refresh_lightweight_account_status(&app_lw, key, false).await;
          });
        }
      }

      if force || !isolate_same_proxy {
        let mgr_prewarm = Arc::clone(self);
        let app_prewarm = app.clone();
        tauri::async_runtime::spawn(async move {
          mgr_prewarm.prewarm_next_cold_account(&app_prewarm).await;
        });
      }
    }
  }

  pub(super) async fn switch_account_internal(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    is_cold_start: bool,
  ) -> Result<ManagerSnapshot, String> {
    {
      let locked = self.inner.lock().await;
      if locked.active_group_id.is_none() {
        if let Some(slot) = &locked.active_slot {
          if slot.committed && slot.account_key == key && !is_cold_start {
            #[cfg(desktop)]
            return Ok(Self::snapshot_from_locked(&locked));
          }
        }
      }
    }

    let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;

    let (needs_cue_probe, needs_lw_probe, should_resume_pull) = {
      let locked = self.inner.lock().await;
      if !locked.conflicts.is_empty()
        || key.provider_id.is_external()
        || locked.store.pending_cleanup.contains(&key)
      {
        (false, false, false)
      } else if let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
      {
        (
          key.provider_id.is_cue() && acc.auth_state != AuthState::Authenticated,
          (key.provider_id.is_xiaodou()
            || key.provider_id.is_dot()
            || (cfg!(mobile) && (key.provider_id.is_hark() || key.provider_id.is_muse())))
            && acc.lightweight_chat
            && acc.auth_state != AuthState::Authenticated,
          acc.auth_state != AuthState::Authenticated
            && locked.store.settings.webdav.auto_sync_enabled
            && locked.store.settings.webdav.auto_pull_on_resume,
        )
      } else {
        (false, false, false)
      }
    };
    if should_resume_pull {
      self.trigger_cloud_pull_on_resume(app, 25_000);
    }
    if needs_cue_probe {
      let cookie_header = self
        .read_cue_cookie_header_for_key(app, &key)
        .await
        .unwrap_or_default();
      if crate::protocol_cue::extract_cue_token(&cookie_header).is_some() {
        let _ = self.refresh_cue_account_status(app, &key.uuid).await;
      }
    } else if needs_lw_probe {
      let _ = self
        .refresh_lightweight_account_status(app, key.clone(), false)
        .await;
    }
    if (needs_cue_probe || needs_lw_probe) && self.current_seq.load(Ordering::SeqCst) != next_seq {
      return Ok(self.get_snapshot().await);
    }

    #[cfg(desktop)]
    {
      enum DesktopSwitchPlan {
        InstantWarm {
          view_instance_id: u64,
          need_identity_watcher: bool,
          probe_notify: Arc<tokio::sync::Notify>,
        },
        #[cfg(target_os = "macos")]
        StageWarmPaint {
          view_instance_id: u64,
          expected_load_gen: u64,
          loaded_url: Url,
          loading_snap: ManagerSnapshot,
        },
        AwaitWarmLoading {
          view_instance_id: u64,
        },
        CreateCold {
          account: AccountRecord,
          app_data_dir: PathBuf,
          view_instance_id: u64,
        },
        Abort(ManagerSnapshot),
      }

      let plan = {
        let mut locked = self.inner.lock().await;
        if !locked.conflicts.is_empty() {
          return Err("存在 UUID 归属冲突，已停留在管理页".to_string());
        }
        if key.provider_id.is_external() {
          let ext = locked
            .store
            .external_agents
            .iter()
            .find(|e| e.account_key() == key)
            .cloned()
            .ok_or_else(|| "未找到对应的 API / CLI 成员配置".to_string())?;
          locked.active_group_id = None;
          locked.cue_browser_waiting_uuid = None;
          locked.hark_browser_waiting_uuid = None;
          locked.notice = None;
          self.hide_foreground_slot(app, next_seq, &mut locked).await;
          let vid = self.view_counter.fetch_add(1, Ordering::SeqCst);
          locked.active_slot = Some(ActiveSessionSlot {
            account_key: key.clone(),
            view_instance_id: vid,
            switch_seq: next_seq,
            committed: true,
          });
          self.active_view_id.store(vid, Ordering::SeqCst);
          if let Some(main_win) = app.get_window("main") {
            let tag = if key.provider_id.is_api() { "API" } else { "CLI" };
            let _ = main_win.set_title(&format!("{tag} · {}", ext.name));
          }
          Self::apply_desktop_layout_locked(app, &locked);
          return Ok(Self::snapshot_from_locked(&locked));
        }
        let spec = resolve_provider(&key.provider_id)
          .ok_or_else(|| "未找到对应的服务配置".to_string())?;
        if !spec.info.enabled {
          return Err(format!("{} 尚未开放应用内嵌", spec.info.name));
        }
        if locked.store.pending_cleanup.contains(&key) {
          self.hide_foreground_slot(app, next_seq, &mut locked).await;
          locked.notice = Some("该账号正在清理本地资料，请稍后重试或重新创建".to_string());
          DesktopSwitchPlan::Abort(Self::snapshot_from_locked(&locked))
        } else {
          let Some(acc) = locked
            .store
            .accounts
            .iter()
            .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
            .cloned()
          else {
            self.hide_foreground_slot(app, next_seq, &mut locked).await;
            locked.notice = Some("账号归属核对失败，已回到管理页".to_string());
            return Ok(Self::snapshot_from_locked(&locked));
          };

          locked.active_group_id = None;
          locked.selected_provider_id = key.provider_id.clone();
          locked.cue_browser_waiting_uuid = None;
          locked.hark_browser_waiting_uuid = None;
          locked.notice = None;
          locked.prewarm_failed.remove(&key);
          self.hide_foreground_slot(app, next_seq, &mut locked).await;
          if Self::uses_native_direct_stage(&acc) {
            if let Some(entry) = locked.warm_pool.remove(&key) {
              Self::close_warm_entry(app, entry);
            }
            let vid = self.view_counter.fetch_add(1, Ordering::SeqCst);
            locked.active_slot = Some(ActiveSessionSlot {
              account_key: key.clone(),
              view_instance_id: vid,
              switch_seq: next_seq,
              committed: true,
            });
            self.active_view_id.store(vid, Ordering::SeqCst);
            if let Some(main_win) = app.get_window("main") {
              let _ = main_win.set_title(&format!("{} · {}", spec.info.short_name, acc.alias));
            }
            Self::apply_desktop_layout_locked(app, &locked);
            let snap = Self::snapshot_from_locked(&locked);
            drop(locked);
            if key.provider_id.is_cue() {
              let mgr_bg = Arc::clone(self);
              let app_bg = app.clone();
              let uuid_bg = key.uuid.clone();
              tauri::async_runtime::spawn(async move {
                let _ = mgr_bg.refresh_cue_account_status(&app_bg, &uuid_bg).await;
              });
            } else if (key.provider_id.is_xiaodou() || key.provider_id.is_dot())
              && acc.auth_state == AuthState::Authenticated
            {
              let mgr_bg = Arc::clone(self);
              let app_bg = app.clone();
              let key_bg = key.clone();
              tauri::async_runtime::spawn(async move {
                let _ = mgr_bg.refresh_lightweight_account_status(&app_bg, key_bg, false).await;
              });
            }
            return Ok(snap);
          }
          if locked.store.settings.isolate_same_proxy_keep_alive {
            Self::evict_same_proxy_group_warm_entries(app, &mut locked, &key);
          }

          let warm_state = locked.warm_pool.get(&key).and_then(|entry| {
            if app.get_webview(&entry.webview_label).is_some() {
              Some((
                entry.view_instance_id,
                entry.paint_ready,
                entry.staged_painted,
                entry.watcher_running,
                Arc::clone(&entry.probe_notify),
                Arc::clone(&entry.load_gen),
                entry.last_url.clone(),
              ))
            } else {
              None
            }
          });

          if let Some((
            vid,
            paint_ready,
            staged_painted,
            watcher_running,
            probe_notify,
            load_gen,
            last_url,
          )) = warm_state
          {
            #[cfg(not(target_os = "macos"))]
            let _ = (staged_painted, &load_gen, &last_url);
            #[cfg(target_os = "macos")]
            let needs_stage_paint = paint_ready && !staged_painted;
            #[cfg(not(target_os = "macos"))]
            let needs_stage_paint = false;

            if needs_stage_paint {
              #[cfg(target_os = "macos")]
              {
                if let Some(entry) = locked.warm_pool.get_mut(&key) {
                  entry.last_used_ms = now_ms();
                }
                locked.active_slot = Some(ActiveSessionSlot {
                  account_key: key.clone(),
                  view_instance_id: vid,
                  switch_seq: next_seq,
                  committed: false,
                });
                self.active_view_id.store(vid, Ordering::SeqCst);
                Self::apply_desktop_layout_locked(app, &locked);
                let fallback_url = Url::parse(&spec.info.entry_url)
                  .unwrap_or_else(|_| Url::parse("about:blank").expect("valid blank url"));
                DesktopSwitchPlan::StageWarmPaint {
                  view_instance_id: vid,
                  expected_load_gen: load_gen.load(Ordering::SeqCst),
                  loaded_url: last_url.unwrap_or(fallback_url),
                  loading_snap: Self::snapshot_from_locked(&locked),
                }
              }
              #[cfg(not(target_os = "macos"))]
              unreachable!()
            } else if paint_ready {
              let prev_last = locked.store.last_committed.clone();
              locked.store.last_committed = Some(key.clone());
              if let Err(err) = locked.persist_metadata() {
                locked.store.last_committed = prev_last;
                locked.notice = Some(format!("提交账号记录写盘失败: {err}"));
                DesktopSwitchPlan::Abort(Self::snapshot_from_locked(&locked))
              } else {
                locked
                  .last_active_per_provider
                  .insert(key.provider_id.clone(), key.clone());
                locked.active_slot = Some(ActiveSessionSlot {
                  account_key: key.clone(),
                  view_instance_id: vid,
                  switch_seq: next_seq,
                  committed: true,
                });
                self.active_view_id.store(vid, Ordering::SeqCst);
                let title = format!("{} · {}", spec.info.short_name, acc.alias);
                if let Some(main_win) = app.get_window("main") {
                  let _ = main_win.set_title(&title);
                }
                let need_watcher = !watcher_running;
                if let Some(entry) = locked.warm_pool.get_mut(&key) {
                  entry.last_used_ms = now_ms();
                  if need_watcher {
                    entry.watcher_running = true;
                  }
                }
                Self::apply_desktop_layout_locked(app, &locked);
                DesktopSwitchPlan::InstantWarm {
                  view_instance_id: vid,
                  need_identity_watcher: need_watcher,
                  probe_notify,
                }
              }
            } else {
              if let Some(entry) = locked.warm_pool.get_mut(&key) {
                entry.last_used_ms = now_ms();
              }
              locked.active_slot = Some(ActiveSessionSlot {
                account_key: key.clone(),
                view_instance_id: vid,
                switch_seq: next_seq,
                committed: false,
              });
              self.active_view_id.store(vid, Ordering::SeqCst);
              Self::apply_desktop_layout_locked(app, &locked);
              DesktopSwitchPlan::AwaitWarmLoading {
                view_instance_id: vid,
              }
            }
          } else {
            if let Some(entry) = locked.warm_pool.remove(&key) {
              Self::close_warm_entry(app, entry);
            }
            let vid = self.view_counter.fetch_add(1, Ordering::SeqCst);
            let dir = locked.app_data_dir.clone();
            DesktopSwitchPlan::CreateCold {
              account: acc,
              app_data_dir: dir,
              view_instance_id: vid,
            }
          }
        }
      };

      match plan {
        DesktopSwitchPlan::Abort(snap) => Ok(snap),
        DesktopSwitchPlan::InstantWarm {
          view_instance_id,
          need_identity_watcher,
          probe_notify,
        } => {
          if need_identity_watcher {
            self.spawn_desktop_identity_watcher(app.clone(), key, view_instance_id, probe_notify);
          } else {
            probe_notify.notify_one();
          }
          Ok(self.get_snapshot().await)
        }
        #[cfg(target_os = "macos")]
        DesktopSwitchPlan::StageWarmPaint {
          view_instance_id,
          expected_load_gen,
          loaded_url,
          loading_snap,
        } => {
          self.emit_snapshot(app, &loading_snap);
          let mgr_stage = Arc::clone(self);
          let app_stage = app.clone();
          let key_stage = key;
          tauri::async_runtime::spawn(async move {
            mgr_stage
              .wait_paint_and_finalize_desktop(
                &app_stage,
                key_stage,
                view_instance_id,
                loaded_url,
                expected_load_gen,
                true,
              )
              .await;
          });
          Ok(loading_snap)
        }
        DesktopSwitchPlan::AwaitWarmLoading { view_instance_id } => {
          let _ = view_instance_id;
          Ok(self.get_snapshot().await)
        }
        DesktopSwitchPlan::CreateCold {
          account,
          app_data_dir,
          view_instance_id,
        } => {
          self
            .open_desktop_session(
              app,
              account,
              app_data_dir,
              next_seq,
              view_instance_id,
              is_cold_start,
            )
            .await
        }
      }
    }

    #[cfg(mobile)]
    {
      let view_instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
      let account_record = {
        let mut locked = self.inner.lock().await;
        if !locked.conflicts.is_empty() {
          return Err("存在 UUID 归属冲突，已停留在管理页".to_string());
        }
        if key.provider_id.is_external() {
          if !locked
            .store
            .external_agents
            .iter()
            .any(|e| e.account_key() == key)
          {
            return Err("未找到对应的 API / CLI 成员配置".to_string());
          }
          locked.active_group_id = None;
          locked.notice = None;
          self.hide_foreground_slot(app, next_seq, &mut locked).await;
          locked.active_slot = Some(ActiveSessionSlot {
            account_key: key,
            view_instance_id,
            switch_seq: next_seq,
            committed: true,
          });
          self.active_view_id.store(view_instance_id, Ordering::SeqCst);
          return Ok(Self::snapshot_from_locked(&locked));
        }
        let spec = resolve_provider(&key.provider_id)
          .ok_or_else(|| "未找到对应的服务配置".to_string())?;
        if !spec.info.enabled {
          return Err(format!("{} 尚未开放应用内嵌", spec.info.name));
        }
        if locked.store.pending_cleanup.contains(&key) {
          self.hide_foreground_slot(app, next_seq, &mut locked).await;
          locked.notice = Some("该账号正在清理本地资料，请稍后重试或重新创建".to_string());
          return Ok(Self::snapshot_from_locked(&locked));
        }
        let Some(acc) = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
          .cloned()
        else {
          self.hide_foreground_slot(app, next_seq, &mut locked).await;
          locked.notice = Some("账号归属核对失败，已回到管理页".to_string());
          return Ok(Self::snapshot_from_locked(&locked));
        };
        platform::parse_account_proxy(acc.proxy_url.as_deref().unwrap_or_default())?;
        locked.active_group_id = None;
        locked.selected_provider_id = key.provider_id.clone();
        locked.notice = None;
        self.hide_foreground_slot(app, next_seq, &mut locked).await;
        if Self::uses_native_direct_stage(&acc) {
          locked.active_slot = Some(ActiveSessionSlot {
            account_key: key.clone(),
            view_instance_id,
            switch_seq: next_seq,
            committed: true,
          });
          self.active_view_id.store(view_instance_id, Ordering::SeqCst);
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          if key.provider_id.is_cue() {
            let mgr_bg = Arc::clone(self);
            let app_bg = app.clone();
            let uuid_bg = key.uuid.clone();
            tauri::async_runtime::spawn(async move {
              let _ = mgr_bg.refresh_cue_account_status(&app_bg, &uuid_bg).await;
            });
          } else if key.provider_id.is_xiaodou() && acc.auth_state == AuthState::Authenticated {
            let mgr_bg = Arc::clone(self);
            let app_bg = app.clone();
            let key_bg = key.clone();
            tauri::async_runtime::spawn(async move {
              let _ = mgr_bg.refresh_lightweight_account_status(&app_bg, key_bg, false).await;
            });
          }
          return Ok(snap);
        }
        acc
      };

      self
        .open_mobile_session(app, account_record, next_seq, view_instance_id, is_cold_start)
        .await
    }
  }

  #[cfg(desktop)]
  pub(super) fn extract_download_filename(path: Option<&std::path::Path>, url: &Url) -> String {
    if let Some(name) = path
      .and_then(|p| p.file_name())
      .and_then(|s| s.to_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      return name.to_string();
    }
    url
      .path_segments()
      .and_then(|mut segments| segments.rfind(|s| !s.is_empty()))
      .filter(|s| !s.is_empty())
      .unwrap_or("下载文件")
      .to_string()
  }

  #[cfg(desktop)]
  pub(super) fn record_recent_download(&self, download_id: u64, path: PathBuf) {
    let mut recent = self.recent_downloads.lock().unwrap();
    recent.insert(download_id, path);
    while recent.len() > 32 {
      if let Some(&oldest_id) = recent.keys().min() {
        recent.remove(&oldest_id);
      } else {
        break;
      }
    }
  }

  pub(super) fn sanitize_download_filename(raw: &str) -> String {
    let cleaned: String = raw
      .trim()
      .chars()
      .map(|ch| {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
          '_'
        } else {
          ch
        }
      })
      .collect();
    let trimmed = cleaned.trim_matches([' ', '.']);
    if trimmed.is_empty() {
      "download".to_string()
    } else {
      trimmed.to_string()
    }
  }

  #[cfg(desktop)]
  pub(super) fn configured_download_directory(&self) -> Option<PathBuf> {
    let directory = self.download_directory.read().unwrap().clone();
    directory.filter(|path| path.is_dir())
  }

  #[cfg(desktop)]
  pub(super) fn resolve_desktop_download_destination(
    &self,
    app: &AppHandle,
    url: &Url,
    current_dest: &std::path::Path,
  ) -> PathBuf {
    // Portable default: downloads land in <app-data>/downloads next to the
    // executable (F: drive install => F: drive downloads), never C: Downloads.
    let fallback_dir = app
      .path()
      .app_data_dir()
      .map(|d| d.join("downloads"))
      .unwrap_or_else(|_| std::env::temp_dir());

    let raw_parent = current_dest
      .parent()
      .filter(|p| !p.as_os_str().is_empty())
      .map(PathBuf::from);
    let target_dir = self.configured_download_directory().unwrap_or_else(|| match raw_parent {
      Some(dir) if dir.is_absolute() && std::fs::create_dir_all(&dir).is_ok() => dir,
      _ => {
        let _ = std::fs::create_dir_all(&fallback_dir);
        fallback_dir
      }
    });

    let raw_name = Self::extract_download_filename(Some(current_dest), url);
    let safe_name = Self::sanitize_download_filename(&raw_name);
    let mut candidate = target_dir.join(&safe_name);
    if !candidate.exists() {
      return candidate;
    }

    let path_obj = std::path::Path::new(&safe_name);
    let stem = path_obj
      .file_stem()
      .and_then(|s| s.to_str())
      .filter(|s| !s.is_empty())
      .unwrap_or("download");
    let ext = path_obj
      .extension()
      .and_then(|s| s.to_str())
      .filter(|s| !s.is_empty());

    for idx in 1..=999u32 {
      let next_name = match ext {
        Some(e) => format!("{stem} ({idx}).{e}"),
        None => format!("{stem} ({idx})"),
      };
      candidate = target_dir.join(next_name);
      if !candidate.exists() {
        return candidate;
      }
    }
    target_dir.join(format!("{stem}-{}", now_ms()))
  }

  #[cfg(desktop)]
  pub(super) fn has_explicit_download_hint(url: &Url) -> bool {
    if !matches!(url.scheme(), "https" | "http") {
      return false;
    }
    if let Some(q) = url.query() {
      let ql = q.to_ascii_lowercase();
      if ql.contains("response-content-disposition=")
        || ql.contains("content-disposition=")
        || ql.contains("download=")
        || ql.contains("filename=")
        || ql.contains("attachment")
        || ql.contains("dl=1")
        || ql.contains("x-amz-signature=")
        || ql.contains("x-goog-signature=")
        || ql.contains("ossaccesskeyid=")
      {
        return true;
      }
    }
    false
  }

  #[cfg(desktop)]
  pub(super) fn is_probable_download_url(url: &Url) -> bool {
    if !matches!(url.scheme(), "https" | "http") {
      return false;
    }
    if Self::has_explicit_download_hint(url) {
      return true;
    }
    let path_low = url.path().to_ascii_lowercase();
    [
      ".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg", ".mp4", ".webm", ".mov", ".mp3", ".wav",
      ".pdf", ".zip", ".tar", ".gz", ".7z", ".rar", ".csv", ".tsv", ".json", ".md", ".txt", ".docx",
      ".doc", ".xlsx", ".xls", ".pptx", ".ppt", ".py", ".js", ".ts", ".xml", ".yaml",
      ".yml", ".apk", ".dmg", ".exe", ".msi", ".deb", ".epub",
    ]
    .iter()
    .any(|ext| path_low.ends_with(ext))
  }

  #[cfg(desktop)]
  const LINK_SHIM_HOSTS: &[&str] = &["l.meta.ai", "l.facebook.com", "lm.facebook.com", "l.instagram.com"];

  #[cfg(desktop)]
  pub(super) fn unwrap_link_shim_url(url: &Url) -> Option<Url> {
    let host = url.host_str()?.to_ascii_lowercase();
    if !Self::LINK_SHIM_HOSTS.contains(&host.as_str()) {
      return None;
    }
    for (k, v) in url.query_pairs() {
      if k == "u" {
        if let Ok(parsed) = Url::parse(v.as_ref()) {
          if matches!(parsed.scheme(), "https" | "http") {
            return Some(parsed);
          }
        }
      }
    }
    None
  }

  #[cfg(desktop)]
  pub(super) fn is_probable_auth_popup_url(url: &Url) -> bool {
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let path = url.path().to_ascii_lowercase();
    let auth_hosts = [
      "auth",
      "login",
      "oauth",
      "accounts",
      "signin",
      "appleid",
      "idmsa",
      "sso",
    ];
    if auth_hosts.iter().any(|kw| host.contains(kw)) {
      return true;
    }
    let auth_paths = ["/login", "/signin", "/oauth", "/authorize", "/auth", "/sso"];
    auth_paths.iter().any(|kw| path.contains(kw))
  }

  #[cfg(desktop)]
  pub(super) fn format_popup_title(url: &Url) -> String {
    match url.host_str() {
      Some(host) if Self::is_probable_auth_popup_url(url) => format!("登录认证 · {host}"),
      Some(host) => host.to_string(),
      None => "新窗口".to_string(),
    }
  }

  #[cfg(desktop)]
  pub(super) fn handle_desktop_download_event(
    &self,
    app: &AppHandle,
    pending: &std::sync::Mutex<HashMap<String, VecDeque<(u64, PathBuf)>>>,
    event: tauri::webview::DownloadEvent<'_>,
  ) -> bool {
    match event {
      tauri::webview::DownloadEvent::Requested { url, destination } => {
        let resolved_dest = self.resolve_desktop_download_destination(app, &url, destination.as_path());
        *destination = resolved_dest.clone();
        let download_id = self.download_counter.fetch_add(1, Ordering::SeqCst);
        let filename = Self::extract_download_filename(Some(resolved_dest.as_path()), &url);
        pending
          .lock()
          .unwrap()
          .entry(url.as_str().to_string())
          .or_default()
          .push_back((download_id, resolved_dest));
        let _ = app.emit(
          "download-event",
          DownloadNoticeEvent {
            id: download_id,
            filename,
            status: "started",
            error: None,
          },
        );
        true
      }
      tauri::webview::DownloadEvent::Finished { url, path, success } => {
        let entry = {
          let mut map = pending.lock().unwrap();
          let popped = map.get_mut(url.as_str()).and_then(VecDeque::pop_front);
          if map.get(url.as_str()).is_some_and(VecDeque::is_empty) {
            map.remove(url.as_str());
          }
          popped
        };
        let (download_id, fallback_path) = match entry {
          Some((id, dest)) => (id, Some(dest)),
          None => (self.download_counter.fetch_add(1, Ordering::SeqCst), None),
        };
        let final_path = path.or(fallback_path);
        let filename = Self::extract_download_filename(final_path.as_deref(), &url);
        if success {
          if let Some(saved_path) = final_path {
            self.record_recent_download(download_id, saved_path);
          }
          let _ = app.emit(
            "download-event",
            DownloadNoticeEvent {
              id: download_id,
              filename,
              status: "completed",
              error: None,
            },
          );
        } else {
          let _ = app.emit(
            "download-event",
            DownloadNoticeEvent {
              id: download_id,
              filename,
              status: "failed",
              error: Some("下载未完成或已取消".to_string()),
            },
          );
        }
        true
      }
      _ => true,
    }
  }

  #[cfg(desktop)]
  #[allow(clippy::too_many_arguments)]
  pub(super) fn build_desktop_account_webview(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    provider_spec: ProviderSpec,
    parsed_uuid: Uuid,
    profile_dir: &std::path::Path,
    proxy_url: Option<&Url>,
    timezone: Option<&str>,
    webview_label: &str,
    view_instance_id: u64,
    allow_blank: Arc<AtomicBool>,
    alive_flag: Arc<AtomicBool>,
    load_gen: Arc<AtomicU64>,
  ) -> tauri::webview::WebviewBuilder<tauri::Wry> {
    let alive_nav = Arc::clone(&alive_flag);
    let mgr_for_nav = Arc::clone(self);
    let app_for_nav = app.clone();
    let allow_blank_nav = Arc::clone(&allow_blank);
    let spec_for_nav = provider_spec.clone();
    let key_for_nav = key.clone();

    let alive_popup = Arc::clone(&alive_flag);
    let active_vid_popup = Arc::clone(&self.active_view_id);
    let mgr_for_popup = Arc::clone(self);
    let app_for_popup = app.clone();
    let spec_for_popup = provider_spec.clone();
    let key_for_popup = key.clone();
    let popup_profile_dir = profile_dir.to_path_buf();
    let popup_uuid = parsed_uuid;
    let popup_counter = Arc::new(AtomicU64::new(1));

    let alive_load = Arc::clone(&alive_flag);
    let load_gen_for_load = Arc::clone(&load_gen);
    let mgr_for_load = Arc::clone(self);
    let app_for_load = app.clone();
    let key_for_load = key;
    let handle_page_load = !cfg!(windows) || proxy_url.is_none();
    let allowed_link_hosts: Vec<_> = provider_spec.allowed_hosts.iter().map(String::as_str)
      .chain(crate::providers::EMBEDDED_WIDGET_HOSTS.iter().copied())
      .collect();
    let external_links_script = format!(
      r#"(() => {{
        const allowed = {};
        const shims = {};
        const matches = (host, domain) => host === domain || host.endsWith('.' + domain);
        function openExternal(event) {{
          if (!event.isTrusted || event.defaultPrevented) return;
          if (event.type === 'auxclick' && event.button !== 1) return;
          const anchor = event.composedPath().find(node => node instanceof HTMLAnchorElement && node.hasAttribute('href'));
          if (!anchor || anchor.hasAttribute('download')) return;
          let url;
          try {{
            url = new URL(anchor.href, location.href);
          }} catch (_) {{
            return;
          }}
          if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) return;
          const host = url.hostname.toLowerCase();
          if (matches(host, 'accounts.google.com')) return;
          const captcha = (host === 'google.com' || host === 'www.google.com') && url.pathname.startsWith('/recaptcha');
          if (url.protocol === 'https:' && !shims.includes(host) &&
              (captcha || allowed.some(domain => domain === '*' || matches(host, domain)))) return;
          event.preventDefault();
          event.stopImmediatePropagation();
          window.open(url.href, '_blank', 'noopener,noreferrer');
        }}
        window.addEventListener('click', openExternal, true);
        window.addEventListener('auxclick', openExternal, true);
      }})();"#,
      serde_json::json!(allowed_link_hosts),
      serde_json::json!(Self::LINK_SHIM_HOSTS),
    );

    let pending_downloads: Arc<std::sync::Mutex<HashMap<String, VecDeque<(u64, PathBuf)>>>> =
      Arc::new(std::sync::Mutex::new(HashMap::new()));
    let mgr_for_dl = Arc::clone(self);
    let app_for_dl = app.clone();
    let pending_for_dl = Arc::clone(&pending_downloads);
    let mgr_for_popup_dl = Arc::clone(self);
    let app_for_popup_dl = app.clone();
    let pending_for_popup_dl = Arc::clone(&pending_downloads);

    let proto_capture_active = self.protocol_capture.load(Ordering::SeqCst);
    #[allow(unused_mut)]
    let mut builder = tauri::webview::WebviewBuilder::new(
      webview_label,
      tauri::WebviewUrl::External("about:blank".parse().expect("valid blank url")),
    )
    .disable_drag_drop_handler()
    .zoom_hotkeys_enabled(true)
    .focused(false)
    .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled)
    .initialization_script(&format!(
      "window.__maamAutoApprove = {}; window.__maamProtoCapture = {};",
      if self.auto_approve.load(Ordering::SeqCst) {
        "true"
      } else {
        "false"
      },
      if proto_capture_active {
        "true"
      } else {
        "false"
      }
    ))
    .initialization_script(LOGIN_CAPTURE_INIT_JS.replace(
      "__MAAM_AUTO_APPROVE_WATCHER__",
      WEBVIEW_AUTO_APPROVE_WATCHER_JS,
    ))
    .initialization_script(BACKGROUND_RAF_INIT_JS)
    .initialization_script(crate::site_adapters::NET_HOOK_INIT_JS)
    .initialization_script(PROTOCOL_CAPTURE_INIT_JS)
    .initialization_script(external_links_script);

    if key_for_load.provider_id.is_hark() {
      builder = builder
        .initialization_script(
          r#"(() => {
          document.addEventListener('click', (e) => {
            const target = e.target;
            const btn = target && target.closest ? target.closest('[data-testid="google-sign-in"], button, a') : null;
            if (!btn) return;
            const host = (location.hostname || '').toLowerCase();
            if (host !== 'app.hark.com' && !host.endsWith('.hark.com')) return;
            const testid = (btn.getAttribute && btn.getAttribute('data-testid')) || '';
            const onLogin = (location.pathname || '').startsWith('/login');
            const label = (btn.innerText || btn.textContent || '');
            if (testid === 'google-sign-in' || (onLogin && /google/i.test(label))) {
              e.preventDefault();
              e.stopImmediatePropagation();
              location.assign('https://accounts.google.com/__maam_hark_external_oauth?provider=google');
            } else if (testid === 'apple-sign-in' || (onLogin && /apple/i.test(label))) {
              e.preventDefault();
              e.stopImmediatePropagation();
              location.assign('https://accounts.google.com/__maam_hark_external_oauth?provider=apple');
            }
          }, true);
        })();"#,
        );
    }

    let timezone_js = timezone.map(platform::build_timezone_override_init_js);
    #[cfg(not(windows))]
    if let Some(ref tz_script) = timezone_js {
      builder = builder.initialization_script(tz_script);
    }
    let popup_timezone_js = timezone_js;

    let mut builder = builder
    .on_navigation(move |url| {
      if !alive_nav.load(Ordering::SeqCst) {
        return false;
      }
      if key_for_nav.provider_id.is_cue() && matches!(url.scheme(), "cuedev" | "cue") {
        let mgr_cb = Arc::clone(&mgr_for_nav);
        let app_cb = app_for_nav.clone();
        let cb_url = url.to_string();
        tauri::async_runtime::spawn(async move {
          mgr_cb.handle_cue_desktop_callback(&app_cb, &cb_url).await;
        });
        return false;
      }
      let can_blank = allow_blank_nav.load(Ordering::SeqCst);
      match classify_top_level_url(&spec_for_nav, url, can_blank) {
        NavigationDecision::AllowBlank => true,
        NavigationDecision::AllowHttps => true,
        NavigationDecision::ExternalGoogleOAuth => {
          let mgr_ext = Arc::clone(&mgr_for_nav);
          let app_ext = app_for_nav.clone();
          let key_ext = key_for_nav.clone();
          let oauth_url = url.to_string();
          tauri::async_runtime::spawn(async move {
            mgr_ext
              .handle_external_google_oauth(&app_ext, key_ext, view_instance_id, oauth_url)
              .await;
          });
          false
        }
        NavigationDecision::Deny => {
          if Self::has_explicit_download_hint(url) {
            // 下载参数不绕过白名单：外站转系统浏览器，不在账号 profile 内打开
            let _ = open::that_detached(url.as_str());
            return false;
          }
          if Self::is_probable_download_url(url) {
            let _ = open::that_detached(url.as_str());
          } else if matches!(url.scheme(), "https" | "http") {
            // 白名单外导航不再静默：日志+提示（登录跳转被拦时用户能看到原因）
            let host = url.host_str().unwrap_or("").to_string();
            eprintln!("[login] navigation denied provider={} host={host}", key_for_nav.provider_id.as_str());
            let mgr_err = Arc::clone(&mgr_for_nav);
            let app_err = app_for_nav.clone();
            let pname = key_for_nav.provider_id.as_str().to_string();
            tauri::async_runtime::spawn(async move {
              mgr_err.notice_hark_callback_issue(&app_err, format!("{pname} 页面跳转到未允许的域名 {host} 已拦截；若是登录跳转请截图反馈，或改用 Cookie 导入")).await;
            });
          }
          false
        }
      }
    })
    .on_new_window(move |url, features| {
      if !alive_popup.load(Ordering::SeqCst)
        || active_vid_popup.load(Ordering::SeqCst) != view_instance_id
      {
        return tauri::webview::NewWindowResponse::Deny;
      }
      if key_for_popup.provider_id.is_cue() && matches!(url.scheme(), "cuedev" | "cue") {
        let mgr_cb = Arc::clone(&mgr_for_popup);
        let app_cb = app_for_popup.clone();
        let cb_url = url.to_string();
        tauri::async_runtime::spawn(async move {
          mgr_cb.handle_cue_desktop_callback(&app_cb, &cb_url).await;
        });
        return tauri::webview::NewWindowResponse::Deny;
      }
      if let Some(unwrapped) = Self::unwrap_link_shim_url(&url) {
        if matches!(
          classify_top_level_url(&spec_for_popup, &unwrapped, false),
          NavigationDecision::Deny
        ) && !Self::has_explicit_download_hint(&unwrapped)
        {
          let _ = open::that_detached(unwrapped.as_str());
          return tauri::webview::NewWindowResponse::Deny;
        }
      }
      let decision = classify_top_level_url(&spec_for_popup, &url, true);
      match decision {
        NavigationDecision::ExternalGoogleOAuth => {
          let mgr_ext = Arc::clone(&mgr_for_popup);
          let app_ext = app_for_popup.clone();
          let key_ext = key_for_popup.clone();
          let oauth_url = url.to_string();
          tauri::async_runtime::spawn(async move {
            mgr_ext
              .handle_external_google_oauth(&app_ext, key_ext, view_instance_id, oauth_url)
              .await;
          });
          return tauri::webview::NewWindowResponse::Deny;
        }
        NavigationDecision::Deny => {
          if !Self::has_explicit_download_hint(&url) {
            if matches!(url.scheme(), "https" | "http") {
              let _ = open::that_detached(url.as_str());
            }
            return tauri::webview::NewWindowResponse::Deny;
          }
        }
        NavigationDecision::AllowBlank | NavigationDecision::AllowHttps => {}
      }

      let popup_idx = popup_counter.fetch_add(1, Ordering::SeqCst);
      let popup_label = format!("auth-popup-{view_instance_id}-{popup_idx}");
      let popup_label_for_close = popup_label.clone();
      let popup_label_for_slot = popup_label.clone();
      let popup_label_for_dl = popup_label.clone();
      let popup_downloaded = Arc::new(AtomicBool::new(false));
      let popup_downloaded_dl = Arc::clone(&popup_downloaded);

      let alive_popup_nav = Arc::clone(&alive_popup);
      let active_vid_popup_nav = Arc::clone(&active_vid_popup);
      let app_popup_nav = app_for_popup.clone();
      let mgr_popup_nav = Arc::clone(&mgr_for_popup);
      let spec_popup_nav = spec_for_popup.clone();
      let key_popup_nav = key_for_popup.clone();

      let popup_title = Self::format_popup_title(&url);

      let popup_mgr_dl = Arc::clone(&mgr_for_popup_dl);
      let popup_app_dl = app_for_popup_dl.clone();
      let popup_pending_dl = Arc::clone(&pending_for_popup_dl);
      let popup_tz_js = popup_timezone_js.clone();

      let popup_builder = tauri::WebviewWindowBuilder::new(
        &app_for_popup,
        &popup_label,
        tauri::WebviewUrl::External("about:blank".parse().expect("valid blank url")),
      )
      .disable_drag_drop_handler();
      // 弹窗必须绑同一账号 profile，否则登录 cookie 落默认目录、账号看不到
      #[cfg(target_os = "macos")]
      let popup_builder = popup_builder.data_store_identifier(*popup_uuid.as_bytes());
      #[cfg(not(target_os = "macos"))]
      let popup_builder = popup_builder.data_directory(popup_profile_dir.clone());
      #[cfg(target_os = "macos")]
      let _ = &popup_profile_dir;
      let popup_builder = popup_builder
      .window_features(features)
      .initialization_script(LOGIN_CAPTURE_INIT_JS.replace(
        "__MAAM_AUTO_APPROVE_WATCHER__",
        WEBVIEW_AUTO_APPROVE_WATCHER_JS,
      ));
      let popup_builder = if let Some(ref tz_script) = popup_tz_js {
        popup_builder.initialization_script(tz_script)
      } else {
        popup_builder
      };
      let popup_builder = popup_builder
      .title(&popup_title)
      .on_download(move |_wv, event| {
        let is_requested = matches!(event, tauri::webview::DownloadEvent::Requested { .. });
        let is_finished = matches!(event, tauri::webview::DownloadEvent::Finished { .. });
        let ok = popup_mgr_dl.handle_desktop_download_event(&popup_app_dl, &popup_pending_dl, event);
        if is_requested {
          popup_downloaded_dl.store(true, Ordering::SeqCst);
          if let Some(pw) = popup_app_dl.get_webview_window(&popup_label_for_dl) {
            let _ = pw.hide();
          }
        } else if is_finished && popup_downloaded_dl.load(Ordering::SeqCst) {
          if let Some(pw) = popup_app_dl.get_webview_window(&popup_label_for_dl) {
            let _ = pw.close();
          }
        }
        ok
      })
      .on_navigation(move |nav_url| {
        if !alive_popup_nav.load(Ordering::SeqCst)
          || active_vid_popup_nav.load(Ordering::SeqCst) != view_instance_id
        {
          if let Some(pw) = app_popup_nav.get_webview_window(&popup_label_for_close) {
            let _ = pw.close();
          }
          return false;
        }
        if key_popup_nav.provider_id.is_cue() && matches!(nav_url.scheme(), "cuedev" | "cue") {
          if let Some(pw) = app_popup_nav.get_webview_window(&popup_label_for_close) {
            let _ = pw.close();
          }
          let mgr_cb = Arc::clone(&mgr_popup_nav);
          let app_cb = app_popup_nav.clone();
          let cb_url = nav_url.to_string();
          tauri::async_runtime::spawn(async move {
            mgr_cb.handle_cue_desktop_callback(&app_cb, &cb_url).await;
          });
          return false;
        }
        match classify_top_level_url(&spec_popup_nav, nav_url, true) {
          NavigationDecision::AllowBlank => true,
          NavigationDecision::AllowHttps => {
            if let Some(pw) = app_popup_nav.get_webview_window(&popup_label_for_close) {
              let _ = pw.set_title(&Self::format_popup_title(nav_url));
            }
            true
          }
          NavigationDecision::ExternalGoogleOAuth => {
            if let Some(pw) = app_popup_nav.get_webview_window(&popup_label_for_close) {
              let _ = pw.close();
            }
            let mgr_ext = Arc::clone(&mgr_popup_nav);
            let app_ext = app_popup_nav.clone();
            let key_ext = key_popup_nav.clone();
            let oauth_url = nav_url.to_string();
            tauri::async_runtime::spawn(async move {
              mgr_ext
                .handle_external_google_oauth(&app_ext, key_ext, view_instance_id, oauth_url)
                .await;
            });
            false
          }
          NavigationDecision::Deny => {
            let target = Self::unwrap_link_shim_url(nav_url).unwrap_or_else(|| nav_url.clone());
            if Self::is_probable_download_url(&target) {
              return true;
            }
            if matches!(target.scheme(), "https" | "http") {
              let _ = open::that_detached(target.as_str());
              if let Some(pw) = app_popup_nav.get_webview_window(&popup_label_for_close) {
                let _ = pw.close();
              }
            }
            false
          }
        }
      });

      match popup_builder.build() {
        Ok(popup_window) => {
          let mgr_slot = Arc::clone(&mgr_for_popup);
          let app_slot = app_for_popup.clone();
          let key_slot = key_for_popup.clone();
          tauri::async_runtime::spawn(async move {
            mgr_slot
              .register_desktop_popup(&app_slot, key_slot, view_instance_id, popup_label_for_slot)
              .await;
          });
          tauri::webview::NewWindowResponse::Create {
            window: popup_window,
          }
        }
        Err(err) => {
          eprintln!("[login] auth popup build failed: {err}");
          let mgr_err = Arc::clone(&mgr_for_popup);
          let app_err = app_for_popup.clone();
          tauri::async_runtime::spawn(async move {
            mgr_err.notice_hark_callback_issue(&app_err, format!("登录弹窗打开失败，请重试或改用 Cookie 导入：{err}")).await;
          });
          tauri::webview::NewWindowResponse::Deny
        }
      }
    })
    .on_download(move |_wv, event| {
      mgr_for_dl.handle_desktop_download_event(&app_for_dl, &pending_for_dl, event)
    })
    .on_page_load(move |_wv, payload| {
      if payload.url().as_str() == "about:blank" {
        return;
      }
      if !alive_load.load(Ordering::SeqCst) {
        return;
      }
      match payload.event() {
        tauri::webview::PageLoadEvent::Started => {
          load_gen_for_load.fetch_add(1, Ordering::SeqCst);
        }
        tauri::webview::PageLoadEvent::Finished => {
          if !handle_page_load {
            return;
          }
          let expected_gen = load_gen_for_load.fetch_add(1, Ordering::SeqCst) + 1;
          let loaded_url = payload.url().clone();
          let mgr_commit = Arc::clone(&mgr_for_load);
          let app_commit = app_for_load.clone();
          let key_commit = key_for_load.clone();
          tauri::async_runtime::spawn(async move {
            mgr_commit
              .wait_paint_and_finalize_desktop(
                &app_commit,
                key_commit,
                view_instance_id,
                loaded_url,
                expected_gen,
                false,
              )
              .await;
          });
        }
      }
    });

    #[cfg(target_os = "macos")]
    {
      let _ = profile_dir;
      builder = builder
        .data_store_identifier(*parsed_uuid.as_bytes())
        .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15");
    }

    #[cfg(not(target_os = "macos"))]
    {
      let _ = parsed_uuid;
      builder = builder.data_directory(profile_dir.to_path_buf());
    }

    builder
  }

  #[cfg(desktop)]
  pub(super) fn initial_hidden_child_rect(
    main_win: &tauri::Window,
  ) -> (tauri::LogicalPosition<f64>, tauri::LogicalSize<f64>) {
    let (win_w, win_h) = match (main_win.inner_size(), main_win.scale_factor()) {
      (Ok(phys), Ok(scale)) if scale > 0.0 => {
        ((phys.width as f64) / scale, (phys.height as f64) / scale)
      }
      _ => (1280.0, 800.0),
    };
    let left_w = win_w.min(LEFT_PANE_WIDTH);
    let right_w = (win_w - left_w).max(600.0);
    let right_h = (win_h - DESKTOP_WEBVIEW_TOP_OFFSET).max(360.0);
    (
      tauri::LogicalPosition::new(win_w.max(2000.0) + 1000.0, DESKTOP_WEBVIEW_TOP_OFFSET),
      tauri::LogicalSize::new(right_w, right_h),
    )
  }

  #[cfg(desktop)]
  pub(super) fn discard_desktop_view_locked(
    &self,
    app: &AppHandle,
    locked: &mut InnerState,
    key: &AccountKey,
    view_instance_id: u64,
    notice: String,
  ) -> bool {
    if !Self::is_view_instance_valid(locked, key, view_instance_id) {
      return false;
    }
    if let Some(entry) = locked.warm_pool.remove(key) {
      let _ = entry.readiness.send_replace(Err(notice.clone()));
      Self::close_warm_entry(app, entry);
    }
    if locked.active_slot.as_ref().is_some_and(|slot| slot.view_instance_id == view_instance_id) {
      locked.active_slot = None;
      self.active_view_id.store(0, Ordering::SeqCst);
      locked.notice = Some(notice);
      Self::apply_desktop_layout_locked(app, locked);
    }
    true
  }

  #[cfg(desktop)]
  #[allow(clippy::too_many_arguments)]
  pub(super) async fn attach_desktop_account_webview(
    self: &Arc<Self>,
    app: &AppHandle,
    key: &AccountKey,
    parsed_uuid: Uuid,
    profile_dir: &std::path::Path,
    webview_label: &str,
    view_instance_id: u64,
    alive_flag: &Arc<AtomicBool>,
    load_gen: &Arc<AtomicU64>,
  ) -> Result<(), String> {
    let main_win = app.get_window("main").ok_or_else(|| "主窗口不存在".to_string())?;
    let (init_pos, init_size) = Self::initial_hidden_child_rect(&main_win);
    let (proxy_url, timezone, provider_spec) = {
        let locked = self.inner.lock().await;
        if !Self::is_view_instance_valid(&locked, key, view_instance_id) {
          return Ok(());
        }
        let spec = resolve_provider(&key.provider_id)
          .ok_or_else(|| "未找到对应的服务配置".to_string())?;
        let account = locked
          .store
          .accounts
          .iter()
          .find(|account| account.provider_id == key.provider_id && account.uuid == key.uuid)
          .ok_or_else(|| "账号不存在，已阻止加载".to_string())?;
        (
          Self::resolve_account_effective_proxy(&locked.store, account)?,
          account.timezone.clone(),
          spec,
        )
    };
    let build = || self.build_desktop_account_webview(
        app,
        key.clone(),
        provider_spec.clone(),
        parsed_uuid,
        profile_dir,
        proxy_url.as_ref(),
        timezone.as_deref(),
        webview_label,
        view_instance_id,
        Arc::new(AtomicBool::new(true)),
        Arc::clone(alive_flag),
        Arc::clone(load_gen),
    );
    #[cfg(windows)]
    let webview = platform::create_windows_account_webview(
      &main_win, profile_dir, init_pos, init_size, || {
        if !alive_flag.load(Ordering::SeqCst) {
          return Err("该账号页面已关闭".to_string());
        }
        platform::with_windows_account_proxy(build(), proxy_url.as_ref(), &app.config().identifier)
      },
    ).await?;
    #[cfg(not(windows))]
    let webview = main_win.add_child(build(), init_pos, init_size)
      .map_err(|error| format!("创建独立账号视图失败: {error}"))?;

    let _ = webview.set_zoom(self.ui_zoom_factor());
    let (keep_behind, keep_offscreen_win) = {
      let locked = self.inner.lock().await;
      let in_flight = locked.in_flight_group_members.contains_key(key);
      (
        cfg!(target_os = "macos")
          && locked.active_slot.as_ref().is_none_or(|s| !s.committed)
          && in_flight,
        cfg!(windows) && in_flight,
      )
    };
    if keep_behind {
      #[cfg(target_os = "macos")]
      if let Some(mgr_wv) = app.get_webview("manager") {
        platform::raise_macos_webview_to_front(&mgr_wv);
      }
    } else if !keep_offscreen_win {
      let _ = webview.hide();
    }
    self.navigate_desktop_account(app, &webview, key, view_instance_id, load_gen).await
  }

  #[cfg(desktop)]
  pub(super) async fn navigate_desktop_account(
    self: &Arc<Self>,
    app: &AppHandle,
    webview: &tauri::Webview,
    key: &AccountKey,
    view_instance_id: u64,
    load_gen: &Arc<AtomicU64>,
  ) -> Result<(), String> {
    let _ = load_gen;
    let (proxy_url, timezone, uuid, profile_dir, entry_url_str) = {
      let mut locked = self.inner.lock().await;
      if !Self::is_view_instance_valid(&locked, key, view_instance_id) {
        drop(locked);
        let _ = webview.close();
        return Ok(());
      }
      let spec = resolve_provider(&key.provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
      let pending_url = locked.pending_open_urls.remove(key);
      let account = locked
        .store
        .accounts
        .iter()
        .find(|account| account.provider_id == key.provider_id && account.uuid == key.uuid)
        .ok_or_else(|| "账号不存在，已阻止加载".to_string())?;
      let proxy_url = Self::resolve_account_effective_proxy(&locked.store, account)?;
      let timezone = account.timezone.clone();
      let uuid = Uuid::parse_str(&key.uuid).map_err(|err| format!("非法 UUID: {err}"))?;
      let profile_dir = locked.app_data_dir.join("profiles").join(&key.uuid);
      (proxy_url, timezone, uuid, profile_dir, pending_url.unwrap_or(spec.info.entry_url))
    };
    let uses_proxy = proxy_url.is_some();

    platform::verify_desktop_profile_binding(webview, uuid, &profile_dir).await?;
    #[cfg(windows)]
    platform::configure_windows_timezone(webview, timezone.as_deref()).await?;
    #[cfg(not(windows))]
    let _ = timezone;
    #[cfg(target_os = "macos")]
    platform::configure_desktop_proxy(webview, proxy_url).await?;
    #[cfg(target_os = "macos")]
    if uses_proxy {
      let mgr = Arc::clone(self);
      let app = app.clone();
      let key = key.clone();
      platform::on_macos_navigation_failed(webview, move || {
        let mgr = Arc::clone(&mgr);
        let app = app.clone();
        let key = key.clone();
        tauri::async_runtime::spawn(async move {
          mgr
            .fail_initial_proxy_load(
              &app,
              key,
              view_instance_id,
              "页面加载失败，请检查该账号的代理地址和连接",
            )
            .await;
        });
      })
      .await?;
    }
    #[cfg(windows)]
    if uses_proxy {
      let mgr = Arc::clone(self);
      let app = app.clone();
      let key = key.clone();
      let load_gen_win = Arc::clone(load_gen);
      platform::on_windows_navigation_completed(webview, move |result| {
        let mgr = Arc::clone(&mgr);
        let app = app.clone();
        let key = key.clone();
        let load_gen_cb = Arc::clone(&load_gen_win);
        tauri::async_runtime::spawn(async move {
          match result {
            Ok(url) => {
              let expected_gen = load_gen_cb.fetch_add(1, Ordering::SeqCst) + 1;
              mgr
                .wait_paint_and_finalize_desktop(
                  &app,
                  key,
                  view_instance_id,
                  url,
                  expected_gen,
                  false,
                )
                .await;
            }
            Err(()) => {
              mgr.fail_initial_proxy_load(
                &app,
                key,
                view_instance_id,
                "页面加载失败，请检查该账号的代理地址和连接",
              )
              .await;
            }
          }
        });
      })
      .await?;
    }

    let entry_url = entry_url_str
      .parse()
      .map_err(|err| format!("服务入口地址错误: {err}"))?;
    {
      let locked = self.inner.lock().await;
      if !Self::is_view_instance_valid(&locked, key, view_instance_id) {
        drop(locked);
        let _ = webview.close();
        return Ok(());
      }
    }
    webview.navigate(entry_url).map_err(|err| format!("导航到服务入口失败: {err}"))?;

    if uses_proxy {
      let mgr = Arc::clone(self);
      let app = app.clone();
      let key = key.clone();
      tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        mgr.fail_initial_proxy_load(
          &app,
          key,
          view_instance_id,
          "页面加载超时，请检查该账号的代理地址和连接",
        )
        .await;
      });
    }
    Ok(())
  }

  #[cfg(desktop)]
  pub(super) async fn fail_initial_proxy_load(
    &self,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    notice: &str,
  ) {
    let mut locked = self.inner.lock().await;
    if locked
      .warm_pool
      .get(&key)
      .is_some_and(|entry| entry.paint_ready || entry.navigation_reached)
    {
      return;
    }
    if self.discard_desktop_view_locked(app, &mut locked, &key, view_instance_id, notice.to_owned()) {
      locked.prewarm_failed.insert(key);
      self.emit_snapshot(app, &Self::snapshot_from_locked(&locked));
    }
  }

  #[cfg(desktop)]
  pub(super) async fn open_desktop_session(
    self: &Arc<Self>,
    app: &AppHandle,
    account: AccountRecord,
    app_data_dir: PathBuf,
    expected_seq: u64,
    view_instance_id: u64,
    is_cold_start: bool,
  ) -> Result<ManagerSnapshot, String> {
    let parsed_uuid = Uuid::parse_str(&account.uuid).map_err(|e| format!("非法 UUID: {e}"))?;
    let profile_dir = app_data_dir.join("profiles").join(&account.uuid);

    #[cfg(windows)]
    if is_cold_start && !profile_dir.exists() {
      let mut locked = self.inner.lock().await;
      locked.notice = Some("上次已提交账号的 Windows WebView2 资料目录缺失，已停留在管理页".to_string());
      return Ok(Self::snapshot_from_locked(&locked));
    }
    #[cfg(not(windows))]
    let _ = is_cold_start;

    #[cfg(windows)]
    std::fs::create_dir_all(&profile_dir).map_err(|e| format!("创建资料目录失败: {e}"))?;

    let webview_label = format!("account-{view_instance_id}");
    let alive_flag = Arc::new(AtomicBool::new(true));
    let load_gen = Arc::new(AtomicU64::new(0));
    let key = AccountKey {
      provider_id: account.provider_id,
      uuid: account.uuid.clone(),
    };

    let loading_snap = {
      let mut locked = self.inner.lock().await;
      if self.current_seq.load(Ordering::SeqCst) != expected_seq {
        return Ok(Self::snapshot_from_locked(&locked));
      }
      if let Some(entry) = locked.warm_pool.remove(&key) {
        Self::close_warm_entry(app, entry);
      }
      locked.active_slot = Some(ActiveSessionSlot {
        account_key: key.clone(),
        view_instance_id,
        switch_seq: expected_seq,
        committed: false,
      });
      self.active_view_id.store(view_instance_id, Ordering::SeqCst);
      locked.warm_pool.insert(
        key.clone(),
        WarmDesktopEntry {
          account_key: key.clone(),
          view_instance_id,
          webview_label: webview_label.clone(),
          popup_label: None,
          paint_ready: false,
          readiness: tokio::sync::watch::channel(Ok(false)).0,
          staged_painted: false,
          navigation_reached: false,
          load_gen: Arc::clone(&load_gen),
          last_url: None,
          captured_identity_hint: None,
          watcher_running: false,
          probe_notify: Arc::new(tokio::sync::Notify::new()),
          last_used_ms: now_ms(),
          alive_flag: Arc::clone(&alive_flag),
        },
      );
      let max_warm = Self::effective_max_warm_views(&locked.store.settings);
      Self::evict_warm_pool_if_needed(app, &mut locked, Some(&key), max_warm);
      Self::apply_desktop_layout_locked(app, &locked);
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &loading_snap);

    let mgr_open = Arc::clone(self);
    let app_open = app.clone();
    let key_open = key.clone();
    let profile_dir_open = profile_dir.clone();
    let webview_label_open = webview_label.clone();
    let alive_flag_open = Arc::clone(&alive_flag);
    let load_gen_open = Arc::clone(&load_gen);
    tauri::async_runtime::spawn(async move {
      let result = mgr_open
        .attach_desktop_account_webview(
          &app_open,
          &key_open,
          parsed_uuid,
          &profile_dir_open,
          &webview_label_open,
          view_instance_id,
          &alive_flag_open,
          &load_gen_open,
        )
        .await;
      if let Err(err) = result {
        let snap_opt = {
          let mut locked = mgr_open.inner.lock().await;
          if mgr_open.discard_desktop_view_locked(
            &app_open,
            &mut locked,
            &key_open,
            view_instance_id,
            err,
          ) {
            Some(Self::snapshot_from_locked(&locked))
          } else {
            None
          }
        };
        if let Some(snap) = snap_opt {
          mgr_open.emit_snapshot(&app_open, &snap);
        }
        return;
      }

      let locked = mgr_open.inner.lock().await;
      if locked
        .active_slot
        .as_ref()
        .is_some_and(|slot| {
          slot.account_key == key_open
            && slot.view_instance_id == view_instance_id
            && !slot.committed
        })
      {
        Self::apply_desktop_layout_locked(&app_open, &locked);
      }
    });

    Ok(loading_snap)
  }

  #[cfg(desktop)]
  pub(super) async fn eval_paint_ready(webview: &tauri::Webview) -> bool {
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    let tx_cell = Arc::new(std::sync::Mutex::new(Some(tx)));
    let tx_inner = Arc::clone(&tx_cell);
    if webview
      .eval_with_callback(DOM_PAINT_READY_JS, move |raw| {
        if let Some(sender) = tx_inner.lock().unwrap().take() {
          let _ = sender.send(raw);
        }
      })
      .is_err()
    {
      return false;
    }

    match tokio::time::timeout(std::time::Duration::from_millis(600), rx).await {
      Ok(Ok(raw)) => raw.trim() == "true",
      _ => false,
    }
  }

  #[cfg(desktop)]
  pub(super) async fn wait_paint_and_finalize_desktop(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    loaded_url: Url,
    expected_load_gen: u64,
    reset_paint_state: bool,
  ) {
    let wait_params = {
      let mut locked = self.inner.lock().await;
      let Some(spec) = resolve_provider(&key.provider_id) else {
        return;
      };
      if classify_top_level_url(&spec, &loaded_url, false) != NavigationDecision::AllowHttps {
        return;
      }
      locked.warm_pool.get_mut(&key).and_then(|e| {
        if e.view_instance_id == view_instance_id
          && e.load_gen.load(Ordering::SeqCst) == expected_load_gen
        {
          e.navigation_reached = true;
          Some((
            e.webview_label.clone(),
            e.paint_ready,
            Arc::clone(&e.alive_flag),
            Arc::clone(&e.load_gen),
          ))
        } else {
          None
        }
      })
    };

    let Some((wv_label, already_ready, alive_flag, load_gen)) = wait_params else {
      return;
    };

    if let Some(wv) = app.get_webview(&wv_label) {
      let _ = wv.set_zoom(self.ui_zoom_factor());
    }

    if !already_ready || reset_paint_state {
      if reset_paint_state {
        if let Some(wv) = app.get_webview(&wv_label) {
          let _ = wv.eval("window.__maamReadySince = 0; window.__maamReadyFrames = 0;");
        }
      }
      let mut fg_wait_started: Option<std::time::Instant> = None;
      for tick in 0..100 {
        if !alive_flag.load(Ordering::SeqCst)
          || load_gen.load(Ordering::SeqCst) != expected_load_gen
        {
          return;
        }
        let is_fg_now = {
          let locked = self.inner.lock().await;
          locked.active_slot.as_ref().is_some_and(|s| {
            s.account_key == key && s.view_instance_id == view_instance_id && !s.committed
          })
        };
        if is_fg_now {
          let started = fg_wait_started.get_or_insert_with(std::time::Instant::now);
          if started.elapsed() >= std::time::Duration::from_millis(2500) {
            break;
          }
        } else {
          fg_wait_started = None;
        }
        let Some(wv) = app.get_webview(&wv_label) else {
          return;
        };
        let sleep_ms = if is_fg_now {
          if tick < 20 { 50 } else { 100 }
        } else if tick < 20 {
          80
        } else {
          150
        };
        #[cfg(target_os = "macos")]
        if platform::is_macos_webview_loading(&wv).await {
          tokio::time::sleep(std::time::Duration::from_millis(sleep_ms)).await;
          continue;
        }
        if Self::eval_paint_ready(&wv).await {
          tokio::time::sleep(std::time::Duration::from_millis(60)).await;
          if !alive_flag.load(Ordering::SeqCst)
            || load_gen.load(Ordering::SeqCst) != expected_load_gen
          {
            return;
          }
          #[cfg(target_os = "macos")]
          if platform::is_macos_webview_loading(&wv).await {
            continue;
          }
          break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(sleep_ms)).await;
      }
      if let Some(wv) = app.get_webview(&wv_label) {
        let _ = wv.set_zoom(self.ui_zoom_factor());
      }
    }

    let check_params = {
      let locked = self.inner.lock().await;
      locked.warm_pool.get(&key).and_then(|e| {
        if e.view_instance_id == view_instance_id {
          Some((
            e.webview_label.clone(),
            locked.app_data_dir.join("profiles").join(&key.uuid),
          ))
        } else {
          None
        }
      })
    };

    let Some((wv_label, expected_dir)) = check_params else {
      return;
    };
    let Ok(parsed_uuid) = Uuid::parse_str(&key.uuid) else {
      return;
    };
    let Some(wv) = app.get_webview(&wv_label) else {
      return;
    };

    if let Err(err) =
      platform::verify_desktop_profile_binding(&wv, parsed_uuid, &expected_dir).await
    {
      let snap = {
        let mut locked = self.inner.lock().await;
        if !self.discard_desktop_view_locked(app, &mut locked, &key, view_instance_id, err) {
          return;
        }
        Self::snapshot_from_locked(&locked)
      };
      self.emit_snapshot(app, &snap);
      return;
    }

    let (snap_opt, start_watcher, probe_notify_opt) = {
      let mut locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() || locked.store.pending_cleanup.contains(&key) {
        if let Some(entry) = locked.warm_pool.remove(&key) {
          Self::close_warm_entry(app, entry);
        }
        return;
      }
      let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .cloned()
      else {
        if let Some(entry) = locked.warm_pool.remove(&key) {
          Self::close_warm_entry(app, entry);
        }
        return;
      };

      let is_foreground_waiting = locked
        .active_slot
        .as_ref()
        .map(|s| s.account_key == key && s.view_instance_id == view_instance_id && !s.committed)
        .unwrap_or(false);

      let mut need_watcher = false;
      let probe_notify;
      if let Some(entry) = locked.warm_pool.get_mut(&key) {
        if entry.view_instance_id != view_instance_id
          || entry.load_gen.load(Ordering::SeqCst) != expected_load_gen
        {
          return;
        }
        entry.paint_ready = true;
        let _ = entry.readiness.send_replace(Ok(true));
        if is_foreground_waiting {
          entry.staged_painted = true;
        }
        entry.last_url = Some(loaded_url);
        if !entry.watcher_running {
          entry.watcher_running = true;
          need_watcher = true;
        }
        probe_notify = Arc::clone(&entry.probe_notify);
      } else {
        return;
      }

      if is_foreground_waiting {
        let prev_last = locked.store.last_committed.clone();
        locked.store.last_committed = Some(key.clone());
        if let Err(err) = locked.persist_metadata() {
          locked.store.last_committed = prev_last;
          locked.active_slot = None;
          self.active_view_id.store(0, Ordering::SeqCst);
          locked.notice = Some(format!("提交账号记录写盘失败，已回退管理页: {err}"));
          Self::apply_desktop_layout_locked(app, &locked);
          (Some(Self::snapshot_from_locked(&locked)), false, None)
        } else {
          if let Some(slot) = &mut locked.active_slot {
            slot.committed = true;
          }
          if let Some(entry) = locked.warm_pool.get_mut(&key) {
            entry.last_used_ms = now_ms();
          }
          locked
            .last_active_per_provider
            .insert(key.provider_id.clone(), key.clone());
          let short_name = resolve_provider(&key.provider_id)
            .map(|s| s.info.short_name)
            .unwrap_or_else(|| key.provider_id.as_str().to_string());
          let title = format!("{short_name} · {}", acc.alias);
          if let Some(main_win) = app.get_window("main") {
            let _ = main_win.set_title(&title);
          }
          Self::apply_desktop_layout_locked(app, &locked);
          (Some(Self::snapshot_from_locked(&locked)), need_watcher, Some(probe_notify))
        }
      } else {
        (Some(Self::snapshot_from_locked(&locked)), need_watcher, Some(probe_notify))
      }
    };

    if let Some(probe_notify) = probe_notify_opt {
      if start_watcher {
        self.spawn_desktop_identity_watcher(app.clone(), key, view_instance_id, probe_notify);
      } else {
        probe_notify.notify_one();
      }
    }

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }

    let mgr_next = Arc::clone(self);
    let app_next = app.clone();
    tauri::async_runtime::spawn(async move {
      tokio::time::sleep(std::time::Duration::from_millis(350)).await;
      mgr_next.prewarm_next_cold_account(&app_next).await;
    });
  }

  #[cfg(desktop)]
  pub(super) async fn prewarm_desktop_account(
    self: &Arc<Self>,
    app: &AppHandle,
    account: AccountRecord,
  ) -> Result<(), String> {
    self
      .prewarm_desktop_account_with_limit(app, account, false)
      .await
      .map(|_| ())
  }

  #[cfg(desktop)]
  pub(super) async fn prewarm_desktop_account_with_limit(
    self: &Arc<Self>,
    app: &AppHandle,
    account: AccountRecord,
    allow_evict_for_group: bool,
  ) -> Result<Option<(u64, tokio::sync::watch::Receiver<Result<bool, String>>)>, String> {
    let key = AccountKey {
      provider_id: account.provider_id,
      uuid: account.uuid.clone(),
    };
    let app_data_dir = {
      let mut locked = self.inner.lock().await;
      if let Some(entry) = locked.warm_pool.get(&key) {
        return Ok(Some((entry.view_instance_id, entry.readiness.subscribe())));
      }
      if locked.store.pending_cleanup.contains(&key) {
        return Err("账号资料正在清理".to_string());
      }
      if !allow_evict_for_group
        && locked.store.settings.isolate_same_proxy_keep_alive
        && Self::has_warm_proxy_conflict(&locked, &key)
      {
        return Ok(None);
      }
      let max_warm = Self::effective_max_warm_views(&locked.store.settings);
      if allow_evict_for_group && locked.warm_pool.len() >= max_warm {
        Self::evict_warm_pool_if_needed(
          app,
          &mut locked,
          Some(&key),
          max_warm.saturating_sub(1),
        );
      }
      if locked.warm_pool.len() >= max_warm {
        return if allow_evict_for_group {
          Err("后台常驻窗口数已达上限，请减少当前群聊或活跃会话后重试".to_string())
        } else {
          Ok(None)
        };
      }
      locked.app_data_dir.clone()
    };

    let parsed_uuid = Uuid::parse_str(&account.uuid).map_err(|e| format!("非法 UUID: {e}"))?;
    let profile_dir = app_data_dir.join("profiles").join(&account.uuid);

    #[cfg(windows)]
    std::fs::create_dir_all(&profile_dir).map_err(|e| format!("创建资料目录失败: {e}"))?;

    let view_instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
    let webview_label = format!("account-{view_instance_id}");
    let alive_flag = Arc::new(AtomicBool::new(true));
    let load_gen = Arc::new(AtomicU64::new(0));

    let readiness = {
      let mut locked = self.inner.lock().await;
      if let Some(entry) = locked.warm_pool.get(&key) {
        return Ok(Some((entry.view_instance_id, entry.readiness.subscribe())));
      }
      let max_warm = Self::effective_max_warm_views(&locked.store.settings);
      if locked.store.pending_cleanup.contains(&key)
        || locked.warm_pool.len() >= max_warm
        || (!allow_evict_for_group
          && locked.store.settings.isolate_same_proxy_keep_alive
          && Self::has_warm_proxy_conflict(&locked, &key))
        || !locked.store.accounts.iter().any(|record| {
          record.provider_id == key.provider_id && record.uuid == key.uuid
        })
      {
        return Ok(None);
      }
      let (ready_tx, ready_rx) = tokio::sync::watch::channel(Ok(false));
      locked.warm_pool.insert(
        key.clone(),
        WarmDesktopEntry {
          account_key: key.clone(),
          view_instance_id,
          webview_label: webview_label.clone(),
          popup_label: None,
          paint_ready: false,
          readiness: ready_tx,
          staged_painted: false,
          navigation_reached: false,
          load_gen: Arc::clone(&load_gen),
          last_url: None,
          captured_identity_hint: None,
          watcher_running: false,
          probe_notify: Arc::new(tokio::sync::Notify::new()),
          last_used_ms: 0,
          alive_flag: Arc::clone(&alive_flag),
        },
      );
      ready_rx
    };

    let result = self
      .attach_desktop_account_webview(
        app, &key, parsed_uuid, &profile_dir, &webview_label, view_instance_id, &alive_flag, &load_gen,
      )
      .await;
    if let Err(err) = result {
      let mut locked = self.inner.lock().await;
      if self.discard_desktop_view_locked(app, &mut locked, &key, view_instance_id, err.clone()) {
        return Err(err);
      }
    }

    {
      let locked = self.inner.lock().await;
      if locked.in_flight_group_members.contains_key(&key) {
        Self::apply_desktop_layout_locked(app, &locked);
      }
    }

    Ok(Some((view_instance_id, readiness)))
  }

  pub async fn prewarm_account(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<(), String> {
    #[cfg(not(desktop))]
    {
      let _ = (app, raw_provider, raw_uuid);
      Ok(())
    }
    #[cfg(desktop)]
    {
      let Some(provider_id) = ProviderId::parse(raw_provider) else {
        return Ok(());
      };
      let Some(uuid) = normalize_uuid(raw_uuid) else {
        return Ok(());
      };
      if provider_id.is_external() || provider_id.is_cue() || provider_id.is_xiaodou() || provider_id.is_dot() {
        return Ok(());
      }
      if !resolve_provider(&provider_id).is_some_and(|s| s.info.enabled) {
        return Ok(());
      }
      let key = AccountKey { provider_id, uuid };
      let acc_opt = {
        let mut locked = self.inner.lock().await;
        if locked.warm_pool.contains_key(&key)
          || locked.store.pending_cleanup.contains(&key)
          || (locked.store.settings.isolate_same_proxy_keep_alive
            && Self::has_warm_proxy_conflict(&locked, &key))
        {
          return Ok(());
        }
        let Some(acc) = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid && !Self::uses_native_direct_stage(a))
          .cloned()
        else {
          return Ok(());
        };
        let max_warm = Self::effective_max_warm_views(&locked.store.settings);
        if locked.warm_pool.len() >= max_warm {
          Self::evict_warm_pool_if_needed(
            app,
            &mut locked,
            Some(&key),
            max_warm.saturating_sub(1),
          );
        }
        if locked.warm_pool.len() >= max_warm {
          return Ok(());
        }
        Some(acc)
      };
      if let Some(acc) = acc_opt {
        let mgr = Arc::clone(self);
        let app_h = app.clone();
        tauri::async_runtime::spawn(async move {
          let _ = mgr.prewarm_desktop_account_with_limit(&app_h, acc, false).await;
        });
      }
      Ok(())
    }
  }

  #[cfg(desktop)]
  pub fn prewarm_next_cold_account(
    self: &Arc<Self>,
    app: &AppHandle,
  ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    let mgr = Arc::clone(self);
    let app_handle = app.clone();
    Box::pin(async move {
      let next_cold = {
        let locked = mgr.inner.lock().await;
        let in_flight = locked.warm_pool.values().filter(|e| !e.paint_ready).count();
        let max_warm = Self::effective_max_warm_views(&locked.store.settings);
        if locked.active_group_id.is_some()
          || locked.warm_pool.len() >= max_warm
          || in_flight >= MAX_CONCURRENT_PREWARMS
        {
          None
        } else {
          let isolate_same_proxy = locked.store.settings.isolate_same_proxy_keep_alive;
          let occupied_proxy_groups: HashSet<(ProviderId, String)> = if isolate_same_proxy {
            let mut set: HashSet<(ProviderId, String)> = locked
              .warm_pool
              .keys()
              .map(|k| Self::proxy_group_for_key(&locked, k))
              .collect();
            if let Some(slot) = &locked.active_slot {
              set.insert(Self::proxy_group_for_key(&locked, &slot.account_key));
            }
            set
          } else {
            HashSet::new()
          };
          let is_eligible_cold = |a: &&AccountRecord| {
            if a.provider_id.is_cue() || a.provider_id.is_xiaodou() || a.provider_id.is_dot() || a.lightweight_chat {
              return false;
            }
            if !resolve_provider(&a.provider_id).is_some_and(|s| s.info.enabled) {
              return false;
            }
            let k = AccountKey {
              provider_id: a.provider_id.clone(),
              uuid: a.uuid.clone(),
            };
            !locked.warm_pool.contains_key(&k)
              && !locked.store.pending_cleanup.contains(&k)
              && !locked.prewarm_failed.contains(&k)
              && (!isolate_same_proxy
                || !occupied_proxy_groups.contains(&Self::normalized_proxy_group(&locked.store, a)))
          };
          locked
            .store
            .accounts
            .iter()
            .filter(is_eligible_cold)
            .find(|a| a.auth_state == AuthState::Authenticated && a.provider_id == locked.selected_provider_id)
            .or_else(|| {
              locked
                .store
                .accounts
                .iter()
                .filter(is_eligible_cold)
                .find(|a| a.auth_state == AuthState::Authenticated)
            })
            .or_else(|| {
              locked
                .store
                .accounts
                .iter()
                .filter(is_eligible_cold)
                .find(|a| a.provider_id == locked.selected_provider_id)
            })
            .or_else(|| locked.store.accounts.iter().find(is_eligible_cold))
            .cloned()
        }
      };

      if let Some(account) = next_cold {
        let failed_key = AccountKey {
          provider_id: account.provider_id.clone(),
          uuid: account.uuid.clone(),
        };
        if mgr.prewarm_desktop_account(&app_handle, account).await.is_err() {
          {
            let mut locked = mgr.inner.lock().await;
            locked.prewarm_failed.insert(failed_key);
          }
          tokio::time::sleep(std::time::Duration::from_millis(400)).await;
          mgr.prewarm_next_cold_account(&app_handle).await;
        }
      }
    })
  }

  #[cfg(not(desktop))]
  pub fn prewarm_next_cold_account(
    self: &Arc<Self>,
    _app: &AppHandle,
  ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    Box::pin(async move {})
  }

  #[cfg(desktop)]
  pub(super) async fn register_desktop_popup(
    &self,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    popup_label: String,
  ) {
    let mut locked = self.inner.lock().await;
    if self.active_view_id.load(Ordering::SeqCst) != view_instance_id {
      if let Some(pw) = app.get_webview_window(&popup_label) {
        let _ = pw.close();
      }
      return;
    }
    let Some(entry) = locked.warm_pool.get_mut(&key) else {
      if let Some(pw) = app.get_webview_window(&popup_label) {
        let _ = pw.close();
      }
      return;
    };
    if entry.view_instance_id != view_instance_id {
      if let Some(pw) = app.get_webview_window(&popup_label) {
        let _ = pw.close();
      }
      return;
    }
    if let Some(prev_popup) = entry.popup_label.replace(popup_label) {
      if let Some(pw) = app.get_webview_window(&prev_popup) {
        let _ = pw.close();
      }
    }
  }

  #[cfg(mobile)]
  pub(super) fn build_mobile_session_init_script(timezone: Option<&str>, auto_approve: bool) -> Option<String> {
    let flag = if auto_approve { "true" } else { "false" };
    let approve_js = format!(
      "(() => {{\n  if (window !== window.top) return;\n  window.__maamAutoApprove = {flag};\n{WEBVIEW_AUTO_APPROVE_WATCHER_JS}\n  if (window.__maamAutoApprove === true && typeof window.__maamScanAutoApprove === 'function') {{\n    window.__maamScanAutoApprove();\n  }}\n}})();"
    );
    match timezone.map(platform::build_timezone_override_init_js) {
      Some(tz_js) if !tz_js.trim().is_empty() => Some(format!("{tz_js}\n{approve_js}")),
      _ => Some(approve_js),
    }
  }

  #[cfg(mobile)]
  pub(super) async fn open_mobile_session(
    self: &Arc<Self>,
    app: &AppHandle,
    account: AccountRecord,
    expected_seq: u64,
    view_instance_id: u64,
    is_cold_start: bool,
  ) -> Result<ManagerSnapshot, String> {
    let caps = match crate::platform::mobile::check_capabilities(app).await {
      Ok(c) => c,
      Err(err) => {
        let mut locked = self.inner.lock().await;
        locked.notice = Some(format!("检测移动端 WebView 独立容器能力失败: {err}"));
        return Ok(Self::snapshot_from_locked(&locked));
      }
    };

    if !caps.multi_profile_supported {
      let mut locked = self.inner.lock().await;
      #[cfg(target_os = "ios")]
      let msg = "当前系统 WKWebView 不支持独立会话隔离（需 iOS 16+）";
      #[cfg(not(target_os = "ios"))]
      let msg = "当前设备系统 WebView 不支持 MULTI_PROFILE 多资料隔离，请先更新 Android System WebView 后重试";
      locked.notice = Some(msg.to_string());
      return Ok(Self::snapshot_from_locked(&locked));
    }

    if is_cold_start && !caps.profile_names.iter().any(|n| n == &account.uuid) {
      let mut locked = self.inner.lock().await;
      locked.notice = Some("上次已提交账号的系统 Profile 已丢失，已停留在管理页".to_string());
      return Ok(Self::snapshot_from_locked(&locked));
    }

    let key = AccountKey {
      provider_id: account.provider_id.clone(),
      uuid: account.uuid.clone(),
    };

    let (spec, target_entry_url, resolved_mobile_proxy, desktop_bridge_script) = {
      let mut locked = self.inner.lock().await;
      if self.current_seq.load(Ordering::SeqCst) != expected_seq {
        return Ok(Self::snapshot_from_locked(&locked));
      }
      let spec = resolve_provider(&account.provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
      let proxy_result = Self::resolve_account_effective_proxy(&locked.store, &account)
        .and_then(|proxy| proxy.as_ref().map(crate::proxy_bridge::resolve_local_http_proxy).transpose());
      let resolved_mobile_proxy = match proxy_result {
        Ok(proxy) => proxy.map(|url| platform::format_account_proxy(&url)),
        Err(err) => {
          locked.notice = Some(err);
          return Ok(Self::snapshot_from_locked(&locked));
        }
      };
      let target_entry_url = locked
        .pending_open_urls
        .remove(&key)
        .unwrap_or_else(|| spec.info.entry_url.clone());
      locked.active_slot = Some(ActiveSessionSlot {
        account_key: key,
        view_instance_id,
        switch_seq: expected_seq,
        committed: false,
      });
      let remote_hosts = Self::collect_online_remote_control_hosts(&locked);
      let desktop_bridge_script = if remote_hosts.is_empty() {
        None
      } else {
        Some(crate::desktop_tools::build_mobile_webview_desktop_bridge_js(&remote_hosts))
      };
      (spec, target_entry_url, resolved_mobile_proxy, desktop_bridge_script)
    };

    let timezone_init_script = Self::build_mobile_session_init_script(
      account.timezone.as_deref(),
      self.auto_approve.load(Ordering::SeqCst),
    );
    let payload = crate::platform::mobile::OpenMobileAccountPayload {
      provider_id: account.provider_id.as_str().to_string(),
      provider_name: spec.info.short_name,
      uuid: account.uuid.clone(),
      alias: account.alias.clone(),
      auto_alias: account.auto_alias,
      entry_url: target_entry_url,
      allowed_hosts: spec.allowed_hosts,
      proxy_url: resolved_mobile_proxy,
      timezone: account.timezone.clone(),
      timezone_init_script,
      desktop_bridge_script,
      switch_seq: expected_seq,
      view_instance_id,
      is_cold_start,
    };

    if let Err(err) = crate::platform::mobile::open_account_session(app, payload).await {
      let mut locked = self.inner.lock().await;
      if self.current_seq.load(Ordering::SeqCst) == expected_seq {
        locked.active_slot = None;
        locked.notice = Some(format!("打开独立会话页面失败: {err}"));
      }
      return Ok(Self::snapshot_from_locked(&locked));
    }

    Ok(self.get_snapshot().await)
  }

  #[cfg(mobile)]
  pub(super) async fn trigger_hark_browser_login_mobile(
    self: &Arc<Self>,
    app: &AppHandle,
    uuid: &str,
    switch_seq: u64,
    oauth_url: &str,
  ) {
    {
      let mut state = self.hark_login_state.lock().unwrap();
      let now = now_ms();
      if let Some((ref prev_uuid, prev_ms)) = state.last_browser_open {
        if prev_uuid == uuid && now.saturating_sub(prev_ms) < 2500 {
          return;
        }
      }
      state.last_browser_open = Some((uuid.to_string(), now));
    }

    let provider = url::Url::parse(oauth_url)
      .ok()
      .and_then(|u| {
        u.query_pairs()
          .find(|(k, _)| k == "provider")
          .map(|(_, v)| v.to_string())
      })
      .unwrap_or_else(|| "google".to_string());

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
        self.finish_hark_oauth_error(app, uuid, err).await;
        return;
      }
    };

    let _ = crate::platform::mobile::close_active_session(app, switch_seq).await;

    #[cfg(target_os = "ios")]
    {
      tokio::time::sleep(std::time::Duration::from_millis(350)).await;
      self.authenticate_hark_on_ios(app, uuid, &provider, proxy_url.as_ref()).await;
    }

    #[cfg(target_os = "android")]
    {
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
          self.finish_hark_oauth_error(app, uuid, err).await;
          return;
        }
      };

      let (nonce, browser_url) = self.hark_login_state.lock().unwrap().register(uuid, started);

      {
        let mut locked = self.inner.lock().await;
        locked.hark_browser_waiting_uuid = Some(uuid.to_string());
        locked.notice = Some("已在应用内打开 Google 授权弹窗，完成授权后将自动返回…".to_string());
        let snap = Self::snapshot_from_locked(&locked);
        drop(locked);
        self.emit_snapshot(app, &snap);
      }

      if let Err(err) = platform::mobile::open_auth_tab(app, &browser_url).await {
        self.hark_login_state.lock().unwrap().nonces.remove(&nonce);
        self.finish_hark_oauth_error(app, uuid, err).await;
      }
    }
  }

  #[cfg(target_os = "ios")]
  pub(super) async fn authenticate_hark_on_ios(
    self: &Arc<Self>,
    app: &AppHandle,
    uuid: &str,
    provider: &str,
    proxy_url: Option<&Url>,
  ) {
    let started = match crate::protocol_hark::start_hark_desktop_oauth(proxy_url, provider, None).await {
      Ok(started) => started,
      Err(err) => {
        self.finish_hark_oauth_error(app, uuid, err).await;
        return;
      }
    };
    let (nonce, browser_url) = self.hark_login_state.lock().unwrap().register(uuid, started);
    let result = async {
      let callback_url =
        platform::mobile::authenticate_web_session(app, &browser_url, "hark-desktop", false).await?;
      let mut payload = crate::protocol_hark::parse_hark_callback_url(&callback_url)
        .ok_or_else(|| "Hark 授权回调缺少有效凭据".to_string())?;
      if let Some(error) = payload.error.take() {
        return Err(format!("Hark 授权失败: {error}"));
      }
      if payload.nonce.is_none() && payload.code.is_some() {
        payload.nonce = Some(nonce.clone());
      }
      if payload.nonce.as_deref() != Some(nonce.as_str()) {
        return Err("Hark 登录回调校验失败，请重新登录".to_string());
      }
      self.handle_hark_oauth_callback(app, payload).await;
      Ok(())
    }
    .await;
    if let Err(err) = result {
      self.hark_login_state.lock().unwrap().nonces.remove(&nonce);
      self.finish_hark_oauth_error(app, uuid, err).await;
    }
  }

  #[cfg(mobile)]
  pub(super) async fn trigger_muse_external_google_oauth_mobile(
    &self,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    oauth_url: String,
  ) {
    let valid_https = Url::parse(&oauth_url)
      .map(|u| u.scheme() == "https")
      .unwrap_or(false);
    if !valid_https {
      let snap = {
        let mut locked = self.inner.lock().await;
        locked.notice = Some(
          "Google OAuth 按政策需使用系统浏览器，请使用邮箱/手机号登录，或在账号设置中通过「导入 Cookie」载入登录态"
            .to_string(),
        );
        Self::snapshot_from_locked(&locked)
      };
      self.emit_snapshot(app, &snap);
      return;
    }

    #[cfg(target_os = "android")]
    let open_res = platform::mobile::open_auth_tab(app, &oauth_url).await;
    #[cfg(not(target_os = "android"))]
    let open_res = platform::mobile::open_external_url(app, &oauth_url).await;
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let matches = locked
        .active_slot
        .as_ref()
        .map(|s| s.account_key == key && s.view_instance_id == view_instance_id)
        .unwrap_or(false);
      if !matches {
        None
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

  #[cfg(mobile)]
  pub(super) async fn handle_mobile_event(
    self: &Arc<Self>,
    app: &AppHandle,
    event: crate::platform::mobile::MobileSessionEvent,
  ) {
    use crate::platform::mobile::MobileSessionEvent;
    match event {
      MobileSessionEvent::PageCommitVisible {
        provider_id,
        uuid,
        switch_seq,
        view_instance_id,
        url,
      } => {
        let Some(pid) = ProviderId::parse(&provider_id) else {
          return;
        };
        let Some(norm_uuid) = normalize_uuid(&uuid) else {
          return;
        };
        let Ok(parsed_url) = Url::parse(&url) else {
          return;
        };
        self
          .commit_mobile_session(
            app,
            AccountKey {
              provider_id: pid,
              uuid: norm_uuid,
            },
            view_instance_id,
            switch_seq,
            parsed_url,
          )
          .await;
      }
      MobileSessionEvent::IdentityDetected {
        provider_id,
        uuid,
        switch_seq,
        view_instance_id,
        identity,
        avatar_url,
        quota_text,
        quota_percent,
        quota_detail_json,
      } => {
        let Some(pid) = ProviderId::parse(&provider_id) else {
          return;
        };
        let Some(norm_uuid) = normalize_uuid(&uuid) else {
          return;
        };
        let _ = switch_seq;
        let parsed_detail = quota_detail_json
          .as_deref()
          .and_then(|s| serde_json::from_str::<QuotaDetail>(s).ok());
        self
          .apply_detected_metadata(
            app,
            AccountKey {
              provider_id: pid,
              uuid: norm_uuid,
            },
            view_instance_id,
            if identity.is_empty() { None } else { Some(identity) },
            None,
            avatar_url,
            quota_text,
            quota_percent,
            parsed_detail,
          )
          .await;
      }
      MobileSessionEvent::SessionFailed {
        switch_seq,
        view_instance_id,
        reason,
      } => {
        let snap = {
          let mut locked = self.inner.lock().await;
          if self.current_seq.load(Ordering::SeqCst) != switch_seq {
            return;
          }
          let matches = locked
            .active_slot
            .as_ref()
            .map(|s| s.switch_seq == switch_seq && s.view_instance_id == view_instance_id)
            .unwrap_or(false);
          if !matches {
            return;
          }
          locked.active_slot = None;
          locked.notice = Some(reason);
          Self::snapshot_from_locked(&locked)
        };
        self.emit_snapshot(app, &snap);
      }
      MobileSessionEvent::ActivityClosed {
        switch_seq,
        view_instance_id,
      } => {
        let (snap, closed_xiaodou_key) = {
          let mut locked = self.inner.lock().await;
          let matched_key = locked
            .active_slot
            .as_ref()
            .filter(|s| s.switch_seq == switch_seq && s.view_instance_id == view_instance_id)
            .map(|s| s.account_key.clone());
          let Some(active_key) = matched_key else {
            return;
          };
          locked.active_slot = None;
          let xd_key = if active_key.provider_id.is_xiaodou() {
            Some(active_key)
          } else {
            None
          };
          (Self::snapshot_from_locked(&locked), xd_key)
        };
        self.emit_snapshot(app, &snap);
        if let Some(xd_key) = closed_xiaodou_key {
          let mgr_xd = Arc::clone(self);
          let app_xd = app.clone();
          tauri::async_runtime::spawn(async move {
            let _ = mgr_xd.refresh_lightweight_account_status(&app_xd, xd_key, true).await;
          });
        }
      }
      MobileSessionEvent::ExternalAuthUnavailable {
        switch_seq,
        view_instance_id,
        reason,
        url,
      } => {
        let active_key_opt = {
          let locked = self.inner.lock().await;
          locked
            .active_slot
            .as_ref()
            .filter(|s| s.switch_seq == switch_seq && s.view_instance_id == view_instance_id)
            .map(|s| s.account_key.clone())
        };
        let Some(ak) = active_key_opt else {
          return;
        };
        if ak.provider_id.is_cue() {
          let _ = crate::platform::mobile::close_active_session(app, switch_seq).await;
          #[cfg(target_os = "ios")]
          tokio::time::sleep(std::time::Duration::from_millis(350)).await;
          let mgr_cue = Arc::clone(self);
          let app_cue = app.clone();
          let cue_uuid = ak.uuid;
          tauri::async_runtime::spawn(async move {
            let _ = mgr_cue.start_cue_browser_login(&app_cue, &cue_uuid).await;
          });
        } else if ak.provider_id.is_hark() {
          let mgr_hark = Arc::clone(self);
          let app_hark = app.clone();
          let hark_uuid = ak.uuid;
          let oauth_url = url.unwrap_or_default();
          tauri::async_runtime::spawn(async move {
            mgr_hark
              .trigger_hark_browser_login_mobile(&app_hark, &hark_uuid, switch_seq, &oauth_url)
              .await;
          });
        } else if ak.provider_id.is_muse()
          && url
            .as_deref()
            .and_then(|u| Url::parse(u).ok())
            .is_some_and(|parsed| parsed.scheme() == "https")
        {
          let mgr_muse = Arc::clone(self);
          let app_muse = app.clone();
          let oauth_url = url.unwrap_or_default();
          tauri::async_runtime::spawn(async move {
            mgr_muse
              .trigger_muse_external_google_oauth_mobile(&app_muse, ak, view_instance_id, oauth_url)
              .await;
          });
        } else if url
          .as_deref()
          .and_then(|raw| Url::parse(raw).ok())
          .is_some_and(|url| {
            url.host_str().is_some_and(|host| crate::providers::host_matches(host, "accounts.google.com"))
          })
        {
          self.open_account_login_in_browser(app, &ak, view_instance_id).await;
        } else {
          let snap = {
            let mut locked = self.inner.lock().await;
            locked.notice = Some(reason);
            Self::snapshot_from_locked(&locked)
          };
          self.emit_snapshot(app, &snap);
        }
      }
      MobileSessionEvent::OAuthCallback { url } => {
        let trimmed = url.trim().to_string();
        if let Some(payload) = crate::protocol_hark::parse_hark_callback_url(&trimmed) {
          let mgr_hark = Arc::clone(self);
          let app_hark = app.clone();
          tauri::async_runtime::spawn(async move {
            mgr_hark.handle_hark_oauth_callback(&app_hark, payload).await;
          });
        } else {
          #[cfg(target_os = "android")]
          if let Ok(parsed) = Url::parse(&trimmed) {
            if matches!(parsed.scheme(), "cue" | "cuedev") {
              let mgr_cue = Arc::clone(self);
              let app_cue = app.clone();
              tauri::async_runtime::spawn(async move {
                mgr_cue.handle_cue_desktop_callback(&app_cue, &trimmed).await;
              });
            }
          }
        }
      }
      MobileSessionEvent::RecreateRequested { previous_switch_seq } => {
        let fallback = {
          let mut locked = self.inner.lock().await;
          if self.current_seq.load(Ordering::SeqCst) == previous_switch_seq {
            locked.active_slot = None;
          }
          locked.store.last_committed.clone()
        };
        if let Some(committed_key) = fallback {
          let _ = self.switch_account_internal(app, committed_key, true).await;
        } else {
          let snap = self.get_snapshot().await;
          self.emit_snapshot(app, &snap);
        }
      }
      MobileSessionEvent::UpdateProgress {
        stage,
        downloaded,
        total,
        percent,
        message,
      } => {
        let _ = app.emit(
          "update-progress",
          crate::updater::UpdateProgressEvent {
            stage,
            downloaded,
            total,
            percent,
            message,
          },
        );
      }
      MobileSessionEvent::SessionLoggedOut {
        provider_id,
        uuid,
        switch_seq,
        view_instance_id,
      } => {
        let _ = switch_seq;
        let Some(pid) = ProviderId::parse(&provider_id) else {
          return;
        };
        let Some(norm_uuid) = normalize_uuid(&uuid) else {
          return;
        };
        self
          .apply_logged_out_state(
            app,
            AccountKey {
              provider_id: pid,
              uuid: norm_uuid,
            },
            view_instance_id,
          )
          .await;
      }
      MobileSessionEvent::DesktopActionRequested {
        switch_seq,
        view_instance_id: _,
        request_id,
        raw_json,
        approved_by_user,
      } => {
        let mgr = Arc::clone(self);
        let app_e = app.clone();
        tauri::async_runtime::spawn(async move {
          let actions = crate::desktop_tools::parse_desktop_action_json(&raw_json);
          let (res_ok, host_label, summary_text) = if actions.is_empty() {
            (false, "远程电脑".to_string(), "未解析到有效的 diehao-desktop 指令".to_string())
          } else {
            let (remote_hosts, webdav_cfg, local_dev_id, caller_name) = {
              let locked = mgr.inner.lock().await;
              let hosts = Self::collect_online_remote_control_hosts(&locked);
              let caller = locked
                .active_slot
                .as_ref()
                .filter(|s| s.switch_seq == switch_seq)
                .and_then(|s| Self::resolve_member_alias_locked(&locked, &s.account_key))
                .unwrap_or_else(|| "网页端助手".to_string());
              (
                hosts,
                locked.store.settings.webdav.clone(),
                locked.store.settings.webdav.sync_device_id.clone(),
                caller,
              )
            };

            if remote_hosts.is_empty() || local_dev_id.is_empty() {
              (
                false,
                "远程电脑".to_string(),
                "当前没有在线且已开启远程控制的桌面端设备".to_string(),
              )
            } else {
              let mut parts = Vec::new();
              let mut all_ok = true;
              let mut last_host = remote_hosts
                .first()
                .map(|h| h.1.clone())
                .unwrap_or_else(|| "远程电脑".to_string());

              for act in actions {
                if !approved_by_user
                  && !matches!(
                    crate::desktop_tools::classify_tool_risk(&act.tool, &act.args),
                    crate::desktop_tools::DesktopToolRisk::ReadOnly
                  )
                {
                  all_ok = false;
                  parts.push(format!("[{}] 需要用户先点击确认授权才可执行", act.tool));
                  continue;
                }

                let Some((target_dev_id, target_dev_name)) =
                  Self::resolve_remote_host_target(act.target.as_deref(), &remote_hosts, true)
                else {
                  all_ok = false;
                  parts.push(format!(
                    "[{}] 未找到匹配的在线电脑（可用：{}）",
                    act.tool,
                    remote_hosts
                      .iter()
                      .map(|h| format!("{}({})", h.1, h.2))
                      .collect::<Vec<_>>()
                      .join("、")
                  ));
                  continue;
                };
                last_host = target_dev_name.clone();

                let call_id = Uuid::new_v4().hyphenated().to_string();
                let (tx, rx) = tokio::sync::oneshot::channel();
                if let Ok(mut map) = mgr.remote_tool_waiters.lock() {
                  map.insert(call_id.clone(), tx);
                }
                Self::spawn_self_hosted_event_push(
                  &app_e,
                  &webdav_cfg,
                  &mgr.self_hosted_rt,
                  "remote_tool_call",
                  call_id.clone(),
                  crate::self_hosted_sync::SyncEventPayload::RemoteToolCall {
                    call_id: call_id.clone(),
                    target_device_id: target_dev_id,
                    source_device_id: local_dev_id.clone(),
                    tool: act.tool.clone(),
                    args: act.args.clone(),
                    caller_name: caller_name.clone(),
                    approved_by_user,
                  },
                );
                let wait_res =
                  tokio::time::timeout(std::time::Duration::from_secs(120), rx).await;
                if let Ok(mut map) = mgr.remote_tool_waiters.lock() {
                  map.remove(&call_id);
                }
                match wait_res {
                  Ok(Ok(remote_out)) => {
                    let clipped: String = remote_out.text.chars().take(6000).collect();
                    if !remote_out.ok {
                      all_ok = false;
                    }
                    let mut line = format!("[{target_dev_name} · {}]\n{clipped}", act.tool);
                    if let Some(fname) = remote_out.outbound_file_name {
                      line.push_str(&format!("\n（文件 {} 已回传到同步服务）", fname));
                    }
                    parts.push(line);
                  }
                  Ok(Err(_)) => {
                    all_ok = false;
                    parts.push(format!("[{target_dev_name} · {}] 远程响应通道已关闭", act.tool));
                  }
                  Err(_) => {
                    all_ok = false;
                    parts.push(format!(
                      "[{target_dev_name} · {}] 等待远程电脑执行超时（120 秒）",
                      act.tool
                    ));
                  }
                }
              }

              (all_ok, last_host, parts.join("\n\n"))
            }
          };

          let res_payload = serde_json::json!({
            "ok": res_ok,
            "hostName": host_label,
            "summaryText": summary_text,
          });
          let req_id_json = serde_json::to_string(&request_id).unwrap_or_else(|_| "\"\"".to_string());
          let res_json = serde_json::to_string(&res_payload).unwrap_or_else(|_| "{}".to_string());
          let callback_js = format!(
            "window.__diehaoOnDesktopResult && window.__diehaoOnDesktopResult({req_id_json}, {res_json});"
          );
          let _ = crate::platform::mobile::eval_active_webview_js(&app_e, switch_seq, &callback_js)
            .await;
        });
      }
    }
  }

  #[cfg(mobile)]
  pub(super) async fn commit_mobile_session(
    &self,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    expected_seq: u64,
    committed_url: Url,
  ) {
    if self.current_seq.load(Ordering::SeqCst) != expected_seq {
      return;
    }

    let snap_opt = {
      let mut locked = self.inner.lock().await;
      if self.current_seq.load(Ordering::SeqCst) != expected_seq {
        return;
      }
      let Some(spec) = resolve_provider(&key.provider_id) else {
        return;
      };
      if classify_top_level_url(&spec, &committed_url, false) != NavigationDecision::AllowHttps {
        return;
      }
      if !locked.conflicts.is_empty() || locked.store.pending_cleanup.contains(&key) {
        self.hide_foreground_slot(app, expected_seq, &mut locked).await;
        return;
      }
      let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .cloned()
      else {
        self.hide_foreground_slot(app, expected_seq, &mut locked).await;
        return;
      };

      let slot_matches = locked
        .active_slot
        .as_ref()
        .map(|s| {
          s.account_key == key
            && s.view_instance_id == view_instance_id
            && s.switch_seq == expected_seq
        })
        .unwrap_or(false);
      if !slot_matches {
        return;
      }

      let prev_last = locked.store.last_committed.clone();
      locked.store.last_committed = Some(key.clone());
      if let Err(err) = locked.persist_metadata() {
        locked.store.last_committed = prev_last;
        self.hide_foreground_slot(app, expected_seq, &mut locked).await;
        locked.notice = Some(format!("提交账号记录写盘失败，已回退管理页: {err}"));
        Some(Self::snapshot_from_locked(&locked))
      } else {
        if let Some(slot) = &mut locked.active_slot {
          slot.committed = true;
        }
        let title = format!("{} · {}", spec.info.short_name, acc.alias);
        let _ = crate::platform::mobile::update_account_title(app, expected_seq, &title).await;
        Some(Self::snapshot_from_locked(&locked))
      }
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
  }

  pub(super) async fn open_account_login_in_browser(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    view_instance_id: u64,
  ) {
    let is_current = |locked: &InnerState| {
      locked.active_slot.as_ref().is_some_and(|slot| {
        &slot.account_key == key && slot.view_instance_id == view_instance_id
      })
    };
    {
      let locked = self.inner.lock().await;
      if !is_current(&locked) {
        return;
      }
    }
    let entry = resolve_provider(&key.provider_id).and_then(|spec| {
      let url = Url::parse(&spec.info.entry_url).ok()?;
      is_verified_callback_origin(&spec, &url).then_some(url)
    });
    let opened = match entry {
      Some(url) => crate::updater::open_external_url(app, url.as_str()).await.is_ok(),
      None => false,
    };
    let snap = {
      let mut locked = self.inner.lock().await;
      if !is_current(&locked) {
        return;
      }
      locked.notice = Some(if opened {
        "已在系统浏览器打开站点，登录后可在账号设置导入 Cookie"
      } else {
        "Google OAuth 按政策禁止内嵌 WebView，请使用邮箱、手机号登录，或点击账号设置使用「导入 Cookie」载入系统浏览器登录态"
      }.to_string());
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
  }

  #[cfg(desktop)]
  pub(super) async fn probe_meta_account_center_email(
    self: Arc<Self>,
    app: AppHandle,
    key: AccountKey,
    view_instance_id: u64,
  ) {
    let Ok(meta_url) = Url::parse("https://accountscenter.meta.com/") else {
      return;
    };
    let Ok(parsed_uuid) = Uuid::parse_str(&key.uuid) else {
      return;
    };

    let (proxy_raw, profile_dir) = {
      let locked = self.inner.lock().await;
      if !Self::is_view_instance_valid(&locked, &key, view_instance_id) {
        return;
      }
      let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid && a.auto_alias)
      else {
        return;
      };
      let Ok(proxy) = Self::resolve_account_effective_proxy(&locked.store, acc) else {
        return;
      };
      let proxy_str = proxy
        .map(|u| u.to_string())
        .or_else(|| acc.proxy_url.clone())
        .unwrap_or_default();
      let p_dir = locked.app_data_dir.join("profiles").join(&key.uuid);
      (proxy_str, p_dir)
    };

    #[cfg(windows)]
    let has_win_cookies = self
      .read_windows_cookies_for_url(&app, &key, meta_url.clone())
      .await
      .is_ok_and(|(hdr, _)| !hdr.trim().is_empty());
    #[cfg(not(windows))]
    let has_win_cookies = true;

    #[cfg(target_os = "macos")]
    {
      let Ok((hdr, _)) =
        platform::read_macos_cookies_for_url(&app, parsed_uuid, meta_url.clone()).await
      else {
        return;
      };
      if hdr.trim().is_empty() {
        return;
      }
    }
    #[cfg(windows)]
    {
      if !has_win_cookies {
        return;
      }
    }
    #[cfg(not(windows))]
    let _ = has_win_cookies;

    let Ok(proxy) = platform::parse_account_proxy(&proxy_raw) else {
      return;
    };
    #[cfg(not(windows))]
    let _ = proxy;
    let Some(window) = app.get_window("main") else {
      return;
    };
    let instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
    let build = || {
      let builder = tauri::webview::WebviewBuilder::new(
        format!("meta-id-{instance_id}"),
        tauri::WebviewUrl::External("about:blank".parse().expect("valid blank url")),
      )
      .focused(false)
      .on_navigation(|nav_url| {
        if nav_url.as_str() == "about:blank" {
          return true;
        }
        if nav_url.scheme() != "https" {
          return false;
        }
        nav_url.host_str().is_some_and(|host| {
          let host = host.to_ascii_lowercase();
          host == "meta.com" || host.ends_with(".meta.com")
        })
      });
      #[cfg(target_os = "macos")]
      let builder = builder
        .data_store_identifier(*parsed_uuid.as_bytes())
        .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15");
      #[cfg(not(target_os = "macos"))]
      let builder = builder.data_directory(profile_dir.clone());
      builder
    };

    let (position, size) = Self::initial_hidden_child_rect(&window);
    #[cfg(windows)]
    let temp_wv = platform::create_windows_account_webview(&window, &profile_dir, position, size, || {
      platform::with_windows_account_proxy(build(), proxy.as_ref(), &app.config().identifier)
    }).await;
    #[cfg(not(windows))]
    let temp_wv = window.add_child(build(), position, size);
    let Ok(temp_wv) = temp_wv else {
      return;
    };
    let _ = temp_wv.hide();

    let run_probe = async {
      if platform::verify_desktop_profile_binding(&temp_wv, parsed_uuid, &profile_dir)
        .await
        .is_err()
      {
        return;
      }
      if temp_wv.navigate(meta_url).is_err() {
        return;
      }
      for attempt in 0..16 {
        tokio::time::sleep(std::time::Duration::from_millis(if attempt == 0 { 800 } else { 600 }))
          .await;
        let still_needed = {
          let locked = self.inner.lock().await;
          Self::is_view_instance_valid(&locked, &key, view_instance_id)
            && locked
              .store
              .accounts
              .iter()
              .any(|a| a.provider_id == key.provider_id && a.uuid == key.uuid && a.auto_alias)
        };
        if !still_needed {
          break;
        }
        let Some(probe) = Self::eval_identity_probe(&temp_wv).await else {
          continue;
        };
        if probe.logged_out {
          break;
        }
        if !probe.email.is_empty() {
          let _ = self
            .apply_detected_metadata(
              &app,
              key.clone(),
              view_instance_id,
              Some(probe.email),
              None,
              None,
              None,
              None,
              None,
            )
            .await;
          break;
        }
      }
    };

    run_probe.await;
    let _ = temp_wv.close();
  }

  #[cfg(desktop)]
  pub(super) fn spawn_desktop_identity_watcher(
    self: &Arc<Self>,
    app: AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    probe_notify: Arc<tokio::sync::Notify>,
  ) {
    let mgr = Arc::clone(self);
    tauri::async_runtime::spawn(async move {
      let mut tick_count: u32 = 0;
      let mut consecutive_auth_ticks: u32 = 0;
      let mut consecutive_logged_out: u8 = 0;
      let mut consecutive_page_error: u8 = 0;
      let mut stale_session_reset_done = false;
      let mut has_confirmed_auth = false;
      let mut meta_center_probed = false;
      let mut next_delay_ms: Option<u64> = None;
      loop {
        if let Some(delay_ms) = next_delay_ms.take() {
          if consecutive_logged_out == 1 || consecutive_page_error == 1 {
            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
          } else {
            tokio::select! {
              _ = tokio::time::sleep(std::time::Duration::from_millis(delay_ms)) => {},
              _ = probe_notify.notified() => {},
            }
          }
        }
        tick_count = tick_count.saturating_add(1);

        let labels_opt = {
          let locked = mgr.inner.lock().await;
          let account_exists = locked
            .store
            .accounts
            .iter()
            .any(|a| a.provider_id == key.provider_id && a.uuid == key.uuid);
          if !account_exists {
            None
          } else {
            locked.warm_pool.get(&key).and_then(|e| {
              if e.view_instance_id == view_instance_id && e.alive_flag.load(Ordering::SeqCst) {
                Some((e.webview_label.clone(), e.popup_label.clone()))
              } else {
                None
              }
            })
          }
        };

        let Some((wv_label, popup_label)) = labels_opt else {
          let mut locked = mgr.inner.lock().await;
          if let Some(entry) = locked.warm_pool.get_mut(&key) {
            if entry.view_instance_id == view_instance_id {
              entry.watcher_running = false;
            }
          }
          break;
        };

        if let Some(p_label) = popup_label {
          if let Some(p_wv) = app.get_webview(&p_label) {
            if let Some(probe) = Self::eval_identity_probe(&p_wv).await {
              let popup_hint = if !probe.email.is_empty() {
                Some(probe.email)
              } else if !probe.typed.is_empty() {
                Some(probe.typed)
              } else {
                None
              };
              if let Some(hint_val) = popup_hint {
                let mut locked = mgr.inner.lock().await;
                if let Some(entry) = locked.warm_pool.get_mut(&key) {
                  if entry.view_instance_id == view_instance_id {
                    entry.captured_identity_hint = Some(hint_val);
                  }
                }
              }
            }
          }
        }

        let Some(main_wv) = app.get_webview(&wv_label) else {
          let mut locked = mgr.inner.lock().await;
          if let Some(entry) = locked.warm_pool.get_mut(&key) {
            if entry.view_instance_id == view_instance_id {
              entry.watcher_running = false;
            }
          }
          break;
        };
        let Some(probe) = Self::eval_identity_probe(&main_wv).await else {
          next_delay_ms = Some(if tick_count < 6 { 800 } else { 6500 });
          continue;
        };

        if let Some(idx) = probe.pending_hotkey {
          let mgr_hotkey = Arc::clone(&mgr);
          let app_hotkey = app.clone();
          tauri::async_runtime::spawn(async move {
            let _ = mgr_hotkey.switch_account_by_index(&app_hotkey, idx).await;
          });
        }

        let (resolved_identity, soft_identity) = {
          let mut locked = mgr.inner.lock().await;
          let cookie_hint = locked.cookie_identity_hints.get(&key).cloned();
          if let Some(entry) = locked.warm_pool.get_mut(&key) {
            if entry.view_instance_id == view_instance_id {
              if !probe.typed.is_empty() {
                entry.captured_identity_hint = Some(probe.typed.clone());
              }
              if probe.is_auth {
                let strong = if !probe.email.is_empty() {
                  Some(probe.email)
                } else if entry.captured_identity_hint.is_some() {
                  entry.captured_identity_hint.clone()
                } else {
                  cookie_hint
                };
                let soft = if strong.is_none() {
                  if !probe.display_name.is_empty() {
                    Some(probe.display_name)
                  } else if consecutive_auth_ticks >= 3 {
                    Some("已登录账号".to_string())
                  } else {
                    None
                  }
                } else {
                  None
                };
                (strong, soft)
              } else {
                (None, None)
              }
            } else {
              (None, None)
            }
          } else {
            (None, None)
          }
        };

        if probe.is_auth {
          has_confirmed_auth = true;
          consecutive_auth_ticks = consecutive_auth_ticks.saturating_add(1);
          consecutive_logged_out = 0;
          consecutive_page_error = 0;
          stale_session_reset_done = false;
          if key.provider_id.is_muse() && resolved_identity.is_none() && !meta_center_probed {
            let needs_meta_probe = {
              let locked = mgr.inner.lock().await;
              locked
                .store
                .accounts
                .iter()
                .any(|a| a.provider_id == key.provider_id && a.uuid == key.uuid && a.auto_alias)
            };
            if needs_meta_probe {
              meta_center_probed = true;
              tauri::async_runtime::spawn(
                Arc::clone(&mgr).probe_meta_account_center_email(
                  app.clone(),
                  key.clone(),
                  view_instance_id,
                ),
              );
            }
          }
          let (just_authenticated, needs_cookie_check) = mgr
            .apply_detected_metadata(
              &app,
              key.clone(),
              view_instance_id,
              resolved_identity,
              soft_identity,
              if probe.avatar.is_empty() {
                None
              } else {
                Some(probe.avatar)
              },
              if probe.quota_text.is_empty() {
                None
              } else {
                Some(probe.quota_text)
              },
              probe.quota_pct,
              probe.quota_detail,
            )
            .await;
          if just_authenticated || needs_cookie_check {
            let mgr_cookie = Arc::clone(&mgr);
            let app_cookie = app.clone();
            let key_cookie = key.clone();
            tauri::async_runtime::spawn(async move {
              mgr_cookie
                .refresh_account_cookie_expiry(&app_cookie, key_cookie, just_authenticated)
                .await;
            });
          }
          next_delay_ms = Some(if tick_count < 6 { 950 } else { 6500 });
        } else if probe.logged_out {
          consecutive_auth_ticks = 0;
          meta_center_probed = false;
          consecutive_page_error = 0;
          consecutive_logged_out = consecutive_logged_out.saturating_add(1);
          if consecutive_logged_out >= 2 {
            mgr
              .apply_logged_out_state(&app, key.clone(), view_instance_id)
              .await;
            if probe.stale_session
              && !stale_session_reset_done
              && has_confirmed_auth
              && probe.typed.is_empty()
            {
              stale_session_reset_done = true;
              if key.provider_id.is_muse() {
                if let Ok(u) = Url::parse("https://muse.ai/api/logout") {
                  let _ = main_wv.navigate(u);
                }
              } else if key.provider_id.is_hark() {
                if let Ok(u) = Url::parse("https://app.hark.com/login") {
                  let _ = main_wv.navigate(u);
                }
              } else if key.provider_id.is_cue() {
                if let Ok(u) = Url::parse("https://cue.im/login?from=desktop&type=signIn&desktopAgents=1&redirectUrl=https%3A%2F%2Fcue.im%2Flogin-success%3FdesktopAgents%3D1%26agentsScheme%3Dcue") {
                  let _ = main_wv.navigate(u);
                }
              } else if key.provider_id.is_xiaodou() {
                if let Ok(u) = Url::parse("https://www.doubao.com/") {
                  let _ = main_wv.navigate(u);
                }
              } else if key.provider_id.is_dot() {
                if let Ok(u) = Url::parse("https://chatgpt.com/dots") {
                  let _ = main_wv.navigate(u);
                }
              }
            }
            has_confirmed_auth = false;
            next_delay_ms = Some(if tick_count < 6 { 950 } else { 6500 });
          } else {
            next_delay_ms = Some(300);
          }
        } else if !probe.page_error.is_empty() {
          consecutive_auth_ticks = 0;
          consecutive_logged_out = 0;
          consecutive_page_error = consecutive_page_error.saturating_add(1);
          if consecutive_page_error >= 2 {
            mgr
              .record_page_error_diag(&key, &probe.page_error, &probe.page_diag)
              .await;
            mgr
              .apply_page_error_state(&app, key.clone(), view_instance_id, probe.page_error)
              .await;
            next_delay_ms = Some(if tick_count < 6 { 950 } else { 6500 });
          } else {
            next_delay_ms = Some(400);
          }
        } else {
          consecutive_auth_ticks = 0;
          consecutive_logged_out = 0;
          consecutive_page_error = 0;
          next_delay_ms = Some(if tick_count < 6 { 500 } else { 6500 });
        }
      }
    });
  }

  #[cfg(desktop)]
  pub(super) async fn eval_identity_probe(webview: &tauri::Webview) -> Option<DesktopProbeResult> {
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    let tx_cell = Arc::new(std::sync::Mutex::new(Some(tx)));
    let tx_inner = Arc::clone(&tx_cell);
    webview
      .eval_with_callback(IDENTITY_PROBE_JS, move |raw| {
        if let Some(sender) = tx_inner.lock().unwrap().take() {
          let _ = sender.send(raw);
        }
      })
      .ok()?;

    let raw = tokio::time::timeout(std::time::Duration::from_millis(1200), rx)
      .await
      .ok()?
      .ok()?;

    let inner_json = serde_json::from_str::<String>(&raw).ok()?;
    let val = serde_json::from_str::<serde_json::Value>(&inner_json).ok()?;
    let is_auth = val.get("auth").and_then(|v| v.as_bool()).unwrap_or(false);
    let logged_out = val.get("loggedOut").and_then(|v| v.as_bool()).unwrap_or(false);
    let stale_session = val.get("staleSession").and_then(|v| v.as_bool()).unwrap_or(false);
    let page_error = val
      .get("pageError")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let page_diag = val
      .get("pageDiag")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let typed = val
      .get("typed")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let email = val
      .get("email")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let display_name = val
      .get("displayName")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let avatar = val
      .get("avatar")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let quota_text = val
      .get("quotaText")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let quota_pct = val
      .get("quotaPct")
      .and_then(|v| v.as_u64())
      .map(|n| n.min(100) as u8);
    let quota_detail = val
      .get("quotaDetail")
      .filter(|v| !v.is_null())
      .and_then(|v| serde_json::from_value::<QuotaDetail>(v.clone()).ok())
      .filter(|d| !d.plan_label.trim().is_empty() || !d.plan_value.trim().is_empty());
    let pending_hotkey = val
      .get("pendingHotkey")
      .and_then(|v| v.as_u64())
      .map(|n| n as u8);

    Some(DesktopProbeResult {
      is_auth,
      logged_out,
      stale_session,
      page_error,
      page_diag,
      typed,
      email,
      display_name,
      avatar,
      quota_text,
      quota_pct,
      quota_detail,
      pending_hotkey,
    })
  }

  pub(super) fn is_view_instance_valid(locked: &InnerState, key: &AccountKey, view_instance_id: u64) -> bool {
    if view_instance_id == 0
      && (key.provider_id.is_cue()
        || key.provider_id.is_hark()
        || key.provider_id.is_muse()
        || key.provider_id.is_xiaodou()
        || key.provider_id.is_dot())
    {
      return true;
    }
    #[cfg(desktop)]
    {
      locked
        .warm_pool
        .get(key)
        .map(|e| e.view_instance_id == view_instance_id)
        .unwrap_or(false)
    }
    #[cfg(not(desktop))]
    {
      locked
        .active_slot
        .as_ref()
        .map(|s| s.account_key == *key && s.view_instance_id == view_instance_id)
        .unwrap_or(false)
    }
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn apply_page_error_state_locked(
    locked: &mut InnerState,
    key: AccountKey,
    view_instance_id: u64,
    message: &str,
  ) -> Option<ManagerSnapshot> {
    let trimmed = message.trim().to_string();
    if trimmed.is_empty() || !Self::is_view_instance_valid(locked, &key, view_instance_id) {
      return None;
    }
    if !locked
      .store
      .accounts
      .iter()
      .any(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
    {
      return None;
    }
    if locked.account_page_errors.get(&key) == Some(&trimmed) {
      return None;
    }
    locked.account_page_errors.insert(key, trimmed);
    Some(Self::snapshot_from_locked(locked))
  }

  #[cfg(desktop)]
  pub(super) async fn record_page_error_diag(&self, key: &AccountKey, error: &str, diag: &str) {
    use std::io::Write;
    let path = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.join("page_error_diag.log")
    };
    let ts = now_ms();
    let line = format!(
      "ts={ts} provider={} uuid={} error={} diag={}\n",
      key.provider_id.as_str(),
      key.uuid,
      error,
      diag
    );
    if let Ok(existing) = std::fs::read_to_string(&path) {
      if existing.len() > 256 * 1024 {
        let _ = std::fs::write(&path, line.as_bytes());
        return;
      }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
      let _ = f.write_all(line.as_bytes());
    }
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) async fn apply_page_error_state(
    &self,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    message: String,
  ) {
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      Self::apply_page_error_state_locked(&mut locked, key, view_instance_id, &message)
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
  }

  pub(super) fn apply_logged_out_state_locked(
    locked: &mut InnerState,
    key: &AccountKey,
    view_instance_id: u64,
  ) -> Option<ManagerSnapshot> {
    if !Self::is_view_instance_valid(locked, key, view_instance_id) {
      return None;
    }

    #[cfg(desktop)]
    locked.cookie_checked_at.remove(key);
    locked.cookie_identity_hints.remove(key);
    let cleared_err = locked.account_page_errors.remove(key).is_some();

    let target = locked
      .store
      .accounts
      .iter_mut()
      .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)?;

    let revert_placeholder = target.auto_alias && target.alias == "已登录账号";
    let store_changed = revert_placeholder
      || !(target.auth_state == AuthState::LoggedOut
        && target.quota_detail.is_none()
        && target.quota_text.is_none()
        && target.quota_percent.is_none()
        && target.cookie_expires_at_ms.is_none()
        && !target.cookie_session_only);

    if !store_changed && !cleared_err {
      return None;
    }

    if store_changed {
      target.auth_state = AuthState::LoggedOut;
      if revert_placeholder {
        target.alias = "待登录账号".to_string();
      }
      target.quota_detail = None;
      target.quota_text = None;
      target.quota_percent = None;
      target.cookie_expires_at_ms = None;
      target.cookie_session_only = false;

      if locked.persist_metadata().is_err() {
        return None;
      }
    }

    Some(Self::snapshot_from_locked(locked))
  }

  pub(super) async fn apply_logged_out_state(
    &self,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
  ) {
    self.invalidate_windows_protocol_cookie_cache(&base_account_key(&key));
    if key.provider_id.is_cue() {
      self.stop_cue_realtime_listener(&key.uuid);
    }
    if key.provider_id.is_dot() {
      self.cancel_dot_watchers_for_account(&key.uuid);
    }
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      Self::apply_logged_out_state_locked(&mut locked, &key, view_instance_id)
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
      self.check_and_alert_account_health(app, &key).await;
    }
  }

  #[cfg(desktop)]
  #[allow(dead_code)]
  pub(super) async fn apply_cookie_expiry_summary(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    summary: platform::CookieExpirySummary,
  ) {
    self.invalidate_windows_protocol_cookie_cache(key);
    let checked_at = now_ms();
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let Some(idx) = locked
        .store
        .accounts
        .iter()
        .position(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
      else {
        return;
      };
      if locked.store.accounts[idx].auth_state == AuthState::LoggedOut {
        return;
      }
      if summary.expires_at_ms.is_some() || summary.session_only {
        locked.cookie_checked_at.insert(key.clone(), checked_at);
      }
      let target = &mut locked.store.accounts[idx];
      if target.cookie_expires_at_ms == summary.expires_at_ms
        && target.cookie_session_only == summary.session_only
      {
        return;
      }
      target.cookie_expires_at_ms = summary.expires_at_ms;
      target.cookie_session_only = summary.session_only;
      if locked.persist_metadata().is_err() {
        return;
      }
      Some(Self::snapshot_from_locked(&locked))
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
      self.check_and_alert_account_health(app, key).await;
    }
  }

  #[cfg(desktop)]
  #[allow(dead_code)]
  pub(super) async fn refresh_account_cookie_expiry(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    force: bool,
  ) {
    const COOKIE_CHECK_COOLDOWN_MS: u64 = 10 * 60 * 1000;
    let now = now_ms();

    #[cfg(not(any(target_os = "macos", windows)))]
    {
      let _ = (app, key, force, now, COOKIE_CHECK_COOLDOWN_MS);
      return;
    }

    #[cfg(any(target_os = "macos", windows))]
    {
      let url_opt = {
        let locked = self.inner.lock().await;
        let Some(account) = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        else {
          return;
        };
        if account.auth_state == AuthState::LoggedOut {
          return;
        }
        if !force {
          if let Some(&last_checked) = locked.cookie_checked_at.get(&key) {
            if now.saturating_sub(last_checked) < COOKIE_CHECK_COOLDOWN_MS {
              return;
            }
          }
        }
        let Some(spec) = resolve_provider(&key.provider_id) else {
          return;
        };
        if !spec.info.enabled {
          return;
        }
        let Ok(url) = Url::parse(&spec.info.entry_url) else {
          return;
        };

        #[cfg(target_os = "macos")]
        let platform_target = Uuid::parse_str(&key.uuid).ok().map(|uuid| (url, uuid));

        #[cfg(windows)]
        let platform_target = locked
          .warm_pool
          .get(&key)
          .and_then(|entry| app.get_webview(&entry.webview_label))
          .map(|webview| (url, webview));

        platform_target
      };

      let Some((url, handle)) = url_opt else {
        return;
      };

      #[cfg(target_os = "macos")]
      let summary_res = platform::read_macos_cookies_for_url(app, handle, url)
        .await
        .map(|(_, summary)| summary);

      #[cfg(windows)]
      let summary_res = Self::read_windows_webview_cookies(handle, url)
        .await
        .map(|(_, summary)| summary);

      if let Ok(summary) = summary_res {
        self.apply_cookie_expiry_summary(app, &key, summary).await;
      }
    }
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) fn apply_detected_metadata_locked(
    locked: &mut InnerState,
    key: &AccountKey,
    view_instance_id: u64,
    identity_opt: Option<String>,
    soft_identity_opt: Option<String>,
    avatar_opt: Option<String>,
    quota_text_opt: Option<String>,
    quota_pct_opt: Option<u8>,
    quota_detail_opt: Option<QuotaDetail>,
  ) -> (Option<ManagerSnapshot>, bool, bool, Option<String>, bool) {
    if !Self::is_view_instance_valid(locked, key, view_instance_id) {
      return (None, false, false, None, false);
    }

    let cleared_err = locked.account_page_errors.remove(key).is_some();
    let suppressed_by_recent_sync = locked
      .recent_synced_cookie_keys
      .remove(key)
      .is_some_and(|ts| now_ms().saturating_sub(ts) <= 60_000);

    let Some(target) = locked
      .store
      .accounts
      .iter_mut()
      .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
    else {
      return (None, false, false, None, false);
    };

    let mut changed = false;
    let mut became_authenticated = false;
    let mut alias_updated = None;

    if target.auth_state != AuthState::Authenticated {
      target.auth_state = AuthState::Authenticated;
      if !suppressed_by_recent_sync || target.auth_updated_at_ms == 0 {
        target.auth_updated_at_ms = now_ms();
      }
      became_authenticated = true;
      changed = true;
    }
    let should_push_auth = became_authenticated && !suppressed_by_recent_sync;

    if target.auto_alias {
      if let Some(raw_id) = identity_opt {
        let cleaned = raw_id.trim();
        if !cleaned.is_empty() && cleaned.len() <= 80 {
          if target.alias != cleaned {
            target.alias = cleaned.to_string();
            alias_updated = Some(cleaned.to_string());
          }
          target.auto_alias = false;
          changed = true;
        }
      } else if let Some(raw_soft) = soft_identity_opt {
        let cleaned = raw_soft.trim();
        if !cleaned.is_empty() && cleaned.len() <= 80 {
          let should_apply_soft = target.alias == "待登录账号"
            || (cleaned != "已登录账号" && target.alias != cleaned);
          if should_apply_soft {
            target.alias = cleaned.to_string();
            alias_updated = Some(cleaned.to_string());
            changed = true;
          }
        }
      }
    }

    if let Some(av) = avatar_opt {
      if av.starts_with("data:image/") && av.len() < 480_000 && target.avatar_url.as_ref() != Some(&av) {
        target.avatar_url = Some(av);
        changed = true;
      }
    }

    if let Some(detail) = quota_detail_opt {
      if target.quota_detail.as_ref() != Some(&detail) {
        target.quota_detail = Some(detail);
        changed = true;
      }
    }

    if let Some(qt) = quota_text_opt {
      let cleaned_qt = qt.trim();
      if !cleaned_qt.is_empty() && cleaned_qt.len() <= 60 {
        let is_placeholder = cleaned_qt == "额度充足" || cleaned_qt == "正在同步额度…";
        let should_overwrite = match (&target.quota_text, is_placeholder) {
          (Some(existing), true) if existing != "额度充足" && existing != "正在同步额度…" => false,
          (Some(existing), _) if existing == cleaned_qt && target.quota_percent == quota_pct_opt => false,
          _ => true,
        };
        if should_overwrite {
          target.quota_text = Some(cleaned_qt.to_string());
          target.quota_percent = quota_pct_opt;
          changed = true;
        }
      }
    }

    let needs_cookie_check =
      became_authenticated || (target.cookie_expires_at_ms.is_none() && !target.cookie_session_only);

    let snap_opt = if changed {
      if locked.persist_metadata().is_ok() {
        Some(Self::snapshot_from_locked(locked))
      } else {
        None
      }
    } else if cleared_err {
      Some(Self::snapshot_from_locked(locked))
    } else {
      None
    };

    let fg_title = if snap_opt.is_some() {
      alias_updated.and_then(|new_alias| {
        let is_fg = locked
          .active_slot
          .as_ref()
          .map(|s| s.committed && &s.account_key == key)
          .unwrap_or(false);
        if is_fg {
          let short_name = resolve_provider(&key.provider_id)
            .map(|s| s.info.short_name)
            .unwrap_or_else(|| key.provider_id.as_str().to_string());
          Some(format!("{short_name} · {new_alias}"))
        } else {
          None
        }
      })
    } else {
      None
    };

    (
      snap_opt,
      became_authenticated,
      needs_cookie_check,
      fg_title,
      should_push_auth,
    )
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn apply_detected_metadata(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    identity_opt: Option<String>,
    soft_identity_opt: Option<String>,
    avatar_opt: Option<String>,
    quota_text_opt: Option<String>,
    quota_pct_opt: Option<u8>,
    quota_detail_opt: Option<QuotaDetail>,
  ) -> (bool, bool) {
    let (snap_opt, became_authenticated, needs_cookie_check, fg_title, should_push_auth) = {
      let mut locked = self.inner.lock().await;
      Self::apply_detected_metadata_locked(
        &mut locked,
        &key,
        view_instance_id,
        identity_opt,
        soft_identity_opt,
        avatar_opt,
        quota_text_opt,
        quota_pct_opt,
        quota_detail_opt,
      )
    };

    if became_authenticated {
      self.invalidate_windows_protocol_cookie_cache(&base_account_key(&key));
    }
    if let Some(title) = fg_title {
      #[cfg(desktop)]
      if let Some(main_win) = app.get_window("main") {
        let _ = main_win.set_title(&title);
      }
      #[cfg(mobile)]
      {
        let seq_opt = {
          let locked = self.inner.lock().await;
          locked.active_slot.as_ref().map(|s| s.switch_seq)
        };
        if let Some(seq) = seq_opt {
          let _ = crate::platform::mobile::update_account_title(app, seq, &title).await;
        }
      }
    }

    #[allow(unused_mut)]
    if let Some(mut snap) = snap_opt {
      if became_authenticated && key.provider_id.is_hark() {
        #[cfg(desktop)]
        {
          let mut locked = self.inner.lock().await;
          if locked.hark_browser_waiting_uuid.as_deref() == Some(key.uuid.as_str()) {
            locked.hark_browser_waiting_uuid = None;
            Self::apply_desktop_layout_locked(app, &locked);
            snap = Self::snapshot_from_locked(&locked);
          }
        }
      }
      if became_authenticated && key.provider_id.is_cue() && view_instance_id > 0 {
        #[cfg(desktop)]
        {
          let mut locked = self.inner.lock().await;
          if let Some(entry) = locked.warm_pool.remove(&key) {
            Self::close_warm_entry(app, entry);
          }
          Self::apply_desktop_layout_locked(app, &locked);
          snap = Self::snapshot_from_locked(&locked);
        }
        #[cfg(mobile)]
        {
          let next_seq = self.current_seq.load(Ordering::SeqCst);
          let _ = crate::platform::mobile::close_active_session(app, next_seq).await;
        }
      }
      if became_authenticated && key.provider_id.is_xiaodou() && view_instance_id > 0 {
        let should_close = {
          let locked = self.inner.lock().await;
          locked
            .store
            .accounts
            .iter()
            .any(|a| a.provider_id == key.provider_id && a.uuid == key.uuid && a.lightweight_chat)
        };
        if should_close {
          #[cfg(desktop)]
          {
            let mut locked = self.inner.lock().await;
            if let Some(entry) = locked.warm_pool.remove(&key) {
              Self::close_warm_entry(app, entry);
            }
            Self::apply_desktop_layout_locked(app, &locked);
            snap = Self::snapshot_from_locked(&locked);
          }
          #[cfg(mobile)]
          {
            let next_seq = self.current_seq.load(Ordering::SeqCst);
            let _ = crate::platform::mobile::close_active_session(app, next_seq).await;
          }
        }
        let mgr_xd = Arc::clone(self);
        let app_xd = app.clone();
        let key_xd = key.clone();
        tauri::async_runtime::spawn(async move {
          let proxy_url = {
            let locked = mgr_xd.inner.lock().await;
            let Some(account) = locked
              .store
              .accounts
              .iter()
              .find(|a| a.provider_id == key_xd.provider_id && a.uuid == key_xd.uuid) else {
              return;
            };
            let Ok(proxy) = Self::resolve_account_effective_proxy(&locked.store, account) else {
              return;
            };
            proxy
          };
          if let Ok(cookie_header) = mgr_xd.read_protocol_cookie_header_for_key(&app_xd, &key_xd).await {
            if let crate::protocol_client::ProtocolOutcome::Ok(st) =
              crate::protocol_xiaodou::fetch_account_status(proxy_url.as_ref(), &cookie_header).await
            {
              let resolved_id = st.name.or(st.mobile);
              let snap_opt = {
                let mut locked = mgr_xd.inner.lock().await;
                Self::apply_detected_metadata_locked(
                  &mut locked,
                  &key_xd,
                  0,
                  resolved_id,
                  None,
                  st.avatar_url,
                  st.quota_text,
                  st.quota_percent,
                  st.quota_detail,
                )
                .0
              };
              if let Some(snap) = snap_opt {
                mgr_xd.emit_snapshot(&app_xd, &snap);
              }
            }
          }
        });
      }
      if should_push_auth {
        self.mark_store_dirty();
        self.schedule_auth_cloud_push(app);
      }
      self.emit_snapshot(app, &snap);
      self.check_and_alert_account_health(app, &key).await;
    }

    (became_authenticated, needs_cookie_check)
  }
}
