use super::*;

impl SessionManager {
  pub async fn upsert_note(
    &self,
    app: &AppHandle,
    raw_id: Option<&str>,
    raw_title: &str,
    raw_content: &str,
    raw_tags: Vec<String>,
    pinned: bool,
    raw_source_label: Option<&str>,
  ) -> Result<ManagerSnapshot, String> {
    let trimmed_title: String = raw_title.trim().chars().take(120).collect();
    let content: String = raw_content.trim_end().chars().take(50_000).collect();
    if trimmed_title.is_empty() && content.trim().is_empty() {
      return Err("笔记标题和正文不能同时为空".to_string());
    }
    let title = if trimmed_title.is_empty() {
      content
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.trim_start_matches(['#', '-', '*', ' ']).chars().take(36).collect::<String>())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "未命名笔记".to_string())
    } else {
      trimmed_title
    };

    let mut tags: Vec<String> = Vec::new();
    for raw_tag in raw_tags {
      let clean: String = raw_tag.trim().chars().take(24).collect();
      if !clean.is_empty() && !tags.iter().any(|t| t.eq_ignore_ascii_case(&clean)) {
        tags.push(clean);
        if tags.len() >= 10 {
          break;
        }
      }
    }
    let source_label = raw_source_label
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(|s| s.chars().take(80).collect::<String>());
    let clean_id = raw_id.map(str::trim).filter(|s| !s.is_empty());
    let now = now_ms();

    let snap = {
      let mut locked = self.inner.lock().await;
      if let Some(id_val) = clean_id {
        if let Some(existing) = locked.store.notes.iter_mut().find(|n| n.id == id_val) {
          existing.title = title.clone();
          existing.content = content;
          existing.tags = tags;
          existing.pinned = pinned;
          if source_label.is_some() {
            existing.source_label = source_label;
          }
          existing.updated_at_ms = now;
        } else {
          locked.store.notes.push(NoteRecord {
            id: id_val.to_string(),
            title: title.clone(),
            content,
            tags,
            pinned,
            source_label,
            created_at_ms: now,
            updated_at_ms: now,
          });
        }
      } else {
        locked.store.notes.push(NoteRecord {
          id: Uuid::new_v4().hyphenated().to_string(),
          title: title.clone(),
          content,
          tags,
          pinned,
          source_label,
          created_at_ms: now,
          updated_at_ms: now,
        });
      }
      locked.store.notes.sort_by(|a, b| {
        b.pinned
          .cmp(&a.pinned)
          .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
      });
      if locked.store.notes.len() > 500 {
        locked.store.notes.truncate(500);
      }
      locked.persist_metadata()?;
      self.mark_store_dirty();
      let saved_note = locked
        .store
        .notes
        .iter()
        .find(|n| n.title == title && n.updated_at_ms == now)
        .cloned();
      if let Some(note) = saved_note {
        let note_id = note.id.clone();
        Self::spawn_self_hosted_event_push(
          app,
          &locked.store.settings.webdav,
          &self.self_hosted_rt,
          "note_upsert",
          note_id,
          crate::self_hosted_sync::SyncEventPayload::NoteUpsert { note },
        );
      }
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn delete_note(
    &self,
    app: &AppHandle,
    note_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let clean_id = note_id.trim();
    let snap = {
      let mut locked = self.inner.lock().await;
      let before = locked.store.notes.len();
      locked.store.notes.retain(|n| n.id != clean_id);
      if locked.store.notes.len() != before {
        locked.persist_metadata()?;
        self.mark_store_dirty();
        Self::spawn_self_hosted_event_push(
          app,
          &locked.store.settings.webdav,
          &self.self_hosted_rt,
          "note_delete",
          clean_id.to_string(),
          crate::self_hosted_sync::SyncEventPayload::NoteDelete {
            note_id: clean_id.to_string(),
            deleted_at_ms: now_ms(),
          },
        );
      }
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn export_note_markdown(
    &self,
    app: &AppHandle,
    note_id: &str,
  ) -> Result<ExportChatMarkdownResponse, String> {
    let note = {
      let locked = self.inner.lock().await;
      locked
        .store
        .notes
        .iter()
        .find(|n| n.id == note_id.trim())
        .cloned()
        .ok_or_else(|| "未找到对应的笔记".to_string())?
    };
    let mut md = format!("# {}\n\n", note.title);
    if !note.tags.is_empty() {
      md.push_str(&format!("Tags: {}\n\n", note.tags.join(", ")));
    }
    if let Some(ref src) = note.source_label {
      md.push_str(&format!("Source: {src}\n\n"));
    }
    md.push_str(&note.content);
    let raw_name = if note.title.trim().is_empty() {
      "note.md".to_string()
    } else {
      format!("{}.md", note.title.trim())
    };
    self.export_chat_markdown(app, &raw_name, &md).await
  }

  pub(super) fn sort_notes_vec(notes: &mut Vec<NoteRecord>) {
    notes.sort_by(|a, b| {
      b.pinned
        .cmp(&a.pinned)
        .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
    });
    if notes.len() > 500 {
      notes.truncate(500);
    }
  }

  pub async fn set_ai_note_access(
    &self,
    app: &AppHandle,
    enabled: bool,
  ) -> Result<ManagerSnapshot, String> {
    let snap = {
      let mut locked = self.inner.lock().await;
      if locked.store.settings.ai_note_access_enabled != enabled {
        locked.store.settings.ai_note_access_enabled = enabled;
        locked.persist_metadata()?;
        self.mark_store_dirty();
      }
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub(super) fn find_message_mut_locked<'a>(
    store: &'a mut AccountsStoreFile,
    scope: &str,
    target_id: &str,
    msg_id: &str,
  ) -> Option<&'a mut GroupChatMessage> {
    match scope.trim() {
      "group" => store
        .group_chats
        .iter_mut()
        .find(|g| g.id == target_id.trim())
        .and_then(|g| g.messages.iter_mut().find(|m| m.id == msg_id)),
      "direct" => {
        let (raw_pid, raw_uuid) = target_id.trim().split_once(':')?;
        let pid = ProviderId::parse(raw_pid)?;
        let uuid = normalize_uuid(raw_uuid)?;
        let chat = store.cue_direct_chats.iter_mut().find(|c| {
          c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &pid && c.account_uuid == uuid
        })?;
        if let Some(pos) = chat.messages.iter().position(|m| m.id == msg_id) {
          return Some(&mut chat.messages[pos]);
        }
        for topic in &mut chat.archived_topics {
          if let Some(pos) = topic.messages.iter().position(|m| m.id == msg_id) {
            return Some(&mut topic.messages[pos]);
          }
        }
        None
      }
      _ => None,
    }
  }

  pub(crate) fn apply_parsed_note_actions_locked(
    store: &mut AccountsStoreFile,
    parsed: Vec<note_agent::ParsedNoteAction>,
    source_label: &str,
    allow_read_followup: bool,
  ) -> (Vec<AiNoteActionRecord>, Vec<(String, String, String)>, bool) {
    let now = now_ms();
    let clean_source = source_label
      .trim()
      .chars()
      .take(80)
      .collect::<String>();
    let source_opt = if clean_source.is_empty() {
      None
    } else {
      Some(clean_source)
    };

    let mut records = Vec::new();
    let mut read_payloads = Vec::new();
    let mut store_mutated = false;

    for act in parsed {
      let action_id = Uuid::new_v4().hyphenated().to_string();
      match act.kind {
        AiNoteActionKind::Create => {
          let raw_content = act
            .content
            .unwrap_or_default()
            .trim_end()
            .chars()
            .take(50_000)
            .collect::<String>();
          let raw_title = act
            .title
            .unwrap_or_default()
            .trim()
            .chars()
            .take(120)
            .collect::<String>();
          if raw_title.is_empty() && raw_content.trim().is_empty() {
            records.push(AiNoteActionRecord {
              id: action_id,
              kind: AiNoteActionKind::Create,
              status: AiNoteActionStatus::Error,
              note_id: None,
              title: "新建笔记".to_string(),
              content: String::new(),
              tags: Vec::new(),
              pinned: act.pinned,
              previous_note: None,
              summary: None,
              error: Some("笔记标题与正文同时为空".to_string()),
            });
            continue;
          }
          let title = if raw_title.is_empty() {
            raw_content
              .lines()
              .map(str::trim)
              .find(|l| !l.is_empty())
              .map(|l| l.trim_start_matches(['#', '-', '*', ' ']).chars().take(36).collect::<String>())
              .filter(|s| !s.is_empty())
              .unwrap_or_else(|| "AI 新建笔记".to_string())
          } else {
            raw_title
          };
          let tags = act.tags.unwrap_or_default();
          let pinned = act.pinned.unwrap_or(false);
          let new_id = Uuid::new_v4().hyphenated().to_string();
          store.notes.push(NoteRecord {
            id: new_id.clone(),
            title: title.clone(),
            content: raw_content.clone(),
            tags: tags.clone(),
            pinned,
            source_label: source_opt.clone(),
            created_at_ms: now,
            updated_at_ms: now,
          });
          Self::sort_notes_vec(&mut store.notes);
          store_mutated = true;
          records.push(AiNoteActionRecord {
            id: action_id,
            kind: AiNoteActionKind::Create,
            status: AiNoteActionStatus::Executed,
            note_id: Some(new_id),
            title,
            content: raw_content,
            tags,
            pinned: Some(pinned),
            previous_note: None,
            summary: Some("已自动新建笔记".to_string()),
            error: None,
          });
        }
        AiNoteActionKind::Append => {
          let append_body = act
            .content
            .unwrap_or_default()
            .trim()
            .chars()
            .take(50_000)
            .collect::<String>();
          let target_id = note_agent::resolve_target_note(
            &store.notes,
            act.note_id.as_deref(),
            act.title.as_deref(),
          )
          .map(|n| n.id.clone());
          let Some(tid) = target_id else {
            records.push(AiNoteActionRecord {
              id: action_id,
              kind: AiNoteActionKind::Append,
              status: AiNoteActionStatus::Error,
              note_id: act.note_id,
              title: act.title.unwrap_or_else(|| "未知笔记".to_string()),
              content: append_body,
              tags: Vec::new(),
              pinned: None,
              previous_note: None,
              summary: None,
              error: Some("未找到可追加的目标笔记".to_string()),
            });
            continue;
          };
          if append_body.is_empty() {
            records.push(AiNoteActionRecord {
              id: action_id,
              kind: AiNoteActionKind::Append,
              status: AiNoteActionStatus::Error,
              note_id: Some(tid),
              title: act.title.unwrap_or_default(),
              content: String::new(),
              tags: Vec::new(),
              pinned: None,
              previous_note: None,
              summary: None,
              error: Some("追加内容不能为空".to_string()),
            });
            continue;
          }
          if let Some(existing) = store.notes.iter_mut().find(|n| n.id == tid) {
            let prev = existing.clone();
            if existing.content.trim().is_empty() {
              existing.content = append_body.clone();
            } else {
              let merged = format!("{}\n\n{}", existing.content.trim_end(), append_body);
              existing.content = merged.chars().take(50_000).collect();
            }
            existing.updated_at_ms = now;
            let note_title = existing.title.clone();
            Self::sort_notes_vec(&mut store.notes);
            store_mutated = true;
            records.push(AiNoteActionRecord {
              id: action_id,
              kind: AiNoteActionKind::Append,
              status: AiNoteActionStatus::Executed,
              note_id: Some(tid),
              title: note_title,
              content: append_body,
              tags: Vec::new(),
              pinned: None,
              previous_note: Some(prev),
              summary: Some("已自动追加内容".to_string()),
              error: None,
            });
          }
        }
        AiNoteActionKind::Replace => {
          let new_content = act
            .content
            .unwrap_or_default()
            .trim_end()
            .chars()
            .take(50_000)
            .collect::<String>();
          let target = note_agent::resolve_target_note(
            &store.notes,
            act.note_id.as_deref(),
            act.title.as_deref(),
          )
          .cloned();
          let Some(existing) = target else {
            records.push(AiNoteActionRecord {
              id: action_id,
              kind: AiNoteActionKind::Replace,
              status: AiNoteActionStatus::Error,
              note_id: act.note_id,
              title: act.title.unwrap_or_else(|| "未知笔记".to_string()),
              content: new_content,
              tags: act.tags.unwrap_or_default(),
              pinned: act.pinned,
              previous_note: None,
              summary: None,
              error: Some("未找到可改写的目标笔记".to_string()),
            });
            continue;
          };
          let new_title = act
            .title
            .map(|s| s.trim().chars().take(120).collect::<String>())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| existing.title.clone());
          let preview: String = new_content
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(70)
            .collect();
          records.push(AiNoteActionRecord {
            id: action_id,
            kind: AiNoteActionKind::Replace,
            status: AiNoteActionStatus::PendingApproval,
            note_id: Some(existing.id),
            title: new_title,
            content: new_content,
            tags: act.tags.unwrap_or_default(),
            pinned: act.pinned,
            previous_note: None,
            summary: Some(if preview.is_empty() {
              "请求改写整篇笔记内容（需确认）".to_string()
            } else {
              format!("请求改写：{preview}")
            }),
            error: None,
          });
        }
        AiNoteActionKind::Delete => {
          let target = note_agent::resolve_target_note(
            &store.notes,
            act.note_id.as_deref(),
            act.title.as_deref(),
          )
          .cloned();
          let Some(existing) = target else {
            records.push(AiNoteActionRecord {
              id: action_id,
              kind: AiNoteActionKind::Delete,
              status: AiNoteActionStatus::Error,
              note_id: act.note_id,
              title: act.title.unwrap_or_else(|| "未知笔记".to_string()),
              content: String::new(),
              tags: Vec::new(),
              pinned: None,
              previous_note: None,
              summary: None,
              error: Some("未找到待删除的目标笔记".to_string()),
            });
            continue;
          };
          records.push(AiNoteActionRecord {
            id: action_id,
            kind: AiNoteActionKind::Delete,
            status: AiNoteActionStatus::PendingApproval,
            note_id: Some(existing.id),
            title: existing.title,
            content: String::new(),
            tags: Vec::new(),
            pinned: None,
            previous_note: None,
            summary: Some("请求删除整篇笔记（需确认）".to_string()),
            error: None,
          });
        }
        AiNoteActionKind::Read => {
          let target = note_agent::resolve_target_note(
            &store.notes,
            act.note_id.as_deref(),
            act.title.as_deref(),
          )
          .cloned();
          let Some(existing) = target else {
            records.push(AiNoteActionRecord {
              id: action_id,
              kind: AiNoteActionKind::Read,
              status: AiNoteActionStatus::Error,
              note_id: act.note_id,
              title: act.title.unwrap_or_else(|| "未知笔记".to_string()),
              content: String::new(),
              tags: Vec::new(),
              pinned: None,
              previous_note: None,
              summary: None,
              error: Some("未找到可读取的目标笔记".to_string()),
            });
            continue;
          };
          if allow_read_followup
            && read_payloads.len() < 2
            && !read_payloads.iter().any(|(id, _, _)| id == &existing.id)
          {
            read_payloads.push((
              existing.id.clone(),
              existing.title.clone(),
              existing.content.chars().take(8000).collect(),
            ));
          }
          records.push(AiNoteActionRecord {
            id: action_id,
            kind: AiNoteActionKind::Read,
            status: AiNoteActionStatus::Executed,
            note_id: Some(existing.id),
            title: existing.title,
            content: String::new(),
            tags: Vec::new(),
            pinned: None,
            previous_note: None,
            summary: Some(if allow_read_followup {
              "已读取全文并自动回传给 AI 继续作答".to_string()
            } else {
              "已读取全文".to_string()
            }),
            error: None,
          });
        }
      }
    }

    (records, read_payloads, store_mutated)
  }

  pub(super) async fn process_ai_note_actions_for_direct(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    msg_id: &str,
    raw_reply: &str,
    orig_user_msg: &str,
    allow_read_followup: bool,
  ) -> Option<String> {
    let parsed = note_agent::parse_note_actions(raw_reply);
    if parsed.is_empty() {
      return None;
    }

    let target_id = format!("{}:{}", key.provider_id.as_str(), key.uuid);
    let (snap_opt, followup_opt) = {
      let mut locked = self.inner.lock().await;
      if !locked.store.settings.ai_note_access_enabled {
        return None;
      }
      let source_label = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .map(|a| format!("AI 单聊 · {}", a.alias))
        .unwrap_or_else(|| "AI 单聊".to_string());
      let (records, read_payloads, store_mutated) =
        Self::apply_parsed_note_actions_locked(&mut locked.store, parsed, &source_label, allow_read_followup);
      if records.is_empty() {
        return None;
      }
      if let Some(msg) = Self::find_message_mut_locked(&mut locked.store, "direct", &target_id, msg_id) {
        msg.note_actions = records;
      }
      locked.persist_or_notify(MessageWrites::Only(msg_id));
      if store_mutated {
        self.mark_store_dirty();
      }
      let followup = if read_payloads.is_empty() {
        None
      } else {
        Some(note_agent::build_read_followup_prompt(orig_user_msg, &read_payloads))
      };
      (Some(Self::snapshot_from_locked(&locked)), followup)
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
    followup_opt
  }

  pub(super) async fn process_ai_note_actions_for_group(
    &self,
    app: &AppHandle,
    group_id: &str,
    msg_id: &str,
    raw_reply: &str,
    orig_user_msg: &str,
    allow_read_followup: bool,
  ) -> Option<String> {
    let parsed = note_agent::parse_note_actions(raw_reply);
    if parsed.is_empty() {
      return None;
    }

    let (snap_opt, followup_opt) = {
      let mut locked = self.inner.lock().await;
      if !locked.store.settings.ai_note_access_enabled {
        return None;
      }
      let source_label = locked
        .store
        .group_chats
        .iter()
        .find(|g| g.id == group_id)
        .map(|g| format!("群聊 · {}", g.name))
        .unwrap_or_else(|| "AI 群聊".to_string());
      let (records, read_payloads, store_mutated) =
        Self::apply_parsed_note_actions_locked(&mut locked.store, parsed, &source_label, allow_read_followup);
      if records.is_empty() {
        return None;
      }
      if let Some(msg) = Self::find_message_mut_locked(&mut locked.store, "group", group_id, msg_id) {
        msg.note_actions = records;
      }
      locked.persist_or_notify(MessageWrites::Only(msg_id));
      if store_mutated {
        self.mark_store_dirty();
      }
      let followup = if read_payloads.is_empty() {
        None
      } else {
        Some(note_agent::build_read_followup_prompt(orig_user_msg, &read_payloads))
      };
      (Some(Self::snapshot_from_locked(&locked)), followup)
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
    followup_opt
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn handle_direct_reply_note_actions(
    self: &Arc<Self>,
    app: &AppHandle,
    key: &AccountKey,
    proxy_url: &Option<Url>,
    timezone: &Option<String>,
    external_agent: &Option<ExternalAgentRecord>,
    orig_content: &str,
    assistant_msg_id: &str,
    raw_reply: &str,
    allow_read_followup: bool,
  ) {
    let Some(followup_prompt) = self
      .process_ai_note_actions_for_direct(
        app,
        key,
        assistant_msg_id,
        raw_reply,
        orig_content,
        allow_read_followup,
      )
      .await
    else {
      return;
    };

    let prep = {
      let mut locked = self.inner.lock().await;
      let alias = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .map(|a| a.alias.clone())
        .or_else(|| external_agent.as_ref().map(|e| e.name.clone()))
        .unwrap_or_else(|| "助手".to_string());
      let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
        c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
          && c.account_uuid == key.uuid
      }) else {
        return;
      };
      let followup_id = Uuid::new_v4().hyphenated().to_string();
      let new_msg = GroupChatMessage {
        id: followup_id.clone(),
        role: "assistant".to_string(),
        sender: Some(key.clone()),
        sender_name: alias,
        content: String::new(),
        created_at_ms: now_ms(),
        status: GroupReplyStatus::Sending,
        targets: Vec::new(),
        error: None,
        stage_label: Some("已读取笔记，继续回复…".to_string()),
        hop_depth: 0,
        auto_routed_channel: None,
        media: Vec::new(),
        pending_approval: None,
        remote_id: None,
        note_actions: Vec::new(),
        reply_to_id: None,
        task: None,
      };
      let (bound_thread_url, last_remote_event_id) = if chat.messages.iter().any(|m| m.id == assistant_msg_id) {
        chat.messages.push(new_msg);
        (chat.thread_url.clone(), chat.last_remote_event_id.clone())
      } else if let Some(topic) = chat
        .archived_topics
        .iter_mut()
        .find(|t| t.messages.iter().any(|m| m.id == assistant_msg_id))
      {
        topic.messages.push(new_msg);
        (topic.thread_url.clone(), topic.last_remote_event_id.clone())
      } else {
        chat.messages.push(new_msg);
        (chat.thread_url.clone(), chat.last_remote_event_id.clone())
      };
      if locked.persist().is_err() {
        return;
      }
      (followup_id, bound_thread_url, last_remote_event_id, Self::snapshot_from_locked(&locked))
    };

    self.emit_snapshot(app, &prep.3);
    self.dispatch_direct_turn(
      app,
      key.clone(),
      proxy_url.clone(),
      timezone.clone(),
      external_agent.clone(),
      orig_content.to_string(),
      Vec::new(),
      prep.1,
      prep.2,
      Some(followup_prompt),
      None,
      prep.0,
      false,
    );
  }

  pub(super) fn collect_online_remote_control_hosts(locked: &InnerState) -> Vec<(String, String, String)> {
    let w = &locked.store.settings.webdav;
    if w.provider != CloudSyncProvider::SelfHosted
      || !w.auto_sync_enabled
      || w.auth_token.trim().is_empty()
      || !locked.self_hosted_sync_status.connected
    {
      return Vec::new();
    }
    let now = now_ms();
    let mut hosts: Vec<(String, String, String)> = locked
      .remote_hosts
      .values()
      .filter(|h| h.remote_control_enabled && now.saturating_sub(h.last_seen_ms) <= 120_000)
      .map(|h| (h.device_id.clone(), h.device_name.clone(), h.platform.clone()))
      .collect();
    hosts.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    hosts
  }

  pub(super) fn resolve_remote_host_target(
    target: Option<&str>,
    hosts: &[(String, String, String)],
    prefer_remote_when_none: bool,
  ) -> Option<(String, String)> {
    if hosts.is_empty() {
      return None;
    }
    let Some(raw) = target.map(str::trim).filter(|s| !s.is_empty()) else {
      return if prefer_remote_when_none {
        hosts.first().map(|h| (h.0.clone(), h.1.clone()))
      } else {
        None
      };
    };
    let low = raw.to_ascii_lowercase();
    if cfg!(desktop) && !prefer_remote_when_none && (low == "local" || raw == "本机") {
      return None;
    }
    if let Some(h) = hosts.iter().find(|h| h.0.eq_ignore_ascii_case(raw)) {
      return Some((h.0.clone(), h.1.clone()));
    }
    if let Some(h) = hosts
      .iter()
      .find(|h| h.1.to_ascii_lowercase().contains(&low) || low.contains(&h.1.to_ascii_lowercase()))
    {
      return Some((h.0.clone(), h.1.clone()));
    }
    let wanted_plat = if low.contains("mac") || low.contains("apple") || low.contains("darwin") {
      Some("mac")
    } else if low.contains("win") {
      Some("win")
    } else if low.contains("linux") {
      Some("linux")
    } else {
      None
    };
    if let Some(p) = wanted_plat {
      if cfg!(desktop) && !prefer_remote_when_none {
        let local_plat = crate::platform::current_platform_name().to_ascii_lowercase();
        if local_plat.contains(p) {
          return None;
        }
      }
      if let Some(h) = hosts
        .iter()
        .find(|h| h.2.to_ascii_lowercase().contains(p))
      {
        return Some((h.0.clone(), h.1.clone()));
      }
    }
    None
  }

  pub(super) fn build_context_desktop_prompt(locked: &InnerState) -> Option<String> {
    let local_os = if cfg!(desktop) && locked.store.settings.computer_use.enabled {
      Some(if cfg!(target_os = "macos") {
        "macOS"
      } else if cfg!(target_os = "windows") {
        "Windows"
      } else {
        "Linux"
      })
    } else {
      None
    };
    let remote_hosts = Self::collect_online_remote_control_hosts(locked);
    if local_os.is_none() && remote_hosts.is_empty() {
      return None;
    }
    Some(crate::desktop_tools::build_desktop_control_prompt_with_hosts(
      local_os,
      &remote_hosts,
    ))
  }

  #[cfg(desktop)]
  pub(super) fn cache_desktop_outbound_media(
    app_data_dir: &Path,
    abs_path: &str,
    custom_name: Option<&str>,
  ) -> Option<GroupMediaAttachment> {
    use base64::Engine as _;
    const MAX_BYTES: usize = 50 * 1024 * 1024;
    let path = std::path::Path::new(abs_path);
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
      return None;
    }
    let file_name = custom_name
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(str::to_string)
      .or_else(|| path.file_name().map(|s| s.to_string_lossy().to_string()))
      .unwrap_or_else(|| "file.bin".to_string());
    let kind = crate::protocol_client::classify_media_kind("", None, Some(&file_name));
    let ext = Self::safe_media_cache_ext(None, Some(&file_name), "");
    let cache_dir = app_data_dir.join("media_cache");
    let _ = std::fs::create_dir_all(&cache_dir);
    let cache_name = format!("{}.{}", Uuid::new_v4().simple(), ext);
    std::fs::write(cache_dir.join(&cache_name), &bytes).ok()?;
    let resolved_mime = Self::mime_from_cache_filename(&cache_name).to_string();
    let text_preview = Self::extract_utf8_text_preview(&bytes, Some(&resolved_mime), Some(&file_name), "");
    let inline_url = if kind == "image" && bytes.len() <= 256 * 1024 {
      format!(
        "data:{};base64,{}",
        resolved_mime,
        base64::engine::general_purpose::STANDARD.encode(&bytes)
      )
    } else {
      String::new()
    };
    Some(GroupMediaAttachment {
      kind: kind.to_string(),
      url: inline_url,
      mime_type: Some(resolved_mime),
      name: Some(file_name),
      local_path: Some(cache_name),
      text_preview,
      size_bytes: Some(bytes.len() as u64),
      sync_blob_sha256: None,
    })
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn append_outbound_media_to_chat_message(
    self: &Arc<Self>,
    app: &AppHandle,
    is_group: bool,
    group_id: &str,
    member_pid: &ProviderId,
    member_uuid: &str,
    msg_id: &str,
    extra_media: Vec<GroupMediaAttachment>,
  ) {
    if extra_media.is_empty() {
      return;
    }
    let push_info = {
      let mut locked = self.inner.lock().await;
      let mut sync_payload: Option<(
        String,
        &'static str,
        String,
        crate::self_hosted_sync::SyncEventPayload,
      )> = None;
      let mut updated = false;
      if is_group {
        if let Some(g) = locked.store.group_chats.iter_mut().find(|g| g.id == group_id) {
          if let Some(m) = g.messages.iter_mut().find(|m| m.id == msg_id) {
            m.media.extend(extra_media);
            updated = true;
            sync_payload = Some((
              group_id.to_string(),
              "group_message_upsert",
              format!("{group_id}:{msg_id}"),
              crate::self_hosted_sync::SyncEventPayload::GroupMessageUpsert {
                group_id: group_id.to_string(),
                message: Self::sanitize_sync_message_for_event(m),
              },
            ));
          }
        }
      } else if let Some(c) = locked.store.cue_direct_chats.iter_mut().find(|c| {
        c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == member_pid
          && c.account_uuid == member_uuid
      }) {
        let thread_url = c.thread_url.clone();
        if let Some(m) = c.messages.iter_mut().find(|m| m.id == msg_id) {
          m.media.extend(extra_media);
          updated = true;
          sync_payload = Some((
            String::new(),
            "direct_message_upsert",
            format!("{}:{}:{}", member_pid.as_str(), member_uuid, msg_id),
            crate::self_hosted_sync::SyncEventPayload::DirectMessageUpsert {
              provider_id: member_pid.clone(),
              account_uuid: member_uuid.to_string(),
              thread_url,
              message: Self::sanitize_sync_message_for_event(m),
            },
          ));
        }
      }
      if !updated {
        return;
      }
      locked.persist_or_notify(MessageWrites::Only(msg_id));
      let snap = Self::snapshot_from_locked(&locked);
      if let Some((_, kind, entity_id, payload)) = sync_payload {
        Self::spawn_self_hosted_event_push_with_media(
          app,
          &locked.store.settings.webdav,
          &self.self_hosted_rt,
          Some(locked.app_data_dir.clone()),
          kind,
          entity_id,
          payload,
        );
      }
      self.mark_store_dirty();
      snap
    };
    self.emit_snapshot(app, &push_info);
  }

  pub(super) async fn append_group_desktop_followup_message(
    &self,
    app: &AppHandle,
    group_id: &str,
    parent_msg_id: &str,
    member_key: &AccountKey,
    hop_depth: u8,
    stage_text: &str,
  ) -> Option<String> {
    let (fid, snap) = {
      let mut locked = self.inner.lock().await;
      let g_idx = locked.store.group_chats.iter().position(|g| g.id == group_id)?;
      let alias = Self::resolve_member_alias_locked(&locked, member_key)
        .unwrap_or_else(|| member_key.uuid.chars().take(6).collect());
      let messages = &mut locked.store.group_chats[g_idx].messages;
      if !messages.iter().any(|message| message.id == parent_msg_id) {
        return None;
      }
      let fid = Uuid::new_v4().hyphenated().to_string();
      messages.push(GroupChatMessage {
        id: fid.clone(),
        role: "assistant".to_string(),
        sender: Some(member_key.clone()),
        sender_name: alias,
        content: String::new(),
        created_at_ms: now_ms(),
        status: GroupReplyStatus::Queued,
        targets: Vec::new(),
        error: None,
        stage_label: Some(stage_text.to_string()),
        hop_depth,
        auto_routed_channel: None,
        media: Vec::new(),
        pending_approval: None,
        remote_id: None,
        note_actions: Vec::new(),
        reply_to_id: Some(parent_msg_id.to_string()),
        task: None,
      });
      if locked.persist().is_err() {
        locked.store.group_chats[g_idx].messages.pop();
        return None;
      }
      (fid, Self::snapshot_from_locked(&locked))
    };
    self.emit_snapshot(app, &snap);
    Some(fid)
  }

  pub(super) async fn execute_chat_desktop_action_blocks(
    self: &Arc<Self>,
    app: &AppHandle,
    chat_key: &str,
    target_name: &str,
    raw_reply: &str,
    is_group: bool,
    target_id: &str,
    member_pid: &ProviderId,
    member_uuid: &str,
    msg_id: &str,
  ) -> Option<(String, Vec<crate::protocol_client::DirectUploadAttachment>, bool)> {
    use base64::Engine as _;
    use crate::desktop_tools::{
      classify_tool_risk, execute_desktop_tool, get_chat_desktop_session_allows,
      is_emergency_stopped, next_chat_desktop_step, parse_desktop_action_blocks,
      register_approval_waiter, set_chat_desktop_session_allow, summarize_tool_call,
      DesktopControlProgress, DesktopToolRisk,
    };
    use crate::storage::{ComputerUseApprovalMode, DirectApprovalOption};

    let actions = parse_desktop_action_blocks(raw_reply);
    if actions.is_empty() {
      return None;
    }
    #[allow(unused_variables)]
    let (cu_settings, remote_hosts, webdav_cfg, app_data_dir, local_dev_id) = {
      let locked = self.inner.lock().await;
      (
        locked.store.settings.computer_use.clone(),
        Self::collect_online_remote_control_hosts(&locked),
        locked.store.settings.webdav.clone(),
        locked.app_data_dir.clone(),
        locked.store.settings.webdav.sync_device_id.clone(),
      )
    };
    let local_enabled = cfg!(desktop) && cu_settings.enabled;
    if (!local_enabled && remote_hosts.is_empty()) || is_emergency_stopped() {
      return None;
    }

    let max_steps = cu_settings.max_steps.min(100);
    let mut result_blocks: Vec<String> = Vec::new();
    let mut screenshot_atts: Vec<crate::protocol_client::DirectUploadAttachment> = Vec::new();
    let mut collected_outbound_media: Vec<GroupMediaAttachment> = Vec::new();
    let mut aborted = false;

    for act in actions {
      if is_emergency_stopped() {
        result_blocks.push("[已触发急停，桌面控制任务已中止]".to_string());
        aborted = true;
        break;
      }
      let Some(step) = next_chat_desktop_step(chat_key, max_steps) else {
        result_blocks.push(format!("[已达到最大控制步数（{max_steps} 步），停止继续操作]"));
        aborted = true;
        break;
      };

      let risk = classify_tool_risk(&act.tool, &act.args);
      let summary = summarize_tool_call(&act.tool, &act.args);
      let (allow_gui, allow_high_risk) = get_chat_desktop_session_allows(chat_key);
      let need_approval = match (cu_settings.approval_mode, risk) {
        (_, DesktopToolRisk::ReadOnly) => false,
        (ComputerUseApprovalMode::AutoAll, _) => false,
        (ComputerUseApprovalMode::AutoGuiAskShell, DesktopToolRisk::Gui) => false,
        (ComputerUseApprovalMode::AutoGuiAskShell, DesktopToolRisk::HighRisk) => !allow_high_risk,
        (ComputerUseApprovalMode::AlwaysAsk, DesktopToolRisk::Gui) => !allow_gui,
        (ComputerUseApprovalMode::AlwaysAsk, DesktopToolRisk::HighRisk) => !allow_high_risk,
      };

      let _ = app.emit(
        "desktop-control-progress",
        DesktopControlProgress {
          active: true,
          step,
          max_steps,
          action: if need_approval {
            format!("等待确认：{summary}")
          } else {
            summary.clone()
          },
          target_name: target_name.to_string(),
        },
      );

      let mut approved = true;
      if need_approval {
        let approval_id = Uuid::new_v4().hyphenated().to_string();
        let req = DirectApprovalRequest {
          provider: "desktop".to_string(),
          approval_id: approval_id.clone(),
          conversation_id: None,
          dispatch_id: None,
          display_hint: Some("电脑控制授权".to_string()),
          message_revision: None,
          allow_always_scope: None,
          input_mode: None,
          input_placeholder: None,
          summary: if max_steps == 0 {
            format!("步骤 {step}（{target_name}）：{summary}")
          } else {
            format!("步骤 {step}/{max_steps}（{target_name}）：{summary}")
          },
          options: vec![
            DirectApprovalOption {
              label: "允许本次".to_string(),
              decision: "allow_once".to_string(),
              destructive: false,
            },
            DirectApprovalOption {
              label: "本轮允许同类".to_string(),
              decision: "allow_session".to_string(),
              destructive: false,
            },
            DirectApprovalOption {
              label: "拒绝".to_string(),
              decision: "deny".to_string(),
              destructive: true,
            },
          ],
        };
        let rx = register_approval_waiter(approval_id);
        if is_group {
          let _ = self
            .update_group_message_approval_state(
              app,
              target_id,
              msg_id,
              GroupReplyStatus::WaitingApproval,
              None,
              Some(None),
              Some(Some(req)),
              true,
            )
            .await;
        } else {
          self
            .update_direct_reply(
              app,
              member_pid,
              member_uuid,
              msg_id,
              GroupReplyStatus::WaitingApproval,
              None,
              Some(None),
              None,
              None,
              Some(Some(req)),
              true,
            )
            .await;
        }
        let decision = rx.await.unwrap_or_else(|_| "deny".to_string());
        if is_group {
          let _ = self
            .update_group_message_approval_state(
              app,
              target_id,
              msg_id,
              GroupReplyStatus::Done,
              None,
              Some(None),
              Some(None),
              true,
            )
            .await;
        } else {
          self
            .update_direct_reply(
              app,
              member_pid,
              member_uuid,
              msg_id,
              GroupReplyStatus::Done,
              None,
              Some(None),
              None,
              None,
              Some(None),
              true,
            )
            .await;
        }
        match decision.as_str() {
          "allow_once" => approved = true,
          "allow_session" => {
            approved = true;
            set_chat_desktop_session_allow(chat_key, risk == DesktopToolRisk::HighRisk);
          }
          _ => approved = false,
        }
      }

      if is_emergency_stopped() {
        result_blocks.push("[已触发急停，桌面控制任务已中止]".to_string());
        aborted = true;
        break;
      }

      if !approved {
        result_blocks.push(format!("[工具 {}] 用户拒绝执行（{summary}）", act.tool));
        continue;
      }

      let _ = app.emit(
        "desktop-control-progress",
        DesktopControlProgress {
          active: true,
          step,
          max_steps,
          action: summary.clone(),
          target_name: target_name.to_string(),
        },
      );

      let remote_dest =
        Self::resolve_remote_host_target(act.target.as_deref(), &remote_hosts, !local_enabled);
      if remote_dest.is_none() && !local_enabled {
        result_blocks.push(format!(
          "[工具 {}] 未找到匹配的在线远程电脑（可用设备：{}）",
          act.tool,
          remote_hosts
            .iter()
            .map(|h| format!("{}({})", h.1, h.2))
            .collect::<Vec<_>>()
            .join("、")
        ));
        continue;
      }

      match remote_dest {
        Some((target_dev_id, target_dev_name)) => {
          if local_dev_id.is_empty() {
            result_blocks.push(format!("[工具 {}] 本机同步设备标识未初始化", act.tool));
            continue;
          }
          let call_id = Uuid::new_v4().hyphenated().to_string();
          let (tx, rx) = tokio::sync::oneshot::channel();
          if let Ok(mut map) = self.remote_tool_waiters.lock() {
            map.insert(call_id.clone(), tx);
          }
          Self::spawn_self_hosted_event_push(
            app,
            &webdav_cfg,
            &self.self_hosted_rt,
            "remote_tool_call",
            call_id.clone(),
            crate::self_hosted_sync::SyncEventPayload::RemoteToolCall {
              call_id: call_id.clone(),
              target_device_id: target_dev_id,
              source_device_id: local_dev_id.clone(),
              tool: act.tool.clone(),
              args: act.args.clone(),
              caller_name: target_name.to_string(),
              approved_by_user: true,
            },
          );
          let wait_res = tokio::time::timeout(std::time::Duration::from_secs(120), rx).await;
          if let Ok(mut map) = self.remote_tool_waiters.lock() {
            map.remove(&call_id);
          }
          match wait_res {
            Ok(Ok(remote_out)) => {
              let clipped: String = remote_out.text.chars().take(6000).collect();
              if remote_out.ok {
                result_blocks.push(format!(
                  "[远程:{target_dev_name} · {} · {summary}]\n{clipped}",
                  act.tool
                ));
              } else {
                result_blocks.push(format!(
                  "[远程:{target_dev_name} · {} 执行失败 · {summary}]\n{clipped}",
                  act.tool
                ));
              }
              if let Some(b64) = remote_out.screenshot_jpeg_b64 {
                let size = base64::engine::general_purpose::STANDARD
                  .decode(b64.trim())
                  .map(|b| b.len())
                  .unwrap_or(0);
                screenshot_atts.push(crate::protocol_client::DirectUploadAttachment {
                  name: format!("desktop_step_{step}.jpg"),
                  mime_type: "image/jpeg".to_string(),
                  data_base64: b64,
                  size,
                  local_path: None,
                });
              }
              if let Some(sha) = remote_out.outbound_file_blob_sha256 {
                let fname = remote_out
                  .outbound_file_name
                  .unwrap_or_else(|| "file.bin".to_string());
                let kind = crate::protocol_client::classify_media_kind(
                  "",
                  remote_out.outbound_file_mime.as_deref(),
                  Some(&fname),
                );
                collected_outbound_media.push(GroupMediaAttachment {
                  kind: kind.to_string(),
                  url: String::new(),
                  mime_type: remote_out.outbound_file_mime,
                  name: Some(fname),
                  local_path: None,
                  text_preview: None,
                  size_bytes: remote_out.outbound_file_size_bytes,
                  sync_blob_sha256: Some(sha),
                });
              }
            }
            Ok(Err(_)) => {
              result_blocks.push(format!("[远程:{target_dev_name} · {}] 远程响应通道已关闭", act.tool));
            }
            Err(_) => {
              result_blocks.push(format!(
                "[远程:{target_dev_name} · {}] 等待远程电脑执行超时（120 秒）",
                act.tool
              ));
            }
          }
        }
        None => match execute_desktop_tool(&act.tool, &act.args, &cu_settings).await {
          Ok(out) => {
            let clipped: String = out.text.chars().take(6000).collect();
            result_blocks.push(format!("[工具 {} · {summary}]\n{clipped}", act.tool));
            if let Some(b64) = out.screenshot_jpeg_b64 {
              let size = base64::engine::general_purpose::STANDARD
                .decode(b64.trim())
                .map(|b| b.len())
                .unwrap_or(0);
              screenshot_atts.push(crate::protocol_client::DirectUploadAttachment {
                name: format!("desktop_step_{step}.jpg"),
                mime_type: "image/jpeg".to_string(),
                data_base64: b64,
                size,
                local_path: None,
              });
            }
            #[cfg(desktop)]
            if let Some((abs_path, custom_name)) = out.outbound_file {
              if let Some(att) = Self::cache_desktop_outbound_media(
                &app_data_dir,
                &abs_path,
                custom_name.as_deref(),
              ) {
                collected_outbound_media.push(att);
              }
            }
          }
          Err(err) => {
            result_blocks.push(format!("[工具 {} 执行失败 · {summary}]\n{err}", act.tool));
          }
        },
      }
    }

    if !collected_outbound_media.is_empty() {
      self
        .append_outbound_media_to_chat_message(
          app,
          is_group,
          target_id,
          member_pid,
          member_uuid,
          msg_id,
          collected_outbound_media,
        )
        .await;
    }

    let _ = app.emit(
      "desktop-control-progress",
      DesktopControlProgress {
        active: false,
        step: 0,
        max_steps: 0,
        action: String::new(),
        target_name: String::new(),
      },
    );

    if result_blocks.is_empty() {
      return None;
    }

    let summary_text = result_blocks.join("\n\n");
    let mut trace = format!("[本机桌面控制执行结果]\n{summary_text}");
    if !screenshot_atts.is_empty() {
      trace.push_str(&format!("\n\n（已附带 {} 张最新屏幕截图，请结合截图继续）", screenshot_atts.len()));
    }
    if !aborted {
      trace.push_str("\n\n请根据以上执行结果继续下一步操作（输出 ```diehao-desktop 代码块），或若任务已完成则直接向用户汇报结果（不要再输出代码块）。");
    }
    Some((trace, screenshot_atts, aborted))
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn handle_direct_reply_desktop_actions(
    self: &Arc<Self>,
    app: &AppHandle,
    key: &AccountKey,
    proxy_url: &Option<Url>,
    timezone: &Option<String>,
    orig_content: &str,
    assistant_msg_id: &str,
    raw_reply: &str,
  ) {
    let target_name = {
      let locked = self.inner.lock().await;
      locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .map(|a| a.alias.clone())
        .unwrap_or_else(|| "助手".to_string())
    };
    let chat_key = format!("direct:{}:{}", key.provider_id.as_str(), key.uuid);
    let Some((followup_prompt, followup_atts, aborted)) = self
      .execute_chat_desktop_action_blocks(
        app,
        &chat_key,
        &target_name,
        raw_reply,
        false,
        "",
        &key.provider_id,
        &key.uuid,
        assistant_msg_id,
      )
      .await
    else {
      return;
    };

    if aborted {
      let combined = format!("{raw_reply}\n\n---\n{followup_prompt}");
      self
        .update_direct_reply(
          app,
          &key.provider_id,
          &key.uuid,
          assistant_msg_id,
          GroupReplyStatus::Done,
          Some(combined),
          Some(None),
          None,
          None,
          Some(None),
          true,
        )
        .await;
      return;
    }

    let prep = {
      let mut locked = self.inner.lock().await;
      let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
        c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
          && c.account_uuid == key.uuid
      }) else {
        return;
      };
      let followup_id = Uuid::new_v4().hyphenated().to_string();
      let new_msg = GroupChatMessage {
        id: followup_id.clone(),
        role: "assistant".to_string(),
        sender: Some(key.clone()),
        sender_name: target_name,
        content: String::new(),
        created_at_ms: now_ms(),
        status: GroupReplyStatus::Sending,
        targets: Vec::new(),
        error: None,
        stage_label: Some("已执行桌面操作，等待继续…".to_string()),
        hop_depth: 0,
        auto_routed_channel: None,
        media: Vec::new(),
        pending_approval: None,
        remote_id: None,
        note_actions: Vec::new(),
        reply_to_id: None,
        task: None,
      };
      let (bound_thread_url, last_remote_event_id, muse_ctx_msgs) =
        if chat.messages.iter().any(|m| m.id == assistant_msg_id) {
          let ctx_msgs = if key.provider_id.is_muse() {
            chat.messages.clone()
          } else {
            Vec::new()
          };
          chat.messages.push(new_msg);
          (chat.thread_url.clone(), chat.last_remote_event_id.clone(), ctx_msgs)
        } else if let Some(topic) = chat
          .archived_topics
          .iter_mut()
          .find(|t| t.messages.iter().any(|m| m.id == assistant_msg_id))
        {
          let ctx_msgs = if key.provider_id.is_muse() {
            topic.messages.clone()
          } else {
            Vec::new()
          };
          topic.messages.push(new_msg);
          (topic.thread_url.clone(), topic.last_remote_event_id.clone(), ctx_msgs)
        } else {
          let ctx_msgs = if key.provider_id.is_muse() {
            chat.messages.clone()
          } else {
            Vec::new()
          };
          chat.messages.push(new_msg);
          (chat.thread_url.clone(), chat.last_remote_event_id.clone(), ctx_msgs)
        };
      if locked.persist().is_err() {
        return;
      }
      (followup_id, bound_thread_url, last_remote_event_id, muse_ctx_msgs, Self::snapshot_from_locked(&locked))
    };

    self.emit_snapshot(app, &prep.4);
    let cu_prefix = {
      let locked = self.inner.lock().await;
      Self::build_context_desktop_prompt(&locked).unwrap_or_default()
    };
    let effective_followup = if key.provider_id.is_muse() {
      Self::build_muse_direct_prompt(&prep.3, &followup_prompt).unwrap_or(followup_prompt)
    } else {
      followup_prompt
    };
    let full_followup = if cu_prefix.is_empty() {
      effective_followup
    } else {
      format!("{cu_prefix}\n\n{effective_followup}")
    };
    if key.provider_id.is_dot() {
      self.cancel_dot_watchers_for_account(&key.uuid);
    }
    self.dispatch_direct_turn(
      app,
      key.clone(),
      proxy_url.clone(),
      timezone.clone(),
      None,
      orig_content.to_string(),
      followup_atts,
      prep.1,
      prep.2,
      Some(full_followup),
      None,
      prep.0,
      false,
    );
  }

  pub(super) async fn process_desktop_actions_for_group(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    member_key: &AccountKey,
    msg_id: &str,
    raw_reply: &str,
  ) -> Option<(String, Vec<crate::protocol_client::DirectUploadAttachment>, bool)> {
    let target_name = {
      let locked = self.inner.lock().await;
      Self::resolve_member_alias_locked(&locked, member_key).unwrap_or_else(|| "助手".to_string())
    };
    let chat_key = format!("group:{group_id}");
    self
      .execute_chat_desktop_action_blocks(
        app,
        &chat_key,
        &target_name,
        raw_reply,
        true,
        group_id,
        &member_key.provider_id,
        &member_key.uuid,
        msg_id,
      )
      .await
  }

  pub(super) async fn append_group_note_followup_message(
    &self,
    app: &AppHandle,
    group_id: &str,
    parent_msg_id: &str,
    member_key: &AccountKey,
    hop_depth: u8,
  ) -> Option<String> {
    let (fid, snap) = {
      let mut locked = self.inner.lock().await;
      let g_idx = locked.store.group_chats.iter().position(|g| g.id == group_id)?;
      let alias = Self::resolve_member_alias_locked(&locked, member_key)
        .unwrap_or_else(|| member_key.uuid.chars().take(6).collect());
      let messages = &mut locked.store.group_chats[g_idx].messages;
      if !messages.iter().any(|message| message.id == parent_msg_id) {
        return None;
      }
      let fid = Uuid::new_v4().hyphenated().to_string();
      messages.push(GroupChatMessage {
        id: fid.clone(),
        role: "assistant".to_string(),
        sender: Some(member_key.clone()),
        sender_name: alias,
        content: String::new(),
        created_at_ms: now_ms(),
        status: GroupReplyStatus::Queued,
        targets: Vec::new(),
        error: None,
        stage_label: Some("已读取笔记，继续回复…".to_string()),
        hop_depth,
        auto_routed_channel: None,
        media: Vec::new(),
        pending_approval: None,
        remote_id: None,
        note_actions: Vec::new(),
        reply_to_id: Some(parent_msg_id.to_string()),
        task: None,
      });
      if locked.persist().is_err() {
        locked.store.group_chats[g_idx].messages.pop();
        return None;
      }
      (fid, Self::snapshot_from_locked(&locked))
    };
    self.emit_snapshot(app, &snap);
    Some(fid)
  }

  pub(crate) fn resolve_single_note_action_locked(
    store: &mut AccountsStoreFile,
    action: &mut AiNoteActionRecord,
    approve: bool,
  ) -> Result<bool, String> {
    if action.status != AiNoteActionStatus::PendingApproval {
      return Err("该笔记操作已处理，无需重复确认".to_string());
    }
    let mut store_mutated = false;
    if !approve {
      action.status = AiNoteActionStatus::Rejected;
      action.summary = Some("已忽略此操作".to_string());
      return Ok(false);
    }

    match action.kind {
      AiNoteActionKind::Replace => {
        let found_idx = action
          .note_id
          .as_deref()
          .and_then(|id| store.notes.iter().position(|n| n.id == id));
        if let Some(idx) = found_idx {
          let existing = store.notes[idx].clone();
          action.previous_note = Some(existing);
          let target_mut = &mut store.notes[idx];
          if !action.title.trim().is_empty() {
            target_mut.title = action.title.trim().chars().take(120).collect();
          }
          target_mut.content = action.content.chars().take(50_000).collect();
          if !action.tags.is_empty() {
            target_mut.tags = action.tags.clone();
          }
          if let Some(p) = action.pinned {
            target_mut.pinned = p;
          }
          target_mut.updated_at_ms = now_ms();
          Self::sort_notes_vec(&mut store.notes);
          action.status = AiNoteActionStatus::Executed;
          action.summary = Some("已确认改写笔记".to_string());
          store_mutated = true;
        } else {
          action.status = AiNoteActionStatus::Error;
          action.error = Some("原笔记已不存在，无法改写".to_string());
        }
      }
      AiNoteActionKind::Delete => {
        let found_idx = action
          .note_id
          .as_deref()
          .and_then(|id| store.notes.iter().position(|n| n.id == id));
        if let Some(idx) = found_idx {
          let removed = store.notes.remove(idx);
          action.previous_note = Some(removed);
          action.status = AiNoteActionStatus::Executed;
          action.summary = Some("已确认删除笔记".to_string());
          store_mutated = true;
        } else {
          action.status = AiNoteActionStatus::Error;
          action.error = Some("目标笔记已不存在".to_string());
        }
      }
      _ => {
        return Err("仅改写或删除操作需要确认".to_string());
      }
    }
    Ok(store_mutated)
  }

  pub(crate) fn undo_single_note_action_locked(
    store: &mut AccountsStoreFile,
    action: &mut AiNoteActionRecord,
  ) -> Result<(), String> {
    if action.status != AiNoteActionStatus::Executed {
      return Err("当前状态不可撤销".to_string());
    }
    if action.kind == AiNoteActionKind::Read {
      return Err("读取操作不支持撤销".to_string());
    }
    match action.kind {
      AiNoteActionKind::Create => {
        if let Some(ref nid) = action.note_id {
          store.notes.retain(|n| &n.id != nid);
        }
        action.summary = Some("已撤销新建（笔记已移除）".to_string());
      }
      AiNoteActionKind::Append | AiNoteActionKind::Replace => {
        let prev = action
          .previous_note
          .clone()
          .ok_or_else(|| "缺少修改前快照，无法撤销".to_string())?;
        if let Some(slot) = store.notes.iter_mut().find(|n| n.id == prev.id) {
          *slot = prev;
        } else {
          store.notes.push(prev);
        }
        Self::sort_notes_vec(&mut store.notes);
        action.summary = Some("已恢复修改前内容".to_string());
      }
      AiNoteActionKind::Delete => {
        let prev = action
          .previous_note
          .clone()
          .ok_or_else(|| "缺少删除前快照，无法恢复".to_string())?;
        if !store.notes.iter().any(|n| n.id == prev.id) {
          store.notes.push(prev);
          Self::sort_notes_vec(&mut store.notes);
        }
        action.summary = Some("已恢复被删除笔记".to_string());
      }
      AiNoteActionKind::Read => unreachable!(),
    }
    action.status = AiNoteActionStatus::Undone;
    Ok(())
  }

  pub(crate) fn resolve_ai_note_action_locked(
    store: &mut AccountsStoreFile,
    scope: &str,
    target_id: &str,
    msg_id: &str,
    action_id: &str,
    approve: bool,
  ) -> Result<bool, String> {
    let mut next_action = {
      let msg = Self::find_message_mut_locked(store, scope, target_id, msg_id)
        .ok_or_else(|| "未找到对应的消息记录".to_string())?;
      msg
        .note_actions
        .iter()
        .find(|a| a.id == action_id)
        .cloned()
        .ok_or_else(|| "未找到对应的笔记操作记录".to_string())?
    };
    let store_mutated = Self::resolve_single_note_action_locked(store, &mut next_action, approve)?;
    if let Some(msg) = Self::find_message_mut_locked(store, scope, target_id, msg_id) {
      if let Some(slot) = msg.note_actions.iter_mut().find(|a| a.id == action_id) {
        *slot = next_action;
      }
    }
    Ok(store_mutated)
  }

  pub(crate) fn undo_ai_note_action_locked(
    store: &mut AccountsStoreFile,
    scope: &str,
    target_id: &str,
    msg_id: &str,
    action_id: &str,
  ) -> Result<(), String> {
    let mut next_action = {
      let msg = Self::find_message_mut_locked(store, scope, target_id, msg_id)
        .ok_or_else(|| "未找到对应的消息记录".to_string())?;
      msg
        .note_actions
        .iter()
        .find(|a| a.id == action_id)
        .cloned()
        .ok_or_else(|| "未找到对应的笔记操作记录".to_string())?
    };
    Self::undo_single_note_action_locked(store, &mut next_action)?;
    if let Some(msg) = Self::find_message_mut_locked(store, scope, target_id, msg_id) {
      if let Some(slot) = msg.note_actions.iter_mut().find(|a| a.id == action_id) {
        *slot = next_action;
      }
    }
    Ok(())
  }

  pub async fn resolve_ai_note_action(
    &self,
    app: &AppHandle,
    scope: &str,
    target_id: &str,
    msg_id: &str,
    action_id: &str,
    approve: bool,
  ) -> Result<ManagerSnapshot, String> {
    let snap = {
      let mut locked = self.inner.lock().await;
      let store_mutated = Self::resolve_ai_note_action_locked(
        &mut locked.store,
        scope,
        target_id,
        msg_id,
        action_id,
        approve,
      )?;
      locked.persist_message(msg_id)?;
      if store_mutated {
        self.mark_store_dirty();
      }
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn undo_ai_note_action(
    &self,
    app: &AppHandle,
    scope: &str,
    target_id: &str,
    msg_id: &str,
    action_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let snap = {
      let mut locked = self.inner.lock().await;
      Self::undo_ai_note_action_locked(&mut locked.store, scope, target_id, msg_id, action_id)?;
      locked.persist_message(msg_id)?;
      self.mark_store_dirty();
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn add_custom_provider(
    &self,
    app: &AppHandle,
    raw_name: &str,
    raw_short_name: Option<&str>,
    raw_entry_url: &str,
    raw_allowed_hosts: Vec<String>,
  ) -> Result<ManagerSnapshot, String> {
    let name = raw_name.trim().chars().take(40).collect::<String>();
    if name.is_empty() {
      return Err("站点名称不能为空".to_string());
    }
    let parsed_url = Url::parse(raw_entry_url.trim())
      .map_err(|_| "请输入合法的 HTTPS 站点地址（例如 https://chatgpt.com/）".to_string())?;
    if parsed_url.scheme() != "https"
      || parsed_url.host_str().is_none_or(|h| h.trim().is_empty())
    {
      return Err("自定义站点仅支持 HTTPS 协议与有效域名".to_string());
    }
    let short_name = raw_short_name
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(|s| s.chars().take(16).collect::<String>())
      .unwrap_or_else(|| name.chars().take(12).collect());
    let mut allowed_hosts = Vec::new();
    for raw in raw_allowed_hosts {
      let clean = raw
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches('.')
        .split('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
      if !clean.is_empty() && !allowed_hosts.contains(&clean) {
        allowed_hosts.push(clean);
      }
    }
    let snap = {
      let mut locked = self.inner.lock().await;
      if locked.store.custom_providers.len() >= 30 {
        return Err("最多支持添加 30 个自定义站点".to_string());
      }
      let id = format!(
        "custom-{}",
        &Uuid::new_v4().simple().to_string()[..8]
      );
      locked.store.custom_providers.push(CustomProviderRecord {
        id: id.clone(),
        name: name.clone(),
        short_name,
        entry_url: parsed_url.to_string(),
        allowed_hosts,
        created_at_ms: now_ms(),
      });
      crate::providers::sync_custom_providers(&locked.store.custom_providers);
      locked.persist_metadata()?;
      self.mark_store_dirty();
      if let Some(pid) = ProviderId::parse(&id) {
        locked.selected_provider_id = pid;
      }
      locked.notice = Some(format!("已添加自定义隔离站点「{name}」"));
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn delete_custom_provider(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id =
      ProviderId::parse(raw_provider_id).filter(|p| p.is_custom()).ok_or_else(|| "无效的自定义站点标识".to_string())?;
    #[cfg(desktop)]
    let mut closed_keys = Vec::new();
    let snap = {
      let mut locked = self.inner.lock().await;
      let Some(pos) = locked
        .store
        .custom_providers
        .iter()
        .position(|p| p.id == provider_id.as_str())
      else {
        return Err("未找到目标自定义站点".to_string());
      };
      let removed = locked.store.custom_providers.remove(pos);
      let mut dropped_keys = Vec::new();
      locked.store.accounts.retain(|a| {
        if a.provider_id == provider_id {
          dropped_keys.push(AccountKey {
            provider_id: a.provider_id.clone(),
            uuid: a.uuid.clone(),
          });
          false
        } else {
          true
        }
      });
      for k in &dropped_keys {
        if !locked.store.pending_cleanup.contains(k) {
          locked.store.pending_cleanup.push(k.clone());
        }
        if locked.store.last_committed.as_ref() == Some(k) {
          locked.store.last_committed = None;
        }
        locked.account_page_errors.remove(k);
        locked.cookie_identity_hints.remove(k);
        #[cfg(desktop)]
        if let Some(entry) = locked.warm_pool.remove(k) {
          closed_keys.push((k.clone(), entry));
        }
      }
      for group in &mut locked.store.group_chats {
        group.members.retain(|m| m.provider_id != provider_id);
        group.member_roles.retain(|mr| mr.member.provider_id != provider_id);
        group.thread_bindings.retain(|tb| tb.member.provider_id != provider_id);
      }
      locked.last_active_per_provider.remove(&provider_id);
      if locked
        .active_slot
        .as_ref()
        .is_some_and(|s| s.account_key.provider_id == provider_id)
      {
        locked.active_slot = None;
      }
      if locked.selected_provider_id == provider_id {
        locked.selected_provider_id = ProviderId::muse();
      }
      crate::providers::sync_custom_providers(&locked.store.custom_providers);
      locked.persist_metadata()?;
      self.mark_store_dirty();
      #[cfg(desktop)]
      Self::apply_desktop_layout_locked(app, &locked);
      locked.notice = Some(format!("已删除自定义站点「{}」", removed.name));
      Self::snapshot_from_locked(&locked)
    };
    #[cfg(desktop)]
    for (_, entry) in closed_keys {
      Self::close_warm_entry(app, entry);
    }
    self.retry_pending_cleanups(app).await;
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn export_chat_markdown(
    &self,
    app: &AppHandle,
    raw_filename: &str,
    content: &str,
  ) -> Result<ExportChatMarkdownResponse, String> {
    let filename = {
      let mut cleaned = Self::sanitize_download_filename(raw_filename);
      if !cleaned.to_ascii_lowercase().ends_with(".md") {
        cleaned.push_str(".md");
      }
      cleaned
    };
    #[cfg(desktop)]
    let (saved_path, download_id) = {
      let base_dir = self
        .configured_download_directory()
        .or_else(|| app.path().app_data_dir().ok().map(|d| d.join("downloads")))
        .unwrap_or_else(|| app.path().app_data_dir().unwrap_or_else(|_| PathBuf::from(".")));
      let dest = Self::write_download_file(&base_dir, &filename, |output| {
        std::io::Write::write_all(output, content.as_bytes())
      })
      .map_err(|err| format!("保存文件失败: {err}"))?;
      let id = self.download_counter.fetch_add(1, Ordering::SeqCst);
      self.record_recent_download(id, dest.clone());
      (Some(dest.to_string_lossy().to_string()), Some(id))
    };
    #[cfg(mobile)]
    let (saved_path, download_id) = (
      Some(Self::save_mobile_export(app, &filename, content.as_bytes(), "text/markdown").await?),
      None,
    );

    Ok(ExportChatMarkdownResponse {
      filename,
      saved_path,
      download_id,
    })
  }

  pub async fn set_protocol_capture_enabled(
    self: &Arc<Self>,
    app: &AppHandle,
    enabled: bool,
  ) -> Result<ManagerSnapshot, String> {
    self.protocol_capture.store(enabled, Ordering::SeqCst);
    #[cfg(desktop)]
    let wv_labels: Vec<String> = {
      let mut locked = self.inner.lock().await;
      locked.protocol_capture_enabled = enabled;
      locked.notice = Some(if enabled {
        "已开启协议抓包诊断：请在账号页面触发一次授权点击或文件上传，再到设置中导出抓包".to_string()
      } else {
        "已关闭协议抓包诊断".to_string()
      });
      locked
        .warm_pool
        .values()
        .map(|e| e.webview_label.clone())
        .collect()
    };
    #[cfg(desktop)]
    {
      let flag = if enabled { "true" } else { "false" };
      let reset_part = if enabled {
        "if (typeof window.__maamInstallProtoCaptureHooks === 'function') window.__maamInstallProtoCaptureHooks(); if (typeof window.__maamProtoCaptureReset === 'function') window.__maamProtoCaptureReset();"
      } else {
        ""
      };
      let js = format!("(() => {{ try {{ window.__maamProtoCapture = {flag}; {reset_part} }} catch (_) {{}} }})()");
      for label in wv_labels {
        if let Some(wv) = app.get_webview(&label) {
          let _ = wv.eval(&js);
        }
      }
    }
    #[cfg(not(desktop))]
    {
      let _ = app;
      let mut locked = self.inner.lock().await;
      locked.protocol_capture_enabled = enabled;
    }
    let snap = self.get_snapshot().await;
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn export_protocol_capture(
    &self,
    app: &AppHandle,
  ) -> Result<ExportProtocolCaptureResponse, String> {
    #[cfg(not(desktop))]
    {
      let _ = app;
      Err("协议抓包诊断导出仅支持桌面端".to_string())
    }
    #[cfg(desktop)]
    {
      let (app_data_dir, targets) = {
        let locked = self.inner.lock().await;
        let list = locked
          .warm_pool
          .values()
          .map(|e| {
            let alias = locked
              .store
              .accounts
              .iter()
              .find(|a| a.provider_id == e.account_key.provider_id && a.uuid == e.account_key.uuid)
              .map(|a| a.alias.clone())
              .unwrap_or_else(|| e.account_key.uuid.clone());
            (e.account_key.clone(), alias, e.webview_label.clone())
          })
          .collect::<Vec<_>>();
        (locked.app_data_dir.clone(), list)
      };

      for (_, _, label) in &targets {
        if let Some(wv) = app.get_webview(label) {
          let _ = wv.eval(
            "(() => { try { if (typeof window.__maamScanCaptureScripts === 'function') window.__maamScanCaptureScripts(); } catch (_) {} })()",
          );
        }
      }
      tokio::time::sleep(std::time::Duration::from_millis(1600)).await;

      let mut captured_views = Vec::new();
      let mut entry_count = 0usize;
      let mut script_hint_count = 0usize;
      for (key, alias, label) in targets {
        let Some(wv) = app.get_webview(&label) else {
          continue;
        };
        let (tx, rx) = tokio::sync::oneshot::channel::<String>();
        let tx_cell = Arc::new(std::sync::Mutex::new(Some(tx)));
        let tx_inner = Arc::clone(&tx_cell);
        let eval_script = r#"(() => {
          try {
            return JSON.stringify({
              url: location.href,
              logs: Array.isArray(window.__maamProtoCaptureLogs) ? window.__maamProtoCaptureLogs : [],
              scriptHints: Array.isArray(window.__maamProtoScriptHints) ? window.__maamProtoScriptHints : [],
              scripts: Array.isArray(window.__maamProtoScripts) ? window.__maamProtoScripts : [],
              scanDone: window.__maamProtoScanDone === true
            });
          } catch (e) {
            return JSON.stringify({ url: location.href, error: String(e), logs: [], scriptHints: [], scripts: [], scanDone: false });
          }
        })()"#;
        if wv
          .eval_with_callback(eval_script, move |raw| {
            if let Some(sender) = tx_inner.lock().unwrap().take() {
              let _ = sender.send(raw);
            }
          })
          .is_err()
        {
          continue;
        }
        let Ok(Ok(raw)) = tokio::time::timeout(std::time::Duration::from_millis(1500), rx).await else {
          continue;
        };
        let parsed = serde_json::from_str::<String>(&raw)
          .ok()
          .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
          .or_else(|| serde_json::from_str::<serde_json::Value>(&raw).ok())
          .unwrap_or_else(|| serde_json::json!({ "raw": raw }));
        entry_count += parsed
          .get("logs")
          .and_then(|v| v.as_array())
          .map(|a| a.len())
          .unwrap_or(0);
        script_hint_count += parsed
          .get("scriptHints")
          .and_then(|v| v.as_array())
          .map(|a| a.len())
          .unwrap_or(0);
        captured_views.push(serde_json::json!({
          "providerId": key.provider_id,
          "uuid": key.uuid,
          "alias": alias,
          "capture": parsed,
        }));
      }

      let report = serde_json::json!({
        "exportedAtMs": now_ms(),
        "viewCount": captured_views.len(),
        "entryCount": entry_count,
        "scriptHintCount": script_hint_count,
        "views": captured_views,
      });
      let pretty = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("序列化抓包日志失败: {e}"))?;

      let app_data_file = app_data_dir.join("protocol-capture.json");
      std::fs::write(&app_data_file, pretty.as_bytes())
        .map_err(|e| format!("写入抓包日志失败: {e}"))?;

      let filename = format!("maam-protocol-capture-{}.json", now_ms() / 1000);
      let base_dir = self
        .configured_download_directory()
        .or_else(|| app.path().app_data_dir().ok().map(|d| d.join("downloads")))
        .unwrap_or_else(|| app_data_dir.clone());
      let dl_dest = base_dir.join(&filename);
      let (saved_path, download_id) = if std::fs::write(&dl_dest, pretty.as_bytes()).is_ok() {
        let id = self.download_counter.fetch_add(1, Ordering::SeqCst);
        self.record_recent_download(id, dl_dest.clone());
        (Some(dl_dest.to_string_lossy().to_string()), Some(id))
      } else {
        (None, None)
      };

      let app_data_path = app_data_file.to_string_lossy().to_string();
      let mut locked = self.inner.lock().await;
      locked.notice = Some(format!(
        "已导出抓包诊断（{entry_count} 条请求/帧，{script_hint_count} 条脚本线索）：{app_data_path}"
      ));
      let snap = Self::snapshot_from_locked(&locked);
      drop(locked);
      self.emit_snapshot(app, &snap);

      Ok(ExportProtocolCaptureResponse {
        filename,
        saved_path,
        app_data_path,
        download_id,
        entry_count,
        script_hint_count,
      })
    }
  }

  pub async fn reload_account(
    self: &Arc<Self>,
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

    #[cfg(desktop)]
    {
      let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
      let action = {
        let mut locked = self.inner.lock().await;
        let Some(acc) = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == provider_id && a.uuid == uuid)
          .cloned()
        else {
          return Err("未找到对应的账号记录".to_string());
        };
        let spec = resolve_provider(&provider_id)
          .ok_or_else(|| "未找到对应的服务配置".to_string())?;
        if !spec.info.enabled {
          return Err("该服务尚未开放应用内嵌".to_string());
        }
        if acc.provider_id.is_cue() && acc.auth_state == AuthState::Authenticated {
          drop(locked);
          return self.refresh_cue_account_status(app, &uuid).await;
        }
        if Self::uses_native_direct_stage(&acc) {
          drop(locked);
          return self.refresh_lightweight_account_status(app, key, true).await;
        }
        if locked.cue_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
          locked.cue_browser_waiting_uuid = None;
        }
        if locked.hark_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
          locked.hark_browser_waiting_uuid = None;
        }
        let was_active = locked
          .active_slot
          .as_ref()
          .is_some_and(|s| s.account_key == key);
        locked.account_page_errors.remove(&key);
        locked.prewarm_failed.remove(&key);
        if let Some(entry) = locked.warm_pool.remove(&key) {
          Self::close_warm_entry(app, entry);
        }
        if was_active {
          self.hide_foreground_slot(app, next_seq, &mut locked).await;
          let app_data_dir = locked.app_data_dir.clone();
          let vid = self.view_counter.fetch_add(1, Ordering::SeqCst);
          Some((acc, app_data_dir, vid))
        } else {
          Self::apply_desktop_layout_locked(app, &locked);
          None
        }
      };

      if let Some((account, app_data_dir, vid)) = action {
        return self
          .open_desktop_session(app, account, app_data_dir, next_seq, vid, false)
          .await;
      }
      return Ok(self.get_snapshot().await);
    }

    #[cfg(not(desktop))]
    {
      let locked = self.inner.lock().await;
      let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .cloned()
      else {
        return Err("未找到对应的账号记录".to_string());
      };
      if acc.provider_id.is_cue() && acc.auth_state == AuthState::Authenticated {
        drop(locked);
        return self.refresh_cue_account_status(app, &uuid).await;
      }
      if Self::uses_native_direct_stage(&acc) {
        drop(locked);
        return self.refresh_lightweight_account_status(app, key, true).await;
      }
      Ok(Self::snapshot_from_locked(&locked))
    }
  }

  pub async fn clear_account_data(
    self: &Arc<Self>,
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
    self.delete_cookie_fallback(&key).await;

    let (was_active, closed_desktop_view, dot_profile_dir) = {
      let mut locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return Err("存在 UUID 归属冲突，请先完成归属裁决".to_string());
      }
      let idx = locked
        .store
        .accounts
        .iter()
        .position(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .ok_or_else(|| "未找到对应的账号记录".to_string())?;

      let active_matches = locked
        .active_slot
        .as_ref()
        .is_some_and(|s| s.account_key == key);
      if active_matches {
        let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.hide_foreground_slot(app, next_seq, &mut locked).await;
      }

      locked.store.accounts[idx].auth_state = AuthState::LoggedOut;
      locked.store.accounts[idx].quota_detail = None;
      locked.store.accounts[idx].quota_text = None;
      locked.store.accounts[idx].quota_percent = None;
      locked.store.accounts[idx].avatar_url = None;
      locked.store.accounts[idx].cookie_expires_at_ms = None;
      locked.store.accounts[idx].cookie_session_only = false;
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
      if !locked.store.pending_cleanup.contains(&key) {
        locked.store.pending_cleanup.push(key.clone());
      }
      locked.persist_metadata()?;

      #[cfg(desktop)]
      let closed = {
        locked.prewarm_failed.remove(&key);
        locked.cookie_checked_at.remove(&key);
        locked.group_context_synced.retain(|(_, k), _| k != &key);
        locked.group_member_context_ids.retain(|(_, k), _| k != &key);
        if let Some(entry) = locked.warm_pool.remove(&key) {
          Self::close_warm_entry(app, entry);
          Self::apply_desktop_layout_locked(app, &locked);
          true
        } else {
          false
        }
      };
      #[cfg(not(desktop))]
      let closed = false;

      let pdir = locked.app_data_dir.join("profiles").join(&uuid);
      (active_matches, closed, pdir)
    };

    if provider_id.is_dot() {
      crate::protocol_dot::clear_oauth_credentials(&dot_profile_dir);
    }

    if closed_desktop_view {
      tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }

    match self.delete_profile_for_key(app, &uuid).await {
      Ok(()) => {
        let snap = {
          let mut locked = self.inner.lock().await;
          locked.store.pending_cleanup.retain(|k| k != &key);
          locked.persist_metadata()?;
          Self::snapshot_from_locked(&locked)
        };
        if was_active {
          return self.switch_account_internal(app, key, false).await;
        }
        Ok(snap)
      }
      Err(err) => {
        let snap = self.get_snapshot().await;
        self.emit_snapshot(app, &snap);
        Err(err)
      }
    }
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn update_app_settings(
    self: &Arc<Self>,
    app: &AppHandle,
    minimize_to_tray: bool,
    raw_shortcut: &str,
    auto_approve: Option<bool>,
    isolate_same_proxy_keep_alive: Option<bool>,
    max_warm_desktop_views: Option<u8>,
    idle_reclaim_mins: Option<u16>,
    silent_sync_interval_mins: Option<u16>,
    enable_protocol_transport: Option<bool>,
    ui_zoom_percent: Option<u16>,
    reply_notification_enabled: Option<bool>,
    reply_sound_enabled: Option<bool>,
    reply_sound_preset: Option<String>,
    reply_sound_volume: Option<u8>,
    reply_sound_custom_name: Option<String>,
    reply_sound_custom_data_url: Option<String>,
    clear_reply_sound_custom: Option<bool>,
    notify_only_when_background: Option<bool>,
    download_directory: Option<String>,
  ) -> Result<ManagerSnapshot, String> {
    let shortcut = raw_shortcut.trim().to_string();
    if shortcut.chars().count() > 80 {
      return Err("全局快捷键长度过长".to_string());
    }

    #[cfg(desktop)]
    let download_directory = download_directory
      .map(|raw| {
        if raw.is_empty() {
          return Ok(None);
        }
        let path = PathBuf::from(raw);
        if !path.is_absolute() || !path.is_dir() {
          return Err("下载目录不可用，请重新选择".to_string());
        }
        Ok(Some(path))
      })
      .transpose()?;
    #[cfg(not(desktop))]
    let _ = download_directory;

    let validated_custom_data = if let Some(raw_data) = reply_sound_custom_data_url {
      let trimmed = raw_data.trim().to_string();
      if trimmed.is_empty() {
        None
      } else if !trimmed.starts_with("data:audio/") {
        return Err("自定义通知音格式不支持，请选择常见音频文件".to_string());
      } else if trimmed.len() > 2_900_000 {
        return Err("自定义通知音文件过大，请选择 2MB 以内的音频".to_string());
      } else {
        Some(trimmed)
      }
    } else {
      None
    };

    let validated_custom_name = reply_sound_custom_name
      .map(|s| s.trim().chars().take(120).collect::<String>())
      .filter(|s| !s.is_empty());

    #[cfg(desktop)]
    let (global_shortcut_active, global_shortcut_error) = {
      let (old_shortcut, old_active) = {
        let locked = self.inner.lock().await;
        (
          locked.store.settings.global_shortcut.clone(),
          locked.global_shortcut_active,
        )
      };
      match Self::apply_global_shortcut_on(app, &shortcut).await {
        Ok(active) => (active, None),
        Err(err) => {
          if old_active && !old_shortcut.trim().is_empty() {
            let _ = Self::apply_global_shortcut_on(app, &old_shortcut).await;
          }
          return Err(err);
        }
      }
    };

    #[cfg(not(desktop))]
    let (global_shortcut_active, global_shortcut_error) = {
      let _ = app;
      (false, None)
    };

    let next_auto_approve = auto_approve.unwrap_or_else(|| self.auto_approve.load(Ordering::SeqCst));

    let (snap, warm_labels, should_trigger_prewarm) = {
      let mut locked = self.inner.lock().await;
      let previous = locked.store.settings.clone();
      let next_isolate = isolate_same_proxy_keep_alive.unwrap_or(previous.isolate_same_proxy_keep_alive);
      let next_max_warm = max_warm_desktop_views
        .map(normalize_max_warm_desktop_views)
        .unwrap_or_else(|| normalize_max_warm_desktop_views(previous.max_warm_desktop_views));
      let next_idle_reclaim = idle_reclaim_mins
        .map(normalize_idle_reclaim_mins)
        .unwrap_or_else(|| normalize_idle_reclaim_mins(previous.idle_reclaim_mins));
      let next_interval = silent_sync_interval_mins
        .map(|v| v.min(120))
        .unwrap_or(previous.silent_sync_interval_mins);
      let next_protocol = enable_protocol_transport.unwrap_or(previous.enable_protocol_transport);
      let next_ui_zoom = ui_zoom_percent
        .map(normalize_ui_zoom_percent)
        .unwrap_or_else(|| normalize_ui_zoom_percent(previous.ui_zoom_percent));
      let next_reply_notif =
        reply_notification_enabled.unwrap_or(previous.reply_notification_enabled);
      let next_reply_sound = reply_sound_enabled.unwrap_or(previous.reply_sound_enabled);
      let next_reply_preset = reply_sound_preset
        .as_deref()
        .map(normalize_reply_sound_preset)
        .unwrap_or_else(|| normalize_reply_sound_preset(&previous.reply_sound_preset));
      let next_reply_volume = reply_sound_volume
        .map(|v| v.min(100))
        .unwrap_or(previous.reply_sound_volume);
      let (next_custom_name, next_custom_data) = if clear_reply_sound_custom.unwrap_or(false) {
        (None, None)
      } else if let Some(data_url) = validated_custom_data {
        let cname = validated_custom_name
          .or_else(|| previous.reply_sound_custom_name.clone())
          .or_else(|| Some("自定义通知音".to_string()));
        (cname, Some(data_url))
      } else {
        (
          previous.reply_sound_custom_name.clone(),
          previous.reply_sound_custom_data_url.clone(),
        )
      };
      let next_notify_bg_only =
        notify_only_when_background.unwrap_or(previous.notify_only_when_background);
      locked.store.settings.minimize_to_tray = minimize_to_tray;
      locked.store.settings.global_shortcut = shortcut;
      locked.store.settings.auto_approve = next_auto_approve;
      locked.store.settings.isolate_same_proxy_keep_alive = next_isolate;
      locked.store.settings.max_warm_desktop_views = next_max_warm;
      locked.store.settings.idle_reclaim_mins = next_idle_reclaim;
      locked.store.settings.silent_sync_interval_mins = next_interval;
      locked.store.settings.enable_protocol_transport = next_protocol;
      locked.store.settings.ui_zoom_percent = next_ui_zoom;
      locked.store.settings.reply_notification_enabled = next_reply_notif;
      locked.store.settings.reply_sound_enabled = next_reply_sound;
      locked.store.settings.reply_sound_preset = next_reply_preset;
      locked.store.settings.reply_sound_volume = next_reply_volume;
      locked.store.settings.reply_sound_custom_name = next_custom_name;
      locked.store.settings.reply_sound_custom_data_url = next_custom_data;
      locked.store.settings.notify_only_when_background = next_notify_bg_only;
      #[cfg(desktop)]
      if let Some(directory) = download_directory {
        locked.store.settings.download_directory = directory;
      }
      if let Err(err) = locked.persist_metadata() {
        locked.store.settings = previous;
        return Err(err);
      }
      #[cfg(desktop)]
      {
        *self.download_directory.write().unwrap() = locked.store.settings.download_directory.clone();
      }
      self.mark_store_dirty();
      #[cfg(desktop)]
      if next_isolate {
        if let Some(active_key) = locked.active_slot.as_ref().map(|s| s.account_key.clone()) {
          Self::evict_same_proxy_group_warm_entries(app, &mut locked, &active_key);
        } else {
          let mut seen_groups: HashSet<(ProviderId, String)> = HashSet::new();
          let needs_auth_members = Self::group_needs_auth_members(&locked);
          let mut entries: Vec<(AccountKey, u64)> = locked
            .warm_pool
            .iter()
            .map(|(k, e)| (k.clone(), e.last_used_ms))
            .collect();
          entries.sort_by_key(|(_, ts)| std::cmp::Reverse(*ts));
          for (k, _) in entries {
            let group = Self::proxy_group_for_key(&locked, &k);
            if !seen_groups.insert(group)
              && locked.in_flight_group_members.get(&k).copied().unwrap_or(0) == 0
              && !needs_auth_members.contains(&k)
            {
              if let Some(entry) = locked.warm_pool.remove(&k) {
                Self::close_warm_entry(app, entry);
              }
            }
          }
        }
      }
      #[cfg(desktop)]
      if next_max_warm < previous.max_warm_desktop_views {
        Self::evict_warm_pool_if_needed(app, &mut locked, None, next_max_warm as usize);
      }
      self.minimize_to_tray.store(minimize_to_tray, Ordering::SeqCst);
      self.auto_approve.store(next_auto_approve, Ordering::SeqCst);
      self.ui_zoom_percent.store(next_ui_zoom, Ordering::SeqCst);
      locked.global_shortcut_active = global_shortcut_active;
      locked.global_shortcut_error = global_shortcut_error;
      #[cfg(desktop)]
      let labels = locked
        .warm_pool
        .values()
        .map(|e| e.webview_label.clone())
        .collect::<Vec<_>>();
      #[cfg(not(desktop))]
      let labels: Vec<String> = Vec::new();
      (
        Self::snapshot_from_locked(&locked),
        labels,
        (previous.isolate_same_proxy_keep_alive && !next_isolate)
          || next_max_warm > previous.max_warm_desktop_views,
      )
    };

    #[cfg(desktop)]
    {
      let sync_js = format!(
        "(() => {{ try {{ window.__maamAutoApprove = {}; if (window.__maamAutoApprove && typeof window.__maamScanAutoApprove === 'function') window.__maamScanAutoApprove(); }} catch (_) {{}} }})()",
        if next_auto_approve { "true" } else { "false" }
      );
      for label in &warm_labels {
        if let Some(wv) = app.get_webview(label) {
          let _ = wv.eval(&sync_js);
        }
      }
      Self::apply_ui_zoom_to_webviews(app, snap.settings.ui_zoom_percent, &warm_labels);
      if should_trigger_prewarm {
        let mgr_prewarm = Arc::clone(self);
        let app_prewarm = app.clone();
        tauri::async_runtime::spawn(async move {
          mgr_prewarm.prewarm_next_cold_account(&app_prewarm).await;
        });
      }
    }
    #[cfg(not(desktop))]
    {
      Self::apply_ui_zoom_to_webviews(app, snap.settings.ui_zoom_percent, &warm_labels);
      let _ = (warm_labels, should_trigger_prewarm);
    }

    if snap.settings.reply_notification_enabled {
      let app_perm = app.clone();
      let _ = tokio::task::spawn_blocking(move || {
        use tauri_plugin_notification::{NotificationExt, PermissionState};
        let notif = app_perm.notification();
        if matches!(
          notif.permission_state(),
          Ok(PermissionState::Prompt | PermissionState::PromptWithRationale)
        ) {
          let _ = notif.request_permission();
        }
      });
    }

    Ok(snap)
  }

  pub async fn reveal_downloaded_file(&self, download_id: u64) -> Result<(), String> {
    #[cfg(desktop)]
    {
      let path = self
        .recent_downloads
        .lock()
        .unwrap()
        .get(&download_id)
        .cloned()
        .ok_or_else(|| "未找到对应的下载文件记录".to_string())?;
      platform::reveal_path_in_file_manager(&path)
    }
    #[cfg(not(desktop))]
    {
      let _ = download_id;
      Err("当前平台不支持打开本地文件夹".to_string())
    }
  }
}
