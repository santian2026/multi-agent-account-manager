use super::*;

impl SessionManager {
  pub async fn select_provider(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;

    #[cfg(desktop)]
    let warm_restore = {
      let mut locked = self.inner.lock().await;
      let spec = resolve_provider(&provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
      locked.active_group_id = None;
      locked.selected_provider_id = provider_id.clone();
      self.hide_foreground_slot(app, next_seq, &mut locked).await;
      if spec.info.enabled && locked.conflicts.is_empty() {
        locked
          .last_active_per_provider
          .get(&provider_id)
          .cloned()
          .filter(|k| {
            locked
              .warm_pool
              .get(k)
              .map(|e| e.paint_ready)
              .unwrap_or(false)
              && locked
                .store
                .accounts
                .iter()
                .any(|a| a.provider_id == k.provider_id && a.uuid == k.uuid)
          })
      } else {
        None
      }
    };

    #[cfg(desktop)]
    if let Some(restore_key) = warm_restore {
      return self.switch_account_internal(app, restore_key, false).await;
    }

    #[cfg(not(desktop))]
    {
      let mut locked = self.inner.lock().await;
      let _ = resolve_provider(&provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
      locked.active_group_id = None;
      locked.selected_provider_id = provider_id;
      self.hide_foreground_slot(app, next_seq, &mut locked).await;
      return Ok(Self::snapshot_from_locked(&locked));
    }

    #[cfg(desktop)]
    Ok(self.get_snapshot().await)
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn add_account(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_alias: &str,
    raw_proxy_url: Option<&str>,
    raw_timezone: Option<&str>,
    raw_cookies: Option<&str>,
    raw_proxy_pool_id: Option<&str>,
    raw_proxy_pool_node_id: Option<&str>,
    proxy_via_relay: Option<bool>,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let trimmed = raw_alias.trim();
    let (alias, auto_alias) = if trimmed.is_empty() {
      ("待登录账号".to_string(), true)
    } else {
      (trimmed.to_string(), false)
    };
    let clean_pool_id = raw_proxy_pool_id
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToString::to_string);
    let clean_pool_node_id = if clean_pool_id.is_some() {
      raw_proxy_pool_node_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
    } else {
      None
    };
    let proxy_url = if clean_pool_id.is_some() {
      None
    } else {
      platform::parse_account_proxy(raw_proxy_url.unwrap_or_default())?
        .map(|url| platform::format_account_proxy(&url))
    };
    let effective_via_relay = clean_pool_id.is_none()
      && proxy_url.is_some()
      && proxy_via_relay.unwrap_or(false);
    let timezone = platform::parse_account_timezone(raw_timezone.unwrap_or_default())?;
    let mut proxy_raw = proxy_url.clone().unwrap_or_default();

    let cookie_raw_opt = raw_cookies
      .map(|s| s.trim())
      .filter(|s| !s.is_empty());

    let (parsed_cookie_specs, cookie_hint, url_opt, spec_enabled_check) = {
      let spec = resolve_provider(&provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
      if !spec.info.enabled {
        return Err(format!("{} 当前待接入，暂不支持添加内嵌账号", spec.info.name));
      }
      if let Some(raw_ck) = cookie_raw_opt {
        let url = Url::parse(&spec.info.entry_url).map_err(|_| "服务入口地址无效".to_string())?;
        let default_host = url
          .host_str()
          .ok_or_else(|| "服务入口域名无效".to_string())?
          .to_string();
        let specs = platform::parse_imported_cookies(
          raw_ck,
          &default_host,
          &spec.cookie_hosts(),
          (now_ms() / 1000) as i64,
        )?;
        let hint = platform::extract_identity_hint_from_cookies(&specs);
        (Some(specs), hint, Some(url), spec.info.name)
      } else {
        (None, None, None, spec.info.name)
      }
    };
    let _ = spec_enabled_check;

    let (created_key, profile_dir) = {
      let mut locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return Err("请先处理 UUID 归属冲突后再新增账号".to_string());
      }

      let uuid = loop {
        let candidate = Uuid::new_v4().hyphenated().to_string();
        let used_in_accounts = locked.store.accounts.iter().any(|a| a.uuid == candidate);
        let used_in_cleanup = locked.store.pending_cleanup.iter().any(|k| k.uuid == candidate);
        if !used_in_accounts && !used_in_cleanup {
          break candidate;
        }
      };

      let initial_auth = if parsed_cookie_specs.is_some() {
        AuthState::Unknown
      } else {
        AuthState::LoggedOut
      };

      if let Some(ref pid) = clean_pool_id {
        if !locked.store.proxy_pools.iter().any(|p| &p.id == pid) {
          return Err("所选代理池不存在".to_string());
        }
      }

      let new_record = AccountRecord {
        provider_id: provider_id.clone(),
        uuid: uuid.clone(),
        alias,
        created_at_ms: now_ms(),
        auto_alias,
        proxy_url,
        proxy_via_relay: effective_via_relay,
        proxy_pool_id: clean_pool_id.clone(),
        proxy_pool_node_id: clean_pool_node_id.clone(),
        proxy_session_nonce: None,
        timezone,
        avatar_url: None,
        quota_text: None,
        quota_percent: None,
        quota_detail: None,
        auth_state: initial_auth,
        auth_updated_at_ms: if initial_auth == AuthState::Authenticated {
          now_ms()
        } else {
          0
        },
        cookie_expires_at_ms: None,
        cookie_session_only: false,
        lightweight_chat: provider_id.is_xiaodou() || provider_id.is_dot(),
        cue_agents: Vec::new(),
        active_cue_agent_uid: None,
      };
      if new_record.proxy_pool_id.is_some() {
        if let Ok(Some(eff)) = Self::resolve_account_effective_proxy(&locked.store, &new_record) {
          proxy_raw = eff.to_string();
        }
      }
      locked.store.accounts.push(new_record);
      if let Err(err) = locked.persist_metadata() {
        locked.store.accounts.pop();
        return Err(err);
      }
      self.mark_store_dirty();
      locked.selected_provider_id = provider_id.clone();
      let dir = locked.app_data_dir.join("profiles").join(&uuid);
      (AccountKey { provider_id, uuid }, dir)
    };

    if effective_via_relay {
      let _ = self.sync_singbox_runtime(app).await;
    }

    if let (Some(specs), Some(url)) = (parsed_cookie_specs.as_ref(), url_opt.as_ref()) {
      let write_res = self
        .write_imported_cookies_to_store(app, &created_key, url, &proxy_raw, &profile_dir, specs)
        .await;
      let win_cold_summary = match write_res {
        Ok(summary) => summary,
        Err(err) => {
          let mut locked = self.inner.lock().await;
          locked.cookie_identity_hints.remove(&created_key);
          locked
            .store
            .accounts
            .retain(|a| !(a.provider_id == created_key.provider_id && a.uuid == created_key.uuid));
          locked.persist_or_notify(MessageWrites::Unchanged);
          return Err(err);
        }
      };

      if let Some(hint) = cookie_hint {
        let mut locked = self.inner.lock().await;
        locked.cookie_identity_hints.insert(created_key.clone(), hint);
      }

      #[cfg(desktop)]
      if let Some(summary) = win_cold_summary {
        self.apply_cookie_expiry_summary(app, &created_key, summary).await;
      }
      #[cfg(not(desktop))]
      let _ = win_cold_summary;

      if created_key.provider_id.is_xiaodou() || created_key.provider_id.is_dot() {
        let _ = self
          .refresh_lightweight_account_status(app, created_key.clone(), false)
          .await;
      }

      let _ = self.switch_account_internal(app, created_key, false).await?;
      let snap = {
        let mut locked = self.inner.lock().await;
        locked.notice = Some("已通过 Cookie 添加一个账号".to_string());
        Self::snapshot_from_locked(&locked)
      };
      self.emit_snapshot(app, &snap);
      return Ok(snap);
    }

    self.switch_account_internal(app, created_key, false).await
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn test_account_proxy(
    &self,
    app: &AppHandle,
    raw_provider: &str,
    raw_proxy_url: &str,
    account_uuid: Option<&str>,
    proxy_pool_id: Option<&str>,
    proxy_pool_node_id: Option<&str>,
    proxy_via_relay: Option<bool>,
  ) -> Result<ProxyTestResult, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let entry_url = resolve_provider(&provider_id)
      .ok_or_else(|| "未找到对应的服务配置".to_string())?
      .info
      .entry_url;

    let clean_pool_id = proxy_pool_id.map(str::trim).filter(|s| !s.is_empty());
    let pool_probe = if let Some(pool_id) = clean_pool_id {
      let locked = self.inner.lock().await;
      let probe_uuid = account_uuid
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("probe000");
      let alias_opt = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == provider_id && a.uuid == probe_uuid)
        .map(|a| a.alias.clone());
      let resolved = Self::resolve_account_pool_route_candidates(
        &locked.store,
        pool_id,
        probe_uuid,
        provider_id.as_str(),
        alias_opt.as_deref(),
        locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == provider_id && a.uuid == probe_uuid)
          .and_then(|a| a.proxy_session_nonce.as_deref()),
        proxy_pool_node_id,
        true,
      )?;
      let Some((pool_name, candidates, active_idx, pinned, _dynamic_rotating)) = resolved else {
        return Err("所选代理池内没有可用节点（如已勾选订阅节点请先保存代理池）".to_string());
      };
      let (_, node_name, candidate_url) = candidates[active_idx].clone();
      Some((pool_name, node_name, pinned, candidate_url))
    } else {
      None
    };

    if let Some((pool_name, node_name, pinned, candidate_url)) = pool_probe {
      let route_tag = format!(
        "池「{}」· {} ({})",
        pool_name,
        node_name,
        if pinned { "固定" } else { "自动" }
      );
      let proxy_str = candidate_url.to_string();
      let (res, exit_info) = tokio::join!(
        platform::test_account_proxy(&entry_url, &proxy_str),
        platform::probe_proxy_exit_ip(&proxy_str)
      );
      let mut result = res?;
      result.route_label = Some(route_tag.clone());
      if let Some((ip, loc)) = exit_info {
        let loc_part = loc
          .as_ref()
          .map(|l| format!(" ({l})"))
          .unwrap_or_default();
        result.exit_ip = Some(ip.clone());
        result.exit_location = loc;
        result.message = format!("{route_tag} · {} · 出口 {ip}{loc_part}", result.message);
      } else {
        result.message = format!("{route_tag} · {}", result.message);
      }
      return Ok(result);
    }

    let (resolved, probe_session_nonce) = {
      let locked = self.inner.lock().await;
      let acc_match = account_uuid
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|uid| {
          locked
            .store
            .accounts
            .iter()
            .find(|a| a.provider_id == provider_id && a.uuid == uid)
        });
      let nonce = acc_match.and_then(|a| a.proxy_session_nonce.clone());
      let resolved = platform::resolve_proxy_url_template_with_session(
        raw_proxy_url,
        provider_id.as_str(),
        acc_match.map(|a| a.uuid.as_str()).unwrap_or("probe000"),
        acc_match.map(|a| a.alias.as_str()).or(Some("probe")),
        nonce.as_deref(),
        true,
      );
      (resolved, nonce)
    };
    let _ = probe_session_nonce;

