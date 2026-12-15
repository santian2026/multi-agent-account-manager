use super::*;

impl SessionManager {
  pub(super) fn normalize_group_member_key(raw: &AccountKey) -> Option<AccountKey> {
    if raw.provider_id.is_cue() {
      let (base, role) = parse_cue_role_uuid(&raw.uuid)?;
      let uuid = match role {
        Some(uid) => format_cue_role_uuid(&base, &uid),
        None => base,
      };
      Some(AccountKey {
        provider_id: raw.provider_id.clone(),
        uuid,
      })
    } else {
      normalize_uuid(&raw.uuid).map(|uuid| AccountKey {
        provider_id: raw.provider_id.clone(),
        uuid,
      })
    }
  }

  pub(super) fn find_group_member_account_locked<'a>(
    locked: &'a InnerState,
    key: &AccountKey,
  ) -> Option<&'a AccountRecord> {
    let base = base_account_key(key);
    locked
      .store
      .accounts
      .iter()
      .find(|a| a.provider_id == base.provider_id && a.uuid == base.uuid)
  }

  pub(super) fn resolve_member_alias_locked(locked: &InnerState, key: &AccountKey) -> Option<String> {
    if key.provider_id.is_external() {
      locked
        .store
        .external_agents
        .iter()
        .find(|e| e.account_key() == *key)
        .map(|e| e.name.clone())
    } else {
      let acc = Self::find_group_member_account_locked(locked, key)?;
      if let Some(role_uid) = cue_role_uid_from_key(key) {
        if let Some(prof) = acc.cue_agents.iter().find(|p| p.agent_uid == role_uid) {
          let role_name = prof.name.trim();
          if !role_name.is_empty() {
            return Some(format!("{}·{}", role_name, acc.alias.trim()));
          }
        }
      }
      Some(acc.alias.clone())
    }
  }

  pub(super) fn is_account_group_eligible(acc: &AccountRecord, now: u64) -> bool {
    resolve_provider(&acc.provider_id).is_some_and(|s| s.info.enabled)
      && acc.auth_state == AuthState::Authenticated
      && acc.cookie_expires_at_ms.is_none_or(|exp| exp > now)
  }

  pub(super) fn normalize_group_members(
    locked: &InnerState,
    raw_members: Vec<AccountKey>,
    allowed_existing: Option<&[AccountKey]>,
  ) -> Result<Vec<AccountKey>, String> {
    let now = now_ms();
    let mut members = Vec::new();
    for raw in raw_members {
      let Some(key) = Self::normalize_group_member_key(&raw) else {
        continue;
      };
      if members.contains(&key) {
        continue;
      }
      if key.provider_id.is_external() {
        if !locked
          .store
          .external_agents
          .iter()
          .any(|e| e.account_key() == key)
        {
          return Err("所选 API/CLI 成员不存在或已被移除".to_string());
        }
        members.push(key);
        continue;
      }
      let Some(acc) = Self::find_group_member_account_locked(locked, &key) else {
        return Err("所选账号不存在或已被移除".to_string());
      };
      if acc.auth_state == AuthState::LoggedOut {
        return Err(format!("账号「{}」已退出登录，不能加入群聊", acc.alias));
      }
      let already_member = allowed_existing.is_some_and(|ex| ex.contains(&key));
      if !already_member && !Self::is_account_group_eligible(acc, now) {
        return Err(format!(
          "账号「{}」尚未完成有效登录（或登录态已过期）",
          acc.alias
        ));
      }
      if let Some(role_uid) = cue_role_uid_from_key(&key) {
        if !already_member && !acc.cue_agents.iter().any(|p| p.agent_uid == role_uid) {
          return Err(format!("账号「{}」中未找到所选 Cue 角色", acc.alias));
        }
      }
      members.push(key);
    }

    if members.is_empty() {
      return Err("请至少选择 1 个可用成员".to_string());
    }
    if members.len() > MAX_GROUP_MEMBERS {
      return Err(format!("单个群聊最多支持 {} 个成员", MAX_GROUP_MEMBERS));
    }
    Ok(members)
  }

  pub(super) fn set_group_window_title(app: &AppHandle, group_name: Option<&str>) {
    #[cfg(desktop)]
    if let Some(main_win) = app.get_window("main") {
      let title = match group_name {
        Some(name) if !name.trim().is_empty() => format!("{APP_TITLE} · 群聊 · {}", name.trim()),
        _ => format!("{APP_TITLE} · 群聊"),
      };
      let _ = main_win.set_title(&title);
    }
    #[cfg(not(desktop))]
    let _ = (app, group_name);
  }

  pub(super) fn starts_with_ignore_case(haystack: &str, needle: &str) -> Option<usize> {
    let n_chars: Vec<char> = needle.chars().flat_map(|c| c.to_lowercase()).collect();
    if n_chars.is_empty() {
      return None;
    }
    let mut matched_idx = 0usize;
    for (byte_idx, ch) in haystack.char_indices() {
      for lc in ch.to_lowercase() {
        if matched_idx >= n_chars.len() || lc != n_chars[matched_idx] {
          return None;
        }
        matched_idx += 1;
      }
      if matched_idx == n_chars.len() {
        return Some(byte_idx + ch.len_utf8());
      }
    }
    None
  }

  pub(super) fn member_mention_provider_tag(provider_id: &ProviderId) -> &'static str {
    if provider_id.is_muse() {
      "Muse"
    } else if provider_id.is_hark() {
      "Hark"
    } else if provider_id.is_cue() {
      "Cue"
    } else if provider_id.is_xiaodou() {
      "小豆"
    } else if provider_id.is_dot() {
      "Dot"
    } else if provider_id.is_api() {
      "API"
    } else if provider_id.is_cli() {
      "CLI"
    } else {
      "AI"
    }
  }

  pub(super) fn build_member_mention_tokens(members: &[(AccountKey, String)]) -> Vec<(&AccountKey, String)> {
    let mut out = Vec::with_capacity(members.len() * 5);
    for (k, alias) in members {
      let trimmed = alias.trim();
      if trimmed.is_empty() {
        continue;
      }
      let tag = Self::member_mention_provider_tag(&k.provider_id);
      let short_id: String = k.uuid.chars().take(6).collect();
      if !short_id.is_empty() {
        out.push((k, format!("{trimmed}({tag}#{short_id})")));
        out.push((k, format!("{trimmed}#{short_id}")));
      }
      out.push((k, format!("{trimmed}({tag})")));
      out.push((k, format!("{tag}:{trimmed}")));
      out.push((k, trimmed.to_string()));
    }
    out.sort_by_key(|(_, token)| std::cmp::Reverse(token.chars().count()));
    out
  }

  pub(super) fn format_disambiguated_member_mention_token(
    member: &AccountKey,
    alias: &str,
    members: &[(AccountKey, String)],
  ) -> String {
    let trimmed = alias.trim();
    if trimmed.is_empty() {
      return member.uuid.chars().take(6).collect();
    }
    let alias_count = members
      .iter()
      .filter(|(_, a)| a.trim().eq_ignore_ascii_case(trimmed))
      .count();
    if alias_count <= 1 {
      return trimmed.to_string();
    }
    let tag = Self::member_mention_provider_tag(&member.provider_id);
    let same_provider_alias_count = members
      .iter()
      .filter(|(k, a)| {
        a.trim().eq_ignore_ascii_case(trimmed)
          && Self::member_mention_provider_tag(&k.provider_id) == tag
      })
      .count();
    if same_provider_alias_count <= 1 {
      format!("{trimmed}({tag})")
    } else {
      let short_id: String = member.uuid.chars().take(6).collect();
      format!("{trimmed}({tag}#{short_id})")
    }
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn parse_at_mentions(
    content: &str,
    members: &[(AccountKey, String)],
  ) -> (bool, Vec<AccountKey>) {
    let sorted_aliases = Self::build_member_mention_tokens(members);

    let mut mentioned = Vec::new();
    for (idx, ch) in content.char_indices() {
      if ch != '@' {
        continue;
      }
      if idx > 0
        && content[..idx]
          .chars()
          .next_back()
          .is_some_and(|prev| prev.is_ascii_alphanumeric())
      {
        continue;
      }
      let after = &content[idx + 1..];
      if after.starts_with("全体成员")
        || after.starts_with("全体")
        || after.starts_with("所有人")
      {
        return (true, Vec::new());
      }
      if let Some(end) = Self::starts_with_ignore_case(after, "all") {
        if !after[end..]
          .chars()
          .next()
          .is_some_and(|next| next.is_ascii_alphanumeric() || next == '_' || next == '-')
        {
          return (true, Vec::new());
        }
      }
      for (key, alias) in &sorted_aliases {
        if let Some(end) = Self::starts_with_ignore_case(after, alias) {
          let needs_ascii_boundary = alias
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_alphanumeric());
          if needs_ascii_boundary
            && after[end..]
              .chars()
              .next()
              .is_some_and(|next| next.is_ascii_alphanumeric())
          {
            continue;
          }
          if !mentioned.contains(*key) {
            mentioned.push((*key).clone());
          }
          break;
        }
      }
    }
    (false, mentioned)
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn strip_routing_mentions(content: &str, members: &[(AccountKey, String)]) -> String {
    let sorted_aliases: Vec<String> = Self::build_member_mention_tokens(members)
      .into_iter()
      .map(|(_, tok)| tok)
      .collect();

    let mut out = String::with_capacity(content.len());
    let mut cursor = 0usize;
    while cursor < content.len() {
      let rest = &content[cursor..];
      let Some(ch) = rest.chars().next() else {
        break;
      };
      if ch != '@' {
        out.push(ch);
        cursor += ch.len_utf8();
        continue;
      }
      let preceded_by_alnum = cursor > 0
        && content[..cursor]
          .chars()
          .next_back()
          .is_some_and(|prev| prev.is_ascii_alphanumeric());
      if preceded_by_alnum {
        out.push(ch);
        cursor += ch.len_utf8();
        continue;
      }

      let after = &content[cursor + 1..];
      let mut matched_len: Option<usize> = None;
      for kw in ["全体成员", "所有人", "全体"] {
        if after.starts_with(kw) {
          matched_len = Some(kw.len());
          break;
        }
      }
      if matched_len.is_none() {
        if let Some(end) = Self::starts_with_ignore_case(after, "all") {
          if !after[end..]
            .chars()
            .next()
            .is_some_and(|next| next.is_ascii_alphanumeric() || next == '_' || next == '-')
          {
            matched_len = Some(end);
          }
        }
      }
      if matched_len.is_none() {
        for alias in &sorted_aliases {
          if let Some(end) = Self::starts_with_ignore_case(after, alias) {
            let needs_ascii_boundary = alias
              .chars()
              .last()
              .is_some_and(|c| c.is_ascii_alphanumeric());
            if needs_ascii_boundary
              && after[end..]
                .chars()
                .next()
                .is_some_and(|next| next.is_ascii_alphanumeric())
            {
              continue;
            }
            matched_len = Some(end);
            break;
          }
        }
      }

      if let Some(m_len) = matched_len {
        cursor += 1 + m_len;
        while let Some(sep) = content[cursor..].chars().next() {
          if sep == ' ' || sep == '\t' || sep == '、' {
            cursor += sep.len_utf8();
          } else {
            break;
          }
        }
      } else {
        out.push(ch);
        cursor += ch.len_utf8();
      }
    }

    let cleaned = out
      .trim_start_matches(|c: char| {
        c.is_whitespace() || matches!(c, '，' | ',' | '、' | '：' | ':')
      })
      .trim()
      .to_string();
    if cleaned.is_empty() {
      content.trim().to_string()
    } else {
      cleaned
    }
  }

  pub(super) fn compute_group_knowledge_fingerprint(group: &GroupChatRecord, member: &AccountKey) -> u64 {
    use std::hash::{Hash, Hasher};

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    group.shared_context.hash(&mut hasher);
    for skill in &group.shared_skills {
      if skill.enabled {
        skill.id.hash(&mut hasher);
        skill.name.hash(&mut hasher);
        skill.content.hash(&mut hasher);
      }
    }
    if let Some(role_entry) = group.member_roles.iter().find(|r| &r.member == member) {
      role_entry.role.hash(&mut hasher);
    }
    hasher.finish()
  }

  pub async fn select_group_chat(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: Option<String>,
  ) -> Result<ManagerSnapshot, String> {
    let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let (snap, group_name) = {
      let mut locked = self.inner.lock().await;
      let cleaned_id = group_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
      let resolved = match cleaned_id {
        Some(ref gid) => {
          let found = locked
            .store
            .group_chats
            .iter()
            .find(|g| &g.id == gid)
            .cloned()
            .ok_or_else(|| "未找到对应的群聊".to_string())?;
          Some(found)
        }
        None => locked.store.group_chats.first().cloned(),
      };

      self.hide_foreground_slot(app, next_seq, &mut locked).await;
      locked.notice = None;
      locked.active_group_id = resolved.as_ref().map(|g| g.id.clone());
      #[cfg(desktop)]
      Self::apply_desktop_layout_locked(app, &locked);
      (Self::snapshot_from_locked(&locked), resolved.map(|g| g.name))
    };

    Self::set_group_window_title(app, group_name.as_deref());
    Ok(snap)
  }

  pub async fn create_group_chat(
    self: &Arc<Self>,
    app: &AppHandle,
    name: String,
    members: Vec<AccountKey>,
  ) -> Result<ManagerSnapshot, String> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
      return Err("群聊名称不能为空".to_string());
    }
    if clean_name.chars().count() > 32 {
      return Err("群聊名称不能超过 32 个字".to_string());
    }

    let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let (snap, final_name) = {
      let mut locked = self.inner.lock().await;
      let valid_members = Self::normalize_group_members(&locked, members, None)?;
      let record = GroupChatRecord {
        id: Uuid::new_v4().hyphenated().to_string(),
        name: clean_name.to_string(),
        members: valid_members,
        created_at_ms: now_ms(),
        messages: Vec::new(),
        shared_context: String::new(),
        shared_skills: Vec::new(),
        member_roles: Vec::new(),
        workflow_mode: GroupWorkflowMode::Parallel,
        max_relay_hops: 2,
        commander: None,
        thread_bindings: Vec::new(),
        cross_member_context: true,
      };
      let new_id = record.id.clone();
      let group_payload = Self::group_metadata_event_payload(&record);
      locked.store.group_chats.push(record);
      if let Err(err) = locked.persist_metadata() {
        locked.store.group_chats.pop();
        return Err(err);
      }
      self.mark_store_dirty();
      Self::spawn_self_hosted_event_push(
        app,
        &locked.store.settings.webdav,
        &self.self_hosted_rt,
        "group_upsert",
        new_id.clone(),
        group_payload,
      );

      self.hide_foreground_slot(app, next_seq, &mut locked).await;
      locked.active_group_id = Some(new_id);
      locked.notice = None;
      #[cfg(desktop)]
      Self::apply_desktop_layout_locked(app, &locked);
      (Self::snapshot_from_locked(&locked), clean_name.to_string())
    };

    Self::set_group_window_title(app, Some(&final_name));
    Ok(snap)
  }

  pub async fn update_group_chat(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: String,
    name: String,
    members: Vec<AccountKey>,
  ) -> Result<ManagerSnapshot, String> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
      return Err("群聊名称不能为空".to_string());
    }
    if clean_name.chars().count() > 32 {
      return Err("群聊名称不能超过 32 个字".to_string());
    }

    let (snap, active_name) = {
      let mut locked = self.inner.lock().await;
      let idx = locked
        .store
        .group_chats
        .iter()
        .position(|g| g.id == group_id)
        .ok_or_else(|| "未找到对应的群聊".to_string())?;
      let existing_members = locked.store.group_chats[idx].members.clone();
      let valid_members =
        Self::normalize_group_members(&locked, members, Some(&existing_members))?;

      let prev_name = locked.store.group_chats[idx].name.clone();
      let prev_roles = locked.store.group_chats[idx].member_roles.clone();
      let prev_bindings = locked.store.group_chats[idx].thread_bindings.clone();
      let prev_commander = locked.store.group_chats[idx].commander.clone();
      locked.store.group_chats[idx].name = clean_name.to_string();
      locked.store.group_chats[idx].members = valid_members.clone();
      locked.store.group_chats[idx]
        .member_roles
        .retain(|mr| valid_members.contains(&mr.member));
      locked.store.group_chats[idx]
        .thread_bindings
        .retain(|tb| valid_members.contains(&tb.member));
      if locked.store.group_chats[idx]
        .commander
        .as_ref()
        .is_some_and(|c| !valid_members.contains(c))
      {
        locked.store.group_chats[idx].commander = valid_members.first().cloned();
      }
      if let Err(err) = locked.persist_metadata() {
        locked.store.group_chats[idx].name = prev_name;
        locked.store.group_chats[idx].members = existing_members;
        locked.store.group_chats[idx].member_roles = prev_roles;
        locked.store.group_chats[idx].thread_bindings = prev_bindings;
        locked.store.group_chats[idx].commander = prev_commander;
        return Err(err);
      }

      #[cfg(desktop)]
      locked
        .group_context_synced
        .retain(|(gid, k), _| gid != &group_id || valid_members.contains(k));
      locked
        .group_member_context_ids
        .retain(|(gid, k), _| gid != &group_id || valid_members.contains(k));

      Self::spawn_self_hosted_event_push(
        app,
        &locked.store.settings.webdav,
        &self.self_hosted_rt,
        "group_upsert",
        group_id.clone(),
        Self::group_metadata_event_payload(&locked.store.group_chats[idx]),
      );

      let is_active = locked.active_group_id.as_deref() == Some(group_id.as_str());
      (
        Self::snapshot_from_locked(&locked),
        if is_active {
          Some(clean_name.to_string())
        } else {
          None
        },
      )
    };

    if let Some(active_name) = active_name {
      Self::set_group_window_title(app, Some(&active_name));
    }
    Ok(snap)
  }

  pub async fn update_group_knowledge(
    &self,
    group_id: String,
    shared_context: String,
    shared_skills: Vec<GroupSharedSkill>,
    member_roles: Vec<GroupMemberRole>,
  ) -> Result<ManagerSnapshot, String> {
    let clean_context: String = shared_context.trim().chars().take(8000).collect();

    let mut clean_skills = Vec::new();
    let mut seen_ids = HashSet::new();
    for sk in shared_skills {
      let name: String = sk.name.trim().chars().take(40).collect();
      let content: String = sk.content.trim().chars().take(2000).collect();
      if name.is_empty() || content.is_empty() {
        continue;
      }
      if clean_skills.len() >= 30 {
        return Err("单个群聊最多支持 30 个共享技能".to_string());
      }
      let id = if sk.id.trim().is_empty() || seen_ids.contains(sk.id.trim()) {
        Uuid::new_v4().hyphenated().to_string()
      } else {
        sk.id.trim().to_string()
      };
      seen_ids.insert(id.clone());
      clean_skills.push(GroupSharedSkill {
        id,
        name,
        description: sk.description.trim().chars().take(120).collect(),
        content,
        enabled: sk.enabled,
      });
    }

    let mut locked = self.inner.lock().await;
    let idx = locked
      .store
      .group_chats
      .iter()
      .position(|g| g.id == group_id)
      .ok_or_else(|| "未找到对应的群聊".to_string())?;
    let members = locked.store.group_chats[idx].members.clone();

    let mut clean_roles: Vec<GroupMemberRole> = Vec::new();
    for mr in member_roles {
      let Some(key) = Self::normalize_group_member_key(&mr.member) else {
        continue;
      };
      let role_str: String = mr.role.trim().chars().take(120).collect();
      let cue_agent_uid = mr
        .cue_agent_uid
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
      if (role_str.is_empty() && cue_agent_uid.is_none())
        || !members.contains(&key)
        || clean_roles.iter().any(|existing| existing.member == key)
      {
        continue;
      }
      clean_roles.push(GroupMemberRole {
        member: key,
        role: role_str,
        cue_agent_uid,
      });
    }

    let prev_ctx = locked.store.group_chats[idx].shared_context.clone();
    let prev_skills = locked.store.group_chats[idx].shared_skills.clone();
    let prev_roles = locked.store.group_chats[idx].member_roles.clone();
    let mut changed_cue_role_members: HashSet<(ProviderId, String)> = HashSet::new();
    for mr in &clean_roles {
      let prev_uid = prev_roles
        .iter()
        .find(|p| p.member == mr.member)
        .and_then(|p| p.cue_agent_uid.as_deref());
      if mr.cue_agent_uid.as_deref() != prev_uid {
        changed_cue_role_members.insert((mr.member.provider_id.clone(), mr.member.uuid.clone()));
      }
    }
    locked.store.group_chats[idx].shared_context = clean_context;
    locked.store.group_chats[idx].shared_skills = clean_skills;
    locked.store.group_chats[idx].member_roles = clean_roles;
    if !changed_cue_role_members.is_empty() {
      locked.store.group_chats[idx].thread_bindings.retain(|tb| {
        !changed_cue_role_members.contains(&(tb.member.provider_id.clone(), tb.member.uuid.clone()))
      });
    }
    if let Err(err) = locked.persist_metadata() {
      locked.store.group_chats[idx].shared_context = prev_ctx;
      locked.store.group_chats[idx].shared_skills = prev_skills;
      locked.store.group_chats[idx].member_roles = prev_roles;
      return Err(err);
    }

    #[cfg(desktop)]
    locked
      .group_context_synced
      .retain(|(gid, _), _| gid != &group_id);
    locked
      .group_member_context_ids
      .retain(|(gid, _), _| gid != &group_id);

    Ok(Self::snapshot_from_locked(&locked))
  }

  pub async fn append_group_shared_context(
    &self,
    group_id: String,
    snippet: String,
  ) -> Result<ManagerSnapshot, String> {
    let clean_snippet = snippet.trim();
    if clean_snippet.is_empty() {
      return Err("沉淀内容不能为空".to_string());
    }

    let mut locked = self.inner.lock().await;
    let idx = locked
      .store
      .group_chats
      .iter()
      .position(|g| g.id == group_id)
      .ok_or_else(|| "未找到对应的群聊".to_string())?;

    let prev = locked.store.group_chats[idx].shared_context.clone();
    let combined = if prev.trim().is_empty() {
      clean_snippet.to_string()
    } else {
      format!("{}\n\n{}", prev.trim(), clean_snippet)
    };
    let final_ctx: String = if combined.chars().count() > 8000 {
      let skip = combined.chars().count() - 8000;
      combined.chars().skip(skip).collect()
    } else {
      combined
    };

    locked.store.group_chats[idx].shared_context = final_ctx;
    if let Err(err) = locked.persist_metadata() {
      locked.store.group_chats[idx].shared_context = prev;
      return Err(err);
    }

    #[cfg(desktop)]
    locked
      .group_context_synced
      .retain(|(gid, _), _| gid != &group_id);
    locked
      .group_member_context_ids
      .retain(|(gid, _), _| gid != &group_id);

    Ok(Self::snapshot_from_locked(&locked))
  }

  pub async fn delete_group_chat(
    &self,
    app: &AppHandle,
    group_id: String,
  ) -> Result<ManagerSnapshot, String> {
    let (snap, next_title, is_group_view) = {
      let mut locked = self.inner.lock().await;
      let idx = locked
        .store
        .group_chats
        .iter()
        .position(|g| g.id == group_id)
        .ok_or_else(|| "未找到对应的群聊".to_string())?;
      let removed = locked.store.group_chats.remove(idx);
      if let Err(err) = locked.persist_metadata() {
        locked.store.group_chats.insert(idx, removed);
        return Err(err);
      }
      self.mark_store_dirty();
      Self::spawn_self_hosted_event_push(
        app,
        &locked.store.settings.webdav,
        &self.self_hosted_rt,
        "group_delete",
        group_id.clone(),
        crate::self_hosted_sync::SyncEventPayload::GroupDelete {
          group_id: group_id.clone(),
          deleted_at_ms: now_ms(),
        },
      );
      #[cfg(desktop)]
      locked
        .group_context_synced
        .retain(|(gid, _), _| gid != &group_id);
      locked
        .group_member_context_ids
        .retain(|(gid, _), _| gid != &group_id);
      let was_active = locked.active_group_id.as_deref() == Some(group_id.as_str());
      if was_active {
        locked.active_group_id = locked.store.group_chats.first().map(|g| g.id.clone());
      }
      let next_name = locked
        .active_group_id
        .as_ref()
        .and_then(|gid| locked.store.group_chats.iter().find(|g| &g.id == gid))
        .map(|g| g.name.clone());
      (Self::snapshot_from_locked(&locked), next_name, was_active)
    };

    self.cancel_group_cue_watchers_for_group(&group_id);
    self.cancel_group_dot_watchers_for_group(&group_id);
    if is_group_view {
      Self::set_group_window_title(app, next_title.as_deref());
    }
    Ok(snap)
  }

  pub async fn get_computer_use_settings(&self) -> crate::storage::ComputerUseSettings {
    self.inner.lock().await.store.settings.computer_use.clone()
  }

  #[cfg(desktop)]
  pub fn get_local_mcp_status(&self) -> crate::storage::LocalMcpStatus {
    self.local_mcp.status()
  }

  #[cfg(desktop)]
  pub async fn update_local_mcp_server(
    self: &Arc<Self>,
    app: &AppHandle,
    enabled: bool,
    port: u16,
    regenerate_token: bool,
  ) -> Result<(ManagerSnapshot, crate::storage::LocalMcpStatus), String> {
    if port < 1024 {
      return Err("端口号须在 1024 ~ 65535 之间".to_string());
    }
    let (next_cfg, snap) = {
      let mut locked = self.inner.lock().await;
      let mut cfg = locked.store.settings.local_mcp.clone();
      cfg.enabled = enabled;
      cfg.port = port;
      if regenerate_token || cfg.token.trim().is_empty() {
        cfg.token = crate::browser_bridge::generate_bridge_token();
      }
      locked.store.settings.local_mcp = cfg.clone();
      locked.persist_metadata()?;
      self.mark_store_dirty();
      let snap = Self::snapshot_from_locked(&locked);
      (cfg, snap)
    };
    self.emit_snapshot(app, &snap);
    self
      .local_mcp
      .sync_with_config(Arc::clone(self), next_cfg)
      .await;
    Ok((snap, self.local_mcp.status()))
  }

  #[cfg(desktop)]
  pub async fn upsert_mcp_server(
    self: &Arc<Self>,
    app: &AppHandle,
    mut cfg: crate::storage::McpServerConfig,
  ) -> Result<ManagerSnapshot, String> {
    cfg.id = cfg.id.trim().to_string();
    if cfg.id.is_empty() {
      cfg.id = Uuid::new_v4().hyphenated().to_string();
    }
    cfg.name = cfg.name.trim().to_string();
    if cfg.name.is_empty() {
      return Err("请填写 MCP 名称".to_string());
    }
    cfg.command = cfg.command.trim().to_string();
    cfg.url = cfg.url.trim().to_string();
    cfg.bearer_token = cfg.bearer_token.trim().to_string();
    cfg.args = cfg
      .args
      .into_iter()
      .map(|a| a.trim().to_string())
      .filter(|a| !a.is_empty())
      .collect();
    match cfg.transport {
      crate::storage::McpTransportKind::Stdio if cfg.command.is_empty() => {
        return Err("Stdio MCP 需要填写启动命令".to_string());
      }
      crate::storage::McpTransportKind::Http => {
        let parsed = url::Url::parse(&cfg.url).map_err(|_| "MCP HTTP URL 格式无效".to_string())?;
        if !matches!(parsed.scheme(), "http" | "https") {
          return Err("MCP HTTP URL 仅支持 http/https".to_string());
        }
      }
      _ => {}
    }
    let snap = {
      let mut locked = self.inner.lock().await;
      let list = &mut locked.store.settings.mcp_servers;
      if let Some(pos) = list.iter().position(|s| s.id == cfg.id) {
        list[pos] = cfg;
      } else {
        if list.len() >= 30 {
          return Err("最多添加 30 个 MCP 扩展".to_string());
        }
        list.push(cfg);
      }
      locked.persist_metadata()?;
      self.mark_store_dirty();
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  #[cfg(desktop)]
  pub async fn delete_mcp_server(
    self: &Arc<Self>,
    app: &AppHandle,
    id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let snap = {
      let mut locked = self.inner.lock().await;
      locked.store.settings.mcp_servers.retain(|s| s.id != id);
      locked.persist_metadata()?;
      self.mark_store_dirty();
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn update_computer_use_settings(
    self: &Arc<Self>,
    app: &AppHandle,
    mut next: crate::storage::ComputerUseSettings,
  ) -> Result<ManagerSnapshot, String> {
    next.max_steps = next.max_steps.clamp(0, 100);
    next.app_blocklist = next
      .app_blocklist
      .into_iter()
      .map(|s| s.trim().to_string())
      .filter(|s| !s.is_empty())
      .take(100)
      .collect();
    next.app_allowlist = next
      .app_allowlist
      .into_iter()
      .map(|s| s.trim().to_string())
      .filter(|s| !s.is_empty())
      .take(100)
      .collect();
    next.local_brain_agent_id = next.local_brain_agent_id.as_deref().and_then(normalize_uuid);

    let snap = {
      let mut locked = self.inner.lock().await;
      let prev = locked.store.settings.computer_use.clone();
      locked.store.settings.computer_use = next;
      if let Err(err) = locked.persist_metadata() {
        locked.store.settings.computer_use = prev;
        return Err(err);
      }
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    self.push_local_host_presence(app).await;
    Ok(snap)
  }

  pub async fn resolve_desktop_approval_by_id(
    self: &Arc<Self>,
    app: &AppHandle,
    approval_id: &str,
    decision: &str,
  ) -> Result<ManagerSnapshot, String> {
    let clean_decision = decision.trim().to_string();
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let mut changed = false;
      for c in &mut locked.store.cue_direct_chats {
        for m in &mut c.messages {
          if m.pending_approval.as_ref().is_some_and(|a| a.approval_id == approval_id) {
            m.pending_approval = None;
            m.status = GroupReplyStatus::Streaming;
            changed = true;
          }
        }
      }
      for g in &mut locked.store.group_chats {
        for m in &mut g.messages {
          if m.pending_approval.as_ref().is_some_and(|a| a.approval_id == approval_id) {
            m.pending_approval = None;
            m.status = GroupReplyStatus::Streaming;
            changed = true;
          }
        }
      }
      if changed {
        locked.persist()?;
        Some(Self::snapshot_from_locked(&locked))
      } else {
        None
      }
    };
    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
    crate::desktop_tools::resolve_pending_desktop_approval(approval_id, &clean_decision);
    Ok(self.get_snapshot().await)
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn upsert_external_agent(
    &self,
    id: Option<String>,
    kind: ExternalAgentKind,
    name: String,
    base_url: String,
    api_key: String,
    model: String,
    command: String,
    args: Vec<String>,
    workdir: Option<String>,
    provider_preset: Option<String>,
    supports_vision: Option<bool>,
    enable_computer_use: Option<bool>,
  ) -> Result<ManagerSnapshot, String> {
    let mut locked = self.inner.lock().await;
    let existing_pos = id
      .as_deref()
      .and_then(normalize_uuid)
      .and_then(|norm_id| locked.store.external_agents.iter().position(|e| e.id == norm_id));
    let created_at = existing_pos.map(|pos| locked.store.external_agents[pos].created_at_ms);

    let mut record = group_transport::normalize_external_agent_input(
      id.as_deref(),
      kind,
      &name,
      &base_url,
      &api_key,
      &model,
      &command,
      args,
      workdir.as_deref(),
      provider_preset.as_deref().unwrap_or(""),
      supports_vision.unwrap_or(false),
      enable_computer_use.unwrap_or(false),
      created_at,
    )?;

    let local_dev_id = locked.store.settings.webdav.ensure_device_id();
    let existing_remote = existing_pos.and_then(|pos| {
      let ex = &locked.store.external_agents[pos];
      if ex
        .host_device_id
        .as_deref()
        .is_some_and(|hid| hid != local_dev_id)
      {
        Some((ex.host_device_id.clone(), ex.host_device_name.clone()))
      } else {
        None
      }
    });
    if let Some((hid, hname)) = existing_remote {
      record.host_device_id = hid;
      record.host_device_name = hname;
    } else if record.requires_host_binding() {
      record.host_device_id = Some(local_dev_id);
      record.host_device_name = Some(crate::self_hosted_sync::default_device_name());
    } else {
      record.host_device_id = None;
      record.host_device_name = None;
    }

    let prev_agents = locked.store.external_agents.clone();
    let prev_groups = locked.store.group_chats.clone();
    if let Some(pos) = existing_pos {
      let old_key = locked.store.external_agents[pos].account_key();
      let new_key = record.account_key();
      locked.store.external_agents[pos] = record;
      if old_key != new_key {
        for group in &mut locked.store.group_chats {
          for m in &mut group.members {
            if *m == old_key {
              *m = new_key.clone();
            }
          }
          for mr in &mut group.member_roles {
            if mr.member == old_key {
              mr.member = new_key.clone();
            }
          }
          for tb in &mut group.thread_bindings {
            if tb.member == old_key {
              tb.member = new_key.clone();
            }
          }
        }
      }
    } else {
      locked.store.external_agents.push(record);
    }

    if let Err(err) = locked.persist_metadata() {
      locked.store.external_agents = prev_agents;
      locked.store.group_chats = prev_groups;
      return Err(err);
    }
    self.mark_store_dirty();

    Ok(Self::snapshot_from_locked(&locked))
  }

  pub async fn delete_external_agent(&self, id: String) -> Result<ManagerSnapshot, String> {
    let norm_id = normalize_uuid(&id).ok_or_else(|| "外部成员 ID 格式非法".to_string())?;
    let mut locked = self.inner.lock().await;
    let pos = locked
      .store
      .external_agents
      .iter()
      .position(|e| e.id == norm_id)
      .ok_or_else(|| "未找到对应的外部成员".to_string())?;
    let removed_key = locked.store.external_agents[pos].account_key();
    let previous = locked.store.clone();

    locked.store.external_agents.remove(pos);
    locked.store.cue_direct_chats.retain(|c| {
      !(c.provider_id.as_ref() == Some(&removed_key.provider_id)
        && c.account_uuid == removed_key.uuid)
    });
    for group in &mut locked.store.group_chats {
      group.members.retain(|m| m != &removed_key);
      group.member_roles.retain(|mr| mr.member != removed_key);
      group.thread_bindings.retain(|tb| tb.member != removed_key);
    }

    if let Err(err) = locked.persist_metadata() {
      locked.store = previous;
      return Err(err);
    }
    if locked.active_slot.as_ref().is_some_and(|s| s.account_key == removed_key) {
      locked.active_slot = None;
    }

    #[cfg(desktop)]
    locked
      .group_context_synced
      .retain(|(_, k), _| k != &removed_key);

    Ok(Self::snapshot_from_locked(&locked))
  }

  pub async fn update_group_workflow(
    &self,
    group_id: String,
    workflow_mode: GroupWorkflowMode,
    max_relay_hops: u8,
    commander: Option<AccountKey>,
    cross_member_context: Option<bool>,
  ) -> Result<ManagerSnapshot, String> {
    let clamped_hops = max_relay_hops.clamp(1, 3);
    let mut locked = self.inner.lock().await;
    let idx = locked
      .store
      .group_chats
      .iter()
      .position(|g| g.id == group_id)
      .ok_or_else(|| "未找到对应的群聊".to_string())?;
    let prev_mode = locked.store.group_chats[idx].workflow_mode;
    let prev_hops = locked.store.group_chats[idx].max_relay_hops;
    let prev_commander = locked.store.group_chats[idx].commander.clone();
    let prev_cross = locked.store.group_chats[idx].cross_member_context;

    let next_commander = if let Some(raw_cmd) = commander {
      Self::normalize_group_member_key(&raw_cmd)
        .filter(|k| locked.store.group_chats[idx].members.contains(k))
    } else if workflow_mode == GroupWorkflowMode::Commander {
      prev_commander
        .clone()
        .filter(|k| locked.store.group_chats[idx].members.contains(k))
        .or_else(|| locked.store.group_chats[idx].members.first().cloned())
    } else {
      prev_commander
        .clone()
        .filter(|k| locked.store.group_chats[idx].members.contains(k))
    };

    locked.store.group_chats[idx].workflow_mode = workflow_mode;
    locked.store.group_chats[idx].max_relay_hops = clamped_hops;
    locked.store.group_chats[idx].commander = next_commander;
    if let Some(cross) = cross_member_context {
      locked.store.group_chats[idx].cross_member_context = cross;
    }

    if let Err(err) = locked.persist_metadata() {
      locked.store.group_chats[idx].workflow_mode = prev_mode;
      locked.store.group_chats[idx].max_relay_hops = prev_hops;
      locked.store.group_chats[idx].commander = prev_commander;
      locked.store.group_chats[idx].cross_member_context = prev_cross;
      return Err(err);
    }
    self.mark_store_dirty();

    Ok(Self::snapshot_from_locked(&locked))
  }

  pub async fn reset_group_thread_binding(
    &self,
    group_id: String,
    member: AccountKey,
  ) -> Result<ManagerSnapshot, String> {
    let target_key = Self::normalize_group_member_key(&member)
      .ok_or_else(|| "成员标识格式非法".to_string())?;
    let mut locked = self.inner.lock().await;
    let idx = locked
      .store
      .group_chats
      .iter()
      .position(|g| g.id == group_id)
      .ok_or_else(|| "未找到对应的群聊".to_string())?;
    let prev_bindings = locked.store.group_chats[idx].thread_bindings.clone();
    locked.store.group_chats[idx]
      .thread_bindings
      .retain(|tb| tb.member != target_key);
    if let Err(err) = locked.persist_metadata() {
      locked.store.group_chats[idx].thread_bindings = prev_bindings;
      return Err(err);
    }
    locked
      .group_context_synced
      .remove(&(group_id.clone(), target_key.clone()));
    locked
      .group_member_context_ids
      .remove(&(group_id, target_key));
    Ok(Self::snapshot_from_locked(&locked))
  }

  pub async fn get_site_adapters(&self) -> SiteAdaptersSnapshot {
    let app_data_dir = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.clone()
    };
    site_adapters::get_adapters_snapshot(&app_data_dir)
  }

  pub async fn save_site_adapter_overrides(
    &self,
    raw_json: String,
  ) -> Result<SiteAdaptersSnapshot, String> {
    let app_data_dir = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.clone()
    };
    site_adapters::validate_and_save_overrides(&app_data_dir, &raw_json)
  }

  pub async fn reset_site_adapter_overrides(&self) -> Result<SiteAdaptersSnapshot, String> {
    let app_data_dir = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.clone()
    };
    site_adapters::reset_overrides(&app_data_dir)
  }

  pub async fn clear_group_messages(
    &self,
    group_id: String,
  ) -> Result<ManagerSnapshot, String> {
    let mut locked = self.inner.lock().await;
    let idx = locked
      .store
      .group_chats
      .iter()
      .position(|g| g.id == group_id)
      .ok_or_else(|| "未找到对应的群聊".to_string())?;
    let prev = std::mem::take(&mut locked.store.group_chats[idx].messages);
    if let Err(err) = locked.persist_metadata() {
      locked.store.group_chats[idx].messages = prev;
      return Err(err);
    }
    if let Ok(mut map) = self.group_webview_interactions.lock() {
      for m in &prev {
        map.remove(&m.id);
      }
    }
    locked
      .group_context_synced
      .retain(|(gid, _), _| gid != &group_id);
    locked
      .group_member_context_ids
      .retain(|(gid, _), _| gid != &group_id);
    let snap = Self::snapshot_from_locked(&locked);
    drop(locked);
    self.cancel_group_cue_watchers_for_group(&group_id);
    self.cancel_group_dot_watchers_for_group(&group_id);
    Ok(snap)
  }

  pub async fn start_group_new_topic(
    &self,
    group_id: String,
    keep_shared_context: bool,
  ) -> Result<ManagerSnapshot, String> {
    let mut locked = self.inner.lock().await;
    let idx = locked
      .store
      .group_chats
      .iter()
      .position(|g| g.id == group_id)
      .ok_or_else(|| "未找到对应的群聊".to_string())?;
    if locked.store.group_chats[idx].messages.iter().any(|m| {
      matches!(
        m.status,
        GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
      )
    }) {
      return Err("有成员正在回复，请等待完成后再开启新话题".to_string());
    }
    let prev_msgs = std::mem::take(&mut locked.store.group_chats[idx].messages);
    let prev_bindings = std::mem::take(&mut locked.store.group_chats[idx].thread_bindings);
    let prev_ctx = locked.store.group_chats[idx].shared_context.clone();
    if !keep_shared_context {
      locked.store.group_chats[idx].shared_context.clear();
    }
    if let Err(err) = locked.persist_metadata() {
      let g = &mut locked.store.group_chats[idx];
      g.messages = prev_msgs;
      g.thread_bindings = prev_bindings;
      g.shared_context = prev_ctx;
      return Err(err);
    }
    if let Ok(mut map) = self.group_webview_interactions.lock() {
      for m in &prev_msgs {
        map.remove(&m.id);
      }
    }
    locked
      .group_context_synced
      .retain(|(gid, _), _| gid != &group_id);
    locked
      .group_member_context_ids
      .retain(|(gid, _), _| gid != &group_id);
    locked
      .group_channel_last_account
      .retain(|(gid, _), _| gid != &group_id);
    Ok(Self::snapshot_from_locked(&locked))
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn collect_group_eligible_members_locked(
    locked: &InnerState,
    g_idx: usize,
  ) -> Vec<(AccountKey, String)> {
    // Dispatch whitelist guard: while a dispatch group run is live (or in
    // its residual window), non-dispatch-allowed members are never
    // eligible, so every round's dispatch re-checks the whitelist and a
    // member added mid-run cannot receive the dispatch prompt. All group
    // dispatch paths (initial targets, commander workers, A2A hops,
    // failover) select from this eligible list. A poisoned guard registry
    // reports guarded=true (fail-closed), so this filtering also holds
    // when the registry lock is poisoned.
    let dispatch_guarded =
      super::bridges_im::dispatch_group_guarded(&locked.store.group_chats[g_idx].id);
    let mut eligible_members = Vec::new();
    for member in &locked.store.group_chats[g_idx].members {
      if dispatch_guarded && !member.provider_id.is_dispatch_allowed() {
        continue;
      }
      if member.provider_id.is_external() {
        if let Some(ext) = locked
          .store
          .external_agents
          .iter()
          .find(|e| &e.account_key() == member)
        {
          eligible_members.push((member.clone(), ext.name.clone()));
        }
      } else if let Some(acc) = Self::find_group_member_account_locked(locked, member) {
        let base_key = base_account_key(member);
        if acc.auth_state != AuthState::LoggedOut
          && resolve_provider(&acc.provider_id).is_some_and(|s| s.info.enabled)
          && !locked.account_page_errors.contains_key(&base_key)
        {
          let label = Self::resolve_member_alias_locked(locked, member)
            .unwrap_or_else(|| acc.alias.clone());
          eligible_members.push((member.clone(), label));
        }
      }
    }
    eligible_members
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn channel_display_label_locked(_locked: &InnerState, channel_pid: &ProviderId) -> String {
    if channel_pid.is_api() {
      return "OpenAI API".to_string();
    }
    if channel_pid.is_cli() {
      return "本地 CLI".to_string();
    }
    resolve_provider(channel_pid)
      .map(|s| s.info.short_name)
      .unwrap_or_else(|| channel_pid.as_str().to_string())
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn select_auto_channel_account_locked(
    locked: &InnerState,
    group_id: &str,
    channel_pid: &ProviderId,
    eligible_members: &[(AccountKey, String)],
    excluded: &[AccountKey],
    now: u64,
  ) -> Result<(AccountKey, String), String> {
    let channel_label = Self::channel_display_label_locked(locked, channel_pid);
    let channel_members: Vec<(AccountKey, String)> = eligible_members
      .iter()
      .filter(|(k, _)| &k.provider_id == channel_pid && !excluded.contains(k))
      .cloned()
      .collect();

    if channel_members.is_empty() {
      return Err(format!(
        "渠道「{channel_label}」下暂无可用且未登录失效的成员"
      ));
    }

    let group_messages = locked
      .store
      .group_chats
      .iter()
      .find(|g| g.id == group_id)
      .map(|g| g.messages.as_slice())
      .unwrap_or(&[]);

    #[derive(Clone)]
    struct Candidate {
      key: AccountKey,
      alias: String,
      quota: AccountQuotaEval,
      is_busy: bool,
      in_cooldown: bool,
      last_assigned: u64,
    }

    let mut usable: Vec<Candidate> = Vec::new();
    for (key, alias) in channel_members {
      let latest_msg = group_messages
        .iter()
        .rev()
        .find(|m| m.role == "assistant" && m.sender.as_ref() == Some(&key));
      if latest_msg.is_some_and(|m| m.status == GroupReplyStatus::NeedsAuth) {
        continue;
      }

      let quota = if key.provider_id.is_external() {
        AccountQuotaEval {
          depleted: false,
          sticky_ok: true,
          tier: 3,
          effective_used_pct: 50,
        }
      } else if let Some(acc) = Self::find_group_member_account_locked(locked, &key) {
        evaluate_account_quota(acc)
      } else {
        continue;
      };

      if quota.depleted {
        continue;
      }

      #[cfg(desktop)]
      let in_flight = locked
        .in_flight_group_members
        .get(&key)
        .copied()
        .unwrap_or(0)
        > 0;
      #[cfg(not(desktop))]
      let in_flight = false;

      let msg_busy = group_messages.iter().any(|m| {
        m.sender.as_ref() == Some(&key)
          && matches!(
            m.status,
            GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
          )
      });
      let is_busy = in_flight || msg_busy;
      let in_cooldown = locked
        .account_cooldown_until_ms
        .get(&key)
        .is_some_and(|&until| until > now);
      let last_assigned = locked
        .account_last_assigned_ms
        .get(&key)
        .copied()
        .unwrap_or(0);

      usable.push(Candidate {
        key,
        alias,
        quota,
        is_busy,
        in_cooldown,
        last_assigned,
      });
    }

    if usable.is_empty() {
      return Err(format!(
        "渠道「{channel_label}」下所有账号额度已耗尽或待授权，请切换其他渠道或处理授权"
      ));
    }

    if let Some(last_key) = locked
      .group_channel_last_account
      .get(&(group_id.to_string(), channel_pid.clone()))
    {
      if let Some(sticky) = usable.iter().find(|c| &c.key == last_key) {
        if !sticky.is_busy && !sticky.in_cooldown && sticky.quota.sticky_ok {
          return Ok((sticky.key.clone(), sticky.alias.clone()));
        }
      }
    }

    usable.sort_by_key(|c| {
      (
        c.in_cooldown,
        c.is_busy,
        c.quota.tier,
        c.quota.effective_used_pct,
        c.last_assigned,
      )
    });
    let best = &usable[0];
    Ok((best.key.clone(), best.alias.clone()))
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn resolve_group_dispatch_targets_locked(
    locked: &mut InnerState,
    group_id: &str,
    trimmed_content: &str,
    eligible_members: &[(AccountKey, String)],
    target_members: Option<Vec<AccountKey>>,
    auto_channels: Option<Vec<String>>,
    now: u64,
  ) -> Result<Vec<(AccountKey, String, Option<ProviderId>)>, String> {
    Self::resolve_group_dispatch_targets_locked_opts(
      locked,
      group_id,
      trimmed_content,
      eligible_members,
      target_members,
      auto_channels,
      now,
      false,
    )
  }

  /// With ignore_inline_mentions (dispatch-bridge path), @mentions in the
  /// task body do not route: targets fall back to the explicit
  /// target_members/auto_channels or the group workflow default
  /// (commander / relay head / all members), so a dispatched prompt cannot
  /// hijack routing past the commander. Manual sends keep @ routing.
  #[cfg_attr(not(desktop), allow(dead_code))]
  #[allow(clippy::too_many_arguments)]
  pub(super) fn resolve_group_dispatch_targets_locked_opts(
    locked: &mut InnerState,
    group_id: &str,
    trimmed_content: &str,
    eligible_members: &[(AccountKey, String)],
    target_members: Option<Vec<AccountKey>>,
    auto_channels: Option<Vec<String>>,
    now: u64,
    ignore_inline_mentions: bool,
  ) -> Result<Vec<(AccountKey, String, Option<ProviderId>)>, String> {
    let (mention_all, mentioned_keys) = if ignore_inline_mentions {
      (false, Vec::new())
    } else {
      Self::parse_at_mentions(trimmed_content, eligible_members)
    };
    if mention_all {
      return Ok(
        eligible_members
          .iter()
          .map(|(k, a)| (k.clone(), a.clone(), None))
          .collect(),
      );
    }

    let requested_keys: Vec<AccountKey> = target_members
      .unwrap_or_default()
      .into_iter()
      .filter_map(|k| Self::normalize_group_member_key(&k))
      .collect();

    let has_inline_mentions = !mentioned_keys.is_empty();
    let explicit_targets: Vec<(AccountKey, String)> = if has_inline_mentions {
      mentioned_keys
        .into_iter()
        .filter_map(|mk| {
          eligible_members
            .iter()
            .find(|(ek, _)| ek == &mk)
            .cloned()
        })
        .collect()
    } else if !requested_keys.is_empty() {
      let mut seen = Vec::new();
      requested_keys
        .iter()
        .filter_map(|rk| {
          if seen.contains(&rk) {
            return None;
          }
          let found = eligible_members.iter().find(|(ek, _)| ek == rk).cloned()?;
          seen.push(rk);
          Some(found)
        })
        .collect()
    } else {
      Vec::new()
    };

    if has_inline_mentions && explicit_targets.is_empty() {
      return Err("指定的 @成员当前未登录或不可用，请重新选择".to_string());
    }

    let mut parsed_channels: Vec<ProviderId> = Vec::new();
    for raw_ch in auto_channels.unwrap_or_default() {
      if let Some(pid) = ProviderId::parse(&raw_ch) {
        if !parsed_channels.contains(&pid) {
          parsed_channels.push(pid);
        }
      }
    }

    let explicit_providers: std::collections::HashSet<ProviderId> = explicit_targets
      .iter()
      .map(|(k, _)| k.provider_id.clone())
      .collect();

    let mut auto_targets: Vec<(AccountKey, String, Option<ProviderId>)> = Vec::new();
    let mut excluded: Vec<AccountKey> = explicit_targets.iter().map(|(k, _)| k.clone()).collect();
    for channel_pid in parsed_channels {
      if explicit_providers.contains(&channel_pid) {
        continue;
      }
      let (picked_key, picked_alias) = Self::select_auto_channel_account_locked(
        locked,
        group_id,
        &channel_pid,
        eligible_members,
        &excluded,
        now,
      )?;
      locked
        .account_last_assigned_ms
        .insert(picked_key.clone(), now);
      excluded.push(picked_key.clone());
      auto_targets.push((picked_key, picked_alias, Some(channel_pid)));
    }

    if explicit_targets.is_empty() && auto_targets.is_empty() {
      if !requested_keys.is_empty() {
        return Err("指定的 @成员当前未登录或不可用，请重新选择".to_string());
      }
      let group = locked
        .store
        .group_chats
        .iter()
        .find(|g| g.id == group_id);
      if let Some(group) = group.filter(|g| {
        matches!(g.workflow_mode, GroupWorkflowMode::Commander | GroupWorkflowMode::A2aRelay)
      }) {
        let preferred = (group.workflow_mode == GroupWorkflowMode::Commander)
          .then_some(group.commander.as_ref())
          .flatten();
        return Ok(preferred
          .and_then(|key| eligible_members.iter().find(|(member, _)| member == key))
          .or_else(|| eligible_members.first())
          .map(|(member, alias)| vec![(member.clone(), alias.clone(), None)])
          .unwrap_or_default());
      }
      return Ok(
        eligible_members
          .iter()
          .map(|(k, a)| (k.clone(), a.clone(), None))
          .collect(),
      );
    }

    let mut combined: Vec<(AccountKey, String, Option<ProviderId>)> = explicit_targets
      .into_iter()
      .map(|(k, a)| (k, a, None))
      .collect();
    combined.extend(auto_targets);
    Ok(combined)
  }

  pub async fn send_group_message(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: String,
    content: String,
    target_members: Option<Vec<AccountKey>>,
    auto_channels: Option<Vec<String>>,
    attachments: Option<Vec<crate::protocol_client::DirectUploadAttachment>>,
    reply_to_id: Option<String>,
  ) -> Result<ManagerSnapshot, String> {
    // Manual group chat: inline @ routing stays enabled.
    self
      .send_group_message_inner(app, group_id, content, target_members, auto_channels, None, attachments, reply_to_id, false)
      .await
      .map(|(snap, _)| snap)
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn send_group_message_inner(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: String,
    content: String,
    target_members: Option<Vec<AccountKey>>,
    auto_channels: Option<Vec<String>>,
    sender_name_override: Option<String>,
    attachments: Option<Vec<crate::protocol_client::DirectUploadAttachment>>,
    reply_to_id: Option<String>,
    ignore_inline_mentions: bool,
  ) -> Result<(ManagerSnapshot, String), String> {
      let trimmed = content.trim().to_string();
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
      if trimmed.is_empty() && atts.is_empty() {
        return Err("发送内容不能为空".to_string());
      }
      if trimmed.chars().count() > 60000 {
        return Err("单条群聊消息不能超过 60000 字".to_string());
      }
      let effective_raw_content = if trimmed.is_empty() {
        "请查看并处理我上传的附件。".to_string()
      } else {
        trimmed.clone()
      };
      let user_sender_label = sender_name_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("我")
        .to_string();

      let (snap, user_msg_id, workflow_mode, dispatch_jobs) = {
        let mut locked = self.inner.lock().await;
        if !locked.conflicts.is_empty() {
          return Err("存在 UUID 归属冲突，请先处理冲突后再发消息".to_string());
        }
        let g_idx = locked
          .store
          .group_chats
          .iter()
          .position(|g| g.id == group_id)
          .ok_or_else(|| "未找到对应的群聊".to_string())?;

        let eligible_members = Self::collect_group_eligible_members_locked(&locked, g_idx);
        if eligible_members.is_empty() {
          return Err("没有可接收消息的可用成员（请检查成员登录或配置状态）".to_string());
        }

        let ts = now_ms();
        let (mention_all, mentioned) = Self::parse_at_mentions(&trimmed, &eligible_members);
        if ignore_inline_mentions && (mention_all || !mentioned.is_empty()) {
          // Dispatch path: body @mentions are content, not routing. They
          // must not set has_explicit_targets (which would suppress the
          // commander pipeline) nor pick targets in resolve below.
          eprintln!(
            "[dispatch] group={group_id} ignored inline @mention routing in dispatch prompt (mention_all={mention_all}, mentioned={})",
            mentioned.len()
          );
        }
        let has_explicit_targets = target_members.as_ref().is_some_and(|v| !v.is_empty())
          || auto_channels.as_ref().is_some_and(|v| !v.is_empty())
          || (!ignore_inline_mentions && (mention_all || !mentioned.is_empty()));
        let target_accounts = Self::resolve_group_dispatch_targets_locked_opts(
          &mut locked,
          &group_id,
          &trimmed,
          &eligible_members,
          target_members,
          auto_channels,
          ts,
          ignore_inline_mentions,
        )?;

        let user_media = if atts.is_empty() {
          Vec::new()
        } else {
          Self::cache_user_upload_attachments(&locked.app_data_dir, &atts)?
        };
        let workflow_mode = locked.store.group_chats[g_idx].workflow_mode;
        let valid_reply_to_id = reply_to_id
          .as_deref()
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .filter(|rid| {
            locked.store.group_chats[g_idx]
              .messages
              .iter()
              .any(|m| m.id == *rid && !m.content.trim().is_empty())
          })
          .map(ToString::to_string);
        let user_id = Uuid::new_v4().hyphenated().to_string();
        let target_keys: Vec<AccountKey> =
          target_accounts.iter().map(|(k, _, _)| k.clone()).collect();
        let user_msg = GroupChatMessage {
          id: user_id.clone(),
          role: "user".to_string(),
          sender: None,
          sender_name: user_sender_label,
          content: trimmed.clone(),
          created_at_ms: ts,
          status: GroupReplyStatus::Done,
          targets: target_keys,
          error: None,
          stage_label: None,
          hop_depth: 0,
          auto_routed_channel: None,
          media: user_media,
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: valid_reply_to_id,
          task: None,
        };
        let sync_user_msg = Self::sanitize_sync_message_for_event(&user_msg);
        locked.store.group_chats[g_idx].messages.push(user_msg);

        let total_targets = target_accounts.len();
        let starts_commander = workflow_mode == GroupWorkflowMode::Commander && !has_explicit_targets;
        let mut jobs = Vec::with_capacity(total_targets);
        for (offset, (member_key, alias, auto_ch)) in target_accounts.into_iter().enumerate() {
          let stage_label = if workflow_mode == GroupWorkflowMode::Review && total_targets >= 2 {
            if offset == 0 {
              Some("方案初稿".to_string())
            } else if offset + 1 == total_targets && total_targets >= 3 {
              Some("综合定稿".to_string())
            } else {
              Some("交叉评审".to_string())
            }
          } else if starts_commander {
            Some("指挥拆解".to_string())
          } else {
            None
          };
          let reply_msg_id = Uuid::new_v4().hyphenated().to_string();
          locked.store.group_chats[g_idx].messages.push(GroupChatMessage {
            id: reply_msg_id.clone(),
            role: "assistant".to_string(),
            sender: Some(member_key.clone()),
            sender_name: alias,
            content: String::new(),
            created_at_ms: ts + (offset as u64) + 1,
            status: GroupReplyStatus::Queued,
            targets: Vec::new(),
            error: None,
            stage_label: stage_label.clone(),
            hop_depth: 0,
            auto_routed_channel: auto_ch.as_ref().map(|p| p.as_str().to_string()),
            media: Vec::new(),
            pending_approval: None,
            remote_id: None,
            note_actions: Vec::new(),
            reply_to_id: None,
            task: Some(Box::new(GroupReplyTask::new(
              &user_id,
              &effective_raw_content,
              match workflow_mode {
                GroupWorkflowMode::Commander if starts_commander => GroupTaskKind::CommanderPlan,
                GroupWorkflowMode::A2aRelay => GroupTaskKind::A2aRelay,
                _ => GroupTaskKind::Reply,
              },
            ))),
          });
          jobs.push((offset, member_key, reply_msg_id, stage_label, auto_ch));
        }

        if let Err(error) = locked.persist_metadata() {
          let messages = &mut locked.store.group_chats[g_idx].messages;
          messages.truncate(messages.len() - jobs.len() - 1);
          return Err(error);
        }
        Self::spawn_self_hosted_event_push_with_media(
          app,
          &locked.store.settings.webdav,
          &self.self_hosted_rt,
          Some(locked.app_data_dir.clone()),
          "group_message_upsert",
          format!("{}:{}", group_id, sync_user_msg.id),
          crate::self_hosted_sync::SyncEventPayload::GroupMessageUpsert {
            group_id: group_id.clone(),
            message: sync_user_msg,
          },
        );
        (
          Self::snapshot_from_locked(&locked),
          user_id,
          workflow_mode,
          jobs,
        )
      };

      self.emit_snapshot(app, &snap);
      #[cfg(desktop)]
      crate::desktop_tools::reset_chat_desktop_session(&format!("group:{group_id}"));

      match workflow_mode {
        GroupWorkflowMode::Review if dispatch_jobs.len() >= 2 => {
          let mgr = Arc::clone(self);
          let app_handle = app.clone();
          let gid = group_id.clone();
          let uid = user_msg_id.clone();
          let raw_content = effective_raw_content.clone();
          tauri::async_runtime::spawn(async move {
            mgr
              .run_group_review_pipeline(app_handle, gid, uid, raw_content, dispatch_jobs)
              .await;
          });
        }
        GroupWorkflowMode::Commander if dispatch_jobs.len() == 1 && dispatch_jobs[0].3.as_deref() == Some("指挥拆解") => {
          let (_, cmd_key, cmd_msg_id, _, auto_ch) = dispatch_jobs.into_iter().next().unwrap();
          let mgr = Arc::clone(self);
          let app_handle = app.clone();
          let gid = group_id.clone();
          let uid = user_msg_id.clone();
          let raw_content = effective_raw_content.clone();
          tauri::async_runtime::spawn(async move {
            mgr
              .run_group_commander_pipeline(
                app_handle,
                gid,
                uid,
                raw_content,
                cmd_key,
                cmd_msg_id,
                auto_ch,
                None,
              )
              .await;
          });
        }
        GroupWorkflowMode::A2aRelay => {
          for (order_idx, member_key, msg_id, _, _) in dispatch_jobs {
            let mgr = Arc::clone(self);
            let app_handle = app.clone();
            let gid = group_id.clone();
            let uid = user_msg_id.clone();
            let raw_content = effective_raw_content.clone();
            tauri::async_runtime::spawn(async move {
              if order_idx > 0 {
                tokio::time::sleep(std::time::Duration::from_millis((order_idx as u64) * 40))
                  .await;
              }
              mgr
                .run_group_a2a_chain(
                  app_handle,
                  gid,
                  member_key,
                  msg_id,
                  uid,
                  raw_content,
                  0,
                  None,
                )
                .await;
            });
          }
        }
        _ => {
          for (order_idx, member_key, msg_id, stage_label, auto_ch) in dispatch_jobs {
            let mgr = Arc::clone(self);
            let app_handle = app.clone();
            let gid = group_id.clone();
            let uid = user_msg_id.clone();
            let raw_content = effective_raw_content.clone();
            tauri::async_runtime::spawn(async move {
              if order_idx > 0 {
                tokio::time::sleep(std::time::Duration::from_millis((order_idx as u64) * 40))
                  .await;
              }
              let _ = mgr
                .run_group_member_turn_with_failover(
                  &app_handle,
                  &gid,
                  &member_key,
                  &msg_id,
                  &uid,
                  &raw_content,
                  stage_label.as_deref(),
                  None,
                  None,
                  0,
                  auto_ch.as_ref(),
                )
                .await;
            });
          }
        }
      }

      Ok((snap, user_msg_id))
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn run_group_member_turn_with_failover(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    member_key: &AccountKey,
    msg_id: &str,
    user_msg_id: &str,
    raw_user_content: &str,
    stage_instruction: Option<&str>,
    fallback_stage_instruction: Option<&str>,
    attachment: Option<&GroupAttachment>,
    hop_depth: u8,
    auto_channel: Option<&ProviderId>,
  ) -> Option<(AccountKey, String)> {
    let prepared = {
      let mut locked = self.inner.lock().await;
      let message = locked.store.group_chats.iter_mut().find(|group| group.id == group_id)?
        .messages.iter_mut().find(|message| message.id == msg_id)?;
      let mut task = message.task.as_deref().cloned()
        .unwrap_or_else(|| GroupReplyTask::new(user_msg_id, raw_user_content, GroupTaskKind::Reply));
      let previous = message.task.clone();
      task.instruction = stage_instruction.map(str::to_owned);
      task.fallback_instruction = fallback_stage_instruction.map(str::to_owned);
      task.attachment = attachment.cloned();
      if previous.as_deref() == Some(&task) {
        Ok(())
      } else {
        message.task = Some(Box::new(task));
        let result = locked.persist_message(msg_id);
        if result.is_err() {
          if let Some(message) = locked.store.group_chats.iter_mut().find(|group| group.id == group_id)
            .and_then(|group| group.messages.iter_mut().find(|message| message.id == msg_id))
          {
            message.task = previous;
          }
        }
        result
      }
    };
    if let Err(error) = prepared {
      self
        .update_group_message_state(app, group_id, msg_id, GroupReplyStatus::Error, None, Some(Some(error)), false)
        .await;
      return None;
    }

    if let Some(reply) = self
      .run_group_member_turn(
        app,
        group_id,
        member_key,
        msg_id,
        user_msg_id,
        raw_user_content,
        stage_instruction,
        fallback_stage_instruction,
        attachment,
        hop_depth,
      )
      .await
    {
      let mut locked = self.inner.lock().await;
      locked.group_channel_last_account.insert(
        (group_id.to_string(), member_key.provider_id.clone()),
        member_key.clone(),
      );
      locked.account_cooldown_until_ms.remove(member_key);
      return Some((member_key.clone(), reply));
    }

    let now = now_ms();
    let failover_snap = {
      let mut locked = self.inner.lock().await;
      locked
        .account_cooldown_until_ms
        .insert(member_key.clone(), now + AUTO_ROUTE_COOLDOWN_MS);
      if let Some(channel_pid) = auto_channel {
        let Some(g_idx) = locked
          .store
          .group_chats
          .iter()
          .position(|g| g.id == group_id)
        else {
          return None;
        };
        let can_failover = locked.store.group_chats[g_idx]
          .messages
          .iter()
          .find(|m| m.id == msg_id)
          .is_some_and(|m| {
            matches!(m.status, GroupReplyStatus::Error | GroupReplyStatus::NeedsAuth)
              && m.content.trim().is_empty()
              && !m.task.as_ref().is_some_and(|task| task.submission_unconfirmed)
          });
        if !can_failover {
          return None;
        }
        let eligible_members = Self::collect_group_eligible_members_locked(&locked, g_idx);
        let excluded = [member_key.clone()];
        let Ok((next_key, next_alias)) = Self::select_auto_channel_account_locked(
          &locked,
          group_id,
          channel_pid,
          &eligible_members,
          &excluded,
          now,
        ) else {
          return None;
        };

        locked
          .account_last_assigned_ms
          .insert(next_key.clone(), now);
        if let Some(m) = locked.store.group_chats[g_idx]
          .messages
          .iter_mut()
          .find(|m| m.id == msg_id)
        {
          m.sender = Some(next_key.clone());
          m.sender_name = next_alias;
          m.status = GroupReplyStatus::Queued;
          m.error = None;
          m.content.clear();
        }
        if let Some(um) = locked.store.group_chats[g_idx]
          .messages
          .iter_mut()
          .find(|m| m.id == user_msg_id && m.role == "user")
        {
          if let Some(slot) = um.targets.iter_mut().find(|t| *t == member_key) {
            *slot = next_key.clone();
          }
        }
        locked.persist_or_notify(MessageWrites::All);
        Some((next_key, Self::snapshot_from_locked(&locked)))
      } else {
        None
      }
    };

    if let Some((next_key, snap)) = failover_snap {
      self.emit_snapshot(app, &snap);
      if let Some(reply) = self
        .run_group_member_turn(
          app,
          group_id,
          &next_key,
          msg_id,
          user_msg_id,
          raw_user_content,
          stage_instruction,
          fallback_stage_instruction,
          attachment,
          hop_depth,
        )
        .await
      {
        let mut locked = self.inner.lock().await;
        locked.group_channel_last_account.insert(
          (group_id.to_string(), next_key.provider_id.clone()),
          next_key.clone(),
        );
        locked.account_cooldown_until_ms.remove(&next_key);
        return Some((next_key, reply));
      } else {
        let mut locked = self.inner.lock().await;
        locked
          .account_cooldown_until_ms
          .insert(next_key, now_ms() + AUTO_ROUTE_COOLDOWN_MS);
      }
    }

    None
  }

  pub(super) async fn store_group_submission(
    &self,
    group_id: &str,
    msg_id: &str,
    receipt: Option<crate::protocol_dot::DotFollowupMeta>,
    unconfirmed: bool,
    submitted_prompt: Option<&str>,
  ) -> Result<(), String> {
    let mut locked = self.inner.lock().await;
    let group_index = locked.store.group_chats.iter().position(|group| group.id == group_id)
      .ok_or_else(|| "未找到原任务".to_string())?;
    let message_index = locked.store.group_chats[group_index].messages.iter()
      .position(|message| message.id == msg_id)
      .ok_or_else(|| "未找到原任务".to_string())?;
    let task = locked.store.group_chats[group_index].messages[message_index].task.as_mut()
      .ok_or_else(|| "未找到原任务".to_string())?;
    if task.submission_unconfirmed == unconfirmed && task.dot_receipt == receipt
      && task.submitted_prompt.as_deref() == submitted_prompt
    {
      return Ok(());
    }
    let previous = (
      std::mem::replace(&mut task.submission_unconfirmed, unconfirmed),
      std::mem::replace(&mut task.dot_receipt, receipt),
      std::mem::replace(&mut task.submitted_prompt, submitted_prompt.map(str::to_owned)),
    );
    if let Err(error) = locked.persist_message(msg_id) {
      if let Some(task) = locked.store.group_chats[group_index].messages[message_index].task.as_mut() {
        (task.submission_unconfirmed, task.dot_receipt, task.submitted_prompt) = previous;
      }
      return Err(error);
    }
    Ok(())
  }

  fn completed_group_reply_text(group: &GroupChatRecord, message: &GroupChatMessage) -> Option<String> {
    let mut replies = vec![message];
    let mut seen = HashSet::from([message.id.as_str()]);
    let mut next = 0;
    while let Some(reply) = replies.get(next).copied() {
      if matches!(
        reply.status,
        GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
          | GroupReplyStatus::WaitingApproval
      ) {
        return None;
      }
      replies.extend(group.messages.iter().filter(|followup| {
        followup.role == "assistant"
          && followup.reply_to_id.as_deref() == Some(reply.id.as_str())
          && seen.insert(followup.id.as_str())
      }));
      next += 1;
    }
    Some(replies.into_iter()
      .filter(|reply| reply.status == GroupReplyStatus::Done && !reply.content.trim().is_empty())
      .map(|reply| reply.content.as_str())
      .collect::<Vec<_>>()
      .join("\n\n"))
  }

  pub(super) fn commander_worker_results(
    group: &GroupChatRecord,
    user_msg_id: &str,
    round: u8,
  ) -> Result<Vec<(String, String, Result<String, String>)>, String> {
    let mut results = Vec::new();
    for message in &group.messages {
      let Some(task) = message.task.as_ref().filter(|task| {
        task.kind == GroupTaskKind::CommanderWorker && task.user_msg_id == user_msg_id
          && message.hop_depth == round
      }) else {
        continue;
      };
      let text = Self::completed_group_reply_text(group, message)
        .ok_or_else(|| "本轮仍有成员在执行或待确认，请处理后再汇总".to_string())?;
      let result = if message.status == GroupReplyStatus::Done {
        Ok(text)
      } else {
        Err(message.error.clone().unwrap_or_else(|| "成员尚未完成".to_string()))
      };
      let (slot, label) = task.worker_label.clone().unwrap_or_else(|| {
        (crate::group_orchestrator::slot_label(results.len()), message.sender_name.clone())
      });
      results.push((slot, label, result));
    }
    if results.is_empty() {
      return Err("找不到这一轮的成员结果".to_string());
    }
    Ok(results)
  }

  pub(super) async fn continue_group_commander(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    msg_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let (task, member, text, round, snapshot) = {
      let locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return Err("存在 UUID 归属冲突，请先处理冲突后再继续指挥".to_string());
      }
      let group = locked.store.group_chats.iter().find(|group| group.id == group_id)
        .ok_or_else(|| "未找到对应的群聊".to_string())?;
      let message = group.messages.iter().find(|message| message.id == msg_id)
        .ok_or_else(|| "未找到原任务".to_string())?;
      let (task, member) = message.task.as_deref().zip(message.sender.as_ref())
        .filter(|(task, _)| task.has_dispatch && message.status == GroupReplyStatus::Done)
        .ok_or_else(|| "该回复没有待执行的派单".to_string())?;
      let next_round = message.hop_depth + 1;
      let mut next_round_tasks = group.messages.iter().filter(|other| other.hop_depth == next_round)
        .filter_map(|other| other.task.as_deref())
        .filter(|other_task| other_task.user_msg_id == task.user_msg_id);
      if next_round_tasks.clone().any(|task| task.kind == GroupTaskKind::CommanderSummary) {
        return Err("下一轮已有汇总记录，请从该记录继续".to_string());
      }
      if next_round_tasks.any(|task| task.kind == GroupTaskKind::CommanderWorker) {
        Self::commander_worker_results(group, &task.user_msg_id, next_round)?;
      }
      (task.clone(), member.clone(), message.content.clone(), message.hop_depth, Self::snapshot_from_locked(&locked))
    };
    let manager = Arc::clone(self);
    let app = app.clone();
    let group_id = group_id.to_string();
    let msg_id = msg_id.to_string();
    tauri::async_runtime::spawn(async move {
      manager.run_group_commander_pipeline(
        app, group_id, task.user_msg_id, task.prompt, member, msg_id, None, Some((text, round)),
      ).await;
    });
    Ok(snapshot)
  }

  pub(super) async fn resume_group_workflow_after_recovery(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    msg_id: &str,
  ) {
    let relay = {
      let locked = self.inner.lock().await;
      locked.store.group_chats.iter().find(|group| group.id == group_id)
        .and_then(|group| group.messages.iter().find(|message| message.id == msg_id))
        .filter(|message| message.status == GroupReplyStatus::Done)
        .and_then(|message| {
          let task = message.task.as_ref().filter(|task| task.kind == GroupTaskKind::A2aRelay)?;
          Some((
            message.sender.clone()?, task.user_msg_id.clone(), task.prompt.clone(),
            message.hop_depth, message.content.clone(),
          ))
        })
    };
    if let Some((member, user_msg_id, prompt, hop_depth, text)) = relay {
      tauri::async_runtime::spawn(Arc::clone(self).run_group_a2a_chain(
        app.clone(), group_id.to_string(), member, msg_id.to_string(),
        user_msg_id, prompt, hop_depth, Some(text),
      ));
    } else {
      let _ = self.continue_group_commander(app, group_id, msg_id).await;
    }
  }

  async fn recover_unconfirmed_group_reply(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    msg_id: &str,
  ) -> Result<Option<ManagerSnapshot>, String> {
    let recovery = {
      let locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return Err("存在 UUID 归属冲突，请先处理冲突后再同步".to_string());
      }
      locked.store.group_chats.iter().find(|group| group.id == group_id)
        .and_then(|group| group.messages.iter().find(|message| message.id == msg_id))
        .filter(|message| matches!(message.status, GroupReplyStatus::Error | GroupReplyStatus::NeedsAuth))
        .and_then(|message| {
          let task = message.task.as_deref().filter(|task| task.submission_unconfirmed)?;
          let member = message.sender.as_ref()?;
          Some((task.clone(), member.clone(), locked.app_data_dir.clone()))
        })
    };
    let Some((task, member, app_data_dir)) = recovery else {
      return Ok(None);
    };
    let Some(receipt) = task.dot_receipt.as_ref() else {
      return Err("原请求可能已提交，请先在原会话确认执行结果".to_string());
    };
    let base_key = base_account_key(&member);
    let proxy = {
      let locked = self.inner.lock().await;
      let account = Self::find_group_member_account_locked(&locked, &member)
        .ok_or_else(|| "找不到原任务账号".to_string())?;
      Self::resolve_account_effective_proxy(&locked.store, account)?
    };
    let cookie = self.read_protocol_cookie_header_for_key(app, &base_key).await.unwrap_or_default();
    let response = crate::protocol_dot::poll_room_dot_messages(
      &app_data_dir.join("profiles").join(&base_key.uuid), proxy.as_ref(), &cookie, receipt, true,
    ).await;
    let crate::protocol_client::ProtocolOutcome::Ok(response) = response else {
      return Err("暂时无法核对原请求，请稍后重试".to_string());
    };
    if response.in_progress || response.text.trim().is_empty()
      || (task.await_dispatch && !crate::group_orchestrator::has_complete_dispatch(&response.text))
    {
      return Err("原请求尚未返回完整结果，请稍后再同步".to_string());
    }
    let text = Self::clean_extracted_reply_text(&response.text);
    if text.trim().is_empty() {
      return Err("原请求尚未返回完整结果，请稍后再同步".to_string());
    }
    let hop_depth = {
      let mut locked = self.inner.lock().await;
      let message = locked.store.group_chats.iter_mut().find(|group| group.id == group_id)
        .and_then(|group| group.messages.iter_mut().find(|message| message.id == msg_id))
        .ok_or_else(|| "未找到原任务".to_string())?;
      if message.task.as_deref() != Some(&task)
        || !matches!(message.status, GroupReplyStatus::Error | GroupReplyStatus::NeedsAuth)
      {
        return Ok(Some(Self::snapshot_from_locked(&locked)));
      }
      if response.messages.len() == 1 {
        message.remote_id = Some(response.messages[0].id.clone());
      }
      message.status = GroupReplyStatus::Streaming;
      message.hop_depth
    };
    self.update_group_message_state(
      app, group_id, msg_id, GroupReplyStatus::Done, Some(text), Some(None), true,
    ).await;
    if !task.await_dispatch {
      let mut receipt = receipt.clone();
      receipt.initial_remote_ids = response.messages.into_iter().map(|message| message.id).collect();
      let profile_dir = app_data_dir.join("profiles").join(&base_key.uuid);
      self.spawn_group_dot_followup_watcher(
        app, group_id.to_string(), member, base_key.uuid, msg_id.to_string(),
        task.user_msg_id, task.prompt, profile_dir, proxy, cookie, hop_depth, receipt,
      );
    }
    self.resume_group_workflow_after_recovery(app, group_id, msg_id).await;
    Ok(Some(self.get_snapshot().await))
  }

  pub async fn retry_group_message(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: String,
    msg_id: String,
    resume_commander: bool,
  ) -> Result<ManagerSnapshot, String> {
      if resume_commander {
        return self.continue_group_commander(app, &group_id, &msg_id).await;
      }
      if let Some(snapshot) = self.recover_unconfirmed_group_reply(app, &group_id, &msg_id).await? {
        return Ok(snapshot);
      }
      let (snap, member_key, task, hop_depth, auto_ch, run_msg_id) = {
        let mut locked = self.inner.lock().await;
        if !locked.conflicts.is_empty() {
          return Err("存在 UUID 归属冲突，请先处理冲突后再重试".to_string());
        }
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
          .ok_or_else(|| "未找到可重试的回复消息".to_string())?;

        let target_msg = &locked.store.group_chats[g_idx].messages[msg_idx];
        let summarize_again = target_msg.status == GroupReplyStatus::Done
          && target_msg.task.as_ref().is_some_and(|task| task.kind == GroupTaskKind::CommanderSummary);
        if !summarize_again && !matches!(
          target_msg.status,
          GroupReplyStatus::Error | GroupReplyStatus::NeedsAuth
        ) {
          return Err("仅支持重试失败的任务或重新汇总".to_string());
        }
        if target_msg.task.as_ref().is_some_and(|task| task.submission_unconfirmed) {
          return Err("原请求可能已提交，请先在原会话确认执行结果".to_string());
        }
        let member_key = target_msg
          .sender
          .clone()
          .ok_or_else(|| "找不到该消息对应的成员".to_string())?;
        let hop_depth = target_msg.hop_depth;
        let auto_ch = target_msg
          .auto_routed_channel
          .as_deref()
          .and_then(ProviderId::parse);

        let member_available = if member_key.provider_id.is_external() {
          locked
            .store
            .external_agents
            .iter()
            .any(|e| e.account_key() == member_key)
        } else {
          Self::find_group_member_account_locked(&locked, &member_key).is_some_and(|acc| {
            acc.auth_state != AuthState::LoggedOut
              && resolve_provider(&acc.provider_id).is_some_and(|s| s.info.enabled)
          })
        };
        if !member_available {
          return Err("该成员当前未登录或配置不可用，请先检查成员状态".to_string());
        }

        let group = &locked.store.group_chats[g_idx];
        let mut task = if let Some(task) = target_msg.task.as_deref() {
          task.clone()
        } else {
          if target_msg.stage_label.is_some() || hop_depth > 0 {
            return Err("这条记录缺少原任务指令，请从原问题重新开始".to_string());
          }
          let parent = group.messages[..msg_idx].iter().rev().find(|message| message.role == "user")
            .filter(|message| message.targets.contains(&member_key))
            .ok_or_else(|| "找不到对应的原始提问消息，请重新发送".to_string())?;
          let prompt = if parent.content.trim().is_empty() {
            "请查看并处理我上传的附件。"
          } else {
            &parent.content
          };
          GroupReplyTask::new(&parent.id, prompt, GroupTaskKind::Reply)
        };
        let stage_label = target_msg.stage_label.as_deref();
        if task.instruction.is_none() && Self::is_group_review_stage(stage_label) {
          let mut earlier_stages = group.messages[..msg_idx].iter().filter(|message| {
            Self::is_group_review_stage(message.stage_label.as_deref())
              && message.task.as_ref().is_some_and(|earlier_task| earlier_task.user_msg_id == task.user_msg_id)
          }).peekable();
          if stage_label != Some("方案初稿") && !earlier_stages.peek().is_some_and(|draft| {
            draft.stage_label.as_deref() == Some("方案初稿")
          }) {
            return Err("请先完成前序评审阶段".to_string());
          }
          let mut completed = Vec::new();
          for earlier in earlier_stages {
            let text = Self::completed_group_reply_text(group, earlier)
              .filter(|text| earlier.status == GroupReplyStatus::Done && !text.is_empty())
              .ok_or_else(|| "请先完成前序评审阶段".to_string())?;
            completed.push((earlier.sender_name.clone(), text));
          }
          let (instruction, fallback, attachment) =
            Self::build_group_review_stage(&member_key, stage_label, &completed);
          task.instruction = Some(instruction);
          task.fallback_instruction = fallback;
          task.attachment = attachment;
        }
        if summarize_again {
          if group.messages.iter().any(|message| {
            message.hop_depth == hop_depth
              && matches!(message.status, GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming)
              && message.task.as_ref().is_some_and(|other| {
                other.kind == GroupTaskKind::CommanderSummary && other.user_msg_id == task.user_msg_id
              })
          }) {
            return Err("该轮已在重新汇总".to_string());
          }
          let results = Self::commander_worker_results(group, &task.user_msg_id, hop_depth)?;
          task.instruction = Some(crate::group_orchestrator::build_commander_synthesis_instruction(
            hop_depth, hop_depth, &task.prompt, &results, member_key.provider_id.is_hark(),
          ));
          task.await_dispatch = false;
          task.commander_round_limit = Some(hop_depth);
          task.has_dispatch = false;
        }

        let run_msg_id = if summarize_again {
          let mut message = target_msg.clone();
          message.id = Uuid::new_v4().hyphenated().to_string();
          message.created_at_ms = now_ms();
          message.content.clear();
          message.error = None;
          message.pending_approval = None;
          message.remote_id = None;
          message.media.clear();
          message.note_actions.clear();
          message.reply_to_id = Some(msg_id.clone());
          message.stage_label = Some(format!("重新汇总 · R{hop_depth}"));
          message.status = GroupReplyStatus::Queued;
          message.task = Some(Box::new(task.clone()));
          let summary_id = message.id.clone();
          locked.store.group_chats[g_idx].messages.push(message);
          if let Err(error) = locked.persist_metadata() {
            locked.store.group_chats[g_idx].messages.pop();
            return Err(error);
          }
          summary_id
        } else {
        let msg_mut = &mut locked.store.group_chats[g_idx].messages[msg_idx];
        let prev_status = msg_mut.status;
        let prev_content = std::mem::take(&mut msg_mut.content);
        let prev_error = msg_mut.error.take();
        let prev_approval = msg_mut.pending_approval.take();
        let prev_task = msg_mut.task.replace(Box::new(task.clone()));
        msg_mut.status = GroupReplyStatus::Queued;
        if let Err(err) = locked.persist() {
          let msg_revert = &mut locked.store.group_chats[g_idx].messages[msg_idx];
          msg_revert.status = prev_status;
          msg_revert.content = prev_content;
          msg_revert.error = prev_error;
          msg_revert.pending_approval = prev_approval;
          msg_revert.task = prev_task;
          return Err(err);
        }
        if let Ok(mut map) = self.group_webview_interactions.lock() {
          map.remove(&msg_id);
        }
        msg_id
        };

        (
          Self::snapshot_from_locked(&locked),
          member_key,
          task,
          hop_depth,
          auto_ch,
          run_msg_id,
        )
      };

      self.emit_snapshot(app, &snap);

      let mgr = Arc::clone(self);
      let app_handle = app.clone();
      let gid = group_id.clone();
      let mid = run_msg_id;
      tauri::async_runtime::spawn(async move {
        if task.kind == GroupTaskKind::CommanderPlan {
          mgr.run_group_commander_pipeline(
            app_handle, gid, task.user_msg_id, task.prompt, member_key, mid, auto_ch, None,
          ).await;
          return;
        }
        if task.kind == GroupTaskKind::A2aRelay {
          mgr.run_group_a2a_chain(
            app_handle, gid, member_key, mid, task.user_msg_id, task.prompt, hop_depth, None,
          ).await;
          return;
        }
        let reply = mgr
          .run_group_member_turn_with_failover(
            &app_handle,
            &gid,
            &member_key,
            &mid,
            &task.user_msg_id,
            &task.prompt,
            task.instruction.as_deref(),
            task.fallback_instruction.as_deref(),
            task.attachment.as_ref(),
            hop_depth,
            auto_ch.as_ref(),
          )
          .await;
        if reply.is_some() && task.kind == GroupTaskKind::CommanderSummary {
          let _ = mgr.continue_group_commander(&app_handle, &gid, &mid).await;
        }
      });

      Ok(snap)
  }

  pub async fn sync_group_message_reply(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: String,
    msg_id: String,
  ) -> Result<ManagerSnapshot, String> {
    let is_dot_reply = {
      let locked = self.inner.lock().await;
      locked.store.group_chats.iter().find(|group| group.id == group_id)
        .and_then(|group| group.messages.iter().find(|message| message.id == msg_id))
        .and_then(|message| message.sender.as_ref())
        .is_some_and(|member| member.provider_id.is_dot())
    };
    if is_dot_reply {
      return self.recover_unconfirmed_group_reply(app, &group_id, &msg_id).await?
        .ok_or_else(|| "当前消息没有待同步的 Dot 请求".to_string());
    }
    #[cfg(not(desktop))]
    {
      let _ = (app, group_id, msg_id);
      Err("群聊功能暂仅支持桌面端".to_string())
    }

    #[cfg(desktop)]
    {
      let (member_key, prompt, match_original, app_data_dir, previous_status, member_lock) = {
        let mut locked = self.inner.lock().await;
        if !locked.conflicts.is_empty() {
          return Err("存在 UUID 归属冲突，请先处理冲突后再同步".to_string());
        }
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
          .ok_or_else(|| "未找到可同步的回复消息".to_string())?;

        let target_msg = &locked.store.group_chats[g_idx].messages[msg_idx];
        if matches!(
          target_msg.status,
          GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
        ) {
          return Err("该消息仍在生成中，请稍候".to_string());
        }
        let member_key = target_msg
          .sender
          .clone()
          .ok_or_else(|| "找不到该消息对应的成员".to_string())?;
        if member_key.provider_id.is_external() {
          return Err("API/CLI 成员不支持从页面同步，请使用重试".to_string());
        }
        if member_key.provider_id.is_cue() {
          return Err("Cue 使用原生协议通道，请直接点击「重试」".to_string());
        }
        let member_available = Self::find_group_member_account_locked(&locked, &member_key).is_some_and(|acc| {
          acc.auth_state != AuthState::LoggedOut
            && resolve_provider(&acc.provider_id).is_some_and(|s| s.info.enabled)
        });
        if !member_available {
          return Err("该成员当前未登录或配置不可用，请先检查成员状态".to_string());
        }
        let match_original = target_msg.task.as_ref().is_some_and(|task| task.submission_unconfirmed);
        let prompt = if match_original {
          target_msg.task.as_ref().and_then(|task| task.submitted_prompt.clone())
            .ok_or_else(|| "原请求可能已提交，请先在原会话确认执行结果".to_string())?
        } else if let Some(task) = target_msg.task.as_ref() {
          task.prompt.clone()
        } else {
          locked.store.group_chats[g_idx].messages[..msg_idx].iter().rev()
            .find(|m| m.role == "user" && !m.content.trim().is_empty())
            .map(|m| m.content.clone())
            .unwrap_or_default()
        };
        let previous_status = target_msg.status;
        let member_lock = Arc::clone(locked.group_member_locks.entry(base_account_key(&member_key)).or_default());
        (member_key, prompt, match_original, locked.app_data_dir.clone(), previous_status, member_lock)
      };

      let _member_guard = member_lock.try_lock()
        .map_err(|_| "该成员正在处理其他任务，请稍后再同步".to_string())?;
      let (wv, _) = self
        .ensure_group_member_webview_ready(app, &member_key)
        .await?;
      Self::wake_and_settle_group_webview(&wv).await;

      let host = wv
        .url()
        .ok()
        .and_then(|u| u.host_str().map(|s| s.to_ascii_lowercase()))
        .unwrap_or_default();
      let adapter = site_adapters::resolve_adapter_for_host(&app_data_dir, &host);
      let is_hark = host.contains("hark.com");

      let sync_js = build_group_sync_latest_js(&adapter, &prompt, match_original);
      let res = Self::eval_json_callback(&wv, &sync_js)
        .await
        .ok_or_else(|| "读取该账号页面内容超时，请前往原生页面确认后重试".to_string())?;
      let raw_text = res
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
      let mut final_text = Self::clean_extracted_reply_text(&raw_text);
      if is_hark && !final_text.trim().is_empty() {
        final_text = self
          .extract_hark_expanded_card_if_needed(&wv, &final_text)
          .await;
        final_text = Self::clean_extracted_reply_text(&final_text);
      }
      if final_text.trim().is_empty() {
        let err_hint = res
          .get("error")
          .and_then(|v| v.as_str())
          .filter(|s| !s.trim().is_empty())
          .unwrap_or("暂未从该账号原生页面读取到有效回复，请前往页面确认后再同步");
        return Err(err_hint.to_string());
      }

      {
        let mut locked = self.inner.lock().await;
        let g = locked
          .store
          .group_chats
          .iter_mut()
          .find(|g| g.id == group_id)
          .ok_or_else(|| "未找到对应的群聊".to_string())?;
        let m = g
          .messages
          .iter_mut()
          .find(|m| m.id == msg_id && m.role == "assistant")
          .ok_or_else(|| "未找到可同步的回复消息".to_string())?;
        if m.status != previous_status || m.sender.as_ref() != Some(&member_key)
          || (match_original && m.task.as_ref().and_then(|task| task.submitted_prompt.as_deref()) != Some(&prompt))
        {
          return Err("任务状态已更新，请刷新后再同步".to_string());
        }
        if previous_status != GroupReplyStatus::Done {
          m.status = GroupReplyStatus::Streaming;
        }
      }
      self.update_group_message_state(
        app, &group_id, &msg_id, GroupReplyStatus::Done, Some(final_text), Some(None), true,
      ).await;
      drop(_member_guard);
      if previous_status != GroupReplyStatus::Done {
        self.resume_group_workflow_after_recovery(app, &group_id, &msg_id).await;
      }
      Ok(self.get_snapshot().await)
    }
  }

  #[cfg(desktop)]
  pub(super) async fn eval_json_callback(webview: &tauri::Webview, js: &str) -> Option<serde_json::Value> {
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    let tx_cell = Arc::new(std::sync::Mutex::new(Some(tx)));
    let tx_inner = Arc::clone(&tx_cell);
    webview
      .eval_with_callback(js, move |raw| {
        if let Some(sender) = tx_inner.lock().unwrap().take() {
          let _ = sender.send(raw);
        }
      })
      .ok()?;
    let raw = tokio::time::timeout(std::time::Duration::from_millis(5000), rx)
      .await
      .ok()?
      .ok()?;
    if let Ok(inner_json) = serde_json::from_str::<String>(&raw) {
      if let Ok(val) = serde_json::from_str::<serde_json::Value>(&inner_json) {
        return Some(val);
      }
    }
    serde_json::from_str::<serde_json::Value>(&raw).ok()
  }

  pub(super) async fn update_group_message_approval_state(
    &self,
    app: &AppHandle,
    group_id: &str,
    msg_id: &str,
    status: GroupReplyStatus,
    content_opt: Option<String>,
    error_opt: Option<Option<String>>,
    pending_approval: Option<Option<DirectApprovalRequest>>,
    persist: bool,
  ) -> bool {
    let (snap_opt, notify_info) = {
      let mut locked = self.inner.lock().await;
      let Some(group_index) = locked.store.group_chats.iter().position(|group| group.id == group_id) else {
        return false;
      };
      let group = &locked.store.group_chats[group_index];
      let group_name = group.name.clone();
      let Some(message_index) = group.messages.iter().position(|message| message.id == msg_id) else {
        return false;
      };
      let message = &group.messages[message_index];
      let has_dispatch = status == GroupReplyStatus::Done && message.task.as_ref().is_some_and(|task| {
        matches!(task.kind, GroupTaskKind::CommanderPlan | GroupTaskKind::CommanderSummary)
          && message.hop_depth < task.commander_round_limit.unwrap_or(group.max_relay_hops.clamp(1, 3))
          && message.sender.as_ref().is_some_and(|commander| {
            let workers = Self::commander_workers(&locked, group_index, commander);
            matches!(crate::group_orchestrator::parse_commander_plan(
              content_opt.as_deref().unwrap_or(&message.content), &workers, commander,
            ), crate::group_orchestrator::CommanderPlan::Dispatch { .. })
          })
      });
      let m = &mut locked.store.group_chats[group_index].messages[message_index];
      let prev_status = m.status;
      let text_only = !persist && prev_status == GroupReplyStatus::Streaming && status == prev_status
        && !m.content.trim().is_empty() && content_opt.as_ref().is_some_and(|text| !text.trim().is_empty())
        && error_opt.is_none() && pending_approval.is_none() && m.note_actions.is_empty();
      let mut changed = prev_status != status;
      m.status = status;
      if let Some(content) = content_opt {
        if m.content != content {
          m.content = content;
          changed = true;
        }
      }
      if let Some(err) = error_opt {
        if m.error != err {
          m.error = err;
          changed = true;
        }
      }
      if let Some(ap_opt) = pending_approval {
        if m.pending_approval != ap_opt {
          m.pending_approval = ap_opt;
          changed = true;
        }
      }
      if status == GroupReplyStatus::Done {
        if let Some(task) = m.task.as_mut() {
          task.submission_unconfirmed = false;
          task.dot_receipt = None;
          task.submitted_prompt = None;
          task.has_dispatch = has_dispatch;
        }
      }
      if !changed && !persist {
        return true;
      }
      if text_only && Self::emit_stream_text(app, &format!("group:{group_id}"), msg_id, &m.content) {
        return true;
      }
      let has_content = !m.content.trim().is_empty() || !m.media.is_empty();
      let notify_info = if prev_status != GroupReplyStatus::WaitingApproval
        && status == GroupReplyStatus::WaitingApproval
        && m.role == "assistant"
      {
        let body = m
          .pending_approval
          .as_ref()
          .map(|a| a.summary.chars().take(120).collect::<String>())
          .filter(|s| !s.trim().is_empty())
          .unwrap_or_else(|| {
            self.notification_text(
              "需要授权或输入确认信息以继续",
              "Approval or additional information is required.",
            ).to_string()
          });
        let status = self.notification_text("（待确认）", " (approval required)");
        Some((format!("{group_name} · {}{status}", m.sender_name), body))
      } else if prev_status != GroupReplyStatus::Done
        && status == GroupReplyStatus::Done
        && m.role == "assistant"
        && has_content
      {
        let preview = Self::format_notification_preview(
          &m.content, !m.media.is_empty(), self.ui_english.load(Ordering::Relaxed),
        );
        Some((format!("{group_name} · {}", m.sender_name), preview))
      } else {
        None
      };
      let group_sync_msg = if persist && status == GroupReplyStatus::Done {
        Some(Self::sanitize_sync_message_for_event(m))
      } else {
        None
      };
      if persist {
        if let Err(error) = locked.persist_message(msg_id) {
          let message = &mut locked.store.group_chats[group_index].messages[message_index];
          message.status = GroupReplyStatus::Error;
          message.error = Some(error.clone());
          if let Some(task) = message.task.as_mut() {
            task.submission_unconfirmed |= status == GroupReplyStatus::Done;
          }
          locked.notice = Some(error);
          let snapshot = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snapshot);
          return false;
        }
        if let Some(sync_msg) = group_sync_msg {
          self.mark_store_dirty();
          Self::spawn_self_hosted_event_push_with_media(
            app,
            &locked.store.settings.webdav,
            &self.self_hosted_rt,
            Some(locked.app_data_dir.clone()),
            "group_message_upsert",
            format!("{}:{}", group_id, sync_msg.id),
            crate::self_hosted_sync::SyncEventPayload::GroupMessageUpsert {
              group_id: group_id.to_string(),
              message: sync_msg,
            },
          );
        }
      }
      (Some(Self::snapshot_from_locked(&locked)), notify_info)
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
      if let Some((title, body)) = notify_info {
        self
          .notify_ai_reply(
            app,
            "group",
            title,
            body,
            None,
            None,
            Some(group_id.to_string()),
          )
          .await;
      }
      true
    } else {
      false
    }
  }

  pub(super) async fn update_group_message_state(
    &self,
    app: &AppHandle,
    group_id: &str,
    msg_id: &str,
    status: GroupReplyStatus,
    content_opt: Option<String>,
    error_opt: Option<Option<String>>,
    persist: bool,
  ) -> bool {
    let clear_ap = if matches!(status, GroupReplyStatus::Done | GroupReplyStatus::Error) {
      Some(None)
    } else {
      None
    };
    self
      .update_group_message_approval_state(
        app,
        group_id,
        msg_id,
        status,
        content_opt,
        error_opt,
        clear_ap,
        persist,
      )
      .await
  }

  #[cfg(desktop)]
  pub(super) async fn ensure_group_member_webview_ready(
    self: &Arc<Self>,
    app: &AppHandle,
    key: &AccountKey,
  ) -> Result<(tauri::Webview, u64), String> {
    let (account, pending_view) = {
      let locked = self.inner.lock().await;
      let account = Self::find_group_member_account_locked(&locked, key)
        .ok_or_else(|| "账号不存在或已被移除".to_string())?;
      if account.auth_state == AuthState::LoggedOut {
        return Err("该账号当前处于未登录状态，请先前往登录".to_string());
      }
      let pending_view = locked.warm_pool.get(key).map(|entry| {
        (entry.view_instance_id, entry.readiness.subscribe())
      });
      (account.clone(), pending_view)
    };

    let (view_id, mut readiness) = match pending_view {
      Some(view) => view,
      None => self.prewarm_desktop_account_with_limit(app, account, true).await?
        .ok_or_else(|| "未能启动该成员页面，请前往该账号页确认状态".to_string())?,
    };
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(50);
    loop {
      if readiness.borrow_and_update().clone()? {
        break;
      }
      tokio::time::timeout_at(deadline, readiness.changed()).await
        .map_err(|_| "成员页面加载超时，请切换至该账号页确认状态".to_string())?
        .map_err(|_| "该账号页面已关闭".to_string())?;
    }

    let mut locked = self.inner.lock().await;
    if Self::find_group_member_account_locked(&locked, key)
      .is_some_and(|account| account.auth_state == AuthState::LoggedOut)
    {
      return Err("该账号未登录或会话已失效，请前往原生页面重新登录".to_string());
    }
    let entry = locked.warm_pool.get_mut(key)
      .filter(|entry| entry.view_instance_id == view_id)
      .ok_or_else(|| "该账号页面已关闭".to_string())?;
    let webview = app.get_webview(&entry.webview_label)
      .ok_or_else(|| "该账号页面已关闭".to_string())?;
    entry.last_used_ms = now_ms();
    Ok((webview, view_id))
  }

  #[cfg(desktop)]
  pub(super) fn normalize_url_for_thread(url: &Url) -> String {
    let scheme = url.scheme().to_ascii_lowercase();
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let path = url.path().trim_end_matches('/');
    match url.query() {
      Some(q) if !q.is_empty() => format!("{scheme}://{host}{path}?{q}"),
      _ => format!("{scheme}://{host}{path}"),
    }
  }

  #[cfg(desktop)]
  pub(super) async fn wait_webview_settled(wv: &tauri::Webview, max_ticks: usize) {
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    for _ in 0..max_ticks {
      #[cfg(target_os = "macos")]
      let loading = platform::is_macos_webview_loading(wv).await;
      #[cfg(not(target_os = "macos"))]
      let loading = false;
      if !loading {
        if let Some(val) = Self::eval_json_callback(wv, "document.readyState === 'complete'").await {
          if val.as_bool() == Some(true) {
            return;
          }
        }
      }
      tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
  }

  #[cfg(desktop)]
  pub(super) async fn prepare_group_member_thread(
    &self,
    group_id: &str,
    member_key: &AccountKey,
    wv: &tauri::Webview,
  ) {
    let Ok(cur_url) = wv.url() else {
      return;
    };
    let (app_data_dir, spec_opt, bound_url) = {
      let locked = self.inner.lock().await;
      let spec = resolve_provider(&member_key.provider_id);
      let group_opt = locked.store.group_chats.iter().find(|g| g.id == group_id);
      let bound = group_opt
        .and_then(|g| g.thread_bindings.iter().find(|tb| &tb.member == member_key))
        .map(|tb| tb.thread_url.clone())
        .or_else(|| {
          if !member_key.provider_id.is_cue() {
            return None;
          }
          let aid = group_opt
            .and_then(|g| g.member_roles.iter().find(|mr| &mr.member == member_key))
            .and_then(|mr| mr.cue_agent_uid.as_deref())?;
          locked
            .store
            .accounts
            .iter()
            .find(|a| a.provider_id == member_key.provider_id && a.uuid == member_key.uuid)
            .and_then(|a| a.cue_agents.iter().find(|p| p.agent_uid == aid))
            .map(|p| format!("https://cue.im/chat/{}", p.session_uid))
        });
      (locked.app_data_dir.clone(), spec, bound)
    };
    let Some(spec) = spec_opt else {
      return;
    };
    let cur_host = cur_url.host_str().unwrap_or("");
    let adapter = site_adapters::resolve_adapter_for_host(&app_data_dir, cur_host);
    if adapter.thread_url_patterns.is_empty() {
      return;
    }

    if let Some(bound_str) = bound_url {
      if let Ok(target_url) = Url::parse(&bound_str) {
        if matches!(
          classify_top_level_url(&spec, &target_url, false),
          NavigationDecision::AllowHttps
        ) && Self::normalize_url_for_thread(&target_url)
          != Self::normalize_url_for_thread(&cur_url)
        {
          if wv.navigate(target_url).is_ok() {
            Self::wait_webview_settled(wv, 24).await;
          }
        }
      }
      return;
    }

    let cur_str = cur_url.as_str();
    let on_existing_thread = adapter
      .thread_url_patterns
      .iter()
      .any(|p| !p.is_empty() && cur_str.contains(p));
    if !on_existing_thread {
      return;
    }

    if !adapter.new_chat_selectors.is_empty() {
      let click_js = build_new_chat_click_js(&adapter);
      if Self::eval_json_callback(wv, &click_js)
        .await
        .and_then(|v| v.get("clicked").and_then(|b| b.as_bool()))
        .unwrap_or(false)
      {
        Self::wait_webview_settled(wv, 14).await;
        return;
      }
    }

    if let Some(new_url) = adapter
      .new_chat_url
      .as_deref()
      .and_then(|s| Url::parse(s).ok())
    {
      if matches!(
        classify_top_level_url(&spec, &new_url, false),
        NavigationDecision::AllowHttps
      ) && Self::normalize_url_for_thread(&new_url)
        != Self::normalize_url_for_thread(&cur_url)
      {
        if wv.navigate(new_url).is_ok() {
          Self::wait_webview_settled(wv, 20).await;
        }
      }
    }
  }

  pub(super) async fn save_group_thread_url_binding(
    &self,
    app: &AppHandle,
    group_id: &str,
    member_key: &AccountKey,
    thread_url: String,
  ) {
    let Ok(parsed_url) = Url::parse(&thread_url) else {
      return;
    };
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let valid_url = resolve_provider(&member_key.provider_id).is_some_and(|spec| {
        matches!(
          classify_top_level_url(&spec, &parsed_url, false),
          NavigationDecision::AllowHttps
        )
      });
      if !valid_url {
        return;
      }
      let Some(g) = locked
        .store
        .group_chats
        .iter_mut()
        .find(|g| g.id == group_id)
      else {
        return;
      };
      if let Some(existing) = g
        .thread_bindings
        .iter_mut()
        .find(|tb| &tb.member == member_key)
      {
        if existing.thread_url == thread_url {
          return;
        }
        existing.thread_url = thread_url;
        existing.updated_at_ms = now_ms();
      } else {
        g.thread_bindings.push(GroupThreadBinding {
          member: member_key.clone(),
          thread_url,
          updated_at_ms: now_ms(),
        });
      }
      locked.persist_or_notify(MessageWrites::Unchanged);
      Some(Self::snapshot_from_locked(&locked))
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
  }

  #[cfg(desktop)]
  pub(super) async fn persist_group_thread_binding(
    &self,
    app: &AppHandle,
    group_id: &str,
    member_key: &AccountKey,
    _pre_send_norm: Option<&str>,
    wv: &tauri::Webview,
    adapter: &SiteAdapterConfig,
  ) {
    if adapter.thread_url_patterns.is_empty() {
      return;
    }
    let Ok(cur_url) = wv.url() else {
      return;
    };
    let cur_str = cur_url.as_str().to_string();
    let matches_pat = adapter
      .thread_url_patterns
      .iter()
      .any(|p| !p.is_empty() && cur_str.contains(p));
    if !matches_pat {
      return;
    }

    self
      .save_group_thread_url_binding(app, group_id, member_key, cur_str)
      .await;
  }

  pub(super) async fn resolve_member_transport_locked(
    locked: &InnerState,
    key: &AccountKey,
  ) -> Result<ResolvedMemberTransport, String> {
    if key.provider_id.is_external() {
      let ext = locked
        .store
        .external_agents
        .iter()
        .find(|e| e.account_key() == *key)
        .cloned()
        .ok_or_else(|| "API/CLI 成员不存在或已被移除".to_string())?;
      return Ok(match ext.kind {
        ExternalAgentKind::OpenaiApi => ResolvedMemberTransport::OpenAiApi { agent: ext },
        ExternalAgentKind::LocalCli => ResolvedMemberTransport::LocalCli { agent: ext },
      });
    }
    Ok(ResolvedMemberTransport::WebView { key: key.clone() })
  }

  pub(super) fn format_safe_speaker_label(raw_speaker: &str, member: Option<&AccountKey>) -> String {
    let trimmed = raw_speaker.trim();
    if let Some((local, _)) = trimmed.split_once('@') {
      let clean_local = local.trim();
      if !clean_local.is_empty() {
        return clean_local.to_string();
      }
    } else if !trimmed.is_empty() {
      return trimmed.to_string();
    }
    member
      .and_then(|mk| resolve_provider(&mk.provider_id).map(|s| s.info.short_name))
      .unwrap_or_else(|| "成员".to_string())
  }

  #[cfg(test)]
  pub(super) fn sanitize_history_assistant_text(raw: &str) -> Option<String> {
    Self::sanitize_history_assistant_text_with_limit(raw, 240)
  }

  pub(super) fn sanitize_history_assistant_text_with_limit(raw: &str, max_chars: usize) -> Option<String> {
    let mut s = raw.trim();
    if s.is_empty() {
      return None;
    }
    for prefix in [
      "我不和其他账号的助手一起协作分工，但",
      "我不和其他账号的助手一起协作分工,",
      "我不和其他账号的助手一起协作分工。",
      "群聊里替某个账号发言我做不了，不过",
      "群聊里替某个账号发言我做不了，",
      "群聊里替某个账号发言我做不了。",
    ] {
      if let Some(rest) = s.strip_prefix(prefix) {
        s = rest.trim();
      }
    }
    if s.is_empty() {
      return None;
    }
    if s.contains("不能当别的应用里的群聊指挥官") || s.contains("群聊指挥官或背后的模型") {
      return None;
    }
    if s.contains("2项预定任务") && s.contains("查看所有预定任务") {
      return None;
    }
    let lines: Vec<&str> = s.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.is_empty() {
      return None;
    }
    if lines.len() <= 3 && s.chars().count() <= 80 {
      let all_transient = lines.iter().all(|l| {
        matches!(
          *l,
          "Muse"
            | "Hark"
            | "空闲中"
            | "已连接"
            | "连接中"
            | "正在连接"
            | "仍在发送中"
            | "发送中"
            | "努力工作中"
            | "工作中"
            | "努力思考中"
            | "正在思考"
            | "思考中"
            | "正在搜索"
            | "正在搜索网页"
            | "正在联网搜索"
            | "搜索中"
            | "检索中"
            | "正在检索"
            | "加载中"
            | "待命中"
            | "Researching channels"
        ) || l.starts_with("Searching for ")
          || l.starts_with("Researching ")
      });
      if all_transient {
        return None;
      }
    }
    Some(s.chars().take(max_chars).collect())
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) fn sanitize_shared_context_for_prompt(raw: &str) -> String {
    let mut out_lines: Vec<String> = Vec::new();
    let mut idx = 0usize;
    for line in raw.trim().lines() {
      let t = line.trim();
      if let Some(inner) = t
        .strip_prefix("[本轮结论汇总")
        .and_then(|s| s.strip_suffix(']'))
      {
        idx = 0;
        let topic = inner.trim_start_matches([' ', '·']).trim();
        out_lines.push(if topic.is_empty() {
          "已有结论".to_string()
        } else {
          format!("已有结论（议题：{topic}）")
        });
        continue;
      }
      if let Some(rest) = t.strip_prefix("- ") {
        if let Some(pos) = rest.find(": ") {
          if rest[..pos].contains('@') {
            idx += 1;
            out_lines.push(format!("- 观点{idx}: {}", &rest[pos + 2..]));
            continue;
          }
        }
      }
      out_lines.push(line.to_string());
    }
    out_lines.join("\n").chars().take(3000).collect()
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn clean_extracted_reply_text(raw: &str) -> String {
    const SPEAKERS: [&str; 6] = ["Gemini", "ChatGPT", "Claude", "DeepSeek", "Grok", "Kimi"];
    const VERBS: [&str; 3] = ["说", "said", "says"];

    let mut s = raw.trim();
    loop {
      let mut stripped = None;
      'outer: for sp in SPEAKERS {
        if let Some(after_sp) = Self::starts_with_ignore_case(s, sp).map(|len| &s[len..]) {
          let after_sp_ws = after_sp.trim_start_matches([' ', '\t']);
          for verb in VERBS {
            if let Some(v_len) = Self::starts_with_ignore_case(after_sp_ws, verb) {
              let tail = &after_sp_ws[v_len..];
              let tail_ws = tail.trim_start_matches([' ', '\t']);
              if tail_ws.is_empty() {
                return String::new();
              }
              if let Some(after_colon) = tail_ws
                .strip_prefix(':')
                .or_else(|| tail_ws.strip_prefix('：'))
              {
                stripped = Some(after_colon.trim_start());
                break 'outer;
              }
              if tail_ws.starts_with('\n') || tail_ws.starts_with('\r') {
                stripped = Some(tail_ws.trim_start());
                break 'outer;
              }
            }
          }
        }
      }
      match stripped {
        Some(next) => s = next,
        None => break,
      }
    }
    s.trim().to_string()
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn adapt_question_for_hark(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for (pat, rep) in [
      ("群里的各位", "你"),
      ("群里各位", "你"),
      ("群里大家", "你"),
      ("各位好", "你好"),
      ("大家好", "你好"),
      ("请各位", "请你"),
      ("请大家", "请你"),
      ("各位成员", "你"),
      ("各位助手", "你"),
      ("你们分别", "请你"),
      ("你们各自", "请你"),
      ("你们几个", "你"),
      ("你们", "你"),
    ] {
      s = s.replace(pat, rep);
    }

    for action in [
      "觉得", "怎么", "看看", "看下", "看", "帮忙", "帮我", "帮", "来", "说说", "说下", "说",
      "回答", "回复", "回", "能否", "能", "可以", "一起", "各自", "都", "有", "给",
    ] {
      s = s.replace(&format!("各位{action}"), &format!("你{action}"));
      s = s.replace(&format!("大家{action}"), &format!("你{action}"));
    }

    for prefix in [
      "各位，",
      "各位,",
      "各位：",
      "各位:",
      "各位、",
      "各位 ",
      "大家，",
      "大家,",
      "大家：",
      "大家:",
      "大家、",
      "大家 ",
    ] {
      if let Some(rest) = s.strip_prefix(prefix) {
        let rest_trim = rest.trim();
        if !rest_trim.is_empty() {
          s = rest_trim.to_string();
          break;
        }
      }
    }

    let cleaned = s.trim().to_string();
    if cleaned.is_empty() {
      raw.trim().to_string()
    } else {
      cleaned
    }
  }

  pub(super) fn sanitize_shared_context_for_hark(raw: &str) -> String {
    let base = Self::sanitize_shared_context_for_prompt(raw);
    let mut out_lines: Vec<String> = Vec::new();
    for line in base.lines() {
      let t = line.trim();
      if t == "已有结论" {
        out_lines.push("背景要点：".to_string());
        continue;
      }
      if let Some(inner) = t
        .strip_prefix("已有结论（议题：")
        .and_then(|s| s.strip_suffix('）'))
      {
        out_lines.push(format!("背景要点（{inner}）："));
        continue;
      }
      if let Some(rest) = t.strip_prefix("- 观点") {
        if let Some(pos) = rest.find(": ") {
          if rest[..pos].chars().all(|c| c.is_ascii_digit()) {
            out_lines.push(format!("- {}", &rest[pos + 2..]));
            continue;
          }
        }
      }
      out_lines.push(line.to_string());
    }
    out_lines.join("\n").chars().take(3000).collect()
  }

  pub(super) async fn record_group_context_delivery(
    &self,
    group_id: &str,
    member_key: &AccountKey,
    msg_id: &str,
    view_instance_id: u64,
    fingerprint: u64,
    context_ids: Vec<String>,
  ) {
    let mut locked = self.inner.lock().await;
    let Some(group) = locked.store.group_chats.iter().find(|g| g.id == group_id) else {
      return;
    };
    if !group.messages.iter().any(|message| message.id == msg_id) {
      return;
    }
    let retained_ids: HashSet<String> = group.messages.iter().map(|message| message.id.clone()).collect();
    let key = (group_id.to_string(), member_key.clone());
    let previous_sync = locked.group_context_synced.insert(key.clone(), (view_instance_id, fingerprint));
    let delivered = locked.group_member_context_ids.entry(key).or_default();
    if previous_sync.is_none_or(|(previous_view_id, _)| previous_view_id != view_instance_id) {
      delivered.clear();
    }
    delivered.extend(context_ids);
    delivered.retain(|id| retained_ids.contains(id));
  }

  pub(super) async fn build_turn_prompt_for_member(
    &self,
    group_id: &str,
    member_key: &AccountKey,
    view_instance_id: u64,
    msg_id: &str,
    user_msg_id: &str,
    raw_user_content: &str,
    stage_instruction: Option<&str>,
    hop_depth: u8,
  ) -> Option<(String, String, String, u64, Vec<String>)> {
    let locked = self.inner.lock().await;
    let group = locked.store.group_chats.iter().find(|g| g.id == group_id)?;

    let fingerprint = Self::compute_group_knowledge_fingerprint(group, member_key);
    let synced_key = (group_id.to_string(), member_key.clone());
    let context_sync = locked.group_context_synced.get(&synced_key)
      .filter(|(synced_view_id, _)| *synced_view_id == view_instance_id);
    let needs_full_sync = member_key.provider_id.is_external()
      || context_sync.is_none_or(|(_, synced_fingerprint)| *synced_fingerprint != fingerprint);

    let member_pairs: Vec<(AccountKey, String)> = group
      .members
      .iter()
      .filter_map(|m| Self::resolve_member_alias_locked(&locked, m).map(|a| (m.clone(), a)))
      .collect();

    let is_hark = member_key.provider_id.is_hark();
    let stripped_question = Self::strip_routing_mentions(raw_user_content, &member_pairs);
    let clean_question = {
      #[cfg_attr(not(desktop), allow(unused_mut))]
      let mut q = if is_hark {
        Self::adapt_question_for_hark(&stripped_question)
      } else {
        stripped_question
      };
      #[cfg(desktop)]
      if let Some(note) = group
        .messages
        .iter()
        .find(|m| m.id == user_msg_id)
        .and_then(|m| {
          Self::format_cached_attachment_paths(
            &locked.app_data_dir,
            &m.media,
            locked.store.settings.computer_use.enabled,
          )
        })
      {
        q = if q.trim().is_empty() {
          note
        } else {
          format!("{q}\n\n{note}")
        };
      }
      q
    };

    let member_role_rec = group.member_roles.iter().find(|r| &r.member == member_key);
    let my_role = member_role_rec
      .map(|r| r.role.trim())
      .filter(|r| !r.is_empty());
    let cue_agent_role_prompt = if member_key.provider_id.is_cue() {
      cue_role_uid_from_key(member_key)
        .or_else(|| member_role_rec.and_then(|r| r.cue_agent_uid.as_deref()))
        .and_then(|aid| {
          Self::find_group_member_account_locked(&locked, member_key)
            .and_then(|a| a.cue_agents.iter().find(|p| p.agent_uid == aid))
        })
        .and_then(|p| p.role_prompt.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
    } else {
      None
    };

    let enabled_skills: Vec<&GroupSharedSkill> =
      group.shared_skills.iter().filter(|s| s.enabled).collect();
    let has_shared_ctx = !group.shared_context.trim().is_empty();
    let stage_clean = stage_instruction.map(str::trim).filter(|s| !s.is_empty());

    let format_skill_lines = |max_chars: usize| -> Vec<String> {
      let mut skill_lines = Vec::new();
      let mut total_chars = 0usize;
      for sk in &enabled_skills {
        let line = format!("- 《{}》：{}", sk.name.trim(), sk.content.trim());
        let count = line.chars().count();
        if total_chars + count > max_chars && !skill_lines.is_empty() {
          break;
        }
        total_chars += count;
        skill_lines.push(line);
      }
      skill_lines
    };

    let is_webview_parallel = !member_key.provider_id.is_external()
      && group.workflow_mode == GroupWorkflowMode::Parallel
      && stage_clean.is_none();
    let note_section = if locked.store.settings.ai_note_access_enabled {
      Some(note_agent::build_note_index_prompt(&locked.store.notes))
    } else {
      None
    };
    let desktop_section = if !member_key.provider_id.is_external() {
      Self::build_context_desktop_prompt(&locked)
    } else {
      None
    };

    let mut cutoff = group
      .messages
      .iter()
      .position(|m| m.id == msg_id)
      .unwrap_or(group.messages.len());
    if group.workflow_mode == GroupWorkflowMode::Review && stage_clean.is_some() {
      if let Some(user_pos) = group.messages.iter().position(|m| m.id == user_msg_id) {
        cutoff = cutoff.min(user_pos);
      }
    }

    let user_msg_opt = group.messages.iter().find(|m| m.id == user_msg_id);
    let quoted_msg_opt = user_msg_opt
      .and_then(|um| um.reply_to_id.as_deref())
      .and_then(|rid| group.messages[..cutoff].iter().find(|m| m.id == rid));
    let quoted_block = quoted_msg_opt.and_then(|qm| {
      let text = if qm.role == "user" {
        let stripped = Self::strip_routing_mentions(&qm.content, &member_pairs);
        let trimmed = stripped.trim();
        if trimmed.is_empty() {
          None
        } else {
          Some(trimmed.chars().take(2000).collect::<String>())
        }
      } else {
        Self::sanitize_history_assistant_text_with_limit(&qm.content, 2000)
      }?;
      let speaker = if qm.role == "user" {
        "用户".to_string()
      } else {
        let raw_speaker = qm
          .sender
          .as_ref()
          .and_then(|sk| Self::resolve_member_alias_locked(&locked, sk))
          .unwrap_or_else(|| qm.sender_name.clone());
        Self::format_safe_speaker_label(&raw_speaker, qm.sender.as_ref())
      };
      Some(if is_hark {
        format!("引用内容（{speaker}）：\n{text}")
      } else {
        format!("[引用消息（{speaker}）]\n{text}")
      })
    });

    let mut mentioned_blocks: Vec<String> = Vec::new();
    let mut mentioned_msg_ids: HashSet<String> = HashSet::new();
    if quoted_block.is_none() && group.cross_member_context && stage_clean.is_none() {
      let q_lower = clean_question.to_lowercase();
      let mut candidates: Vec<(&AccountKey, String)> = member_pairs
        .iter()
        .filter(|(mk, alias)| {
          base_account_key(mk) != base_account_key(member_key) && alias.trim().chars().count() >= 2
        })
        .map(|(mk, alias)| (mk, Self::format_safe_speaker_label(alias, Some(mk))))
        .collect();
      candidates.sort_by(|a, b| b.1.chars().count().cmp(&a.1.chars().count()));
      let mut seen_speakers: HashSet<AccountKey> = HashSet::new();
      for (mk, safe_alias) in candidates {
        if mentioned_blocks.len() >= 2 {
          break;
        }
        let base_mk = base_account_key(mk);
        if seen_speakers.contains(&base_mk) {
          continue;
        }
        let raw_alias_lower = member_pairs
          .iter()
          .find(|(k, _)| k == mk)
          .map(|(_, a)| a.trim().to_lowercase())
          .unwrap_or_default();
        let hit = q_lower.contains(&safe_alias.to_lowercase())
          || (!raw_alias_lower.is_empty() && raw_alias_lower.chars().count() >= 2 && q_lower.contains(&raw_alias_lower));
        if !hit {
          continue;
        }
        if let Some(latest) = group.messages[..cutoff]
          .iter()
          .rev()
          .find(|m| {
            m.role == "assistant"
              && m.id != msg_id
              && m.status == GroupReplyStatus::Done
              && m.sender.as_ref().is_some_and(|s| s == mk)
              && !m.content.trim().is_empty()
          })
        {
          if let Some(full_text) = Self::sanitize_history_assistant_text_with_limit(&latest.content, 2000) {
            seen_speakers.insert(base_mk);
            mentioned_msg_ids.insert(latest.id.clone());
            mentioned_blocks.push(if is_hark {
              format!("{safe_alias} 刚才的回复：\n{full_text}")
            } else {
              format!("[提及成员「{safe_alias}」的最近回复]\n{full_text}")
            });
          }
        }
      }
    }

    let delivered = context_sync.and_then(|_| locked.group_member_context_ids.get(&synced_key));
    let was_delivered = |message: &GroupChatMessage| {
      !member_key.provider_id.is_external() && delivered.is_some_and(|ids| ids.contains(&message.id))
    };
    let mut context_ids = mentioned_msg_ids.iter().cloned().collect::<Vec<_>>();
    if quoted_block.is_some() {
      context_ids.extend(quoted_msg_opt.map(|message| message.id.clone()));
    }

    if is_webview_parallel {
      let mut sys_sections: Vec<String> = Vec::new();
      if needs_full_sync {
        if group.cross_member_context && group.members.len() > 1 {
          let mut seen_peers: HashSet<AccountKey> = HashSet::new();
          let mut peer_labels: Vec<String> = Vec::new();
          let target_base = base_account_key(member_key);
          for (mk, raw_alias) in &member_pairs {
            let bm = base_account_key(mk);
            if bm == target_base || !seen_peers.insert(bm) {
              continue;
            }
            peer_labels.push(Self::format_safe_speaker_label(raw_alias, Some(mk)));
            if peer_labels.len() >= 6 {
              break;
            }
          }
          if !peer_labels.is_empty() {
            let topic = group.name.trim();
            let peers_joined = peer_labels.join("、");
            if is_hark {
              sys_sections.push(format!(
                "当前为话题「{topic}」的多方讨论（其余参与方：{peers_joined}），请直接给出你的独立观点。"
              ));
            } else {
              sys_sections.push(format!(
                "[多方讨论背景] 讨论主题：{topic}；同组其他参与方：{peers_joined}（后续如有其他参与方回复会一并附带供参考）。"
              ));
            }
          }
        }
        if let Some(role) = my_role {
          sys_sections.push(format!("请侧重从「{role}」视角回答。"));
        }
        if let Some(ref cue_rp) = cue_agent_role_prompt {
          sys_sections.push(format!("[角色设定]\n{cue_rp}"));
        }
        if has_shared_ctx {
          let ctx_snip = if is_hark {
            Self::sanitize_shared_context_for_hark(&group.shared_context)
          } else {
            Self::sanitize_shared_context_for_prompt(&group.shared_context)
          };
          sys_sections.push(format!("参考背景：\n{ctx_snip}"));
        }
        if !enabled_skills.is_empty() {
          let skill_lines = format_skill_lines(4000);
          if !skill_lines.is_empty() {
            sys_sections.push(format!("回答要求：\n{}", skill_lines.join("\n")));
          }
        }
      }
      if let Some(ref ns) = note_section {
        sys_sections.push(ns.clone());
      }
      if let Some(ref ds) = desktop_section {
        sys_sections.push(ds.clone());
      }

      let mut user_sections: Vec<String> = Vec::new();
      if let Some(ref qb) = quoted_block {
        user_sections.push(qb.clone());
      } else if group.cross_member_context {
        for mb in &mentioned_blocks {
          user_sections.push(mb.clone());
        }
        let delta_lines = group.messages[..cutoff]
          .iter()
          .rev()
          .filter(|m| {
            m.id != user_msg_id
              && m.id != msg_id
              && !mentioned_msg_ids.contains(&m.id)
              && !was_delivered(m)
              && m.role == "assistant"
              && m.status == GroupReplyStatus::Done
              && !m.content.trim().is_empty()
              && m.sender.as_ref().is_some_and(|s| s != member_key)
          })
          .filter_map(|m| {
            let snip = Self::sanitize_history_assistant_text_with_limit(&m.content, 400)?;
            let raw_speaker = m
              .sender
              .as_ref()
              .and_then(|sk| Self::resolve_member_alias_locked(&locked, sk))
              .unwrap_or_else(|| m.sender_name.clone());
            let label = Self::format_safe_speaker_label(&raw_speaker, m.sender.as_ref());
            Some((&m.id, format!("- {label}: {snip}")))
          })
          .take(6)
          .collect::<Vec<_>>()
          .into_iter()
          .rev()
          .map(|(id, line)| {
            context_ids.push(id.clone());
            line
          })
          .collect::<Vec<_>>();
        if !delta_lines.is_empty() {
          let header = if is_hark {
            "群内其他成员最近回复："
          } else {
            "[其他成员增量回复]"
          };
          user_sections.push(format!("{header}\n{}", delta_lines.join("\n")));
        }
      }

      if sys_sections.is_empty() && user_sections.is_empty() {
        return Some((
          String::new(),
          clean_question.clone(),
          clean_question,
          fingerprint,
          context_ids,
        ));
      }

      user_sections.push(format!("问题：\n{clean_question}"));
      let system_section = sys_sections.join("\n\n");
      let user_section = user_sections.join("\n\n");
      let full_prompt = if system_section.is_empty() {
        user_section.clone()
      } else {
        format!("{system_section}\n\n{user_section}")
      };
      return Some((system_section, user_section, full_prompt, fingerprint, context_ids));
    }

    let include_general_history = quoted_block.is_none() && (group.cross_member_context || stage_clean.is_some());
    let history_lines = if include_general_history {
      group.messages[..cutoff]
        .iter()
        .rev()
        .filter(|m| {
          m.id != user_msg_id
            && m.id != msg_id
            && !mentioned_msg_ids.contains(&m.id)
            && (stage_clean.is_some() || !was_delivered(m))
            && m.status == GroupReplyStatus::Done
            && !m.content.trim().is_empty()
        })
        .filter_map(|m| {
          if m.role == "user" {
            let q = Self::strip_routing_mentions(&m.content, &member_pairs);
            let snip: String = q.trim().chars().take(200).collect();
            if snip.is_empty() {
              None
            } else {
              Some((&m.id, format!("- 提问: {snip}")))
            }
          } else {
            let snip = Self::sanitize_history_assistant_text_with_limit(&m.content, 400)?;
            let raw_speaker = m
              .sender
              .as_ref()
              .and_then(|sk| Self::resolve_member_alias_locked(&locked, sk))
              .unwrap_or_else(|| m.sender_name.clone());
            let label = Self::format_safe_speaker_label(&raw_speaker, m.sender.as_ref());
            Some((&m.id, format!("- {label}: {snip}")))
          }
        })
        .take(6)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
    } else {
      Vec::new()
    };

    let is_a2a_active = group.workflow_mode == GroupWorkflowMode::A2aRelay
      && hop_depth < group.max_relay_hops.clamp(1, 3);
    let is_commander_stage =
      group.workflow_mode == GroupWorkflowMode::Commander && stage_clean.is_some();

    let mut sys_sections: Vec<String> = Vec::new();
    if needs_full_sync {
      if let Some(role) = my_role {
        if is_commander_stage && is_hark {
          sys_sections.push(format!("请侧重从「{role}」视角处理。"));
        } else {
          sys_sections.push(format!(
            "[回答视角偏好]\n请重点从「{role}」视角进行分析与解答。"
          ));
        }
      }
      if let Some(ref cue_rp) = cue_agent_role_prompt {
        sys_sections.push(format!("[角色设定]\n{cue_rp}"));
      }
      if has_shared_ctx {
        let ctx_snip = if is_hark {
          Self::sanitize_shared_context_for_hark(&group.shared_context)
        } else {
          Self::sanitize_shared_context_for_prompt(&group.shared_context)
        };
        if is_commander_stage && is_hark {
          sys_sections.push(format!("参考背景：\n{ctx_snip}"));
        } else {
          sys_sections.push(format!("[背景资料]\n{ctx_snip}"));
        }
      }
      if !enabled_skills.is_empty() {
        let skill_lines = format_skill_lines(4000);
        if !skill_lines.is_empty() {
          if is_commander_stage && is_hark {
            sys_sections.push(format!("输出要求：\n{}", skill_lines.join("\n")));
          } else {
            sys_sections.push(format!("[输出规范]\n{}", skill_lines.join("\n")));
          }
        }
      }
    } else if has_shared_ctx || !enabled_skills.is_empty() || my_role.is_some() {
      sys_sections.push("（请继续遵循本会话已提供的背景资料与输出规范）".to_string());
    }

    if !is_commander_stage {
      if let Some(stage_inst) = stage_clean {
        sys_sections.push(format!("[阶段要求]\n{stage_inst}"));
      }
    }
    let include_note_section = !is_commander_stage || !(is_hark || hop_depth == 0);
    if include_note_section {
      if let Some(ns) = note_section {
        sys_sections.push(ns);
      }
      if let Some(ds) = desktop_section {
        sys_sections.push(ds);
      }
    }

    let mut user_sections: Vec<String> = Vec::new();
    if let Some(ref qb) = quoted_block {
      user_sections.push(qb.clone());
    } else {
      for mb in &mentioned_blocks {
        user_sections.push(mb.clone());
      }
      if !history_lines.is_empty() && (!is_commander_stage || hop_depth == 0) {
        let history = history_lines
          .into_iter()
          .map(|(id, line)| {
            context_ids.push(id.clone());
            line
          })
          .collect::<Vec<_>>()
          .join("\n");
        if is_commander_stage && is_hark {
          user_sections.push(format!("此前讨论背景：\n{history}"));
        } else if is_hark {
          user_sections.push(format!("此前讨论参考：\n{history}"));
        } else {
          user_sections.push(format!("[上文纪要]\n{history}"));
        }
      }
    }

    if is_a2a_active {
      let other_names = group
        .members
        .iter()
        .filter(|m| *m != member_key)
        .filter_map(|m| {
          Self::resolve_member_alias_locked(&locked, m)
            .map(|a| format!("@{}", Self::format_disambiguated_member_mention_token(m, &a, &member_pairs)))
        })
        .collect::<Vec<_>>()
        .join("、");
      if !other_names.is_empty() {
        let instruction = format!(
          "如需接力给其他成员继续处理，请在回答末尾原样附上完整 @标记（可选：{other_names}，同名成员需保留括号后缀）；无需接力则不要写 @。"
        );
        user_sections.push(if is_hark { instruction } else { format!("[接力标记说明]\n{instruction}") });
      }
    }

    if is_commander_stage {
      if let Some(stage_inst) = stage_clean {
        user_sections.push(stage_inst.to_string());
      }
    } else {
      if sys_sections.is_empty() && user_sections.is_empty() {
        return Some((
          String::new(),
          clean_question.clone(),
          clean_question,
          fingerprint,
          context_ids,
        ));
      }

      user_sections.push(format!(
        "[当前问题]\n{}\n（请直接回答「当前问题」，不要复述上方方括号标题）",
        clean_question
      ));
    }

    let system_section = sys_sections.join("\n\n");
    let user_section = user_sections.join("\n\n");
    let full_prompt = if system_section.is_empty() {
      user_section.clone()
    } else {
      format!("{system_section}\n\n{user_section}")
    };
    Some((system_section, user_section, full_prompt, fingerprint, context_ids))
  }
}
