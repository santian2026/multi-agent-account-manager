use super::*;

impl SessionManager {
  #[allow(dead_code)]
  pub(super) fn collect_provider_cookie_urls(spec: &ProviderSpec) -> Vec<Url> {
    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    if let Ok(u) = Url::parse(&spec.info.entry_url) {
      if seen.insert(u.as_str().to_string()) {
        urls.push(u);
      }
    }
    for host in spec.cookie_hosts() {
      let clean = host.trim().trim_start_matches('.').to_ascii_lowercase();
      if clean.is_empty() {
        continue;
      }
      if let Ok(u) = Url::parse(&format!("https://{clean}/")) {
        if seen.insert(u.as_str().to_string()) {
          urls.push(u);
        }
      }
    }
    urls
  }

  pub(super) async fn build_sync_bundle_payload(
    &self,
    app: &AppHandle,
    include_proxy: bool,
    account_keys: Option<&[String]>,
    include_history: bool,
  ) -> Result<(crate::sync_bundle::SyncBundlePayload, usize), String> {
    let (
      accounts,
      group_chats,
      external_agents,
      cue_direct_chats,
      custom_providers,
      prompt_templates,
      notes,
      proxy_pools,
      provider_order,
    ) = {
      let locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return Err("存在 UUID 归属冲突，请先处理冲突后再导出".to_string());
      }
      let all_accounts = locked
        .store
        .accounts
        .iter()
        .filter(|a| {
          !locked
            .store
            .pending_cleanup
            .iter()
            .any(|p| p.provider_id == a.provider_id && p.uuid == a.uuid)
        })
        .cloned()
        .collect::<Vec<_>>();
      let total_count = all_accounts.len();
      let selected_set = account_keys.map(|keys| {
        keys
          .iter()
          .map(|k| k.trim().to_ascii_lowercase())
          .collect::<HashSet<String>>()
      });
      let accounts = all_accounts
        .into_iter()
        .filter(|a| {
          if let Some(ref set) = selected_set {
            let key = format!(
              "{}:{}",
              a.provider_id.as_str().to_ascii_lowercase(),
              a.uuid.to_ascii_lowercase()
            );
            set.contains(&key)
          } else {
            true
          }
        })
        .map(|mut cloned| {
          if !include_proxy {
            cloned.proxy_url = None;
            cloned.proxy_via_relay = false;
            cloned.proxy_pool_id = None;
            cloned.proxy_pool_node_id = None;
            cloned.proxy_session_nonce = None;
          }
          cloned
        })
        .collect::<Vec<_>>();
      if selected_set.is_some() && total_count > 0 && accounts.is_empty() {
        return Err("请至少选择一个要同步的账号".to_string());
      }
      let proxy_pools = if !include_proxy {
        Vec::new()
      } else if accounts.len() < total_count {
        let referenced_pool_ids = accounts
          .iter()
          .filter_map(|a| a.proxy_pool_id.as_deref())
          .map(str::trim)
          .filter(|id| !id.is_empty())
          .collect::<HashSet<&str>>();
        locked
          .store
          .proxy_pools
          .iter()
          .filter(|pool| referenced_pool_ids.contains(pool.id.as_str()))
          .cloned()
          .collect::<Vec<_>>()
      } else {
        locked.store.proxy_pools.clone()
      };
      let mut group_chats = if accounts.len() < total_count {
        let kept_keys = accounts
          .iter()
          .map(|a| (a.provider_id.clone(), a.uuid.to_ascii_lowercase()))
          .collect::<HashSet<(ProviderId, String)>>();
        locked
          .store
          .group_chats
          .iter()
          .cloned()
          .filter_map(|mut grp| {
            let member_kept = |m: &AccountKey| -> bool {
              let base = base_account_key(m);
              base.provider_id.is_external()
                || kept_keys.contains(&(base.provider_id, base.uuid.to_ascii_lowercase()))
            };
            grp.members.retain(&member_kept);
            grp.member_roles.retain(|r| member_kept(&r.member));
            grp.thread_bindings.retain(|tb| member_kept(&tb.member));
            if grp.commander.as_ref().is_some_and(|c| !grp.members.contains(c)) {
              grp.commander = grp.members.first().cloned();
            }
            if grp.members.iter().any(|m| !m.provider_id.is_external()) {
              Some(grp)
            } else {
              None
            }
          })
          .collect::<Vec<_>>()
      } else {
        locked.store.group_chats.clone()
      };
      let mut cue_direct_chats = if accounts.len() < total_count {
        let kept_keys = accounts
          .iter()
          .map(|a| (a.provider_id.clone(), a.uuid.to_ascii_lowercase()))
          .collect::<HashSet<(ProviderId, String)>>();
        locked
          .store
          .cue_direct_chats
          .iter()
          .cloned()
          .filter(|c| {
            let pid = c.provider_id.clone().unwrap_or_else(ProviderId::cue);
            pid.is_external() || kept_keys.contains(&(pid, c.account_uuid.to_ascii_lowercase()))
          })
          .collect::<Vec<_>>()
      } else {
        locked.store.cue_direct_chats.clone()
      };
      if include_history {
        locked.storage.include_history(&mut group_chats, &mut cue_direct_chats)?;
      }
      (
        accounts,
        group_chats,
        locked.store.external_agents.clone(),
        cue_direct_chats,
        locked.store.custom_providers.clone(),
        locked.store.prompt_templates.clone(),
        locked.store.notes.clone(),
        proxy_pools,
        locked.store.settings.provider_order.clone(),
      )
    };