    if proxy_via_relay.unwrap_or(false) && !resolved.trim().is_empty() {
      let (relay_spec, enable_ipv6) = {
        let locked = self.inner.lock().await;
        (
          crate::singbox_sidecar::resolve_relay_outbound(
            &locked.store.settings.relay_proxy,
            &locked.store.proxy_pools,
          ),
          locked.store.settings.relay_proxy.enable_ipv6,
        )
      };
      let relay_spec =
        relay_spec.ok_or_else(|| "请先在「代理池」中启用并配置全局前置线路代理".to_string())?;
      return crate::singbox_sidecar::probe_chained_proxy_temp(
        app,
        &relay_spec,
        &resolved,
        &entry_url,
        enable_ipv6,
      )
      .await;
    }

    let (res, exit_info) = tokio::join!(
      platform::test_account_proxy(&entry_url, &resolved),
      platform::probe_proxy_exit_ip(&resolved)
    );
    let mut result = res?;
    if let Some((ip, loc)) = exit_info {
      let loc_part = loc
        .as_ref()
        .map(|l| format!(" ({l})"))
        .unwrap_or_default();
      result.exit_ip = Some(ip.clone());
      result.exit_location = loc;
      result.message = format!("{} · 出口 {ip}{loc_part}", result.message);
    }
    Ok(result)
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn update_account_settings(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
    raw_alias: &str,
    raw_proxy_url: Option<&str>,
    raw_timezone: Option<&str>,
    raw_proxy_pool_id: Option<&str>,
    raw_proxy_pool_node_id: Option<&str>,
    proxy_via_relay: Option<bool>,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let alias = raw_alias.trim();
    if alias.is_empty()
      && raw_timezone.is_none()
      && raw_proxy_pool_id.is_none()
      && (raw_proxy_url.is_none() || !platform::SUPPORTS_ACCOUNT_PROXY)
    {
      return Err("账号别名不能为空".to_string());
    }
    let proxy_update = raw_proxy_url.map(platform::parse_account_proxy).transpose()?;
    let timezone_update = raw_timezone.map(platform::parse_account_timezone).transpose()?;

    let mut locked = self.inner.lock().await;
    let spec = resolve_provider(&provider_id)
      .ok_or_else(|| "未找到对应的服务配置".to_string())?;
    let index = locked
      .store
      .accounts
      .iter()
      .position(|a| a.provider_id == provider_id && a.uuid == uuid)
      .ok_or_else(|| "未找到匹配的账号记录".to_string())?;
    let mut updated = locked.store.accounts[index].clone();
    if !alias.is_empty() {
      updated.alias = alias.to_string();
      updated.auto_alias = false;
    }

    if let Some(raw_pid) = raw_proxy_pool_id {
      let clean_pid = raw_pid.trim();
      if clean_pid.is_empty() {
        updated.proxy_pool_id = None;
        updated.proxy_pool_node_id = None;
        if let Some(proxy) = proxy_update {
          updated.proxy_url = proxy.map(|url| platform::format_account_proxy(&url));
        }
      } else {
        if !locked.store.proxy_pools.iter().any(|p| p.id == clean_pid) {
          return Err("所选代理池不存在".to_string());
        }
        updated.proxy_pool_id = Some(clean_pid.to_string());
        updated.proxy_url = None;
        if let Some(raw_nid) = raw_proxy_pool_node_id {
          let clean_nid = raw_nid.trim();
          updated.proxy_pool_node_id = if clean_nid.is_empty() {
            None
          } else {
            Some(clean_nid.to_string())
          };
        }
      }
    } else if let Some(proxy) = proxy_update {
      updated.proxy_url = proxy.map(|url| platform::format_account_proxy(&url));
      if updated.proxy_url.is_some() {
        updated.proxy_pool_id = None;
        updated.proxy_pool_node_id = None;
      }
    } else if let Some(raw_nid) = raw_proxy_pool_node_id {
      if updated.proxy_pool_id.is_some() {
        let clean_nid = raw_nid.trim();
        updated.proxy_pool_node_id = if clean_nid.is_empty() {
          None
        } else {
          Some(clean_nid.to_string())
        };
      }
    }

    if let Some(via) = proxy_via_relay {
      updated.proxy_via_relay = via && updated.proxy_pool_id.is_none() && updated.proxy_url.is_some();
    } else if updated.proxy_pool_id.is_some() || updated.proxy_url.is_none() {
      updated.proxy_via_relay = false;
    }

    if let Some(tz) = timezone_update {
      updated.timezone = tz;
    }
    let proxy_changed = updated.proxy_url != locked.store.accounts[index].proxy_url
      || updated.proxy_via_relay != locked.store.accounts[index].proxy_via_relay
      || updated.proxy_pool_id != locked.store.accounts[index].proxy_pool_id
      || updated.proxy_pool_node_id != locked.store.accounts[index].proxy_pool_node_id;
    let timezone_changed = updated.timezone != locked.store.accounts[index].timezone;
    if (proxy_changed || timezone_changed) && !locked.conflicts.is_empty() {
      return Err("请先处理 UUID 归属冲突后再修改代理或时区".to_string());
    }
    if updated == locked.store.accounts[index] {
      return Ok(Self::snapshot_from_locked(&locked));
    }
    let previous = std::mem::replace(&mut locked.store.accounts[index], updated);
    if let Err(err) = locked.persist_metadata() {
      locked.store.accounts[index] = previous;
      return Err(err);
    }

    #[cfg(desktop)]
    if proxy_changed || timezone_changed {
      let key = AccountKey {
        provider_id: provider_id.clone(),
        uuid: uuid.clone(),
      };
      let native_stage = Self::uses_native_direct_stage(&locked.store.accounts[index]);
      let was_active = locked.active_slot.as_ref().is_some_and(|slot| slot.account_key == key);
      locked.prewarm_failed.remove(&key);
      if let Some(entry) = locked.warm_pool.remove(&key) {
        Self::close_warm_entry(app, entry);
      }
      if was_active && !native_stage {
        let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.hide_foreground_slot(app, next_seq, &mut locked).await;
        locked.notice = None;
        let account = locked.store.accounts[index].clone();
        let app_data_dir = locked.app_data_dir.clone();
        let view_instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
        drop(locked);
        let _ = self.sync_singbox_runtime(app).await;
        return self
          .open_desktop_session(app, account, app_data_dir, next_seq, view_instance_id, false)
          .await;
      } else {
        Self::apply_desktop_layout_locked(app, &locked);
      }
    }

    if let Some(slot) = &locked.active_slot {
      if slot.committed && slot.account_key.provider_id == provider_id && slot.account_key.uuid == uuid {
        let title = format!("{} · {}", spec.info.short_name, locked.store.accounts[index].alias);
        #[cfg(desktop)]
        if let Some(main_win) = app.get_window("main") {
          let _ = main_win.set_title(&title);
        }
        #[cfg(mobile)]
        {
          let _ = crate::platform::mobile::update_account_title(app, slot.switch_seq, &title).await;
        }
      }
    }

    let snap = Self::snapshot_from_locked(&locked);
    drop(locked);
    if proxy_changed {
      let _ = self.sync_singbox_runtime(app).await;
    }
    Ok(snap)
  }

  pub async fn fetch_subscription_nodes(
    &self,
    source: &str,
  ) -> Result<Vec<SubscriptionNode>, String> {
    crate::singbox_sidecar::fetch_subscription_nodes(source).await
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn save_proxy_pool(
    &self,
    app: &AppHandle,
    pool_id: Option<&str>,
    raw_name: &str,
    raw_proxies: &[String],
    raw_timezone: Option<&str>,
    account_keys: &[AccountKey],
    subscription_url: Option<&str>,
    node_filter: Option<&str>,
    subscription_nodes: Option<Vec<SubscriptionNode>>,
    bypass_tun: bool,
    dynamic_rotating: bool,
    enable_ipv6: Option<bool>,
  ) -> Result<ManagerSnapshot, String> {
    let name = raw_name.trim();
    if name.is_empty() {
      return Err("代理池名称不能为空".to_string());
    }
    let has_nonempty_manual = raw_proxies
      .iter()
      .any(|l| !l.trim().is_empty() && !l.trim().starts_with('#'));
    let sub_nodes = subscription_nodes.unwrap_or_default();
    let has_active_sub = sub_nodes.iter().any(|n| n.enabled);
    if !has_nonempty_manual && !has_active_sub {
      return Err("请至少输入一条有效代理地址，或拉取并勾选至少 1 个订阅节点".to_string());
    }
    let proxies = if has_nonempty_manual {
      Self::expand_proxy_pool_entries(raw_proxies)?
    } else {
      Vec::new()
    };
    #[cfg(mobile)]
    if has_active_sub {
      let effective_ipv6 = if let Some(v) = enable_ipv6 {
        v
      } else {
        self.inner.lock().await.store.settings.relay_proxy.enable_ipv6
      };
      crate::singbox_sidecar::validate_subscription_nodes(&sub_nodes, effective_ipv6).await?;
    }
    let timezone = raw_timezone
      .map(platform::parse_account_timezone)
      .transpose()?
      .flatten();
    let target_set: HashSet<(ProviderId, String)> = account_keys
      .iter()
      .map(|k| (k.provider_id.clone(), k.uuid.clone()))
      .collect();

    let (resolved_id, prev_pool, prev_account_bindings, prev_enable_ipv6, snap) = {
      let mut locked = self.inner.lock().await;
      let resolved_id = pool_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());
      let prev_pool = locked
        .store
        .proxy_pools
        .iter()
        .find(|p| p.id == resolved_id)
        .cloned();
      let prev_enable_ipv6 = locked.store.settings.relay_proxy.enable_ipv6;
      let ipv6_changed = enable_ipv6.is_some_and(|v| v != prev_enable_ipv6);
      if let Some(v) = enable_ipv6 {
        locked.store.settings.relay_proxy.enable_ipv6 = v;
      }

      let clean_sub_url = subscription_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
      let clean_filter = node_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
      let sub_updated_ms = if !sub_nodes.is_empty() {
        Some(now_ms())
      } else {
        None
      };

      let pool = ProxyPool {
        id: resolved_id.clone(),
        name: name.to_string(),
        proxies: proxies.clone(),
        timezone: timezone.clone(),
        subscription_url: clean_sub_url,
        node_filter: clean_filter,
        subscription_nodes: sub_nodes,
        subscription_updated_at_ms: sub_updated_ms,
        bypass_tun,
        dynamic_rotating,
        updated_at_ms: now_ms(),
      };
      let prev_dynamic_rotating = prev_pool.as_ref().map(|p| p.dynamic_rotating);
      if let Some(pos) = locked.store.proxy_pools.iter().position(|p| p.id == resolved_id) {
        locked.store.proxy_pools[pos] = pool;
      } else {
        locked.store.proxy_pools.push(pool);
      }

      let mut affected_keys = Vec::new();
      let mut prev_account_bindings = Vec::new();
      let pool_snapshot = locked
        .store
        .proxy_pools
        .iter()
        .find(|p| p.id == resolved_id)
        .cloned();
      let node_exists_in_pool = |node_id: &str| -> bool {
        let Some(ref pl) = pool_snapshot else {
          return false;
        };
        if let Some(raw_manual) = node_id.strip_prefix("manual:") {
          return pl.proxies.iter().any(|p| p == raw_manual);
        }
        pl.subscription_nodes
          .iter()
          .any(|n| n.enabled && n.id == node_id)
      };
      for acc in &mut locked.store.accounts {
        let key_tuple = (acc.provider_id.clone(), acc.uuid.clone());
        let should_bind = target_set.contains(&key_tuple);
        let was_bound = acc.proxy_pool_id.as_deref() == Some(resolved_id.as_str());
        let orig_binding = (
          acc.provider_id.clone(),
          acc.uuid.clone(),
          acc.proxy_pool_id.clone(),
          acc.proxy_pool_node_id.clone(),
          acc.proxy_url.clone(),
          acc.timezone.clone(),
        );
        let mut modified_fields = false;
        if should_bind {
          let mut changed = false;
          if !was_bound {
            acc.proxy_pool_id = Some(resolved_id.clone());
            acc.proxy_pool_node_id = None;
            acc.proxy_url = None;
            if acc.timezone.is_none() {
              acc.timezone = timezone.clone();
            }
            changed = true;
            modified_fields = true;
          } else if let Some(ref pinned_id) = acc.proxy_pool_node_id {
            if !node_exists_in_pool(pinned_id) {
              acc.proxy_pool_node_id = None;
              changed = true;
              modified_fields = true;
            }
          }
          if !changed && prev_dynamic_rotating.is_some_and(|prev| prev != dynamic_rotating) {
            changed = true;
          }
          if changed || (ipv6_changed && acc.proxy_via_relay) {
            affected_keys.push(AccountKey {
              provider_id: acc.provider_id.clone(),
              uuid: acc.uuid.clone(),
            });
          }
        } else if was_bound {
          acc.proxy_pool_id = None;
          acc.proxy_pool_node_id = None;
          modified_fields = true;
          affected_keys.push(AccountKey {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
          });
        } else if ipv6_changed && acc.proxy_via_relay {
          affected_keys.push(AccountKey {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
          });
        }
        if modified_fields {
          prev_account_bindings.push(orig_binding);
        }
      }

      locked.persist_metadata()?;
      self.mark_store_dirty();

      let evict_urls: Vec<Option<Url>> = locked
        .store
        .accounts
        .iter()
        .filter(|a| {
          a.proxy_pool_id.as_deref() == Some(resolved_id.as_str())
            || affected_keys
              .iter()
              .any(|k| k.provider_id == a.provider_id && k.uuid == a.uuid)
        })
        .map(|a| Self::resolve_account_effective_proxy(&locked.store, a).ok().flatten())
        .collect();
      for u in &evict_urls {
        crate::protocol_client::evict_protocol_http_client(u.as_ref());
      }

      #[cfg(desktop)]
      for key in affected_keys {
        locked.prewarm_failed.remove(&key);
        if let Some(entry) = locked.warm_pool.remove(&key) {
          Self::close_warm_entry(app, entry);
        }
      }
      #[cfg(not(desktop))]
      let _ = app;

      let snap = Self::snapshot_from_locked(&locked);
      (
        resolved_id,
        prev_pool,
        prev_account_bindings,
        prev_enable_ipv6,
        snap,
      )
    };

    if let Err(err) = self.sync_singbox_runtime(app).await {
      let rollback_snap = {
        let mut locked = self.inner.lock().await;
        if let Some(old_pool) = prev_pool {
          if let Some(pos) = locked.store.proxy_pools.iter().position(|p| p.id == resolved_id) {
            locked.store.proxy_pools[pos] = old_pool;
          } else {
            locked.store.proxy_pools.push(old_pool);
          }
        } else {
          locked.store.proxy_pools.retain(|p| p.id != resolved_id);
        }
        locked.store.settings.relay_proxy.enable_ipv6 = prev_enable_ipv6;
        for (pid, uuid, old_pool_id, old_node_id, old_proxy_url, old_tz) in prev_account_bindings {
          if let Some(acc) = locked
            .store
            .accounts
            .iter_mut()
            .find(|a| a.provider_id == pid && a.uuid == uuid)
          {
            acc.proxy_pool_id = old_pool_id;
            acc.proxy_pool_node_id = old_node_id;
            acc.proxy_url = old_proxy_url;
            acc.timezone = old_tz;
          }
        }
        locked.persist_or_notify(MessageWrites::Unchanged);
        Self::snapshot_from_locked(&locked)
      };
      let _ = self.sync_singbox_runtime(app).await;
      self.emit_snapshot(app, &rollback_snap);
      return Err(err);
    }
    #[cfg(desktop)]
    {
      let locked = self.inner.lock().await;
      Self::sync_bound_pool_routes(&locked.store, &resolved_id);
    }
    #[cfg(mobile)]
    let _ = resolved_id;
    Ok(snap)
  }

  pub async fn rotate_account_proxy_session(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id =
      ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let next_nonce: String = Uuid::new_v4().simple().to_string().chars().take(10).collect();

    let mut locked = self.inner.lock().await;
    let index = locked
      .store
      .accounts
      .iter()
      .position(|a| a.provider_id == provider_id && a.uuid == uuid)
      .ok_or_else(|| "未找到匹配的账号记录".to_string())?;

    let old_effective = Self::resolve_account_effective_proxy(&locked.store, &locked.store.accounts[index])
      .ok()
      .flatten();
    locked.store.accounts[index].proxy_session_nonce = Some(next_nonce);
    let alias = locked.store.accounts[index].alias.clone();

    locked.persist_metadata()?;
    self.mark_store_dirty();

    crate::protocol_client::evict_protocol_http_client(old_effective.as_ref());
    if let Some(ref pid) = locked.store.accounts[index].proxy_pool_id.clone() {
      Self::sync_bound_pool_routes(&locked.store, pid);
    } else if let Ok(Some(new_eff)) =
      Self::resolve_account_effective_proxy(&locked.store, &locked.store.accounts[index])
    {
      crate::protocol_client::evict_protocol_http_client(Some(&new_eff));
    }

    let notice_text = format!("已为「{alias}」刷新代理会话 IP");
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };

    #[cfg(desktop)]
    {
      let native_stage = Self::uses_native_direct_stage(&locked.store.accounts[index]);
      let was_active = locked
        .active_slot
        .as_ref()
        .is_some_and(|slot| slot.account_key == key);
      locked.prewarm_failed.remove(&key);
      if let Some(entry) = locked.warm_pool.remove(&key) {
        Self::close_warm_entry(app, entry);
      }
      if was_active && !native_stage {
        let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.hide_foreground_slot(app, next_seq, &mut locked).await;
        locked.notice = Some(notice_text);
        let account = locked.store.accounts[index].clone();
        let app_data_dir = locked.app_data_dir.clone();
        let view_instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
        drop(locked);
        let _ = self.sync_singbox_runtime(app).await;
        return self
          .open_desktop_session(app, account, app_data_dir, next_seq, view_instance_id, false)
          .await;
      }
      Self::apply_desktop_layout_locked(app, &locked);
    }
    #[cfg(not(desktop))]
    let _ = (&key, app);