    let mut account_cookies: std::collections::BTreeMap<String, Vec<platform::ImportedCookieSpec>> =
      std::collections::BTreeMap::new();
    let mut dot_oauth_credentials: std::collections::BTreeMap<
      String,
      crate::protocol_dot::DotOAuthCredentials,
    > = std::collections::BTreeMap::new();
    let mut cookie_account_count = 0usize;
    let profiles_root = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.join("profiles")
    };

    for acc in &accounts {
      let Some(spec) = resolve_provider(&acc.provider_id) else {
        continue;
      };
      if !spec.info.enabled {
        continue;
      }
      let key_str = format!("{}:{}", acc.provider_id.as_str(), acc.uuid);
      let mut cookie_specs: Vec<platform::ImportedCookieSpec> = Vec::new();

      #[cfg(target_os = "macos")]
      {
        let _ = app;
        if let Ok(parsed_uuid) = Uuid::parse_str(&acc.uuid) {
          if let Ok(list) = platform::read_macos_cookie_specs_for_hosts(
            app,
            parsed_uuid,
            spec.cookie_hosts(),
          )
          .await
          {
            cookie_specs = list;
          }
        }
      }

      #[cfg(windows)]
      {
        let key = AccountKey {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
        };
        if let Ok(list) = self
          .read_windows_cookie_specs_for_hosts(app, &key, spec.cookie_hosts())
          .await
        {
          cookie_specs = list;
        }
      }

      #[cfg(mobile)]
      {
        let urls = Self::collect_provider_cookie_urls(&spec)
          .into_iter()
          .map(|u| u.to_string())
          .collect::<Vec<_>>();
        if let Ok(list) = platform::mobile::export_profile_cookies(
          app,
          &acc.uuid,
          spec.cookie_hosts(),
          urls,
        )
        .await
        {
          cookie_specs = list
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
        }
      }

      #[cfg(not(any(target_os = "macos", windows, mobile)))]
      {
        let _ = (app, &spec);
      }

      let mut has_account_auth = false;
      if !cookie_specs.is_empty() {
        account_cookies.insert(key_str.clone(), cookie_specs);
        has_account_auth = true;
      }
      if acc.provider_id.is_dot() {
        let dot_profile_dir = profiles_root.join(&acc.uuid);
        if let Some(creds) = crate::protocol_dot::load_oauth_credentials(&dot_profile_dir) {
          dot_oauth_credentials.insert(key_str, creds);
          has_account_auth = true;
        }
      }
      if has_account_auth {
        cookie_account_count += 1;
      }
    }

    let payload = crate::sync_bundle::SyncBundlePayload {
      schema_version: 1,
      exported_at_ms: now_ms(),
      source_platform: platform::current_platform_name().to_string(),
      accounts,
      account_cookies,
      dot_oauth_credentials,
      group_chats,
      external_agents,
      cue_direct_chats,
      custom_providers,
      prompt_templates,
      notes,
      proxy_pools,
      provider_order,
    };
    Ok((payload, cookie_account_count))
  }

  fn merge_chat_messages(local: &mut Vec<GroupChatMessage>, incoming: Vec<GroupChatMessage>) {
    let mut positions: HashMap<_, _> = local.iter().enumerate()
      .map(|(index, message)| (message.id.clone(), index)).collect();
    let previous = local.len();
    for message in incoming {
      if let Some(&index) = positions.get(&message.id) {
        Self::merge_message_media_sync_blobs(&mut local[index], &message);
      } else {
        positions.insert(message.id.clone(), local.len());
        local.push(message);
      }
    }
    if local.len() != previous {
      local.sort_by_key(|message| message.created_at_ms);
    }
  }

  fn merge_chat_topic(chat: &mut CueDirectChatRecord, topic: DirectChatTopic) {
    if chat.active_topic_id.as_ref() == Some(&topic.id) {
      Self::merge_chat_messages(&mut chat.messages, topic.messages);
    } else if let Some(local) = chat.archived_topics.iter_mut().find(|item| item.id == topic.id) {
      Self::merge_chat_messages(&mut local.messages, topic.messages);
    } else {
      chat.archived_topics.push(topic);
    }
  }

  /// 同步登录态保护：本地已有账号只接受时间戳严格更新的同步登录态。
  /// 本地已登录、或本地有登录记录（auth_updated_at_ms > 0，探针误判
  /// LoggedOut/Unknown 时也算）时，旧同步数据（时间戳更旧/相等/为 0）
  /// 一律不覆盖；双时间戳都为 0 无法证明同步数据更新，同样不覆盖
  /// 已有账号，避免旧云端数据冲掉本地登录。新增账号不走此判断。
  pub(super) fn sync_should_accept_cookie(
    existing_state: AuthState,
    existing_auth_updated_at_ms: u64,
    incoming_auth_updated_at_ms: u64,
  ) -> bool {
    if incoming_auth_updated_at_ms > existing_auth_updated_at_ms {
      return true;
    }
    // 本地从未记录过登录、且明确未登录时，才允许无时间戳的同步
    // 登录态写入（占位账号首次恢复）；Authenticated/Unknown 不放行。
    existing_auth_updated_at_ms == 0
      && incoming_auth_updated_at_ms == 0
      && existing_state == AuthState::LoggedOut
  }

  pub(super) async fn apply_sync_bundle(
    self: &Arc<Self>,
    app: &AppHandle,
    payload: crate::sync_bundle::SyncBundlePayload,
    include_proxy: bool,
  ) -> Result<ImportSyncBundleResponse, String> {
    let mut added_accounts = 0usize;
    let mut updated_accounts = 0usize;
    let mut merged_groups = 0usize;
    let mut merged_external_agents = 0usize;
    let mut merged_proxy_pools = 0usize;
    let mut proxy_changed_keys: Vec<AccountKey> = Vec::new();
    let mut pending_cookie_writes: Vec<(
      AccountKey,
      ProviderSpec,
      String,
      PathBuf,
      Vec<platform::ImportedCookieSpec>,
    )> = Vec::new();
    let mut pending_dot_writes: Vec<(
      AccountKey,
      PathBuf,
      crate::protocol_dot::DotOAuthCredentials,
    )> = Vec::new();
    let mut accepted_cookie_ts: HashMap<(ProviderId, String), u64> = HashMap::new();
    let mut protected_cookie_accounts = 0usize;

    {
      let mut locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return Err("存在 UUID 归属冲突，请先处理冲突后再导入".to_string());
      }
      let previous = locked.store.clone();

      if !payload.custom_providers.is_empty() {
        for cp in payload.custom_providers {
          let Some(pid) = ProviderId::parse(&cp.id).filter(|p| p.is_custom()) else {
            continue;
          };
          let Ok(parsed) = Url::parse(cp.entry_url.trim()) else {
            continue;
          };
          if parsed.scheme() != "https" || cp.name.trim().is_empty() {
            continue;
          }
          if !locked
            .store
            .custom_providers
            .iter()
            .any(|existing| existing.id == pid.as_str())
            && locked.store.custom_providers.len() < 30
          {
            locked.store.custom_providers.push(cp);
          }
        }
        crate::providers::sync_custom_providers(&locked.store.custom_providers);
      }

      for tpl in payload.prompt_templates {
        if tpl.id.trim().is_empty()
          || tpl.shortcut.trim().is_empty()
          || tpl.title.trim().is_empty()
          || tpl.content.trim().is_empty()
        {
          continue;
        }
        let exists = locked.store.prompt_templates.iter().any(|existing| {
          existing.id == tpl.id || existing.shortcut.eq_ignore_ascii_case(&tpl.shortcut)
        });
        if !exists {
          locked.store.prompt_templates.push(tpl);
        }
      }

      for incoming_note in payload.notes {
        if incoming_note.id.trim().is_empty()
          || (incoming_note.title.trim().is_empty() && incoming_note.content.trim().is_empty())
        {
          continue;
        }
        if let Some(existing) = locked.store.notes.iter_mut().find(|n| n.id == incoming_note.id) {
          if incoming_note.updated_at_ms > existing.updated_at_ms {
            *existing = incoming_note;
          }
        } else {
          locked.store.notes.push(incoming_note);
        }
      }
      locked.store.notes.sort_by(|a, b| {
        b.pinned
          .cmp(&a.pinned)
          .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
      });
      if locked.store.notes.len() > 500 {
        locked.store.notes.truncate(500);
      }

      if include_proxy && platform::SUPPORTS_ACCOUNT_PROXY {
        for mut pool in payload.proxy_pools {
          let pool_id = pool.id.trim().to_string();
          let pool_name = pool.name.trim().to_string();
          if pool_id.is_empty() || pool_name.is_empty() {
            continue;
          }
          pool.id = pool_id;
          pool.name = pool_name;

          let mut seen_proxies = HashSet::new();
          let mut clean_proxies = Vec::new();
          for raw_proxy in pool.proxies {
            if let Some(formatted) = platform::parse_account_proxy(&raw_proxy)
              .ok()
              .flatten()
              .map(|u| platform::format_account_proxy(&u))
            {
              if seen_proxies.insert(formatted.clone()) {
                clean_proxies.push(formatted);
              }
            }
          }
          pool.proxies = clean_proxies;
          pool.timezone = pool
            .timezone
            .as_deref()
            .and_then(|t| platform::parse_account_timezone(t).ok().flatten());
          pool.subscription_url = pool
            .subscription_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && crate::protocol_client::is_safe_public_url(s, false))
            .map(ToString::to_string);
          pool.node_filter = pool
            .node_filter
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
          pool
            .subscription_nodes
            .retain(|n| !n.id.trim().is_empty());

          let has_active_sub = pool.subscription_nodes.iter().any(|n| n.enabled);
          if pool.proxies.is_empty() && !has_active_sub && pool.subscription_url.is_none() {
            continue;
          }

          if let Some(existing) = locked.store.proxy_pools.iter_mut().find(|p| p.id == pool.id) {
            if pool.updated_at_ms > existing.updated_at_ms {
              *existing = pool;
              merged_proxy_pools += 1;
            } else if pool.updated_at_ms == 0 && existing.updated_at_ms == 0 {
              let mut changed = false;
              if existing.subscription_url.is_none() && pool.subscription_url.is_some() {
                existing.subscription_url = pool.subscription_url;
                if existing.node_filter.is_none() {
                  existing.node_filter = pool.node_filter;
                }
                changed = true;
              }
              for proxy in pool.proxies {
                if !existing.proxies.iter().any(|p| p == &proxy) {
                  existing.proxies.push(proxy);
                  changed = true;
                }
              }
              for node in pool.subscription_nodes {
                if !existing.subscription_nodes.iter().any(|n| n.id == node.id) {
                  existing.subscription_nodes.push(node);
                  changed = true;
                }
              }
              if changed {
                merged_proxy_pools += 1;
              }
            }
          } else {
            locked.store.proxy_pools.push(pool);
            merged_proxy_pools += 1;
          }
        }
      }

      let validate_pool_binding = |pools: &[ProxyPool],
                                   raw_pool_id: Option<&str>,
                                   raw_node_id: Option<&str>|
       -> (Option<String>, Option<String>) {
        let Some(pid) = raw_pool_id.map(str::trim).filter(|s| !s.is_empty()) else {
          return (None, None);
        };
        let Some(pool) = pools.iter().find(|p| p.id == pid) else {
          return (None, None);
        };
        let node_id = raw_node_id
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .filter(|nid| {
            if let Some(raw_manual) = nid.strip_prefix("manual:") {
              pool.proxies.iter().any(|p| p == raw_manual)
            } else {
              pool
                .subscription_nodes
                .iter()
                .any(|n| n.enabled && n.id == *nid)
            }
          })
          .map(ToString::to_string);
        (Some(pid.to_string()), node_id)
      };

      let mut incoming_account_order: HashMap<(ProviderId, String), usize> = HashMap::new();
      let mut incoming_provider_counts: HashMap<ProviderId, usize> = HashMap::new();
      for (idx, incoming) in payload.accounts.iter().enumerate() {
        if let Some(norm_uuid) = normalize_uuid(&incoming.uuid) {
          let key = (incoming.provider_id.clone(), norm_uuid);
          if let std::collections::hash_map::Entry::Vacant(e) = incoming_account_order.entry(key) {
            e.insert(idx);
            *incoming_provider_counts
              .entry(incoming.provider_id.clone())
              .or_insert(0) += 1;
          }
        }
      }

      for mut incoming in payload.accounts {
        let Some(norm_uuid) = normalize_uuid(&incoming.uuid) else {
          continue;
        };
        if resolve_provider(&incoming.provider_id).is_none() {
          continue;
        }
        incoming.uuid = norm_uuid.clone();
        if locked.store.accounts.iter().any(|existing| {
          existing.uuid == norm_uuid && existing.provider_id != incoming.provider_id
        }) {
          continue;
        }
        let proxy_valid = if include_proxy && platform::SUPPORTS_ACCOUNT_PROXY {
          incoming
            .proxy_url
            .as_deref()
            .and_then(|p| platform::parse_account_proxy(p).ok().flatten())
            .map(|u| platform::format_account_proxy(&u))
        } else {
          None
        };
        let (pool_id_valid, pool_node_id_valid) =
          if include_proxy && platform::SUPPORTS_ACCOUNT_PROXY {
            validate_pool_binding(
              &locked.store.proxy_pools,
              incoming.proxy_pool_id.as_deref(),
              incoming.proxy_pool_node_id.as_deref(),
            )
          } else {
            (None, None)
          };
        let tz_valid = incoming
          .timezone
          .as_deref()
          .and_then(|t| platform::parse_account_timezone(t).ok().flatten());

        if let Some(existing) = locked.store.accounts.iter_mut().find(|a| {
          a.provider_id == incoming.provider_id && a.uuid == incoming.uuid
        }) {
          let accept_cookie = Self::sync_should_accept_cookie(
            existing.auth_state,
            existing.auth_updated_at_ms,
            incoming.auth_updated_at_ms,
          );
          if accept_cookie {
            accepted_cookie_ts.insert(
              (incoming.provider_id.clone(), incoming.uuid.clone()),
              incoming.auth_updated_at_ms,
            );
          } else {
            // 同步包带了该账号登录态但本地更新：跳过覆盖并计数提示，
            // 让用户知道本地登录态被保护、没有被旧同步数据冲掉。
            let key_str = format!("{}:{}", incoming.provider_id.as_str(), incoming.uuid);
            let has_incoming_login = payload
              .account_cookies
              .get(&key_str)
              .is_some_and(|specs| !specs.is_empty())
              || payload.dot_oauth_credentials.contains_key(&key_str);
            if has_incoming_login {
              protected_cookie_accounts += 1;
            }
          }
          if !incoming.alias.trim().is_empty() {
            existing.alias = incoming.alias.clone();
            existing.auto_alias = incoming.auto_alias;
          }
          if incoming.created_at_ms > 0
            && (existing.created_at_ms == 0 || incoming.created_at_ms < existing.created_at_ms)
          {
            existing.created_at_ms = incoming.created_at_ms;
          }
          if include_proxy && platform::SUPPORTS_ACCOUNT_PROXY {
            let prev_proxy_state = (
              existing.proxy_url.clone(),
              existing.proxy_via_relay,
              existing.proxy_pool_id.clone(),
              existing.proxy_pool_node_id.clone(),
            );
            if pool_id_valid.is_some() {
              existing.proxy_pool_id = pool_id_valid;
              existing.proxy_pool_node_id = pool_node_id_valid;
              existing.proxy_url = None;
              existing.proxy_via_relay = false;
            } else if proxy_valid.is_some() {
              existing.proxy_url = proxy_valid;
              existing.proxy_via_relay = incoming.proxy_via_relay;
              existing.proxy_pool_id = None;
              existing.proxy_pool_node_id = None;
            }
            if existing.proxy_session_nonce.is_none() && incoming.proxy_session_nonce.is_some() {
              existing.proxy_session_nonce = incoming.proxy_session_nonce;
            }
            let next_proxy_state = (
              existing.proxy_url.clone(),
              existing.proxy_via_relay,
              existing.proxy_pool_id.clone(),
              existing.proxy_pool_node_id.clone(),
            );
            if next_proxy_state != prev_proxy_state {
              proxy_changed_keys.push(AccountKey {
                provider_id: existing.provider_id.clone(),
                uuid: existing.uuid.clone(),
              });
            }
          }
          if tz_valid.is_some() {
            existing.timezone = tz_valid;
          }
          if existing.avatar_url.is_none() && incoming.avatar_url.is_some() {
            existing.avatar_url = incoming.avatar_url;
          }
          if incoming.lightweight_chat && !existing.provider_id.is_dot() {
            existing.lightweight_chat = true;
          }
          if !incoming.cue_agents.is_empty() {
            for inc_agent in incoming.cue_agents {
              if !existing.cue_agents.iter().any(|a| a.agent_uid == inc_agent.agent_uid) {
                existing.cue_agents.push(inc_agent);
              }
            }
          }
          if existing.active_cue_agent_uid.is_none() && incoming.active_cue_agent_uid.is_some() {
            existing.active_cue_agent_uid = incoming.active_cue_agent_uid;
          }
          updated_accounts += 1;
        } else {
          let mut rec = incoming;
          accepted_cookie_ts.insert(
            (rec.provider_id.clone(), rec.uuid.clone()),
            rec.auth_updated_at_ms,
          );
          if include_proxy && platform::SUPPORTS_ACCOUNT_PROXY {
            if pool_id_valid.is_some() {
              rec.proxy_pool_id = pool_id_valid;
              rec.proxy_pool_node_id = pool_node_id_valid;
              rec.proxy_url = None;
              rec.proxy_via_relay = false;
            } else {
              rec.proxy_url = proxy_valid;
              rec.proxy_via_relay = rec.proxy_via_relay && rec.proxy_url.is_some();
              rec.proxy_pool_id = None;
              rec.proxy_pool_node_id = None;
            }
          } else {
            rec.proxy_url = None;
            rec.proxy_via_relay = false;
            rec.proxy_pool_id = None;
            rec.proxy_pool_node_id = None;
            rec.proxy_session_nonce = None;
          }
          rec.timezone = tz_valid;
          rec.auth_state = AuthState::Unknown;
          rec.cookie_expires_at_ms = None;
          rec.cookie_session_only = false;
          if rec.alias.trim().is_empty() {
            rec.alias = format!("账号 {}", locked.store.accounts.len() + 1);
            rec.auto_alias = true;
          }
          locked.store.accounts.push(rec);
          added_accounts += 1;
        }
      }

      for (pid, incoming_count) in incoming_provider_counts {
        if incoming_count < 2 {
          continue;
        }
        let slot_indices: Vec<usize> = locked
          .store
          .accounts
          .iter()
          .enumerate()
          .filter_map(|(idx, acc)| (acc.provider_id == pid).then_some(idx))
          .collect();
        if slot_indices.len() > 1 {
          let mut prov_accounts: Vec<_> = slot_indices
            .iter()
            .map(|&idx| locked.store.accounts[idx].clone())
            .collect();
          prov_accounts.sort_by_key(|acc| {
            incoming_account_order
              .get(&(acc.provider_id.clone(), acc.uuid.clone()))
              .copied()
              .unwrap_or(usize::MAX)
          });
          for (slot_idx, acc) in slot_indices.into_iter().zip(prov_accounts.into_iter()) {
            locked.store.accounts[slot_idx] = acc;
          }
        }
      }

      if !payload.provider_order.is_empty() {
        let valid_ids: HashSet<String> = all_provider_infos()
          .into_iter()
          .map(|p| p.id.as_str().to_string())
          .collect();
        let mut seen_order = HashSet::new();
        let mut next_order = Vec::new();
        for raw_id in payload.provider_order {
          let id = raw_id.trim().to_ascii_lowercase();
          if !id.is_empty() && valid_ids.contains(&id) && seen_order.insert(id.clone()) {
            next_order.push(id);
          }
        }
        for existing_id in &locked.store.settings.provider_order {
          let id = existing_id.trim().to_ascii_lowercase();
          if !id.is_empty() && valid_ids.contains(&id) && seen_order.insert(id.clone()) {
            next_order.push(id);
          }
        }
        if !next_order.is_empty() {
          locked.store.settings.provider_order = next_order;
        }
      }

      let local_dev_id = locked.store.settings.webdav.ensure_device_id();
      for ext in payload.external_agents {
        if ext.id.trim().is_empty() || ext.name.trim().is_empty() {
          continue;
        }
        let remote_hosted = ext
          .host_device_id
          .as_deref()
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .is_some_and(|hid| hid != local_dev_id);

        if ext.kind == ExternalAgentKind::LocalCli && !remote_hosted {
          // 出于安全考虑，禁止从外部同步包直接导入本地 CLI 执行命令
          continue;
        }

        let validated = if remote_hosted {
          let Some(norm_id) = normalize_uuid(&ext.id) else {
            continue;
          };
          let clean_name: String = ext.name.trim().chars().take(40).collect();
          if clean_name.is_empty() {
            continue;
          }
          ExternalAgentRecord {
            id: norm_id,
            kind: ext.kind,
            name: clean_name,
            base_url: if ext.kind == ExternalAgentKind::LocalCli {
              String::new()
            } else {
              ext.base_url.trim().to_string()
            },
            api_key: String::new(),
            model: ext.model.trim().chars().take(120).collect(),
            command: String::new(),
            args: Vec::new(),
            workdir: None,
            created_at_ms: ext.created_at_ms,
            provider_preset: ext.provider_preset.trim().chars().take(40).collect(),
            supports_vision: ext.supports_vision,
            enable_computer_use: ext.enable_computer_use,
            host_device_id: ext.host_device_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
            host_device_name: ext
              .host_device_name
              .map(|s| s.trim().to_string())
              .filter(|s| !s.is_empty()),
          }
        } else {
          let Ok(mut norm) = group_transport::normalize_external_agent_input(
            Some(ext.id.as_str()),
            ext.kind,
            &ext.name,
            &ext.base_url,
            &ext.api_key,
            &ext.model,
            &ext.command,
            ext.args,
            ext.workdir.as_deref(),
            &ext.provider_preset,
            ext.supports_vision,
            ext.enable_computer_use,
            Some(ext.created_at_ms),
          ) else {
            continue;
          };
          if !crate::protocol_client::is_safe_public_url(&norm.base_url, true) {
            continue;
          }
          if norm.requires_host_binding() {
            norm.host_device_id = ext
              .host_device_id
              .map(|s| s.trim().to_string())
              .filter(|s| !s.is_empty());
            norm.host_device_name = ext
              .host_device_name
              .map(|s| s.trim().to_string())
              .filter(|s| !s.is_empty());
          }
          norm
        };

        if let Some(existing) = locked
          .store
          .external_agents
          .iter_mut()
          .find(|e| e.id == validated.id)
        {
          if existing
            .host_device_id
            .as_deref()
            .is_none_or(|hid| hid != local_dev_id)
            && (validated.host_device_id.is_some() || existing.host_device_id.is_some())
          {
            let mut changed_ext = false;
            if existing.host_device_id != validated.host_device_id {
              existing.host_device_id = validated.host_device_id;
              existing.host_device_name = validated.host_device_name;
              changed_ext = true;
            }
            if existing.name != validated.name {
              existing.name = validated.name;
              changed_ext = true;
            }
            if existing.model != validated.model && !validated.model.is_empty() {
              existing.model = validated.model;
              changed_ext = true;
            }
            if existing.enable_computer_use != validated.enable_computer_use {
              existing.enable_computer_use = validated.enable_computer_use;
              changed_ext = true;
            }
            if changed_ext {
              merged_external_agents += 1;
            }
          }
        } else {
          locked.store.external_agents.push(validated);
          merged_external_agents += 1;
        }
      }

      let mut incoming_group_order: HashMap<String, usize> = HashMap::new();
      for (idx, grp) in payload.group_chats.iter().enumerate() {
        let gid = grp.id.trim();
        if !gid.is_empty() {
          incoming_group_order.entry(gid.to_string()).or_insert(idx);
        }
      }

      for mut grp in payload.group_chats {
        if grp.id.trim().is_empty() || grp.name.trim().is_empty() {
          continue;
        }
        let accs_snapshot = locked.store.accounts.clone();
        let exts_snapshot = locked.store.external_agents.clone();
        let member_valid = |m: &AccountKey| -> bool {
          let base = base_account_key(m);
          if base.provider_id.is_external() {
            exts_snapshot.iter().any(|e| e.account_key() == base)
          } else {
            accs_snapshot
              .iter()
              .any(|a| a.provider_id == base.provider_id && a.uuid == base.uuid)
          }
        };
        grp.members.retain(&member_valid);
        grp.member_roles.retain(|r| member_valid(&r.member));
        grp.thread_bindings.retain(|tb| member_valid(&tb.member));
        if grp.commander.as_ref().is_some_and(|c| !grp.members.contains(c)) {
          grp.commander = grp.members.first().cloned();
        }
        if let Some(existing) = locked.store.group_chats.iter_mut().find(|g| g.id == grp.id) {
          for m in grp.members {
            if !existing.members.contains(&m) {
              existing.members.push(m);
            }
          }
          for role in grp.member_roles {
            if existing.members.contains(&role.member)
              && !existing.member_roles.iter().any(|r| r.member == role.member)
            {
              existing.member_roles.push(role);
            }
          }
          if existing.workflow_mode == GroupWorkflowMode::Parallel
            && grp.workflow_mode != GroupWorkflowMode::Parallel
          {
            existing.workflow_mode = grp.workflow_mode;
            existing.max_relay_hops = grp.max_relay_hops;
          }
          existing.cross_member_context = grp.cross_member_context;
          if existing.commander.is_none() && grp.commander.is_some() {
            existing.commander = grp.commander.filter(|c| existing.members.contains(c));
          }
          if existing.shared_context.trim().is_empty() && !grp.shared_context.trim().is_empty() {
            existing.shared_context = grp.shared_context;
          }
          for sk in grp.shared_skills {
            if !existing.shared_skills.iter().any(|s| s.id == sk.id) {
              existing.shared_skills.push(sk);
            }
          }
          Self::merge_chat_messages(&mut existing.messages, grp.messages);
        } else if !grp.members.is_empty() {
          locked.store.group_chats.push(grp);
          merged_groups += 1;
        }
      }

      if !incoming_group_order.is_empty() && locked.store.group_chats.len() > 1 {
        locked.store.group_chats.sort_by_key(|g| {
          incoming_group_order
            .get(g.id.as_str())
            .copied()
            .unwrap_or(usize::MAX)
        });
      }

      for mut dc in payload.cue_direct_chats {
        let Some(norm_uuid) = normalize_uuid(&dc.account_uuid) else {
          continue;
        };
        let target_pid = dc.provider_id.clone().unwrap_or_else(ProviderId::cue);
        let owner_exists = if target_pid.is_external() {
          locked.store.external_agents.iter().any(|e| {
            e.account_key()
              == AccountKey {
                provider_id: target_pid.clone(),
                uuid: norm_uuid.clone(),
              }
          })
        } else {
          locked
            .store
            .accounts
            .iter()
            .any(|a| a.provider_id == target_pid && a.uuid == norm_uuid)
        };
        if !owner_exists {
          continue;
        }
        dc.account_uuid = norm_uuid.clone();
        dc.provider_id = if target_pid.is_cue() {
          None
        } else {
          Some(target_pid.clone())
        };
        for m in &mut dc.messages {
          if matches!(
            m.status,
            GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
          ) {
            m.stage_label = None;
            if m.content.trim().is_empty() {
              m.status = GroupReplyStatus::Error;
              m.error.get_or_insert_with(|| "同步时上轮回复未完成".to_string());
            } else {
              m.status = GroupReplyStatus::Done;
            }
          }
        }
        if let Some(existing) = locked.store.cue_direct_chats.iter_mut().find(|c| {
          c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &target_pid
            && c.account_uuid == norm_uuid
        }) {
          if existing.messages.is_empty() && existing.active_topic_id.is_none() {
            existing.active_topic_id = dc.active_topic_id.clone().filter(|id| {
              !existing.archived_topics.iter().any(|topic| &topic.id == id)
            });
            if existing.active_topic_id.is_some() {
              existing.active_topic_title = dc.active_topic_title.clone();
            }
          }
          let separate_topic = dc.active_topic_id.as_ref().is_some_and(|id| {
            existing.archived_topics.iter().any(|topic| &topic.id == id)
              || (existing.active_topic_id.is_some() && existing.active_topic_id.as_ref() != Some(id)
                && !existing.messages.iter().any(|local| dc.messages.iter().any(|msg| msg.id == local.id)))
          });
          if separate_topic {
            Self::archive_current_direct_topic(&mut dc);
          } else {
            if existing.thread_url.is_none() {
              existing.thread_url = dc.thread_url;
            }
            Self::merge_chat_messages(&mut existing.messages, dc.messages);
          }
          for topic in dc.archived_topics {
            Self::merge_chat_topic(existing, topic);
          }
          if existing.archived_topics.len() > 30 {
            existing.archived_topics.truncate(30);
          }
        } else {
          locked.store.cue_direct_chats.push(dc);
        }
      }

      let app_data_dir = locked.app_data_dir.clone();
      for acc in &locked.store.accounts {
        if !accepted_cookie_ts.contains_key(&(acc.provider_id.clone(), acc.uuid.clone())) {
          continue;
        }
        let key_str = format!("{}:{}", acc.provider_id.as_str(), acc.uuid);
        if acc.provider_id.is_dot() {
          if let Some(creds) = payload.dot_oauth_credentials.get(&key_str) {
            pending_dot_writes.push((
              AccountKey {
                provider_id: acc.provider_id.clone(),
                uuid: acc.uuid.clone(),
              },
              app_data_dir.join("profiles").join(&acc.uuid),
              creds.clone(),
            ));
          }
        }
        let Some(specs) = payload.account_cookies.get(&key_str) else {
          continue;
        };
        if specs.is_empty() {
          continue;
        }
        let Some(spec) = resolve_provider(&acc.provider_id) else {
          continue;
        };
        if !spec.info.enabled {
          continue;
        }
        let mut merged_specs = specs.clone();
        if acc.provider_id.is_cue() {
          let extracted_tok = specs
            .iter()
            .find(|c| {
              c.name.trim().eq_ignore_ascii_case("cue_session_id") && !c.value.trim().is_empty()
            })
            .or_else(|| {
              specs.iter().find(|c| {
                c.name.trim().eq_ignore_ascii_case("session_id") && !c.value.trim().is_empty()
              })
            })
            .map(|c| c.value.trim().to_string());
          if let Some(tok) = extracted_tok {
            for extra in crate::protocol_cue::build_cue_cookie_specs(&tok) {
              let already_has = merged_specs.iter().any(|existing| {
                existing.name == extra.name
                  && existing.domain.eq_ignore_ascii_case(&extra.domain)
                  && existing.path == extra.path
              });
              if !already_has {
                merged_specs.push(extra);
              }
            }
          }
        }
        let key = AccountKey {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
        };
        let effective_proxy_raw = Self::resolve_account_effective_proxy(&locked.store, &acc)
          .ok()
          .flatten()
          .and_then(|u| crate::proxy_bridge::resolve_local_http_proxy(&u).ok().or(Some(u)))
          .map(|u| u.to_string())
          .unwrap_or_default();
        pending_cookie_writes.push((
          key,
          spec,
          effective_proxy_raw,
          app_data_dir.join("profiles").join(&acc.uuid),
          merged_specs,
        ));
      }

      for key in &proxy_changed_keys {
        if let Some(acc) = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        {
          let eff = Self::resolve_account_effective_proxy(&locked.store, acc)
            .ok()
            .flatten();
          crate::protocol_client::evict_protocol_http_client(eff.as_ref());
        }
        #[cfg(desktop)]
        {
          locked.prewarm_failed.remove(key);
          if let Some(entry) = locked.warm_pool.remove(key) {
            Self::close_warm_entry(app, entry);
          }
        }
      }

      if let Err(error) = locked.persist() {
        locked.store = previous;
        crate::providers::sync_custom_providers(&locked.store.custom_providers);
        return Err(error);
      }
    }

    let proxy_sync_error = if merged_proxy_pools > 0 || !proxy_changed_keys.is_empty() {
      self.sync_singbox_runtime(app).await.err()
    } else {
      None
    };

    let mut skipped_cookie_accounts = 0usize;
    let mut first_cookie_err: Option<String> = None;
    let mut refreshed_keys: Vec<AccountKey> = Vec::new();

    let mut cookie_ok_keys: HashSet<AccountKey> = HashSet::new();

    for (key, spec, proxy_raw, profile_dir, specs) in pending_cookie_writes {
      let Ok(url) = Url::parse(&spec.info.entry_url) else {
        skipped_cookie_accounts += 1;
        continue;
      };
      match self
        .write_imported_cookies_to_store(app, &key, &url, &proxy_raw, &profile_dir, &specs)
        .await
      {
        Ok(_) => {
          cookie_ok_keys.insert(key.clone());
          if !refreshed_keys.contains(&key) {
            refreshed_keys.push(key);
          }
        }
        Err(err) => {
          eprintln!(
            "[sync-cookie-import] failed {:?} {}: {}",
            key.provider_id, key.uuid, err
          );
          if first_cookie_err.is_none() {
            first_cookie_err = Some(err);
          }
          skipped_cookie_accounts += 1;
        }
      }
    }

    for (key, profile_dir, creds) in pending_dot_writes {
      match crate::protocol_dot::save_oauth_credentials(&profile_dir, &creds) {
        Ok(_) => {
          cookie_ok_keys.insert(key.clone());
          if !refreshed_keys.contains(&key) {
            refreshed_keys.push(key);
          }
        }
        Err(err) => {
          eprintln!("[sync-dot-oauth-import] failed {}: {}", key.uuid, err);
          if first_cookie_err.is_none() {
            first_cookie_err = Some(err);
          }
          if !cookie_ok_keys.contains(&key) {
            skipped_cookie_accounts += 1;
          }
        }
      }
    }
    let imported_cookie_accounts = cookie_ok_keys.len();

    let snap = {
      let mut locked = self.inner.lock().await;
      let sync_mark_ts = now_ms();
      locked
        .recent_synced_cookie_keys
        .retain(|_, ts| sync_mark_ts.saturating_sub(*ts) <= 60_000);
      for key in &refreshed_keys {
        locked.account_page_errors.remove(key);
        locked
          .recent_synced_cookie_keys
          .insert(key.clone(), sync_mark_ts);
        #[cfg(desktop)]
        {
          locked.prewarm_failed.remove(key);
          locked.cookie_checked_at.remove(key);
        }
        if let Some(target) = locked
          .store
          .accounts
          .iter_mut()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        {
          target.auth_state = AuthState::Unknown;
          if let Some(&ts) = accepted_cookie_ts.get(&(key.provider_id.clone(), key.uuid.clone())) {
            if ts > target.auth_updated_at_ms {
              target.auth_updated_at_ms = ts;
            }
          }
          target.cookie_expires_at_ms = None;
          target.cookie_session_only = false;
        }
      }
      locked.persist_metadata()?;
      let mut notice = format!(
        "同步完成：新增 {} 个账号，更新 {} 个账号，写入 {} 个账号登录态",
        added_accounts, updated_accounts, imported_cookie_accounts
      );
      if merged_proxy_pools > 0 {
        notice.push_str(&format!("，合并 {} 个代理池", merged_proxy_pools));
      }
      if let Some(error) = proxy_sync_error {
        notice.push_str(&format!("，代理池启动失败（{error}）"));
      }
      if skipped_cookie_accounts > 0 {
        let reason = first_cookie_err.unwrap_or_else(|| "未知错误".to_string());
        notice.push_str(&format!(
          "，{} 个账号登录态写入失败（{}）",
          skipped_cookie_accounts, reason
        ));
      }
      if protected_cookie_accounts > 0 {
        notice.push_str(&format!(
          "，{} 个账号本地登录态较新，已跳过同步覆盖",
          protected_cookie_accounts
        ));
      }
      locked.notice = Some(notice);
      Self::snapshot_from_locked(&locked)
    };

    self.emit_snapshot(app, &snap);

    for key in &refreshed_keys {
      if key.provider_id.is_cue() {
        let _ = self.refresh_cue_account_status(app, &key.uuid).await;
      } else if key.provider_id.is_xiaodou() || key.provider_id.is_dot() {
        let _ = self
          .refresh_lightweight_account_status(app, key.clone(), false)
          .await;
      } else if key.provider_id.is_hark() || key.provider_id.is_muse() {
        let is_lightweight = {
          let locked = self.inner.lock().await;
          locked
            .store
            .accounts
            .iter()
            .any(|a| a.provider_id == key.provider_id && a.uuid == key.uuid && a.lightweight_chat)
        };
        if is_lightweight {
          let _ = self
            .refresh_lightweight_account_status(app, key.clone(), false)
            .await;
        }
      }
    }

    #[cfg(desktop)]
    for key in &refreshed_keys {
      let should_reload = {
        let locked = self.inner.lock().await;
        locked
          .active_slot
          .as_ref()
          .is_some_and(|s| &s.account_key == key)
          || locked.warm_pool.contains_key(key)
      };
      if should_reload {
        let _ = self
          .reload_account(app, key.provider_id.as_str(), &key.uuid)
          .await;
      }
    }

    let final_snap = self.get_snapshot().await;

    Ok(ImportSyncBundleResponse {
      snapshot: final_snap,
      summary: crate::sync_bundle::SyncImportSummary {
        added_accounts,
        updated_accounts,
        imported_cookie_accounts,
        skipped_cookie_accounts,
        merged_groups,
        merged_external_agents,
        merged_proxy_pools,
      },
    })
  }

  pub async fn export_sync_bundle(
    &self,
    app: &AppHandle,
    passphrase: String,
    include_proxy: bool,
    account_keys: Option<Vec<String>>,
  ) -> Result<crate::sync_bundle::ExportSyncBundleResponse, String> {
    let (payload, cookie_account_count) = self
      .build_sync_bundle_payload(app, include_proxy, account_keys.as_deref(), true)
      .await?;
    let account_count = payload.accounts.len();
    let bundle_json = crate::sync_bundle::encrypt_sync_bundle(&payload, &passphrase)?;
    if bundle_json.len() > crate::sync_bundle::MAX_SYNC_BODY_BYTES {
      return Err("加密备份超过 16 MB 导入上限，请分批选择账号导出".to_string());
    }
    let filename = format!("account-manager-sync-{}.maam", now_ms() / 1000);

    #[cfg(desktop)]
    let (saved_path, download_id) = {
      let base_dir = self
        .configured_download_directory()
        .or_else(|| app.path().app_data_dir().ok().map(|d| d.join("downloads")))
        .unwrap_or_else(|| app.path().app_data_dir().unwrap_or_else(|_| PathBuf::from(".")));
      if let Ok(dest) = Self::write_download_file(&base_dir, &filename, |output| {
        std::io::Write::write_all(output, bundle_json.as_bytes())
      }) {
        let id = self.download_counter.fetch_add(1, Ordering::SeqCst);
        self
          .recent_downloads
          .lock()
          .unwrap()
          .insert(id, dest.clone());
        (Some(dest.to_string_lossy().to_string()), Some(id))
      } else {
        (None, None)
      }
    };
    #[cfg(mobile)]
    let (saved_path, download_id) = (
      Some(
        Self::save_mobile_export(app, &filename, bundle_json.as_bytes(), "application/octet-stream")
          .await?,
      ),
      None,
    );

    Ok(crate::sync_bundle::ExportSyncBundleResponse {
      filename,
      saved_path,
      download_id,
      bundle_json,
      account_count,
      cookie_account_count,
    })
  }

  pub async fn import_sync_bundle(
    self: &Arc<Self>,
    app: &AppHandle,
    bundle_json: String,
    passphrase: String,
    include_proxy: bool,
  ) -> Result<ImportSyncBundleResponse, String> {
    let payload = crate::sync_bundle::decrypt_sync_bundle(&bundle_json, &passphrase)?;
    self.apply_sync_bundle(app, payload, include_proxy).await
  }

  pub async fn start_lan_sync_share(
    &self,
    app: &AppHandle,
    passphrase: Option<String>,
    include_proxy: bool,
    account_keys: Option<Vec<String>>,
  ) -> Result<crate::sync_bundle::LanSyncShareInfo, String> {
    let _ = self.stop_lan_sync_share(app).await;

    let pass = match passphrase.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
      Some(p) => crate::sync_bundle::validate_sync_passphrase(p)?,
      None => crate::sync_bundle::generate_lan_pin(),
    };

    let (payload, cookie_account_count) = self
      .build_sync_bundle_payload(app, include_proxy, account_keys.as_deref(), false)
      .await?;
    let account_count = payload.accounts.len();
    let encrypted = crate::sync_bundle::encrypt_sync_bundle(&payload, &pass)?;
    let started = crate::sync_bundle::spawn_lan_sync_server(encrypted, pass.clone(), 3, 180).await?;

    {
      let mut locked = self.inner.lock().await;
      if let Some(prev) = locked.lan_sync_cancel.take() {
        let _ = prev.send(());
      }
      locked.lan_sync_cancel = Some(started.cancel_tx);
    }

    Ok(crate::sync_bundle::LanSyncShareInfo {
      mode: "lan".to_string(),
      relay_url: None,
      address: started.address,
      passphrase: pass,
      sync_uri: started.sync_uri,
      qr_svg: started.qr_svg,
      expires_at_ms: started.expires_at_ms,
      max_downloads: started.max_downloads,
      account_count,
      cookie_account_count,
    })
  }

  pub async fn start_relay_sync_share(
    &self,
    app: &AppHandle,
    relay_url: Option<String>,
    include_proxy: bool,
    account_keys: Option<Vec<String>>,
  ) -> Result<crate::sync_bundle::LanSyncShareInfo, String> {
    let _ = self.stop_lan_sync_share(app).await;

    let base_url =
      crate::sync_bundle::normalize_relay_base_url(relay_url.as_deref().unwrap_or(""))?;
    let (payload, cookie_account_count) = self
      .build_sync_bundle_payload(app, include_proxy, account_keys.as_deref(), false)
      .await?;
    let account_count = payload.accounts.len();
    let prepared = crate::sync_bundle::prepare_relay_drop(&payload, &base_url, 3, 180)?;
    crate::sync_bundle::upload_relay_drop(app, &base_url, prepared.upload_json).await?;

    {
      let mut locked = self.inner.lock().await;
      locked.active_relay_drop = Some(crate::sync_bundle::ActiveRelayDrop {
        relay_url: base_url.clone(),
        channel_id: prepared.channel_id.clone(),
        delete_token: prepared.delete_token,
      });
    }

    let host = url::Url::parse(&base_url)
      .ok()
      .and_then(|u| u.host_str().map(str::to_string))
      .unwrap_or_else(|| base_url.clone());

    Ok(crate::sync_bundle::LanSyncShareInfo {
      mode: "relay".to_string(),
      relay_url: Some(base_url),
      address: format!("{host} / {}", &prepared.channel_id[..8]),
      passphrase: "每次随机 256-bit 密钥（仅含于二维码）".to_string(),
      sync_uri: prepared.sync_uri,
      qr_svg: prepared.qr_svg,
      expires_at_ms: prepared.expires_at_ms,
      max_downloads: prepared.max_downloads,
      account_count,
      cookie_account_count,
    })
  }

  pub async fn stop_lan_sync_share(&self, app: &AppHandle) -> Result<(), String> {
    let relay_drop = {
      let mut locked = self.inner.lock().await;
      if let Some(cancel) = locked.lan_sync_cancel.take() {
        let _ = cancel.send(());
      }
      locked.active_relay_drop.take()
    };
    if let Some(drop) = relay_drop {
      let _ = crate::sync_bundle::delete_relay_drop(app, &drop).await;
    }
    Ok(())
  }

  pub async fn pull_lan_sync_share(
    self: &Arc<Self>,
    app: &AppHandle,
    address: String,
    passphrase: String,
    include_proxy: bool,
  ) -> Result<ImportSyncBundleResponse, String> {
    if crate::sync_bundle::is_relay_sync_uri(&address) {
      let target = crate::sync_bundle::parse_relay_target(&address, &passphrase)?;
      let resp = crate::sync_bundle::fetch_relay_drop(app, &target).await?;
      let payload = crate::sync_bundle::decrypt_relay_drop(&resp, &target.key)?;
      return self.apply_sync_bundle(app, payload, include_proxy).await;
    }
    let (ip, port, pass) = crate::sync_bundle::parse_lan_target(&address, &passphrase)?;
    let encrypted = crate::sync_bundle::fetch_lan_sync_bundle(ip, port, &pass).await?;
    let payload = crate::sync_bundle::decrypt_sync_bundle(&encrypted, &pass)?;
    self.apply_sync_bundle(app, payload, include_proxy).await
  }

  pub async fn scan_sync_qr_code(&self, app: &AppHandle) -> Result<ScanQrResult, String> {
    #[cfg(mobile)]
    {
      let res = platform::mobile::scan_qr_code(app).await?;
      Ok(ScanQrResult {
        content: res.content,
        cancelled: res.cancelled,
      })
    }
    #[cfg(not(mobile))]
    {
      let _ = app;
      Err("桌面端请使用加密备份文件或输入局域网同步地址".to_string())
    }
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn persist_cloud_sync_config(
    &self,
    app: &AppHandle,
    req_cfg: &crate::sync_bundle::CloudSyncRequestConfig,
    resolved_gist_id: Option<&str>,
    sync_passphrase: Option<&str>,
    exported_at_ms: Option<u64>,
    status_note: Option<&str>,
  ) -> Result<(), String> {
    let clean_file = crate::sync_bundle::normalize_cloud_filename(req_cfg.filename.as_deref());
    let clean_slot = crate::sync_bundle::normalize_cloud_slot_id(&req_cfg.slot_id)
      .unwrap_or_else(|_| "default".to_string());
    let snap = {
      let mut locked = self.inner.lock().await;
      let previous = locked.store.settings.webdav.clone();
      let mut next = previous.clone();
      next.provider = req_cfg.provider;
      next.url = req_cfg.url.trim().to_string();
      next.username = req_cfg.username.trim().to_string();
      next.password = req_cfg.password.clone();
      next.filename = clean_file;
      next.auth_header_name = req_cfg.auth_header_name.trim().to_string();
      next.auth_token = req_cfg.auth_token.trim().to_string();
      next.gist_id = resolved_gist_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| req_cfg.gist_id.trim())
        .to_string();
      next.slot_id = clean_slot;
      if let Some(pass) = sync_passphrase {
        if !pass.trim().is_empty() {
          next.sync_passphrase = pass.to_string();
        }
      }
      if let Some(ts) = exported_at_ms {
        next.last_sync_at_ms = now_ms();
        if ts > next.last_remote_exported_at_ms {
          next.last_remote_exported_at_ms = ts;
        }
      }
      if let Some(st) = status_note {
        next.last_sync_status = st.to_string();
      }
      locked.store.settings.webdav = next;
      if let Err(err) = locked.persist_metadata() {
        locked.store.settings.webdav = previous;
        return Err(err);
      }
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(())
  }

  pub async fn test_cloud_sync(
    &self,
    app: &AppHandle,
    cfg: crate::sync_bundle::CloudSyncRequestConfig,
  ) -> Result<crate::sync_bundle::CloudSyncTestResult, String> {
    let res = crate::sync_bundle::test_cloud_sync_connection(app, &cfg).await?;
    let _ = self
      .persist_cloud_sync_config(
        app,
        &cfg,
        res.resolved_gist_id.as_deref(),
        None,
        None,
        Some("云端连接测试通过"),
      )
      .await;
    Ok(res)
  }

  pub async fn push_cloud_sync(
    &self,
    app: &AppHandle,
    cfg: crate::sync_bundle::CloudSyncRequestConfig,
    passphrase: String,
    include_proxy: bool,
    account_keys: Option<Vec<String>>,
  ) -> Result<crate::sync_bundle::CloudSyncPushResult, String> {
    crate::sync_bundle::validate_cloud_sync_request_config(&cfg, false)?;
    let _ = crate::sync_bundle::validate_sync_passphrase(&passphrase)?;
    let _guard = self.webdav_sync_lock.lock().await;
    if cfg.provider == CloudSyncProvider::SelfHosted {
      self
        .ensure_self_hosted_media_blobs_uploaded(app, &cfg.url, &cfg.auth_token, &passphrase)
        .await;
    }
    let ver = self.store_mutation_version.load(Ordering::SeqCst);
    let (payload, cookie_account_count) = self
      .build_sync_bundle_payload(app, include_proxy, account_keys.as_deref(), false)
      .await?;
    let exported_at = payload.exported_at_ms;
    let account_count = payload.accounts.len();
    let encrypted = crate::sync_bundle::encrypt_sync_bundle(&payload, &passphrase)?;
    let size_bytes = encrypted.len();
    let (remote_url, resolved_gist_id) =
      crate::sync_bundle::upload_cloud_sync_bundle(app, &cfg, encrypted).await?;
    self
      .last_pushed_mutation_version
      .store(ver, Ordering::SeqCst);
    let _ = self
      .persist_cloud_sync_config(
        app,
        &cfg,
        resolved_gist_id.as_deref(),
        Some(&passphrase),
        Some(exported_at),
        Some("已手动加密上传至云端"),
      )
      .await;
    Ok(crate::sync_bundle::CloudSyncPushResult {
      remote_url,
      resolved_gist_id,
      account_count,
      cookie_account_count,
      size_bytes,
    })
  }

  pub async fn pull_cloud_sync(
    self: &Arc<Self>,
    app: &AppHandle,
    cfg: crate::sync_bundle::CloudSyncRequestConfig,
    passphrase: String,
    include_proxy: bool,
  ) -> Result<ImportSyncBundleResponse, String> {
    crate::sync_bundle::validate_cloud_sync_request_config(&cfg, true)?;
    let _ = crate::sync_bundle::validate_sync_passphrase(&passphrase)?;
    let _guard = self.webdav_sync_lock.lock().await;
    let encrypted = crate::sync_bundle::download_cloud_sync_bundle(app, &cfg).await?;
    let payload = crate::sync_bundle::decrypt_sync_bundle(&encrypted, &passphrase)?;
    let exported_at = payload.exported_at_ms;
    let _ = self
      .persist_cloud_sync_config(
        app,
        &cfg,
        None,
        Some(&passphrase),
        Some(exported_at),
        Some("已从云端拉取并合并"),
      )
      .await;
    self.apply_sync_bundle(app, payload, include_proxy).await
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn update_cloud_sync_config(
    self: &Arc<Self>,
    app: &AppHandle,
    cfg: crate::sync_bundle::CloudSyncRequestConfig,
    sync_passphrase: &str,
    auto_sync_enabled: bool,
    auto_pull_on_startup: bool,
    auto_push_on_auth: bool,
    auto_pull_on_resume: bool,
    auto_push_interval_mins: u16,
    auto_include_proxy: bool,
  ) -> Result<ManagerSnapshot, String> {
    if auto_sync_enabled {
      crate::sync_bundle::validate_cloud_sync_request_config(&cfg, false)?;
      let _ = crate::sync_bundle::validate_sync_passphrase(sync_passphrase)?;
    }
    let clean_file = crate::sync_bundle::normalize_cloud_filename(cfg.filename.as_deref());
    let clean_slot = crate::sync_bundle::normalize_cloud_slot_id(&cfg.slot_id)
      .unwrap_or_else(|_| "default".to_string());
    let interval = auto_push_interval_mins.clamp(1, 1440);
    let (snap, next_cfg) = {
      let mut locked = self.inner.lock().await;
      let previous = locked.store.settings.webdav.clone();
      let mut next = previous.clone();
      next.provider = cfg.provider;
      next.url = cfg.url.trim().to_string();
      next.username = cfg.username.trim().to_string();
      next.password = cfg.password;
      next.filename = clean_file;
      next.auth_header_name = cfg.auth_header_name.trim().to_string();
      next.auth_token = cfg.auth_token.trim().to_string();
      next.gist_id = cfg.gist_id.trim().to_string();
      next.slot_id = clean_slot;
      next.sync_passphrase = sync_passphrase.to_string();
      next.auto_sync_enabled = auto_sync_enabled;
      next.auto_pull_on_startup = auto_pull_on_startup;
      next.auto_push_on_auth = auto_push_on_auth;
      next.auto_pull_on_resume = auto_pull_on_resume;
      next.auto_push_interval_mins = interval;
      next.auto_include_proxy = auto_include_proxy;
      next.sync_realtime_enabled = cfg.sync_realtime_enabled;
      if (previous.provider == CloudSyncProvider::SelfHosted
        && next.provider != CloudSyncProvider::SelfHosted)
        || (next.provider == CloudSyncProvider::SelfHosted
          && (previous.url.trim() != next.url || previous.username.trim() != next.username))
      {
        next.sync_events_cursor = 0;
      }
      next.last_sync_status = if auto_sync_enabled {
        format!("已开启自动同步（每 {interval} 分钟 / 登录变更即时触发）")
      } else {
        "自动同步已关闭".to_string()
      };
      locked.store.settings.webdav = next.clone();
      if let Err(err) = locked.persist_metadata() {
        locked.store.settings.webdav = previous;
        return Err(err);
      }
      (Self::snapshot_from_locked(&locked), next)
    };
    self
      .self_hosted_rt
      .sync_with_config(Arc::clone(self), app.clone(), next_cfg);
    let _ = snap;
    let updated_snap = self.get_snapshot().await;
    self.emit_snapshot(app, &updated_snap);
    Ok(updated_snap)
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn export_cloud_sync_config_qr(
    &self,
    cfg: crate::sync_bundle::CloudSyncRequestConfig,
    sync_passphrase: String,
    auto_sync_enabled: bool,
    auto_pull_on_startup: bool,
    auto_push_on_auth: bool,
    auto_pull_on_resume: bool,
    auto_push_interval_mins: u16,
    auto_include_proxy: bool,
  ) -> Result<crate::sync_bundle::CloudSyncConfigQrResult, String> {
    let payload = crate::sync_bundle::CloudSyncSharePayload {
      v: 1,
      provider: cfg.provider,
      url: cfg.url.trim().to_string(),
      username: cfg.username.trim().to_string(),
      password: cfg.password,
      filename: crate::sync_bundle::normalize_cloud_filename(cfg.filename.as_deref()),
      auth_header_name: cfg.auth_header_name.trim().to_string(),
      auth_token: cfg.auth_token.trim().to_string(),
      gist_id: cfg.gist_id.trim().to_string(),
      slot_id: crate::sync_bundle::normalize_cloud_slot_id(&cfg.slot_id)?,
      sync_passphrase,
      auto_sync_enabled,
      auto_pull_on_startup,
      auto_push_on_auth,
      auto_pull_on_resume,
      auto_push_interval_mins: auto_push_interval_mins.clamp(1, 1440),
      auto_include_proxy,
      sync_realtime_enabled: cfg.sync_realtime_enabled,
    };
    crate::sync_bundle::encode_cloud_sync_config_uri(&payload)
  }

  pub async fn import_cloud_sync_config_uri(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uri: String,
    pull_now: bool,
  ) -> Result<ManagerSnapshot, String> {
    let payload = crate::sync_bundle::decode_cloud_sync_config_uri(&raw_uri)?;
    let req_cfg = crate::sync_bundle::CloudSyncRequestConfig {
      provider: payload.provider,
      url: payload.url,
      username: payload.username,
      password: payload.password,
      filename: Some(payload.filename),
      auth_header_name: payload.auth_header_name,
      auth_token: payload.auth_token,
      gist_id: payload.gist_id,
      slot_id: payload.slot_id,
      sync_realtime_enabled: payload.sync_realtime_enabled,
    };
    let snap = self
      .update_cloud_sync_config(
        app,
        req_cfg.clone(),
        &payload.sync_passphrase,
        payload.auto_sync_enabled,
        payload.auto_pull_on_startup,
        payload.auto_push_on_auth,
        payload.auto_pull_on_resume,
        payload.auto_push_interval_mins,
        payload.auto_include_proxy,
      )
      .await?;

    if pull_now
      && crate::sync_bundle::validate_cloud_sync_request_config(&req_cfg, true).is_ok()
    {
      match self
        .pull_cloud_sync(
          app,
          req_cfg,
          payload.sync_passphrase,
          payload.auto_include_proxy,
        )
        .await
      {
        Ok(res) => return Ok(res.snapshot),
        Err(err) if err.contains("404") || err.contains("尚无") => return Ok(snap),
        Err(err) => return Err(err),
      }
    }
    Ok(snap)
  }

  pub async fn test_webdav_sync(
    &self,
    app: &AppHandle,
    url: String,
    username: String,
    password: String,
    filename: Option<String>,
  ) -> Result<crate::sync_bundle::WebDavTestResult, String> {
    let res = crate::sync_bundle::test_webdav_connection(
      app,
      &url,
      &username,
      &password,
      filename.as_deref(),
    )
    .await?;
    let cfg = crate::sync_bundle::CloudSyncRequestConfig {
      provider: CloudSyncProvider::Webdav,
      url,
      username,
      password,
      filename,
      auth_header_name: String::new(),
      auth_token: String::new(),
      gist_id: String::new(),
      slot_id: "default".to_string(),
      sync_realtime_enabled: false,
    };
    let _ = self
      .persist_cloud_sync_config(app, &cfg, None, None, None, Some("WebDAV 连接测试通过"))
      .await;
    Ok(res)
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn push_webdav_sync(
    &self,
    app: &AppHandle,
    url: String,
    username: String,
    password: String,
    filename: Option<String>,
    passphrase: String,
    include_proxy: bool,
    account_keys: Option<Vec<String>>,
  ) -> Result<crate::sync_bundle::WebDavPushResult, String> {
    let cfg = crate::sync_bundle::CloudSyncRequestConfig {
      provider: CloudSyncProvider::Webdav,
      url,
      username,
      password,
      filename,
      auth_header_name: String::new(),
      auth_token: String::new(),
      gist_id: String::new(),
      slot_id: "default".to_string(),
      sync_realtime_enabled: false,
    };
    let res = self
      .push_cloud_sync(app, cfg, passphrase, include_proxy, account_keys)
      .await?;
    Ok(crate::sync_bundle::WebDavPushResult {
      remote_url: res.remote_url,
      account_count: res.account_count,
      cookie_account_count: res.cookie_account_count,
      size_bytes: res.size_bytes,
    })
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn pull_webdav_sync(
    self: &Arc<Self>,
    app: &AppHandle,
    url: String,
    username: String,
    password: String,
    filename: Option<String>,
    passphrase: String,
    include_proxy: bool,
  ) -> Result<ImportSyncBundleResponse, String> {
    let cfg = crate::sync_bundle::CloudSyncRequestConfig {
      provider: CloudSyncProvider::Webdav,
      url,
      username,
      password,
      filename,
      auth_header_name: String::new(),
      auth_token: String::new(),
      gist_id: String::new(),
      slot_id: "default".to_string(),
      sync_realtime_enabled: false,
    };
    self
      .pull_cloud_sync(app, cfg, passphrase, include_proxy)
      .await
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn update_webdav_auto_sync(
    self: &Arc<Self>,
    app: &AppHandle,
    url: &str,
    username: &str,
    password: &str,
    filename: Option<&str>,
    sync_passphrase: &str,
    auto_sync_enabled: bool,
    auto_pull_on_startup: bool,
    auto_push_interval_mins: u16,
    auto_include_proxy: bool,
  ) -> Result<ManagerSnapshot, String> {
    let (push_on_auth, pull_on_resume) = {
      let locked = self.inner.lock().await;
      (
        locked.store.settings.webdav.auto_push_on_auth,
        locked.store.settings.webdav.auto_pull_on_resume,
      )
    };
    let cfg = crate::sync_bundle::CloudSyncRequestConfig {
      provider: CloudSyncProvider::Webdav,
      url: url.to_string(),
      username: username.to_string(),
      password: password.to_string(),
      filename: filename.map(ToString::to_string),
      auth_header_name: String::new(),
      auth_token: String::new(),
      gist_id: String::new(),
      slot_id: "default".to_string(),
      sync_realtime_enabled: false,
    };
    self
      .update_cloud_sync_config(
        app,
        cfg,
        sync_passphrase,
        auto_sync_enabled,
        auto_pull_on_startup,
        push_on_auth,
        pull_on_resume,
        auto_push_interval_mins,
        auto_include_proxy,
      )
      .await
  }

  pub(super) async fn update_webdav_sync_meta(
    &self,
    app: &AppHandle,
    sync_at_ms: Option<u64>,
    remote_exported_at_ms: Option<u64>,
    status: String,
    resolved_gist_id: Option<&str>,
  ) {
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let w = &mut locked.store.settings.webdav;
      if let Some(ts) = sync_at_ms {
        w.last_sync_at_ms = ts;
      }
      if let Some(rts) = remote_exported_at_ms {
        if rts > w.last_remote_exported_at_ms {
          w.last_remote_exported_at_ms = rts;
        }
      }
      if let Some(gid) = resolved_gist_id.map(str::trim).filter(|s| !s.is_empty()) {
        w.gist_id = gid.to_string();
      }
      w.last_sync_status = status;
      if locked.persist_metadata().is_ok() {
        Some(Self::snapshot_from_locked(&locked))
      } else {
        None
      }
    };
    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
  }

  pub(crate) fn schedule_auth_cloud_push(self: &Arc<Self>, app: &AppHandle) {
    let seq = self.auth_sync_push_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let mgr = Arc::clone(self);
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
      tokio::time::sleep(tokio::time::Duration::from_secs(3)).await;
      if mgr.auth_sync_push_seq.load(Ordering::SeqCst) != seq {
        return;
      }
      let enabled = {
        let locked = mgr.inner.lock().await;
        locked.conflicts.is_empty()
          && locked.store.settings.webdav.auto_sync_enabled
          && locked.store.settings.webdav.auto_push_on_auth
      };
      if enabled {
        mgr.run_cloud_auto_push(&app_handle, true).await;
      }
    });
  }

  pub(crate) fn trigger_cloud_pull_on_resume(
    self: &Arc<Self>,
    app: &AppHandle,
    cooldown_ms: u64,
  ) {
    let now = now_ms();
    let prev = self.last_resume_pull_ms.load(Ordering::SeqCst);
    if now > prev && now - prev < cooldown_ms {
      return;
    }
    if self
      .last_resume_pull_ms
      .compare_exchange(prev, now, Ordering::SeqCst, Ordering::SeqCst)
      .is_err()
    {
      return;
    }
    let mgr = Arc::clone(self);
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
      let enabled = {
        let locked = mgr.inner.lock().await;
        locked.conflicts.is_empty()
          && locked.store.settings.webdav.auto_sync_enabled
          && locked.store.settings.webdav.auto_pull_on_resume
      };
      if enabled {
        mgr.run_cloud_auto_pull(&app_handle, false).await;
      }
    });
  }

  pub(crate) async fn run_cloud_auto_pull(self: &Arc<Self>, app: &AppHandle, is_startup: bool) {
    let cfg = {
      let locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return;
      }
      locked.store.settings.webdav.clone()
    };
    if !cfg.auto_sync_enabled || cfg.sync_passphrase.trim().len() < 4 {
      return;
    }
    if is_startup && !cfg.auto_pull_on_startup {
      return;
    }
    if !is_startup
      && !cfg.auto_pull_on_resume
      && !(cfg.provider == CloudSyncProvider::SelfHosted && cfg.sync_realtime_enabled)
    {
      return;
    }
    let req_cfg = crate::sync_bundle::CloudSyncRequestConfig::from_webdav_config(&cfg);
    if crate::sync_bundle::validate_cloud_sync_request_config(&req_cfg, true).is_err() {
      return;
    }
    let prefix = if is_startup { "启动" } else { "恢复" };
    let _guard = self.webdav_sync_lock.lock().await;
    let encrypted = match crate::sync_bundle::download_cloud_sync_bundle(app, &req_cfg).await {
      Ok(data) => data,
      Err(err) => {
        if err.contains("404") || err.contains("尚无") || err.contains("不存在") {
          self
            .update_webdav_sync_meta(
              app,
              None,
              None,
              "云端尚无备份，变更后将自动创建".to_string(),
              None,
            )
            .await;
        } else {
          self
            .update_webdav_sync_meta(
              app,
              None,
              None,
              format!("{prefix}自动拉取跳过：{err}"),
              None,
            )
            .await;
        }
        return;
      }
    };
    let payload = match crate::sync_bundle::decrypt_sync_bundle(&encrypted, &cfg.sync_passphrase) {
      Ok(p) => p,
      Err(err) => {
        self
          .update_webdav_sync_meta(app, None, None, format!("自动解密失败：{err}"), None)
          .await;
        return;
      }
    };
    let remote_ts = payload.exported_at_ms;
    if remote_ts <= cfg.last_remote_exported_at_ms {
      self
        .update_webdav_sync_meta(
          app,
          Some(now_ms()),
          None,
          format!("{prefix}检查：本地已是最新"),
          None,
        )
        .await;
      return;
    }
    match self
      .apply_sync_bundle(app, payload, cfg.auto_include_proxy)
      .await
    {
      Ok(res) => {
        let mut locked = self.inner.lock().await;
        locked.notice = None;
        drop(locked);
        self
          .update_webdav_sync_meta(
            app,
            Some(now_ms()),
            Some(remote_ts),
            format!(
              "{prefix}已自动合并（新增 {} / 更新 {} 账号 / 同步 {} 登录态）",
              res.summary.added_accounts,
              res.summary.updated_accounts,
              res.summary.imported_cookie_accounts
            ),
            None,
          )
          .await;
      }
      Err(err) => {
        self
          .update_webdav_sync_meta(
            app,
            None,
            None,
            format!("{prefix}自动合并失败：{err}"),
            None,
          )
          .await;
      }
    }
  }

  pub(super) async fn run_cloud_auto_push(self: &Arc<Self>, app: &AppHandle, bypass_interval: bool) {
    let cur_ver = self.store_mutation_version.load(Ordering::SeqCst);
    let pushed_ver = self.last_pushed_mutation_version.load(Ordering::SeqCst);
    if !bypass_interval && (cur_ver == 0 || cur_ver == pushed_ver) {
      return;
    }
    let cfg = {
      let locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return;
      }
      locked.store.settings.webdav.clone()
    };
    if !cfg.auto_sync_enabled || cfg.sync_passphrase.trim().len() < 4 {
      return;
    }
    let req_cfg = crate::sync_bundle::CloudSyncRequestConfig::from_webdav_config(&cfg);
    if crate::sync_bundle::validate_cloud_sync_request_config(&req_cfg, false).is_err() {
      return;
    }
    if !bypass_interval {
      let interval_ms = u64::from(cfg.auto_push_interval_mins.max(1)) * 60_000;
      let now = now_ms();
      if cfg.last_sync_at_ms > 0 && now.saturating_sub(cfg.last_sync_at_ms) < interval_ms {
        return;
      }
    }

    let _guard = self.webdav_sync_lock.lock().await;
    let mut remote_ts_seen = cfg.last_remote_exported_at_ms;
    // 先检查云端是否有更新版本，若有则先按时间戳增量合并防覆盖
    if crate::sync_bundle::validate_cloud_sync_request_config(&req_cfg, true).is_ok() {
      if let Ok(encrypted_remote) =
        crate::sync_bundle::download_cloud_sync_bundle(app, &req_cfg).await
      {
        if let Ok(remote_payload) =
          crate::sync_bundle::decrypt_sync_bundle(&encrypted_remote, &cfg.sync_passphrase)
        {
          if remote_payload.exported_at_ms > remote_ts_seen {
            remote_ts_seen = remote_payload.exported_at_ms;
            if self
              .apply_sync_bundle(app, remote_payload, cfg.auto_include_proxy)
              .await
              .is_ok()
            {
              let mut locked = self.inner.lock().await;
              locked.notice = None;
            }
          }
        }
      }
    }

    if cfg.provider == CloudSyncProvider::SelfHosted {
      self
        .ensure_self_hosted_media_blobs_uploaded(
          app,
          &cfg.url,
          &cfg.auth_token,
          &cfg.sync_passphrase,
        )
        .await;
    }
    let target_ver = self.store_mutation_version.load(Ordering::SeqCst);
    let (payload, _) = match self
      .build_sync_bundle_payload(app, cfg.auto_include_proxy, None, false)
      .await
    {
      Ok(v) => v,
      Err(err) => {
        self
          .update_webdav_sync_meta(
            app,
            None,
            Some(remote_ts_seen),
            format!("自动同步打包失败：{err}"),
            None,
          )
          .await;
        return;
      }
    };
    let new_exported_at = payload.exported_at_ms;
    let encrypted = match crate::sync_bundle::encrypt_sync_bundle(&payload, &cfg.sync_passphrase) {
      Ok(b) => b,
      Err(err) => {
        self
          .update_webdav_sync_meta(
            app,
            None,
            Some(remote_ts_seen),
            format!("自动加密失败：{err}"),
            None,
          )
          .await;
        return;
      }
    };
    match crate::sync_bundle::upload_cloud_sync_bundle(app, &req_cfg, encrypted).await {
      Ok((_, resolved_gist_id)) => {
        self
          .last_pushed_mutation_version
          .store(target_ver, Ordering::SeqCst);
        let status_label = if bypass_interval {
          "登录态变更已自动同步至云端".to_string()
        } else {
          "自动静默同步完成".to_string()
        };
        self
          .update_webdav_sync_meta(
            app,
            Some(now_ms()),
            Some(new_exported_at.max(remote_ts_seen)),
            status_label,
            resolved_gist_id.as_deref(),
          )
          .await;
      }
      Err(err) => {
        self
          .update_webdav_sync_meta(
            app,
            None,
            Some(remote_ts_seen),
            format!("自动上传失败：{err}"),
            None,
          )
          .await;
      }
    }
  }

  pub(super) fn group_metadata_event_payload(
    g: &GroupChatRecord,
  ) -> crate::self_hosted_sync::SyncEventPayload {
    let mut slim = g.clone();
    slim.messages.clear();
    crate::self_hosted_sync::SyncEventPayload::GroupUpsert { group: slim }
  }

  pub(super) fn sanitize_sync_message_for_event(msg: &GroupChatMessage) -> GroupChatMessage {
    let mut out = msg.clone();
    for m in &mut out.media {
      if m.url.starts_with("data:") && m.url.len() > 128 * 1024 {
        m.url.clear();
      }
    }
    out
  }

  pub(super) fn merge_message_media_sync_blobs(
    existing: &mut GroupChatMessage,
    incoming: &GroupChatMessage,
  ) -> bool {
    if incoming.media.is_empty() {
      return false;
    }
    if existing.media.is_empty() {
      existing.media = incoming.media.clone();
      return true;
    }
    let mut changed = false;
    for inc in &incoming.media {
      let Some(ref sha) = inc.sync_blob_sha256 else {
        continue;
      };
      if let Some(target) = existing.media.iter_mut().find(|em| {
        em.sync_blob_sha256.is_none()
          && ((em.local_path.is_some() && em.local_path == inc.local_path)
            || (!em.url.is_empty() && em.url == inc.url)
            || (em.name.is_some() && em.name == inc.name && em.kind == inc.kind))
      }) {
        target.sync_blob_sha256 = Some(sha.clone());
        changed = true;
      }
    }
    changed
  }

  pub(super) async fn ensure_self_hosted_media_blobs_uploaded(
    &self,
    app: &AppHandle,
    url: &str,
    token: &str,
    passphrase: &str,
  ) {
    if url.trim().is_empty()
      || token.trim().is_empty()
      || passphrase.trim().chars().count() < 4
    {
      return;
    }
    let (app_data_dir, pending_files) = {
      let locked = self.inner.lock().await;
      let mut names = Vec::<String>::new();
      let mut seen = HashSet::<String>::new();
      let mut collect_msgs = |msgs: &[GroupChatMessage]| {
        for msg in msgs {
          for m in &msg.media {
            if m.sync_blob_sha256.is_some() {
              continue;
            }
            if let Some(ref lp) = m.local_path {
              if let Ok(safe) = Self::validate_media_cache_filename(lp) {
                let s = safe.to_string();
                if seen.insert(s.clone()) {
                  names.push(s);
                }
              }
            }
          }
        }
      };
      for grp in &locked.store.group_chats {
        collect_msgs(&grp.messages);
      }
      for dc in &locked.store.cue_direct_chats {
        collect_msgs(&dc.messages);
        for topic in &dc.archived_topics {
          collect_msgs(&topic.messages);
        }
      }
      (locked.app_data_dir.clone(), names)
    };
    if pending_files.is_empty() {
      return;
    }
    let mut uploaded = HashMap::<String, String>::new();
    let cache_dir = app_data_dir.join("media_cache");
    for fname in pending_files {
      let path = cache_dir.join(&fname);
      let Ok(meta) = std::fs::metadata(&path) else {
        continue;
      };
      if meta.len() == 0 || meta.len() > crate::sync_bundle::MAX_SYNC_BLOB_RAW_BYTES as u64 {
        continue;
      }
      let Ok(bytes) = tokio::fs::read(&path).await else {
        continue;
      };
      if let Ok(sha) = crate::self_hosted_sync::upload_encrypted_blob(
        app,
        url,
        token,
        passphrase,
        &bytes,
      )
      .await
      {
        uploaded.insert(fname, sha);
      }
    }
    if uploaded.is_empty() {
      return;
    }
    let mut locked = self.inner.lock().await;
    let mut changed = false;
    let apply_msgs = |msgs: &mut [GroupChatMessage], changed_flag: &mut bool| {
      for msg in msgs {
        for m in &mut msg.media {
          if m.sync_blob_sha256.is_none() {
            if let Some(ref lp) = m.local_path {
              if let Some(sha) = uploaded.get(lp.trim()) {
                m.sync_blob_sha256 = Some(sha.clone());
                *changed_flag = true;
              }
            }
          }
        }
      }
    };
    for grp in &mut locked.store.group_chats {
      apply_msgs(&mut grp.messages, &mut changed);
    }
    for dc in &mut locked.store.cue_direct_chats {
      apply_msgs(&mut dc.messages, &mut changed);
      for topic in &mut dc.archived_topics {
        apply_msgs(&mut topic.messages, &mut changed);
      }
    }
    if changed {
      locked.persist_or_notify(MessageWrites::All);
    }
  }

  pub(super) fn spawn_self_hosted_event_push(
    app: &AppHandle,
    cfg: &crate::storage::WebDavConfig,
    rt: &Arc<crate::self_hosted_sync::SelfHostedRealtimeRuntime>,
    kind: &'static str,
    entity_id: String,
    payload: crate::self_hosted_sync::SyncEventPayload,
  ) {
    Self::spawn_self_hosted_event_push_with_media(app, cfg, rt, None, kind, entity_id, payload);
  }

  pub(super) fn spawn_self_hosted_event_push_with_media(
    app: &AppHandle,
    cfg: &crate::storage::WebDavConfig,
    rt: &Arc<crate::self_hosted_sync::SelfHostedRealtimeRuntime>,
    app_data_dir: Option<PathBuf>,
    kind: &'static str,
    entity_id: String,
    mut payload: crate::self_hosted_sync::SyncEventPayload,
  ) {
    if cfg.provider != CloudSyncProvider::SelfHosted
      || !cfg.auto_sync_enabled
      || !cfg.sync_realtime_enabled
      || cfg.url.trim().is_empty()
      || cfg.auth_token.trim().is_empty()
      || cfg.sync_passphrase.trim().chars().count() < 4
    {
      return;
    }
    let app_clone = app.clone();
    let rt_clone = Arc::clone(rt);
    let url = cfg.url.clone();
    let token = cfg.auth_token.clone();
    let passphrase = cfg.sync_passphrase.clone();
    let event_id = Uuid::new_v4().hyphenated().to_string();
    tauri::async_runtime::spawn(async move {
      if let Some(ref data_dir) = app_data_dir {
        match &mut payload {
          crate::self_hosted_sync::SyncEventPayload::GroupMessageUpsert { message, .. }
          | crate::self_hosted_sync::SyncEventPayload::DirectMessageUpsert { message, .. } => {
            for m in &mut message.media {
              if m.sync_blob_sha256.is_some() {
                continue;
              }
              let Some(ref lp) = m.local_path else {
                continue;
              };
              if let Ok(safe) = Self::validate_media_cache_filename(lp) {
                let path = data_dir.join("media_cache").join(safe);
                if let Ok(bytes) = tokio::fs::read(&path).await {
                  if !bytes.is_empty()
                    && bytes.len() <= crate::sync_bundle::MAX_SYNC_BLOB_RAW_BYTES
                  {
                    if let Ok(sha) = crate::self_hosted_sync::upload_encrypted_blob(
                      &app_clone,
                      &url,
                      &token,
                      &passphrase,
                      &bytes,
                    )
                    .await
                    {
                      m.sync_blob_sha256 = Some(sha);
                    }
                  }
                }
              }
            }
          }
          _ => {}
        }
      }
      if let Ok(latest_seq) = crate::self_hosted_sync::push_single_event(
        &app_clone,
        &url,
        &token,
        &passphrase,
        &event_id,
        kind,
        &entity_id,
        &payload,
      )
      .await
      {
        rt_clone.advance_seq(latest_seq);
      }
    });
  }

  pub(crate) async fn enqueue_group_upsert_by_id(&self, app: &AppHandle, group_id: &str) {
    let locked = self.inner.lock().await;
    if let Some(g) = locked.store.group_chats.iter().find(|g| g.id == group_id) {
      Self::spawn_self_hosted_event_push(
        app,
        &locked.store.settings.webdav,
        &self.self_hosted_rt,
        "group_upsert",
        group_id.to_string(),
        Self::group_metadata_event_payload(g),
      );
    }
  }

  pub(super) fn resolve_remote_target_for_external(
    locked: &InnerState,
    ext: &ExternalAgentRecord,
  ) -> Option<String> {
    let local_id = locked.store.settings.webdav.sync_device_id.trim();
    let host_id = ext.host_device_id.as_deref()?.trim();
    if host_id.is_empty() || host_id == local_id {
      None
    } else {
      Some(host_id.to_string())
    }
  }

  pub(crate) async fn push_local_host_presence(&self, app: &AppHandle) {
    #[cfg(desktop)]
    {
      let locked = self.inner.lock().await;
      let cfg = locked.store.settings.webdav.clone();
      let dev_id = cfg.sync_device_id.trim().to_string();
      if dev_id.is_empty() {
        return;
      }
      let remote_control_enabled = locked.store.settings.computer_use.enabled
        && locked.store.settings.computer_use.allow_remote_control;
      let hosted_agent_ids = locked
        .store
        .external_agents
        .iter()
        .filter(|e| {
          e.host_device_id.as_deref() == Some(dev_id.as_str())
            || (e.host_device_id.is_none() && e.requires_host_binding())
        })
        .map(|e| e.id.clone())
        .collect::<Vec<_>>();
      Self::spawn_self_hosted_event_push(
        app,
        &cfg,
        &self.self_hosted_rt,
        "remote_host_presence",
        dev_id.clone(),
        crate::self_hosted_sync::SyncEventPayload::RemoteHostPresence {
          device_id: dev_id,
          device_name: crate::self_hosted_sync::default_device_name(),
          platform: platform::current_platform_name().to_string(),
          remote_control_enabled,
          hosted_agent_ids,
          updated_at_ms: now_ms(),
        },
      );
    }
    #[cfg(not(desktop))]
    {
      let _ = app;
    }
  }

  pub(crate) async fn current_self_hosted_cursor(&self) -> u64 {
    let locked = self.inner.lock().await;
    locked.store.settings.webdav.sync_events_cursor
  }

  pub(crate) async fn apply_self_hosted_sync_events(
    self: &Arc<Self>,
    app: &AppHandle,
    envelopes: Vec<crate::self_hosted_sync::SelfHostedEventEnvelope>,
  ) -> Result<usize, String> {
    if envelopes.is_empty() {
      return Ok(0);
    }
    let (passphrase, local_device_id) = {
      let locked = self.inner.lock().await;
      let w = &locked.store.settings.webdav;
      if w.provider != CloudSyncProvider::SelfHosted || w.sync_passphrase.trim().chars().count() < 4
      {
        return Err("尚未配置自建同步加密口令".to_string());
      }
      (w.sync_passphrase.clone(), w.sync_device_id.clone())
    };

    let mut max_seq = 0u64;
    let mut non_local_count = 0usize;
    let mut decoded: Vec<crate::self_hosted_sync::SyncEventPayload> = Vec::new();
    let mut first_decrypt_err: Option<String> = None;

    for env in envelopes {
      max_seq = max_seq.max(env.seq);
      if !local_device_id.is_empty() && env.device_id == local_device_id {
        continue;
      }
      non_local_count += 1;
      match crate::self_hosted_sync::decrypt_event_payload(&env.ciphertext, &passphrase) {
        Ok(payload) => decoded.push(payload),
        Err(err) => {
          if first_decrypt_err.is_none() {
            first_decrypt_err = Some(err);
          }
        }
      }
    }

    if non_local_count > 0 && decoded.is_empty() {
      if let Some(err) = first_decrypt_err {
        return Err(err);
      }
    }

    struct PendingRemoteDirectDispatch {
      key: AccountKey,
      ext: ExternalAgentRecord,
      content: String,
      attachments: Vec<crate::protocol_client::DirectUploadAttachment>,
      context_prompt: Option<String>,
      user_msg_id: String,
      assistant_msg_id: String,
    }

    struct PendingRemoteToolCall {
      call_id: String,
      source_device_id: String,
      tool: String,
      args: serde_json::Value,
      approved_by_user: bool,
    }

    let applied_count = decoded.len();
    let mut pending_dispatches: Vec<PendingRemoteDirectDispatch> = Vec::new();
    let mut pending_approvals: Vec<(String, String)> = Vec::new();
    let mut pending_cancels: Vec<(AccountKey, String)> = Vec::new();
    let mut pending_remote_tool_calls: Vec<PendingRemoteToolCall> = Vec::new();
    let mut pending_remote_result_ids: Vec<(String, RemoteToolExecResult)> = Vec::new();
    let mut immediate_tool_rejects: Vec<(String, String, String)> = Vec::new();
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let mut changed = false;

      for event in decoded {
        match event {
          crate::self_hosted_sync::SyncEventPayload::GroupUpsert { mut group } => {
            if group.id.trim().is_empty() || group.name.trim().is_empty() {
              continue;
            }
            if let Some(existing) = locked
              .store
              .group_chats
              .iter_mut()
              .find(|g| g.id == group.id)
            {
              existing.name = group.name;
              existing.members = group.members;
              existing.member_roles = group.member_roles;
              existing.workflow_mode = group.workflow_mode;
              existing.max_relay_hops = group.max_relay_hops;
              existing.commander = group.commander;
              existing.cross_member_context = group.cross_member_context;
              existing.shared_context = group.shared_context;
              existing.shared_skills = group.shared_skills;
              Self::merge_chat_messages(&mut existing.messages, group.messages);
              changed = true;
            } else {
              group.messages.sort_by_key(|m| m.created_at_ms);
              locked.store.group_chats.push(group);
              changed = true;
            }
          }
          crate::self_hosted_sync::SyncEventPayload::GroupMessageUpsert { group_id, mut message } => {
            if matches!(
              message.status,
              GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
            ) {
              message.stage_label = None;
              if message.content.trim().is_empty() {
                message.status = GroupReplyStatus::Error;
                message
                  .error
                  .get_or_insert_with(|| "同步时上轮回复未完成".to_string());
              } else {
                message.status = GroupReplyStatus::Done;
              }
            }
            if let Some(existing_grp) = locked
              .store
              .group_chats
              .iter_mut()
              .find(|g| g.id == group_id)
            {
              if let Some(existing_msg) = existing_grp
                .messages
                .iter_mut()
                .find(|m| m.id == message.id)
              {
                let media_merged = Self::merge_message_media_sync_blobs(existing_msg, &message);
                let should_update = (message.status == GroupReplyStatus::Done
                  && existing_msg.status != GroupReplyStatus::Done)
                  || message.content.len() > existing_msg.content.len()
                  || (existing_msg.media.is_empty() && !message.media.is_empty());
                if should_update {
                  *existing_msg = message;
                  changed = true;
                } else if media_merged {
                  changed = true;
                }
              } else {
                existing_grp.messages.push(message);
                existing_grp.messages.sort_by_key(|m| m.created_at_ms);
                changed = true;
              }
            }
          }
          crate::self_hosted_sync::SyncEventPayload::GroupDelete { group_id, .. } => {
            let before = locked.store.group_chats.len();
            locked.store.group_chats.retain(|g| g.id != group_id);
            if locked.store.group_chats.len() != before {
              if locked.active_group_id.as_deref() == Some(group_id.as_str()) {
                locked.active_group_id =
                  locked.store.group_chats.first().map(|g| g.id.clone());
              }
              changed = true;
            }
          }
          crate::self_hosted_sync::SyncEventPayload::DirectMessageUpsert {
            provider_id,
            account_uuid,
            thread_url,
            mut message,
          } => {
            let Some(norm_uuid) = normalize_uuid(&account_uuid) else {
              continue;
            };
            let is_remote_hosted = provider_id.is_external()
              && locked.store.external_agents.iter().any(|e| {
                e.account_key().provider_id == provider_id
                  && e.id == norm_uuid
                  && Self::resolve_remote_target_for_external(&locked, e).is_some()
              });
            let is_recent_msg = now_ms().saturating_sub(message.created_at_ms) <= 180_000;
            if matches!(
              message.status,
              GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
            ) && !(is_remote_hosted && is_recent_msg)
            {
              message.stage_label = None;
              if message.content.trim().is_empty() {
                message.status = GroupReplyStatus::Error;
                message
                  .error
                  .get_or_insert_with(|| "同步时上轮回复未完成".to_string());
              } else {
                message.status = GroupReplyStatus::Done;
              }
            }
            let pos = locked
              .store
              .cue_direct_chats
              .iter()
              .position(|c| {
                c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &provider_id
                  && c.account_uuid == norm_uuid
              })
              .unwrap_or_else(|| {
                locked.store.cue_direct_chats.push(CueDirectChatRecord {
                  provider_id: if provider_id.is_cue() {
                    None
                  } else {
                    Some(provider_id.clone())
                  },
                  account_uuid: norm_uuid.clone(),
                  thread_url: thread_url.clone(),
                  last_remote_event_id: None,
                  active_topic_id: None,
                  active_topic_title: None,
                  archived_topics: Vec::new(),
                  messages: Vec::new(),
                });
                locked.store.cue_direct_chats.len() - 1
              });
            let chat = &mut locked.store.cue_direct_chats[pos];
            if chat.thread_url.is_none() && thread_url.is_some() {
              chat.thread_url = thread_url;
              changed = true;
            }
            if let Some(existing_msg) = chat.messages.iter_mut().find(|m| m.id == message.id) {
              let media_merged = Self::merge_message_media_sync_blobs(existing_msg, &message);
              let existing_terminal = matches!(
                existing_msg.status,
                GroupReplyStatus::Done | GroupReplyStatus::Error | GroupReplyStatus::NeedsAuth
              );
              let incoming_terminal = matches!(
                message.status,
                GroupReplyStatus::Done | GroupReplyStatus::Error | GroupReplyStatus::NeedsAuth
              );
              let should_update = if existing_terminal && !incoming_terminal {
                false
              } else if existing_msg.status == GroupReplyStatus::WaitingApproval
                && matches!(message.status, GroupReplyStatus::Sending | GroupReplyStatus::Streaming)
              {
                false
              } else if message.status == GroupReplyStatus::WaitingApproval
                && existing_msg.status == GroupReplyStatus::WaitingApproval
              {
                existing_msg.pending_approval.as_ref().map(|a| &a.approval_id)
                  != message.pending_approval.as_ref().map(|a| &a.approval_id)
              } else {
                (incoming_terminal && !existing_terminal)
                  || (message.status == GroupReplyStatus::WaitingApproval
                    && existing_msg.status != GroupReplyStatus::WaitingApproval)
                  || (message.status == GroupReplyStatus::Streaming
                    && (existing_msg.status != GroupReplyStatus::Streaming
                      || message.stage_label != existing_msg.stage_label
                      || message.content.len() >= existing_msg.content.len()))
                  || message.content.len() > existing_msg.content.len()
                  || (existing_msg.media.is_empty() && !message.media.is_empty())
              };
              if should_update {
                *existing_msg = message;
                changed = true;
              } else if media_merged {
                changed = true;
              }
            } else {
              chat.messages.push(message);
              chat.messages.sort_by_key(|m| m.created_at_ms);
              changed = true;
            }
          }
          crate::self_hosted_sync::SyncEventPayload::NoteUpsert { note } => {
            if note.id.trim().is_empty() {
              continue;
            }
            if let Some(existing) = locked.store.notes.iter_mut().find(|n| n.id == note.id) {
              if note.updated_at_ms >= existing.updated_at_ms {
                *existing = note;
                changed = true;
              }
            } else {
              locked.store.notes.push(note);
              changed = true;
            }
            locked.store.notes.sort_by(|a, b| {
              b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
            });
            if locked.store.notes.len() > 500 {
              locked.store.notes.truncate(500);
            }
          }
          crate::self_hosted_sync::SyncEventPayload::NoteDelete { note_id, .. } => {
            let before = locked.store.notes.len();
            locked.store.notes.retain(|n| n.id != note_id);
            if locked.store.notes.len() != before {
              changed = true;
            }
          }
          crate::self_hosted_sync::SyncEventPayload::RemoteHostPresence {
            device_id,
            device_name,
            platform,
            remote_control_enabled,
            hosted_agent_ids,
            updated_at_ms,
          } => {
            let clean_id = device_id.trim().to_string();
            if clean_id.is_empty() || clean_id == local_device_id {
              continue;
            }
            let effective_seen = updated_at_ms.min(now_ms());
            let mut updated_presence = false;
            match locked.remote_hosts.get_mut(&clean_id) {
              Some(existing) => {
                if existing.remote_control_enabled != remote_control_enabled
                  || existing.device_name != device_name
                  || existing.hosted_agent_ids != hosted_agent_ids
                {
                  updated_presence = true;
                }
                existing.device_name = device_name;
                existing.platform = platform;
                existing.remote_control_enabled = remote_control_enabled;
                existing.hosted_agent_ids = hosted_agent_ids;
                existing.last_seen_ms = effective_seen;
              }
              None => {
                locked.remote_hosts.insert(
                  clean_id.clone(),
                  crate::storage::RemoteHostPresence {
                    device_id: clean_id,
                    device_name,
                    platform,
                    remote_control_enabled,
                    hosted_agent_ids,
                    last_seen_ms: effective_seen,
                  },
                );
                updated_presence = true;
              }
            }
            if updated_presence {
              changed = true;
            }
          }
          crate::self_hosted_sync::SyncEventPayload::RemoteTaskDispatch {
            target_device_id,
            source_device_id: _,
            provider_id,
            account_uuid,
            user_msg_id,
            assistant_msg_id,
            content,
            attachments,
            created_at_ms,
          } => {
            if target_device_id.trim() != local_device_id || local_device_id.is_empty() {
              continue;
            }
            if now_ms().saturating_sub(created_at_ms) > 120_000 {
              continue;
            }
            let Some(norm_uuid) = normalize_uuid(&account_uuid) else {
              continue;
            };
            let key = AccountKey {
              provider_id: provider_id.clone(),
              uuid: norm_uuid.clone(),
            };
            let already_exists = locked.store.cue_direct_chats.iter().any(|c| {
              c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
                && c.account_uuid == norm_uuid
                && c.messages.iter().any(|m| m.id == assistant_msg_id)
            });
            if already_exists {
              continue;
            }

            let matched_ext = locked
              .store
              .external_agents
              .iter()
              .find(|e| {
                e.account_key() == key
                  && e
                    .host_device_id
                    .as_deref()
                    .is_none_or(|hid| hid == local_device_id)
              })
              .cloned();
            let remote_allowed = cfg!(desktop)
              && locked.store.settings.computer_use.enabled
              && locked.store.settings.computer_use.allow_remote_control;

            if !remote_allowed || matched_ext.is_none() {
              let err_text = if !remote_allowed {
                "目标电脑未开启「允许远程控制」或电脑控制开关".to_string()
              } else {
                "目标电脑未找到对应的本地 Agent 配置".to_string()
              };
              let err_msg = GroupChatMessage {
                id: assistant_msg_id.clone(),
                role: "assistant".to_string(),
                sender: Some(key.clone()),
                sender_name: matched_ext
                  .as_ref()
                  .map(|e| e.name.clone())
                  .unwrap_or_else(|| "远程电脑".to_string()),
                content: String::new(),
                created_at_ms: now_ms(),
                status: GroupReplyStatus::Error,
                targets: Vec::new(),
                error: Some(err_text),
                stage_label: None,
                hop_depth: 0,
                auto_routed_channel: None,
                media: Vec::new(),
                pending_approval: None,
                remote_id: None,
                note_actions: Vec::new(),
                reply_to_id: None,
                task: None,
              };
              Self::spawn_self_hosted_event_push(
                app,
                &locked.store.settings.webdav,
                &self.self_hosted_rt,
                "direct_message_upsert",
                format!("{}:{}:{}", key.provider_id.as_str(), norm_uuid, assistant_msg_id),
                crate::self_hosted_sync::SyncEventPayload::DirectMessageUpsert {
                  provider_id: key.provider_id,
                  account_uuid: norm_uuid,
                  thread_url: None,
                  message: err_msg,
                },
              );
              continue;
            }

            let ext = matched_ext.unwrap();
            let user_media = if attachments.is_empty() {
              Vec::new()
            } else {
              Self::cache_user_upload_attachments(&locked.app_data_dir, &attachments)
                .unwrap_or_default()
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
            let pos = locked
              .store
              .cue_direct_chats
              .iter()
              .position(|c| {
                c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
                  && c.account_uuid == norm_uuid
              })
              .unwrap_or_else(|| {
                locked.store.cue_direct_chats.push(CueDirectChatRecord {
                  provider_id: if key.provider_id.is_cue() {
                    None
                  } else {
                    Some(key.provider_id.clone())
                  },
                  account_uuid: norm_uuid.clone(),
                  thread_url: None,
                  last_remote_event_id: None,
                  active_topic_id: None,
                  active_topic_title: None,
                  archived_topics: Vec::new(),
                  messages: Vec::new(),
                });
                locked.store.cue_direct_chats.len() - 1
              });
            let clean_content = content.trim().chars().take(20000).collect::<String>();
            let base_p = if clean_content.is_empty() && !attachments.is_empty() {
              "请查看并处理我上传的附件。"
            } else {
              clean_content.as_str()
            };
            let mut ctx_prompt =
              Self::build_muse_direct_prompt(&locked.store.cue_direct_chats[pos].messages, base_p);
            if locked.store.settings.ai_note_access_enabled {
              let note_prefix = note_agent::build_note_index_prompt(&locked.store.notes);
              let base_user = ctx_prompt.take().unwrap_or_else(|| base_p.to_string());
              ctx_prompt = Some(format!("{note_prefix}\n\n{base_user}"));
            }
            #[cfg(desktop)]
            if let Some(ref attach_note) = cached_attach_note {
              let base_user = ctx_prompt.take().unwrap_or_else(|| base_p.to_string());
              ctx_prompt = Some(format!("{base_user}\n\n{attach_note}"));
            }

            let now_ts = now_ms();
            let user_msg = GroupChatMessage {
              id: user_msg_id.clone(),
              role: "user".to_string(),
              sender: None,
              sender_name: "我（远程）".to_string(),
              content: clean_content.clone(),
              created_at_ms: created_at_ms.min(now_ts),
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
            let assistant_msg = GroupChatMessage {
              id: assistant_msg_id.clone(),
              role: "assistant".to_string(),
              sender: Some(key.clone()),
              sender_name: ext.name.clone(),
              content: String::new(),
              created_at_ms: now_ts,
              status: GroupReplyStatus::Sending,
              targets: Vec::new(),
              error: None,
              stage_label: Some("收到远程指令，正在处理…".to_string()),
              hop_depth: 0,
              auto_routed_channel: None,
              media: Vec::new(),
              pending_approval: None,
              remote_id: None,
              note_actions: Vec::new(),
              reply_to_id: None,
              task: None,
            };
            let msgs = &mut locked.store.cue_direct_chats[pos].messages;
            msgs.push(user_msg);
            msgs.push(assistant_msg);
            changed = true;
            pending_dispatches.push(PendingRemoteDirectDispatch {
              key,
              ext,
              content: clean_content,
              attachments,
              context_prompt: ctx_prompt,
              user_msg_id,
              assistant_msg_id,
            });
          }
          crate::self_hosted_sync::SyncEventPayload::RemoteApprovalDecision {
            target_device_id,
            provider_id: _,
            account_uuid: _,
            msg_id: _,
            approval_id,
            decision,
          } => {
            if target_device_id.trim() != local_device_id
              || local_device_id.is_empty()
              || !locked.store.settings.computer_use.enabled
              || !locked.store.settings.computer_use.allow_remote_control
            {
              continue;
            }
            for c in &mut locked.store.cue_direct_chats {
              for m in &mut c.messages {
                if m
                  .pending_approval
                  .as_ref()
                  .is_some_and(|ap| ap.approval_id == approval_id)
                {
                  m.pending_approval = None;
                  m.status = GroupReplyStatus::Streaming;
                  m.stage_label = Some(if decision.to_ascii_lowercase().contains("deny") {
                    "远程已拒绝，继续处理…".to_string()
                  } else {
                    "远程已授权，继续执行…".to_string()
                  });
                  changed = true;
                }
              }
            }
            pending_approvals.push((approval_id, decision));
          }
          crate::self_hosted_sync::SyncEventPayload::RemoteTaskCancel {
            target_device_id,
            provider_id,
            account_uuid,
            msg_id,
          } => {
            if target_device_id.trim() != local_device_id
              || local_device_id.is_empty()
              || !locked.store.settings.computer_use.enabled
              || !locked.store.settings.computer_use.allow_remote_control
            {
              continue;
            }
            if let Some(norm_uuid) = normalize_uuid(&account_uuid) {
              pending_cancels.push((
                AccountKey {
                  provider_id,
                  uuid: norm_uuid,
                },
                msg_id,
              ));
            }
          }
          crate::self_hosted_sync::SyncEventPayload::RemoteToolCall {
            call_id,
            target_device_id,
            source_device_id,
            tool,
            args,
            caller_name: _,
            approved_by_user,
          } => {
            if target_device_id.trim() != local_device_id || local_device_id.is_empty() {
              continue;
            }
            if !cfg!(desktop)
              || !locked.store.settings.computer_use.enabled
              || !locked.store.settings.computer_use.allow_remote_control
            {
              immediate_tool_rejects.push((
                call_id,
                source_device_id,
                "目标电脑未开启「允许远程控制」".to_string(),
              ));
              continue;
            }
            pending_remote_tool_calls.push(PendingRemoteToolCall {
              call_id,
              source_device_id,
              tool,
              args,
              approved_by_user,
            });
          }
          crate::self_hosted_sync::SyncEventPayload::RemoteToolResult {
            call_id,
            target_device_id,
            source_device_id: _,
            ok,
            text,
            screenshot_jpeg_b64,
            outbound_file_name,
            outbound_file_blob_sha256,
            outbound_file_mime,
            outbound_file_size_bytes,
          } => {
            if target_device_id.trim() != local_device_id || local_device_id.is_empty() {
              continue;
            }
            pending_remote_result_ids.push((
              call_id,
              RemoteToolExecResult {
                ok,
                text,
                screenshot_jpeg_b64,
                outbound_file_name,
                outbound_file_blob_sha256,
                outbound_file_mime,
                outbound_file_size_bytes,
              },
            ));
          }
        }
      }

      let prev_cursor = locked.store.settings.webdav.sync_events_cursor;
      let cursor_advanced = max_seq > prev_cursor;
      if cursor_advanced {
        locked.store.settings.webdav.sync_events_cursor = max_seq;
      }
      if changed || cursor_advanced {
        let saved = if changed { locked.persist() } else { locked.persist_metadata() };
        if let Err(error) = saved {
          locked.store.settings.webdav.sync_events_cursor = prev_cursor;
          return Err(error);
        }
      }
      if max_seq > 0 {
        self.self_hosted_rt.advance_seq(max_seq);
      }
      locked.self_hosted_sync_status = self.self_hosted_rt.status();
      if changed || cursor_advanced {
        Some(Self::snapshot_from_locked(&locked))
      } else {
        None
      }
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
    for (ap_id, decision) in pending_approvals {
      crate::desktop_tools::resolve_pending_desktop_approval(&ap_id, &decision);
    }
    for (key, msg_id) in pending_cancels {
      let mut matched_inflight = false;
      if let Ok(mut map) = self.direct_inflight_cancels.lock() {
        if let Some(tx) = map.remove(&(key.provider_id.clone(), key.uuid.clone(), msg_id.clone())) {
          matched_inflight = true;
          let _ = tx.send(());
        }
      }
      if matched_inflight {
        crate::desktop_tools::trigger_emergency_stop();
      }
      let _ = self.finalize_cancelled_direct_reply(app, &key, &msg_id).await;
    }
    for item in pending_dispatches {
      self.dispatch_direct_turn(
        app,
        item.key,
        None,
        None,
        Some(item.ext),
        item.content,
        item.attachments,
        None,
        None,
        item.context_prompt,
        Some(item.user_msg_id),
        item.assistant_msg_id,
        true,
      );
    }
    for (call_id, res) in pending_remote_result_ids {
      if let Ok(mut map) = self.remote_tool_waiters.lock() {
        if let Some(tx) = map.remove(&call_id) {
          let _ = tx.send(res);
        }
      }
    }
    if !immediate_tool_rejects.is_empty() || !pending_remote_tool_calls.is_empty() {
      let (webdav_cfg, cu_settings, local_dev_id) = {
        let locked = self.inner.lock().await;
        (
          locked.store.settings.webdav.clone(),
          locked.store.settings.computer_use.clone(),
          locked.store.settings.webdav.sync_device_id.clone(),
        )
      };
      for (call_id, source_device_id, err_text) in immediate_tool_rejects {
        Self::spawn_self_hosted_event_push(
          app,
          &webdav_cfg,
          &self.self_hosted_rt,
          "remote_tool_result",
          call_id.clone(),
          crate::self_hosted_sync::SyncEventPayload::RemoteToolResult {
            call_id,
            target_device_id: source_device_id,
            source_device_id: local_dev_id.clone(),
            ok: false,
            text: err_text,
            screenshot_jpeg_b64: None,
            outbound_file_name: None,
            outbound_file_blob_sha256: None,
            outbound_file_mime: None,
            outbound_file_size_bytes: None,
          },
        );
      }
      for call in pending_remote_tool_calls {
        let app_c = app.clone();
        let webdav_c = webdav_cfg.clone();
        let rt_c = Arc::clone(&self.self_hosted_rt);
        let cu_c = cu_settings.clone();
        let src_dev = local_dev_id.clone();
        tauri::async_runtime::spawn(async move {
          let risk = crate::desktop_tools::classify_tool_risk(&call.tool, &call.args);
          let policy_err = match (risk, cu_c.approval_mode) {
            (crate::desktop_tools::DesktopToolRisk::ReadOnly, _) => None,
            (_, crate::storage::ComputerUseApprovalMode::AutoAll) => None,
            (
              crate::desktop_tools::DesktopToolRisk::Gui,
              crate::storage::ComputerUseApprovalMode::AutoGuiAskShell,
            ) => None,
            _ if call.approved_by_user => None,
            _ => Some("目标电脑权限策略未授权远程直接执行该高危操作"),
          };
          let (ok, mut text, screenshot_jpeg_b64, outbound_file, mut outbound_file_name, mut outbound_file_blob_sha256, mut outbound_file_mime, mut outbound_file_size_bytes) =
            if let Some(msg) = policy_err {
              (false, msg.to_string(), None, None, None, None, None, None)
            } else {
              match crate::desktop_tools::execute_desktop_tool(&call.tool, &call.args, &cu_c).await {
                Ok(out) => (true, out.text, out.screenshot_jpeg_b64, out.outbound_file, None, None, None, None),
                Err(e) => (false, e, None, None, None, None, None, None),
              }
            };
          if ok {
            if let Some((abs_path, custom_name_opt)) = outbound_file {
              let custom_name = custom_name_opt.unwrap_or_else(|| {
                std::path::Path::new(&abs_path)
                  .file_name()
                  .map(|s| s.to_string_lossy().to_string())
                  .unwrap_or_else(|| "file.bin".to_string())
              });
              if let Ok(bytes) = tokio::fs::read(&abs_path).await {
                if !bytes.is_empty() && bytes.len() <= crate::sync_bundle::MAX_SYNC_BLOB_RAW_BYTES {
                  match crate::self_hosted_sync::upload_encrypted_blob(
                    &app_c,
                    &webdav_c.url,
                    &webdav_c.auth_token,
                    &webdav_c.sync_passphrase,
                    &bytes,
                  )
                  .await
                  {
                    Ok(sha) => {
                      let ext_mime = Self::mime_from_cache_filename(&custom_name).to_string();
                      outbound_file_name = Some(custom_name);
                      outbound_file_blob_sha256 = Some(sha);
                      outbound_file_mime = Some(ext_mime);
                      outbound_file_size_bytes = Some(bytes.len() as u64);
                    }
                    Err(e) => {
                      text.push_str(&format!("\n（文件加密上传同步失败：{e}）"));
                    }
                  }
                } else if bytes.len() > crate::sync_bundle::MAX_SYNC_BLOB_RAW_BYTES {
                  text.push_str("\n（文件超过 14MB 远程同步上限，无法直接回传手机端）");
                }
              }
            }
          }
          Self::spawn_self_hosted_event_push(
            &app_c,
            &webdav_c,
            &rt_c,
            "remote_tool_result",
            call.call_id.clone(),
            crate::self_hosted_sync::SyncEventPayload::RemoteToolResult {
              call_id: call.call_id,
              target_device_id: call.source_device_id,
              source_device_id: src_dev,
              ok,
              text,
              screenshot_jpeg_b64,
              outbound_file_name,
              outbound_file_blob_sha256,
              outbound_file_mime,
              outbound_file_size_bytes,
            },
          );
        });
      }
    }
    Ok(applied_count)
  }

  pub(crate) async fn self_hosted_sync_pull_events_internal(
    self: &Arc<Self>,
    app: &AppHandle,
  ) -> Result<usize, String> {
    let mut total_applied = 0usize;
    for _ in 0..20 {
      let (url, token, cursor) = {
        let locked = self.inner.lock().await;
        let w = &locked.store.settings.webdav;
        if w.provider != CloudSyncProvider::SelfHosted
          || w.url.trim().is_empty()
          || w.auth_token.trim().is_empty()
          || w.sync_passphrase.trim().chars().count() < 4
        {
          return Ok(total_applied);
        }
        (w.url.clone(), w.auth_token.clone(), w.sync_events_cursor)
      };

      let page =
        crate::self_hosted_sync::pull_events(app, &url, &token, cursor, 200).await?;
      self.self_hosted_rt.advance_seq(page.latest_seq);
      if page.events.is_empty() {
        break;
      }
      let next_cursor = page.events.iter().map(|e| e.seq).max().unwrap_or(cursor);
      let applied = self.apply_self_hosted_sync_events(app, page.events).await?;
      total_applied += applied;
      if !page.has_more || next_cursor <= cursor {
        break;
      }
    }
    Ok(total_applied)
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn self_hosted_sync_auth(
    self: &Arc<Self>,
    app: &AppHandle,
    url: String,
    username: String,
    password: String,
    invite_code: Option<String>,
    sync_passphrase: String,
    is_register: bool,
    sync_realtime_enabled: bool,
  ) -> Result<ManagerSnapshot, String> {
    let _ = crate::sync_bundle::validate_sync_passphrase(&sync_passphrase)?;
    let local_dev_id = {
      let mut locked = self.inner.lock().await;
      let prev = locked.store.settings.webdav.sync_device_id.clone();
      let dev_id = locked.store.settings.webdav.ensure_device_id();
      if locked.store.settings.webdav.sync_device_id != prev {
        locked.persist_or_notify(MessageWrites::Unchanged);
      }
      dev_id
    };
    let (clean_url, auth) = crate::self_hosted_sync::auth_register_or_login(
      app,
      &url,
      &username,
      &password,
      invite_code.as_deref(),
      Some(&local_dev_id),
      is_register,
    )
    .await?;

    let (next_cfg, prev_local_has_data) = {
      let mut locked = self.inner.lock().await;
      let has_data = !locked.store.accounts.is_empty()
        || !locked.store.group_chats.is_empty()
        || !locked.store.cue_direct_chats.is_empty()
        || !locked.store.notes.is_empty()
        || !locked.store.external_agents.is_empty();
      let previous = locked.store.settings.webdav.clone();
      let mut next = previous.clone();
      let identity_changed = previous.provider != CloudSyncProvider::SelfHosted
        || previous.url.trim() != clean_url
        || previous.username.trim() != auth.username;
      next.provider = CloudSyncProvider::SelfHosted;
      next.url = clean_url.clone();
      next.username = auth.username.clone();
      next.password.clear();
      next.auth_token = auth.access_token;
      next.sync_device_id = auth.device_id;
      next.sync_passphrase = sync_passphrase;
      next.auto_sync_enabled = true;
      next.sync_realtime_enabled = sync_realtime_enabled;
      if identity_changed {
        next.sync_events_cursor = 0;
        next.last_remote_exported_at_ms = 0;
      }
      next.last_sync_at_ms = now_ms();
      next.last_sync_status = if is_register {
        format!("已注册并登录自建账号 {}", auth.username)
      } else {
        format!("已登录自建账号 {}", auth.username)
      };
      locked.store.settings.webdav = next.clone();
      if let Err(err) = locked.persist_metadata() {
        locked.store.settings.webdav = previous;
        return Err(err);
      }
      (next, has_data)
    };

    self.run_cloud_auto_pull(app, false).await;
    let _ = self.self_hosted_sync_pull_events_internal(app).await;
    let remote_still_empty = {
      let locked = self.inner.lock().await;
      locked.store.settings.webdav.last_remote_exported_at_ms == 0
    };
    if prev_local_has_data && remote_still_empty {
      self.mark_store_dirty();
      self.run_cloud_auto_push(app, true).await;
    }
    self
      .self_hosted_rt
      .sync_with_config(Arc::clone(self), app.clone(), next_cfg);
    let snap = self.get_snapshot().await;
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn self_hosted_sync_list_devices(
    &self,
    app: &AppHandle,
  ) -> Result<Vec<crate::self_hosted_sync::SelfHostedDeviceInfo>, String> {
    let (url, token) = {
      let locked = self.inner.lock().await;
      let w = &locked.store.settings.webdav;
      if w.provider != CloudSyncProvider::SelfHosted || w.auth_token.trim().is_empty() {
        return Err("请先登录自建同步账号".to_string());
      }
      (w.url.clone(), w.auth_token.clone())
    };
    crate::self_hosted_sync::list_devices(app, &url, &token).await
  }

  pub async fn self_hosted_sync_revoke_device(
    self: &Arc<Self>,
    app: &AppHandle,
    device_id: &str,
  ) -> Result<Vec<crate::self_hosted_sync::SelfHostedDeviceInfo>, String> {
    let (url, token, local_device_id) = {
      let locked = self.inner.lock().await;
      let w = &locked.store.settings.webdav;
      if w.provider != CloudSyncProvider::SelfHosted || w.auth_token.trim().is_empty() {
        return Err("请先登录自建同步账号".to_string());
      }
      (
        w.url.clone(),
        w.auth_token.clone(),
        w.sync_device_id.clone(),
      )
    };
    crate::self_hosted_sync::revoke_device(app, &url, &token, device_id).await?;
    if !local_device_id.is_empty() && device_id.trim() == local_device_id {
      let _ = self.self_hosted_sync_logout(app).await;
      return Ok(Vec::new());
    }
    crate::self_hosted_sync::list_devices(app, &url, &token).await
  }

  pub async fn self_hosted_sync_logout(
    &self,
    app: &AppHandle,
  ) -> Result<ManagerSnapshot, String> {
    let (url, token) = {
      let locked = self.inner.lock().await;
      let w = &locked.store.settings.webdav;
      (w.url.clone(), w.auth_token.clone())
    };
    if !url.trim().is_empty() && !token.trim().is_empty() {
      let _ = crate::self_hosted_sync::logout(app, &url, &token).await;
    }
    self.self_hosted_rt.stop();
    let snap = {
      let mut locked = self.inner.lock().await;
      locked.store.settings.webdav.auth_token.clear();
      locked.store.settings.webdav.last_sync_status = "已退出自建同步账号".to_string();
      locked.remote_hosts.clear();
      locked.persist_metadata()?;
      locked.self_hosted_sync_status = self.self_hosted_rt.status();
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn self_hosted_sync_pull_events_now(
    self: &Arc<Self>,
    app: &AppHandle,
  ) -> Result<ManagerSnapshot, String> {
    self.run_cloud_auto_pull(app, false).await;
    let applied = self.self_hosted_sync_pull_events_internal(app).await?;
    let snap = {
      let mut locked = self.inner.lock().await;
      locked.store.settings.webdav.last_sync_at_ms = now_ms();
      locked.store.settings.webdav.last_sync_status = if applied > 0 {
        format!("已同步 {applied} 条最新消息与变更")
      } else {
        "实时消息已是最新".to_string()
      };
      locked.persist_or_notify(MessageWrites::Unchanged);
      locked.self_hosted_sync_status = self.self_hosted_rt.status();
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }
}