    locked.notice = Some(notice_text);
    Ok(Self::snapshot_from_locked(&locked))
  }

  pub async fn delete_proxy_pool(
    &self,
    app: &AppHandle,
    pool_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let snap = {
      let mut locked = self.inner.lock().await;
      locked.store.proxy_pools.retain(|p| p.id != pool_id);
      if locked.store.settings.relay_proxy.pool_id.as_deref() == Some(pool_id) {
        locked.store.settings.relay_proxy.pool_id = None;
        locked.store.settings.relay_proxy.node_id = None;
        if locked
          .store
          .settings
          .relay_proxy
          .manual_url
          .as_deref()
          .is_none_or(|s| s.trim().is_empty())
        {
          locked.store.settings.relay_proxy.enabled = false;
        }
      }
      let mut affected_keys = Vec::new();
      for acc in &mut locked.store.accounts {
        if acc.proxy_pool_id.as_deref() == Some(pool_id) {
          acc.proxy_pool_id = None;
          acc.proxy_pool_node_id = None;
          affected_keys.push(AccountKey {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
          });
        }
      }
      locked.persist_metadata()?;
      self.mark_store_dirty();
      #[cfg(desktop)]
      for key in affected_keys {
        locked.prewarm_failed.remove(&key);
        if let Some(entry) = locked.warm_pool.remove(&key) {
          Self::close_warm_entry(app, entry);
        }
      }
      #[cfg(not(desktop))]
      let _ = app;
      Self::snapshot_from_locked(&locked)
    };

    let _ = self.sync_singbox_runtime(app).await;
    Ok(snap)
  }

  pub async fn update_relay_proxy_settings(
    &self,
    app: &AppHandle,
    enabled: bool,
    pool_id: Option<&str>,
    node_id: Option<&str>,
    manual_url: Option<&str>,
    bypass_tun: Option<bool>,
    enable_ipv6: Option<bool>,
  ) -> Result<ManagerSnapshot, String> {
    let clean_pool_id = pool_id
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToString::to_string);
    let clean_node_id = if clean_pool_id.is_some() {
      node_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
    } else {
      None
    };
    let clean_manual_url = if let Some(raw) = manual_url.map(str::trim).filter(|s| !s.is_empty()) {
      let parsed = platform::parse_account_proxy(raw)?
        .ok_or_else(|| "前置线路代理地址无效".to_string())?;
      Some(platform::format_account_proxy(&parsed))
    } else {
      None
    };

    if enabled && clean_pool_id.is_none() && clean_manual_url.is_none() {
      return Err("启用前置线路中转时，请选择代理池节点或填写有效代理地址".to_string());
    }

    let snap = {
      let mut locked = self.inner.lock().await;
      if let Some(ref pid) = clean_pool_id {
        if !locked.store.proxy_pools.iter().any(|p| &p.id == pid) {
          return Err("所选前置代理池不存在".to_string());
        }
      }
      let next_bypass = bypass_tun.unwrap_or(locked.store.settings.relay_proxy.bypass_tun);
      let next_ipv6 = enable_ipv6.unwrap_or(locked.store.settings.relay_proxy.enable_ipv6);
      let next_cfg = crate::storage::RelayProxyConfig {
        enabled,
        pool_id: clean_pool_id,
        node_id: clean_node_id,
        manual_url: clean_manual_url,
        bypass_tun: next_bypass,
        enable_ipv6: next_ipv6,
      };
      if enabled
        && crate::singbox_sidecar::resolve_relay_outbound(&next_cfg, &locked.store.proxy_pools)
          .is_none()
      {
        return Err("所选前置线路节点无效或当前代理池暂无可用节点".to_string());
      }
      let prev = locked.store.settings.relay_proxy.clone();
      locked.store.settings.relay_proxy = next_cfg;
      if let Err(err) = locked.persist_metadata() {
        locked.store.settings.relay_proxy = prev;
        return Err(err);
      }
      self.mark_store_dirty();
      #[cfg(desktop)]
      {
        let affected_keys: Vec<AccountKey> = locked
          .store
          .accounts
          .iter()
          .filter(|a| a.proxy_via_relay)
          .map(|a| AccountKey {
            provider_id: a.provider_id.clone(),
            uuid: a.uuid.clone(),
          })
          .collect();
        for key in affected_keys {
          locked.prewarm_failed.remove(&key);
          if let Some(entry) = locked.warm_pool.remove(&key) {
            Self::close_warm_entry(app, entry);
          }
        }
      }
      locked.notice = Some(if enabled {
        "已保存并启用全局前置线路中转代理".to_string()
      } else {
        "已关闭全局前置线路中转代理".to_string()
      });
      Self::snapshot_from_locked(&locked)
    };

    self.sync_singbox_runtime(app).await?;
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn test_proxy_pool(
    &self,
    app: &AppHandle,
    raw_provider: &str,
    raw_proxies: &[String],
    subscription_nodes: Option<Vec<SubscriptionNode>>,
    bypass_tun: bool,
    enable_ipv6: Option<bool>,
  ) -> Result<Vec<ProxyPoolNodeTestResult>, String> {
    let has_nonempty_manual = raw_proxies
      .iter()
      .any(|l| !l.trim().is_empty() && !l.trim().starts_with('#'));
    let sub_nodes = subscription_nodes.unwrap_or_default();
    let has_active_sub = sub_nodes.iter().any(|n| n.enabled);
    if !has_nonempty_manual && !has_active_sub {
      return Err("请至少输入一条有效代理地址或勾选至少 1 个订阅节点".to_string());
    }
    let effective_ipv6 = if let Some(v) = enable_ipv6 {
      v
    } else {
      self.inner.lock().await.store.settings.relay_proxy.enable_ipv6
    };
    #[cfg(mobile)]
    crate::singbox_sidecar::validate_subscription_nodes(&sub_nodes, effective_ipv6).await?;
    let proxies = if has_nonempty_manual {
      Self::expand_proxy_pool_entries(raw_proxies)?
    } else {
      Vec::new()
    };
    let provider_id =
      ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let pid_str = provider_id.as_str().to_string();
    let sem = Arc::new(tokio::sync::Semaphore::new(12));
    let mut tasks = Vec::with_capacity(proxies.len());
    for proxy in proxies {
      let resolved = platform::resolve_proxy_url_template(&proxy, &pid_str, "probe000", Some("probe"));
      let permit_sem = Arc::clone(&sem);
      tasks.push(tokio::spawn(async move {
        let _permit = permit_sem.acquire_owned().await;
        match platform::test_proxy_node_latency(&resolved).await {
          Ok(res) => ProxyPoolNodeTestResult {
            node_id: None,
            proxy,
            ok: res.ok,
            latency_ms: res.latency_ms,
            message: res.message,
          },
          Err(err) => ProxyPoolNodeTestResult {
            node_id: None,
            proxy,
            ok: false,
            latency_ms: 0,
            message: err,
          },
        }
      }));
    }
    let mut results = Vec::with_capacity(tasks.len());
    for task in tasks {
      if let Ok(item) = task.await {
        results.push(item);
      }
    }

    if has_active_sub {
      let sub_res = crate::singbox_sidecar::test_subscription_nodes_temp(
        app,
        &sub_nodes,
        bypass_tun,
        effective_ipv6,
      )
      .await?;
      for (node_id, label, outcome) in sub_res {
        match outcome {
          Ok((ms, msg)) => results.push(ProxyPoolNodeTestResult {
            node_id: Some(node_id),
            proxy: label,
            ok: true,
            latency_ms: ms,
            message: msg,
          }),
          Err(err) => results.push(ProxyPoolNodeTestResult {
            node_id: Some(node_id),
            proxy: label,
            ok: false,
            latency_ms: 0,
            message: err,
          }),
        }
      }
    }
    Ok(results)
  }

  pub async fn check_accounts_proxy_health(
    &self,
    raw_provider: &str,
  ) -> Result<Vec<AccountProxyHealthResult>, String> {
    let provider_id =
      ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let spec = resolve_provider(&provider_id)
      .ok_or_else(|| "未找到对应的服务配置".to_string())?;
    let entry_url = spec.info.entry_url;

    let (accounts, pools, relay_enabled) = {
      let locked = self.inner.lock().await;
      let accs = locked
        .store
        .accounts
        .iter()
        .filter(|a| a.provider_id == provider_id)
        .cloned()
        .collect::<Vec<_>>();
      (
        accs,
        locked.store.proxy_pools.clone(),
        locked.store.settings.relay_proxy.enabled,
      )
    };

    let mut unique_proxies = HashSet::new();
    for acc in &accounts {
      if let Some(pid) = acc.proxy_pool_id.as_deref() {
        if let Some(pool) = pools.iter().find(|p| p.id == pid) {
          for p in &pool.proxies {
            unique_proxies.insert(platform::resolve_proxy_url_template_with_session(
              p,
              acc.provider_id.as_str(),
              &acc.uuid,
              Some(&acc.alias),
              acc.proxy_session_nonce.as_deref(),
              true,
            ));
          }
          for u in crate::singbox_sidecar::get_pool_local_proxies(&pool.id) {
            unique_proxies.insert(u.to_string());
          }
          continue;
        }
      }
      if acc.proxy_pool_id.is_none() && acc.proxy_via_relay && relay_enabled {
        if let Some(chained) = crate::singbox_sidecar::get_chained_account_proxy(&acc.uuid) {
          unique_proxies.insert(chained.to_string());
          continue;
        }
      }
      if let Some(p) = acc.proxy_url.as_deref() {
        unique_proxies.insert(platform::resolve_proxy_url_template_with_session(
          p,
          acc.provider_id.as_str(),
          &acc.uuid,
          Some(&acc.alias),
          acc.proxy_session_nonce.as_deref(),
          true,
        ));
      }
    }

    let mut tasks = Vec::with_capacity(unique_proxies.len());
    #[cfg(mobile)]
    let health_limit = Arc::new(tokio::sync::Semaphore::new(8));
    for proxy in unique_proxies {
      let target = entry_url.clone();
      #[cfg(mobile)]
      let health_limit = Arc::clone(&health_limit);
      tasks.push(tokio::spawn(async move {
        #[cfg(mobile)]
        let _permit = health_limit.acquire_owned().await;
        let res = match platform::test_account_proxy(&target, &proxy).await {
          Ok(r) => (r.ok, Some(r.latency_ms), r.message),
          Err(e) => (false, None, e),
        };
        (proxy, res)
      }));
    }

    let mut result_map: HashMap<String, (bool, Option<u64>, String)> = HashMap::new();
    for task in tasks {
      if let Ok((proxy, res)) = task.await {
        result_map.insert(proxy, res);
      }
    }

    let mut out = Vec::with_capacity(accounts.len());
    for acc in accounts {
      if let Some(pid) = acc.proxy_pool_id.as_deref() {
        if let Some(pool) = pools.iter().find(|p| p.id == pid) {
          let sb_nodes = crate::singbox_sidecar::get_pool_local_nodes(&pool.id);
          if let Some(node_id) = acc
            .proxy_pool_node_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
          {
            let (matched_name, proxy_key) = if let Some(manual_raw) = node_id.strip_prefix("manual:") {
              if pool.proxies.iter().any(|p| p == manual_raw) {
                let resolved = platform::resolve_proxy_url_template_with_session(
                  manual_raw,
                  acc.provider_id.as_str(),
                  &acc.uuid,
                  Some(&acc.alias),
                  acc.proxy_session_nonce.as_deref(),
                  true,
                );
                (Some(manual_raw.to_string()), Some(resolved))
              } else {
                (None, None)
              }
            } else {
              let node = sb_nodes.iter().find(|n| n.node_id == node_id);
              (
                node.map(|n| n.name.clone()),
                node.map(|n| n.url.to_string()),
              )
            };
            let (ok, latency_ms, message) = proxy_key
              .as_deref()
              .and_then(|k| result_map.get(k))
              .cloned()
              .unwrap_or((false, None, "绑定的代理池或指定节点不可用".to_string()));
            out.push(AccountProxyHealthResult {
              provider_id: acc.provider_id,
              uuid: acc.uuid,
              configured: true,
              ok,
              latency_ms,
              message,
              route_label: matched_name.map(|name| format!("{} · {} (固定)", pool.name, name)),
            });
            continue;
          }
          let mut best_ms: Option<u64> = None;
          let mut ok_count = 0usize;
          let mut total_nodes = pool.proxies.len();
          let mut first_err = None;
          for p in &pool.proxies {
            let resolved_p = platform::resolve_proxy_url_template_with_session(
              p,
              acc.provider_id.as_str(),
              &acc.uuid,
              Some(&acc.alias),
              acc.proxy_session_nonce.as_deref(),
              true,
            );
            if let Some((ok, ms, msg)) = result_map.get(&resolved_p) {
              if *ok {
                ok_count += 1;
                if let Some(m) = ms {
                  best_ms = Some(best_ms.map_or(*m, |prev| prev.min(*m)));
                }
              } else if first_err.is_none() {
                first_err = Some(msg.clone());
              }
            }
          }
          let mut ordered_names: Vec<String> =
            Vec::with_capacity(pool.proxies.len() + sb_nodes.len());
          let mut ordered_ids: Vec<String> =
            Vec::with_capacity(pool.proxies.len() + sb_nodes.len());
          for p in &pool.proxies {
            ordered_ids.push(format!("manual:{p}"));
            ordered_names.push(p.clone());
          }
          for n in &sb_nodes {
            ordered_ids.push(n.node_id.clone());
            ordered_names.push(n.name.clone());
            if let Some((ok, ms, msg)) = result_map.get(n.url.as_str()) {
              if *ok {
                ok_count += 1;
                if let Some(m) = ms {
                  best_ms = Some(best_ms.map_or(*m, |prev| prev.min(*m)));
                }
              } else if first_err.is_none() {
                first_err = Some(msg.clone());
              }
            }
          }
          total_nodes += sb_nodes.len();
          let route_label = if ordered_names.is_empty() {
            None
          } else {
            let clean_pref = acc
              .proxy_pool_node_id
              .as_deref()
              .map(str::trim)
              .filter(|s| !s.is_empty());
            let (idx, pinned) = match clean_pref.and_then(|pref| {
              ordered_ids.iter().position(|id| id == pref)
            }) {
              Some(i) => (i, true),
              None => (
                crate::proxy_bridge::hash_pool_node_index(&acc.uuid, ordered_names.len()),
                false,
              ),
            };
            Some(format!(
              "{} · {} ({})",
              pool.name,
              ordered_names[idx],
              if pinned { "固定" } else { "自动" }
            ))
          };
          let ok = ok_count > 0;
          let route_prefix = route_label
            .as_ref()
            .map(|r| format!("[{r}] "))
            .unwrap_or_default();
          let message = if ok {
            format!(
              "{route_prefix}代理池「{}」可用 ({}/{} 节点 · {}ms)",
              pool.name,
              ok_count,
              total_nodes,
              best_ms.unwrap_or(0)
            )
          } else {
            format!(
              "{route_prefix}代理池「{}」全部节点不可用：{}",
              pool.name,
              first_err.unwrap_or_else(|| "连接失败".to_string())
            )
          };
          out.push(AccountProxyHealthResult {
            provider_id: acc.provider_id,
            uuid: acc.uuid,
            configured: true,
            ok,
            latency_ms: best_ms,
            message,
            route_label,
          });
          continue;
        }
      }
      if acc.proxy_pool_id.is_none() && acc.proxy_via_relay && relay_enabled {
        if let Some(chained) = crate::singbox_sidecar::get_chained_account_proxy(&acc.uuid) {
          let (ok, latency_ms, message) = result_map
            .get(chained.as_str())
            .cloned()
            .unwrap_or((false, None, "中转链式代理未检测到状态".to_string()));
          out.push(AccountProxyHealthResult {
            provider_id: acc.provider_id,
            uuid: acc.uuid,
            configured: true,
            ok,
            latency_ms,
            message,
            route_label: Some("中转 → 落地代理".to_string()),
          });
          continue;
        }
      }
      if let Some(raw_proxy) = acc.proxy_url.as_deref() {
        let resolved_single = platform::resolve_proxy_url_template_with_session(
          raw_proxy,
          acc.provider_id.as_str(),
          &acc.uuid,
          Some(&acc.alias),
          acc.proxy_session_nonce.as_deref(),
          true,
        );
        let (ok, latency_ms, message) = result_map
          .get(&resolved_single)
          .cloned()
          .unwrap_or((false, None, "未检测到代理状态".to_string()));
        out.push(AccountProxyHealthResult {
          provider_id: acc.provider_id,
          uuid: acc.uuid,
          configured: true,
          ok,
          latency_ms,
          message,
          route_label: None,
        });
      } else {
        out.push(AccountProxyHealthResult {
          provider_id: acc.provider_id,
          uuid: acc.uuid,
          configured: false,
          ok: true,
          latency_ms: None,
          message: "未配置独立代理（使用系统网络）".to_string(),
          route_label: None,
        });
      }
    }
    Ok(out)
  }

  pub async fn copy_account_cookie(
    &self,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<(), String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid,
    };
    let locked = self.inner.lock().await;
    if !locked.conflicts.is_empty() {
      return Err("存在 UUID 归属冲突，请先完成归属裁决".to_string());
    }
    if locked.store.pending_cleanup.contains(&key)
      || !locked.store.accounts.iter().any(|account| {
        account.provider_id == key.provider_id && account.uuid == key.uuid
      })
    {
      return Err("账号归属核对失败，未找到可用的账号".to_string());
    }
    let spec = resolve_provider(&provider_id)
      .ok_or_else(|| "未找到对应的服务配置".to_string())?;
    if !spec.info.enabled {
      return Err("该服务尚未开放应用内嵌".to_string());
    }
    let url = Url::parse(&spec.info.entry_url).map_err(|_| "服务入口地址无效".to_string())?;

    #[cfg(target_os = "macos")]
    {
      drop(locked);
      let uuid = Uuid::parse_str(&key.uuid).map_err(|_| "账号资料标识无效".to_string())?;
      let specs =
        platform::read_macos_cookie_specs_for_hosts(app, uuid, spec.cookie_hosts()).await?;
      if specs.is_empty() {
        return Err("该账号暂无可复制的 Cookie，请先登录".to_string());
      }
      if let Ok((_, summary)) = platform::read_macos_cookies_for_url(app, uuid, url).await {
        self.apply_cookie_expiry_summary(app, &key, summary).await;
      }
      let json = platform::format_exported_cookies_json(&specs, (now_ms() / 1000) as i64);
      platform::write_cookie_clipboard(app, json).await
    }
    #[cfg(windows)]
    {
      let allowed_hosts = spec.cookie_hosts();
      drop(locked);
      let specs_res = self
        .read_windows_cookie_specs_for_hosts(app, &key, allowed_hosts)
        .await;
      let summary_res = self.read_windows_cookies_for_url(app, &key, url).await;
      let specs = specs_res?;
      if specs.is_empty() {
        return Err("该账号暂无可复制的 Cookie，请先登录".to_string());
      }
      if let Ok((_, summary)) = summary_res {
        self.apply_cookie_expiry_summary(app, &key, summary).await;
      }
      let json = platform::format_exported_cookies_json(&specs, (now_ms() / 1000) as i64);
      platform::write_cookie_clipboard(app, json).await
    }
    #[cfg(mobile)]
    {
      drop(locked);
      let urls = Self::collect_provider_cookie_urls(&spec)
        .into_iter()
        .map(|u| u.to_string())
        .collect::<Vec<_>>();
      let mobile_specs = platform::mobile::export_profile_cookies(
        app,
        &key.uuid,
        spec.cookie_hosts(),
        urls,
      )
      .await?;
      if mobile_specs.is_empty() {
        return Err("该账号暂无可复制的 Cookie，请先登录".to_string());
      }
      let specs: Vec<platform::ImportedCookieSpec> = mobile_specs
        .into_iter()
        .map(|c| platform::ImportedCookieSpec {
          name: c.name,
          value: c.value,
          domain: c.domain,
          path: c.path,
          secure: c.secure,
          http_only: c.http_only,
          same_site: c.same_site,
          max_age_secs: c.max_age_secs,
        })
        .collect();
      let json = platform::format_exported_cookies_json(&specs, (now_ms() / 1000) as i64);
      platform::mobile::copy_profile_cookie(app, &key.uuid, url.as_str(), Some(json)).await
    }
    #[cfg(not(any(target_os = "macos", windows, mobile)))]
    {
      drop(locked);
      let _ = (app, url);
      Err("当前平台不支持复制 Cookie".to_string())
    }
  }

  pub(super) fn invalidate_windows_protocol_cookie_cache(&self, key: &AccountKey) {
    #[cfg(windows)]
    {
      if let Ok(mut cache) = self.windows_protocol_cookie_cache.lock() {
        cache.remove(key);
      }
    }
    #[cfg(not(windows))]
    {
      let _ = key;
    }
  }

  #[cfg(windows)]
  pub(super) async fn read_windows_webview_cookies(
    webview: tauri::Webview,
    url: Url,
  ) -> Result<(String, platform::CookieExpirySummary), String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
      let current_ms = now_ms();
      let cookies = webview
        .cookies_for_url(url)
        .map_err(|_| "读取账号 Cookie 失败".to_string())?;
      let mut pairs = Vec::with_capacity(cookies.len());
      let mut metas = Vec::with_capacity(cookies.len());
      for cookie in &cookies {
        let (session_only, expires_at_ms) = match cookie.expires_datetime() {
          None => (true, None),
          Some(dt) => match platform::unix_secs_i64_to_ms(dt.unix_timestamp()) {
            Some(exp) if exp > current_ms => (false, Some(exp)),
            _ => continue,
          },
        };
        let name = cookie.name().to_string();
        metas.push(platform::CookieMeta {
          name: name.clone(),
          http_only: cookie.http_only().unwrap_or(false),
          session_only,
          expires_at_ms,
        });
        pairs.push(format!("{}={}", cookie.name(), cookie.value()));
      }
      let header = pairs.join("; ");
      let summary = platform::summarize_cookie_expiry(&metas, current_ms);
      Ok((header, summary))
    });
    tokio::time::timeout(std::time::Duration::from_secs(12), task)
      .await
      .map_err(|_| "读取账号 Cookie 超时".to_string())?
      .map_err(|_| "读取账号 Cookie 中断".to_string())?
  }

  #[cfg(windows)]
  pub(super) async fn resolve_or_create_windows_cookie_webview(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    label_prefix: &str,
  ) -> Result<Option<(PathBuf, Uuid, tauri::Webview, Option<tokio::sync::OwnedSemaphorePermit>)>, String> {
    let uuid = Uuid::parse_str(&key.uuid).map_err(|_| "账号资料标识无效".to_string())?;
    let (profile_dir, existing, proxy) = {
      let locked = self.inner.lock().await;
      let p_dir = locked.app_data_dir.join("profiles").join(&key.uuid);
      let existing_wv = locked
        .warm_pool
        .get(key)
        .and_then(|entry| app.get_webview(&entry.webview_label));
      let proxy_opt = if existing_wv.is_some() {
        None
      } else {
        let account = locked
          .store
          .accounts
          .iter()
          .find(|account| account.provider_id == key.provider_id && account.uuid == key.uuid)
          .ok_or_else(|| "未找到可用的账号".to_string())?;
        Self::resolve_account_effective_proxy(&locked.store, account)?
      };
      (p_dir, existing_wv, proxy_opt)
    };

    if let Some(webview) = existing {
      return Ok(Some((profile_dir, uuid, webview, None)));
    }
    if !profile_dir.is_dir() {
      return Ok(None);
    }

    let permit = Arc::clone(&self.windows_cookie_read_semaphore)
      .acquire_owned()
      .await
      .map_err(|_| "Cookie 读取队列不可用".to_string())?;
    {
      let locked = self.inner.lock().await;
      if let Some(webview) = locked
        .warm_pool
        .get(key)
        .and_then(|entry| app.get_webview(&entry.webview_label))
      {
        return Ok(Some((profile_dir, uuid, webview, None)));
      }
    }

    let window = app.get_window("main").ok_or_else(|| "主窗口不存在".to_string())?;
    let (position, size) = Self::initial_hidden_child_rect(&window);
    let instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
    let webview = platform::create_windows_account_webview(&window, &profile_dir, position, size, || {
      let builder = tauri::webview::WebviewBuilder::new(
        format!("{label_prefix}-{instance_id}"),
        tauri::WebviewUrl::External("about:blank".parse().expect("valid blank url")),
      )
      .data_directory(profile_dir.clone())
      .on_navigation(|url| url.as_str() == "about:blank")
      .focused(false);
      platform::with_windows_account_proxy(builder, proxy.as_ref(), &app.config().identifier)
    }).await?;
    let _ = webview.hide();
    Ok(Some((profile_dir, uuid, webview, Some(permit))))
  }

  #[cfg(windows)]
  pub(super) async fn read_windows_cookies_for_url(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    url: Url,
  ) -> Result<(String, platform::CookieExpirySummary), String> {
    let Some((profile_dir, uuid, webview, permit)) = self
      .resolve_or_create_windows_cookie_webview(app, key, "cookie")
      .await?
    else {
      return Err("该账号暂无可复制的 Cookie，请先登录".to_string());
    };

    let result = async {
      platform::verify_desktop_profile_binding(&webview, uuid, &profile_dir).await?;
      Self::read_windows_webview_cookies(webview.clone(), url).await
    }
    .await;
    if permit.is_some() {
      let _ = webview.close();
    }
    drop(permit);
    result
  }

  #[cfg(windows)]
  pub(super) async fn read_windows_cookie_specs_for_hosts(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    allowed_hosts: Vec<String>,
  ) -> Result<Vec<platform::ImportedCookieSpec>, String> {
    let Some((profile_dir, uuid, webview, permit)) = self
      .resolve_or_create_windows_cookie_webview(app, key, "sync-cookie")
      .await?
    else {
      return Ok(Vec::new());
    };

    let result = async {
      platform::verify_desktop_profile_binding(&webview, uuid, &profile_dir).await?;
      platform::read_windows_cookie_specs(&webview, allowed_hosts).await
    }
    .await;

    if permit.is_some() {
      let _ = webview.close();
    }
    drop(permit);
    result
  }

  pub(super) async fn write_imported_cookies_to_store(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    url: &Url,
    proxy_raw: &str,
    profile_dir: &Path,
    specs: &[platform::ImportedCookieSpec],
  ) -> Result<Option<platform::CookieExpirySummary>, String> {
    // 豆包/Cue 兜底落盘（见 save_cookie_specs_file）：先存再写 WebView，
    // WebView 没落盘时读取走这份，不再报「未读到任何 Cookie」或刚导入就掉线。
    if key.provider_id.is_xiaodou() {
      Self::save_cookie_specs_file(profile_dir, "xiaodou-cookies.json", specs);
    } else if key.provider_id.is_cue() {
      Self::save_cookie_specs_file(profile_dir, "cue-cookies.json", specs);
    }
    #[cfg(target_os = "macos")]
    {
      let _ = (url, proxy_raw, profile_dir);
      let parsed_uuid = Uuid::parse_str(&key.uuid).map_err(|_| "账号资料标识无效".to_string())?;
      platform::write_macos_cookies_to_store(app, parsed_uuid, specs).await?;
      return Ok(None);
    }

    #[cfg(all(desktop, not(target_os = "macos")))]
    {
      let _ = url;
      let parsed_uuid = Uuid::parse_str(&key.uuid).map_err(|_| "账号资料标识无效".to_string())?;
      #[cfg(not(windows))]
      let tauri_cookies = specs
        .iter()
        .map(platform::imported_cookie_to_tauri)
        .collect::<Result<Vec<_>, _>>()?;

      let existing_wv = {
        let locked = self.inner.lock().await;
        locked
          .warm_pool
          .get(key)
          .and_then(|entry| app.get_webview(&entry.webview_label))
      };

      let (wv, created_temp) = match existing_wv {
        Some(wv) => (wv, false),
        None => {
          let proxy = platform::parse_account_proxy(proxy_raw)?;
          let window = app.get_window("main").ok_or_else(|| "主窗口不存在".to_string())?;
          let instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
          let build = || tauri::webview::WebviewBuilder::new(
            format!("cookie-import-{instance_id}"),
            tauri::WebviewUrl::External("about:blank".parse().expect("valid blank url")),
          )
          .on_navigation(|nav_url| nav_url.as_str() == "about:blank")
          .focused(false)
          .data_directory(profile_dir.to_path_buf());
          let (position, size) = Self::initial_hidden_child_rect(&window);
          #[cfg(windows)]
          let temp_wv = platform::create_windows_account_webview(&window, profile_dir, position, size, || {
            platform::with_windows_account_proxy(build(), proxy.as_ref(), &app.config().identifier)
          }).await?;
          #[cfg(not(windows))]
          let temp_wv = window
            .add_child(build(), position, size)
            .map_err(|_| "无法创建 Cookie 导入视图，请重试".to_string())?;
          let _ = temp_wv.hide();
          (temp_wv, true)
        }
      };

      let apply_res: Result<Option<platform::CookieExpirySummary>, String> = async {
        platform::verify_desktop_profile_binding(&wv, parsed_uuid, profile_dir).await?;
        #[cfg(windows)]
        platform::write_windows_cookie_specs(&wv, specs, url.as_str()).await?;
        #[cfg(not(windows))]
        for cookie in tauri_cookies {
          wv.set_cookie(cookie)
            .map_err(|err| format!("写入 Cookie 失败: {err}"))?;
        }
        // 冷导入临时视图关闭前多等落盘，避免异步提交未完成丢登录态。
        tokio::time::sleep(std::time::Duration::from_millis(if created_temp { 2000 } else { 350 })).await;
        #[cfg(windows)]
        {
          if created_temp {
            if let Ok((_, summary)) = Self::read_windows_webview_cookies(wv.clone(), url.clone()).await
            {
              return Ok(Some(summary));
            }
          }
        }
        Ok(None)
      }
      .await;

      if created_temp {
        let _ = wv.close();
      }
      if apply_res.is_ok() {
        self.invalidate_windows_protocol_cookie_cache(key);
      }
      apply_res
    }

    #[cfg(mobile)]
    {
      let _ = (self, proxy_raw, profile_dir);
      let headers = specs
        .iter()
        .map(platform::imported_cookie_to_set_cookie_header)
        .collect::<Vec<_>>();
      let mobile_specs = specs
        .iter()
        .map(|s| platform::mobile::MobileImportedCookie {
          name: s.name.clone(),
          value: s.value.clone(),
          domain: s.domain.clone(),
          path: s.path.clone(),
          secure: s.secure,
          http_only: s.http_only,
          same_site: s.same_site.clone(),
          max_age_secs: s.max_age_secs,
        })
        .collect::<Vec<_>>();
      platform::mobile::import_profile_cookies(
        app,
        &key.uuid,
        url.as_str(),
        headers,
        mobile_specs,
      )
      .await?;
      self.invalidate_windows_protocol_cookie_cache(key);
      Ok(None)
    }

    #[cfg(not(any(desktop, mobile)))]
    {
      let _ = (self, app, key, url, proxy_raw, profile_dir, specs);
      Err("当前平台不支持导入 Cookie".to_string())
    }
  }

  pub async fn import_account_cookies(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
    raw_cookies: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };

    let (spec, url, default_host, proxy_raw, profile_dir) = {
      let locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return Err("存在 UUID 归属冲突，请先完成归属裁决".to_string());
      }
      if locked.store.pending_cleanup.contains(&key) {
        return Err("该账号正在清理缓存，请稍后再试".to_string());
      }
      let account = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .ok_or_else(|| "未找到对应的账号记录".to_string())?;
      let spec = resolve_provider(&provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
      if !spec.info.enabled {
        return Err("该服务尚未开放应用内嵌".to_string());
      }
      let url = Url::parse(&spec.info.entry_url).map_err(|_| "服务入口地址无效".to_string())?;
      let default_host = url
        .host_str()
        .ok_or_else(|| "服务入口域名无效".to_string())?
        .to_string();
      let effective_proxy_raw = Self::resolve_account_effective_proxy(&locked.store, account)
        .map_err(|e| format!("代理解析失败，已取消导入（不会直连）：{e}"))?
        .and_then(|u| crate::proxy_bridge::resolve_local_http_proxy(&u).ok().or(Some(u)))
        .map(|u| u.to_string())
        .unwrap_or_default();
      (
        spec,
        url,
        default_host,
        effective_proxy_raw,
        locked.app_data_dir.join("profiles").join(&key.uuid),
      )
    };

    let mut specs = platform::parse_imported_cookies(
      raw_cookies,
      &default_host,
      &spec.cookie_hosts(),
      (now_ms() / 1000) as i64,
    )?;
    if provider_id.is_xiaodou() {
      // 导入前先验会话 Cookie：导出里没有 sessionid 等会话标记时
      // 直接报错并列出已解析到的 Cookie 名，不写入、不静默报缺少。
      let header = specs
        .iter()
        .map(|c| format!("{}={}", c.name, c.value))
        .collect::<Vec<_>>()
        .join("; ");
      if crate::protocol_xiaodou::extract_xiaodou_session(&header).is_none() {
        return Err(format!(
          "{}。未写入，请重新导出后再导入",
          crate::protocol_xiaodou::missing_xiaodou_session_message(&header)
        ));
      }
      // 补齐 sessionid/sid_tt/sessionid_ss 三件套（同值）：导出常只带其一，
      // 协议端与网页端认的名不完全一致，缺哪个补哪个。
      // 只有 d_ticket/d_session_id 时不补：票据值不是 sessionid，
      // 冒充写入会毒化登录态，原样写票据、服务端验活。
      let session = crate::protocol_xiaodou::extract_xiaodou_canonical_session(&header);
      for name in ["sessionid", "sid_tt", "sessionid_ss"] {
        let Some(session) = &session else { break };
        if !specs.iter().any(|c| c.name.eq_ignore_ascii_case(name)) {
          specs.push(platform::ImportedCookieSpec {
            name: name.to_string(),
            value: session.clone(),
            domain: ".doubao.com".to_string(),
            path: "/".to_string(),
            secure: true,
            http_only: true,
            same_site: None,
            max_age_secs: Some(30 * 86_400),
          });
        }
      }
    }
    let cookie_hint = platform::extract_identity_hint_from_cookies(&specs);
    eprintln!(
      "[cookie-import] provider={} count={} cookies={:?}",
      provider_id.as_str(),
      specs.len(),
      specs
        .iter()
        .map(|c| format!("{}@{} secure={} http_only={} same_site={:?}", c.name, c.domain, c.secure, c.http_only, c.same_site))
        .collect::<Vec<_>>()
    );
    // Hark 导入前服务端预验证：区分 Cookie 本身被拒与 WebView 作用域/旧值问题，失败明确提示不静默。
    let hark_verify_notice: Option<String> = if provider_id.is_hark() {
      let header = specs
        .iter()
        .map(|c| format!("{}={}", c.name, c.value))
        .collect::<Vec<_>>()
        .join("; ");
      let proxy_opt = platform::parse_account_proxy(&proxy_raw).ok().flatten();
      match crate::protocol_hark::check_session(proxy_opt.as_ref(), &header).await {
        crate::protocol_client::ProtocolOutcome::Ok(_) => {
          eprintln!("[cookie-import] hark session verify ok");
          Some("Hark Cookie 服务端验证通过，正在进入聊天页".to_string())
        }
        crate::protocol_client::ProtocolOutcome::NeedsAuth(msg) => {
          eprintln!("[cookie-import] hark session verify needs_auth: {msg}");
          // 坏 Cookie 不写入，避免覆盖现有可用登录态
          return Err(format!("Hark Cookie 服务端不认，未写入（原登录态保留）：{msg}。请在系统浏览器重新登录后重新导出再导入"));
        }
        crate::protocol_client::ProtocolOutcome::FallbackWebView(msg) => {
          eprintln!("[cookie-import] hark session verify fallback: {msg}");
          Some(format!("Hark Cookie 已写入，服务端验证未完成（{msg}），正在刷新页面确认"))
        }
        crate::protocol_client::ProtocolOutcome::NeedsApproval { approval, .. } => {
          Some(format!("Hark Cookie 已写入，需要确认：{}", approval.summary))
        }
      }
    } else {
      None
    };

    let win_cold_summary = self
      .write_imported_cookies_to_store(app, &key, &url, &proxy_raw, &profile_dir, &specs)
      .await?;
    self.invalidate_windows_protocol_cookie_cache(&key);
    if provider_id.is_hark() {
      self.clear_pending_hark_login(&uuid);
    }
    if provider_id.is_cue() {
      self.clear_pending_cue_login(&uuid);
    }
    if provider_id.is_dot() {
      self.cancel_pending_dot_oauth_for_uuid(&uuid);
    }

    #[cfg(desktop)]
    {
      let (was_active, was_warm, dot_protocol_mode) = {
        let mut locked = self.inner.lock().await;
        if provider_id.is_hark() && locked.hark_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
          locked.hark_browser_waiting_uuid = None;
        }
        locked.account_page_errors.remove(&key);
        locked.prewarm_failed.remove(&key);
        locked.cookie_checked_at.remove(&key);
        if let Some(hint) = cookie_hint {
          locked.cookie_identity_hints.insert(key.clone(), hint);
        }
        let mut dot_protocol_mode = false;
        if let Some(target) = locked
          .store
          .accounts
          .iter_mut()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        {
          dot_protocol_mode = target.provider_id.is_dot() && target.lightweight_chat;
          target.auth_state = AuthState::Unknown;
          target.auth_updated_at_ms = now_ms();
          target.cookie_expires_at_ms = None;
          target.cookie_session_only = false;
        }
        locked.persist_or_notify(MessageWrites::Unchanged);
        self.mark_store_dirty();
        let active = locked
          .active_slot
          .as_ref()
          .is_some_and(|s| s.account_key == key);
        let warm = locked.warm_pool.contains_key(&key);
        (active, warm, dot_protocol_mode)
      };

      self.schedule_auth_cloud_push(app);

      if provider_id.is_cue() {
        return self.refresh_cue_account_status(app, &uuid).await;
      }
      if provider_id.is_xiaodou() || dot_protocol_mode {
        return self.refresh_lightweight_account_status(app, key, true).await;
      }

      if was_active || was_warm {
        // 原地导航刷新：销毁重建 WebView 可能在 Cookie 落盘前关闭导致登录态丢失。
        let existing_wv = {
          let locked = self.inner.lock().await;
          locked.warm_pool.get(&key).and_then(|entry| app.get_webview(&entry.webview_label))
        };
        let nav_url = if provider_id.is_hark() {
          Url::parse("https://app.hark.com/chat").unwrap_or_else(|_| url.clone())
        } else {
          url.clone()
        };
        let navigated = existing_wv.as_ref().is_some_and(|wv| wv.navigate(nav_url).is_ok());
        if !navigated {
          tokio::time::sleep(std::time::Duration::from_millis(800)).await;
          let _ = self.reload_account(app, raw_provider, raw_uuid).await?;
        }
        let snap = {
          let mut locked = self.inner.lock().await;
          locked.notice = Some(hark_verify_notice.clone().unwrap_or_else(|| "Cookie 已写入并刷新页面，正在确认登录态".to_string()));
          Self::snapshot_from_locked(&locked)
        };
        self.emit_snapshot(app, &snap);
        return Ok(snap);
      }

      if let Some(summary) = win_cold_summary {
        self.apply_cookie_expiry_summary(app, &key, summary).await;
      } else {
        self.refresh_account_cookie_expiry(app, key.clone(), true).await;
      }

      let snap = {
        let mut locked = self.inner.lock().await;
        locked.notice = Some(hark_verify_notice.clone().unwrap_or_else(|| "Cookie 已写入，点击账号加载后确认登录态".to_string()));
        Self::snapshot_from_locked(&locked)
      };
      self.emit_snapshot(app, &snap);
      Ok(snap)
    }

    #[cfg(mobile)]
    {
      let _ = (win_cold_summary, &hark_verify_notice);
      if provider_id.is_cue() {
        return self.refresh_cue_account_status(app, &uuid).await;
      }
      if provider_id.is_xiaodou() || provider_id.is_dot() {
        return self.refresh_lightweight_account_status(app, key, true).await;
      }
      let snap = {
        let mut locked = self.inner.lock().await;
        locked.account_page_errors.remove(&key);
        if let Some(hint) = cookie_hint {
          locked.cookie_identity_hints.insert(key.clone(), hint);
        }
        if let Some(target) = locked
          .store
          .accounts
          .iter_mut()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        {
          target.auth_state = AuthState::Unknown;
          target.auth_updated_at_ms = now_ms();
        }
        locked.persist_or_notify(MessageWrites::Unchanged);
        self.mark_store_dirty();
        locked.notice = Some("已通过 Cookie 更新账号登录态，点击账号即可进入".to_string());
        Self::snapshot_from_locked(&locked)
      };
      self.schedule_auth_cloud_push(app);
      self.emit_snapshot(app, &snap);
      Ok(snap)
    }

    #[cfg(not(any(desktop, mobile)))]
    {
      let _ = (win_cold_summary, cookie_hint);
      Err("当前平台不支持导入 Cookie".to_string())
    }
  }

  pub async fn remove_account(
    &self,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };
    if provider_id.is_cue() {
      self.stop_cue_realtime_listener(&uuid);
      self.clear_pending_cue_login(&uuid);
    }
    if provider_id.is_hark() {
      self.clear_pending_hark_login(&uuid);
    }
    if provider_id.is_dot() {
      self.cancel_pending_dot_oauth_for_uuid(&uuid);
      self.cancel_dot_watchers_for_account(&uuid);
    }
    self.invalidate_windows_protocol_cookie_cache(&key);

    let (closed_desktop_view, removed_via_relay, profile_dir_for_dot) = {
      let mut locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return Err("存在 UUID 归属冲突，请先完成归属裁决".to_string());
      }
      let idx = locked
        .store
        .accounts
        .iter()
        .position(|a| a.provider_id == provider_id && a.uuid == uuid)
        .ok_or_else(|| "账号归属核对失败，未找到该账号".to_string())?;

      let previous = locked.store.clone();
      let removed_via_relay = locked.store.accounts.remove(idx).proxy_via_relay;
      locked.store.cue_direct_chats.retain(|chat| {
        chat.account_uuid != uuid || chat.provider_id.as_ref().unwrap_or(&ProviderId::cue()) != &provider_id
      });
      for group in &mut locked.store.group_chats {
        group
          .members
          .retain(|m| base_account_key(m) != key);
        group
          .member_roles
          .retain(|mr| base_account_key(&mr.member) != key);
        group
          .thread_bindings
          .retain(|tb| base_account_key(&tb.member) != key);
        if group.commander.as_ref().is_some_and(|c| base_account_key(c) == key) {
          group.commander = group.members.first().cloned();
        }
      }
      if locked.store.last_committed.as_ref() == Some(&key) {
        locked.store.last_committed = None;
      }
      if !locked.store.pending_cleanup.contains(&key) {
        locked.store.pending_cleanup.push(key.clone());
      }
      if let Err(error) = locked.persist_metadata() {
        locked.store = previous;
        return Err(error);
      }
      drop(previous);
      self.mark_store_dirty();
      #[cfg(desktop)]
      locked
        .group_context_synced
        .retain(|(_, k), _| base_account_key(k) != key);
      locked
        .group_member_context_ids
        .retain(|(_, k), _| base_account_key(k) != key);
      if locked.last_active_per_provider.get(&provider_id) == Some(&key) {
        locked.last_active_per_provider.remove(&provider_id);
      }
      locked.account_page_errors.remove(&key);
      locked.cookie_identity_hints.remove(&key);
      if locked.cue_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
        locked.cue_browser_waiting_uuid = None;
      }
      if locked.hark_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
        locked.hark_browser_waiting_uuid = None;
      }
      if locked.dot_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
        locked.dot_browser_waiting_uuid = None;
        locked.dot_oauth_authorize_url = None;
      }
      let active_matches = locked
        .active_slot
        .as_ref()
        .map(|s| s.account_key == key)
        .unwrap_or(false);
      if active_matches {
        let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.hide_foreground_slot(app, next_seq, &mut locked).await;
      }

      #[cfg(desktop)]
      {
        locked.prewarm_failed.remove(&key);
        locked.cookie_checked_at.remove(&key);
        let closed = if let Some(warm_entry) = locked.warm_pool.remove(&key) {
          Self::close_warm_entry(app, warm_entry);
          Self::apply_desktop_layout_locked(app, &locked);
          true
        } else {
          false
        };
        let pdir = locked.app_data_dir.join("profiles").join(&uuid);
        (closed, removed_via_relay, pdir)
      }
      #[cfg(not(desktop))]
      {
        let pdir = locked.app_data_dir.join("profiles").join(&uuid);
        (false, removed_via_relay, pdir)
      }
    };

    if provider_id.is_dot() {
      crate::protocol_dot::clear_oauth_credentials(&profile_dir_for_dot);
    }

    if closed_desktop_view {
      tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    }

    if self.delete_profile_for_key(app, &uuid).await.is_ok() {
      let mut locked = self.inner.lock().await;
      locked.store.pending_cleanup.retain(|k| k != &key);
      locked.persist_or_notify(MessageWrites::Unchanged);
    }

    if removed_via_relay {
      let _ = self.sync_singbox_runtime(app).await;
    }
    Ok(self.get_snapshot().await)
  }

  pub async fn reorder_accounts(
    &self,
    raw_provider: &str,
    ordered_uuids: Vec<String>,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let mut locked = self.inner.lock().await;
    if !locked.conflicts.is_empty() {
      return Err("存在 UUID 归属冲突，请先处理冲突后再调整顺序".to_string());
    }

    let slot_indices: Vec<usize> = locked
      .store
      .accounts
      .iter()
      .enumerate()
      .filter_map(|(idx, acc)| (acc.provider_id == provider_id).then_some(idx))
      .collect();

    if ordered_uuids.len() != slot_indices.len() {
      return Err("账号数量变化，请刷新后重试".to_string());
    }

    let existing_by_uuid: HashMap<String, usize> = slot_indices
      .iter()
      .map(|&idx| (locked.store.accounts[idx].uuid.clone(), idx))
      .collect();

    let mut seen = HashSet::with_capacity(ordered_uuids.len());
    let mut reordered = Vec::with_capacity(ordered_uuids.len());
    for raw_uuid in ordered_uuids {
      let uuid = normalize_uuid(&raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
      if !seen.insert(uuid.clone()) {
        return Err("存在重复的账号排序项".to_string());
      }
      let &src_idx = existing_by_uuid
        .get(&uuid)
        .ok_or_else(|| "账号列表已变更，请刷新后重试".to_string())?;
      reordered.push(locked.store.accounts[src_idx].clone());
    }

    let unchanged = slot_indices
      .iter()
      .zip(reordered.iter())
      .all(|(&idx, record)| locked.store.accounts[idx].uuid == record.uuid);
    if unchanged {
      return Ok(Self::snapshot_from_locked(&locked));
    }

    let previous = locked.store.accounts.clone();
    for (slot_idx, record) in slot_indices.into_iter().zip(reordered.into_iter()) {
      locked.store.accounts[slot_idx] = record;
    }
    if let Err(err) = locked.persist_metadata() {
      locked.store.accounts = previous;
      return Err(err);
    }
    self.mark_store_dirty();

    Ok(Self::snapshot_from_locked(&locked))
  }

  pub async fn reorder_providers(
    &self,
    ordered_provider_ids: Vec<String>,
  ) -> Result<ManagerSnapshot, String> {
    if ordered_provider_ids.is_empty() {
      return Err("服务排序列表不能为空".to_string());
    }
    let valid_ids: Vec<String> = all_provider_infos()
      .into_iter()
      .map(|p| p.id.as_str().to_string())
      .collect();
    let valid_set: HashSet<&str> = valid_ids.iter().map(String::as_str).collect();
    let mut seen = HashSet::with_capacity(ordered_provider_ids.len());
    let mut next_order = Vec::with_capacity(valid_ids.len());
    for raw_id in ordered_provider_ids {
      let id = raw_id.trim().to_ascii_lowercase();
      if id.is_empty() || !valid_set.contains(id.as_str()) {
        return Err("无效的服务标识".to_string());
      }
      if !seen.insert(id.clone()) {
        return Err("存在重复的服务排序项".to_string());
      }
      next_order.push(id);
    }

    let mut locked = self.inner.lock().await;
    for existing in &locked.store.settings.provider_order {
      if valid_set.contains(existing.as_str()) && seen.insert(existing.clone()) {
        next_order.push(existing.clone());
      }
    }
    for id in valid_ids {
      if seen.insert(id.clone()) {
        next_order.push(id);
      }
    }

    if locked.store.settings.provider_order == next_order {
      return Ok(Self::snapshot_from_locked(&locked));
    }
    let previous = std::mem::replace(&mut locked.store.settings.provider_order, next_order);
    if let Err(err) = locked.persist_metadata() {
      locked.store.settings.provider_order = previous;
      return Err(err);
    }
    self.mark_store_dirty();
    Ok(Self::snapshot_from_locked(&locked))
  }

  pub async fn reorder_group_chats(
    &self,
    ordered_group_ids: Vec<String>,
  ) -> Result<ManagerSnapshot, String> {
    let mut locked = self.inner.lock().await;
    let total = locked.store.group_chats.len();
    if ordered_group_ids.len() != total {
      return Err("群聊数量已变化，请刷新后重试".to_string());
    }
    let idx_by_id: HashMap<String, usize> = locked
      .store
      .group_chats
      .iter()
      .enumerate()
      .map(|(idx, g)| (g.id.clone(), idx))
      .collect();
    let mut seen = HashSet::with_capacity(total);
    let mut reordered = Vec::with_capacity(total);
    for raw_id in ordered_group_ids {
      let id = raw_id.trim().to_string();
      if id.is_empty() || !seen.insert(id.clone()) {
        return Err("存在无效或重复的群聊排序项".to_string());
      }
      let &src_idx = idx_by_id
        .get(&id)
        .ok_or_else(|| "群聊列表已变更，请刷新后重试".to_string())?;
      reordered.push(locked.store.group_chats[src_idx].clone());
    }

    let unchanged = locked
      .store
      .group_chats
      .iter()
      .zip(reordered.iter())
      .all(|(cur, next)| cur.id == next.id);
    if unchanged {
      return Ok(Self::snapshot_from_locked(&locked));
    }

    let previous = std::mem::replace(&mut locked.store.group_chats, reordered);
    if let Err(err) = locked.persist_metadata() {
      locked.store.group_chats = previous;
      return Err(err);
    }
    self.mark_store_dirty();
    Ok(Self::snapshot_from_locked(&locked))
  }
}
