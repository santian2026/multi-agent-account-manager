use super::*;

impl SessionManager {
  #[allow(clippy::too_many_arguments)]
  pub(super) async fn try_protocol_member_turn(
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
  ) -> Option<Option<String>> {
    let base_key = base_account_key(member_key);
    enum SetupAbort {
      Fallback,
      MobileError(String),
    }
    let setup = {
      let locked = self.inner.lock().await;
      match Self::find_group_member_account_locked(&locked, member_key) {
        None => Err(if cfg!(not(desktop)) {
          SetupAbort::MobileError("未找到群聊成员账号".to_string())
        } else {
          SetupAbort::Fallback
        }),
        Some(acc) => {
          if !locked.store.settings.enable_protocol_transport
            && !acc.lightweight_chat
            && !member_key.provider_id.is_cue()
            && !member_key.provider_id.is_xiaodou()
          {
            Err(if cfg!(not(desktop)) {
              SetupAbort::MobileError(
                "请先在设置中开启「协议直连」，移动端群聊仅支持协议直连".to_string(),
              )
            } else {
              SetupAbort::Fallback
            })
          } else {
            let Some(spec) = resolve_provider(&member_key.provider_id) else {
              return None;
            };
            match Self::resolve_account_effective_proxy(&locked.store, acc) {
              Err(err) => Err(if cfg!(not(desktop)) {
                SetupAbort::MobileError(format!("代理配置未就绪：{err}"))
              } else {
                SetupAbort::Fallback
              }),
              Ok(proxy) => {
                let group_opt = locked.store.group_chats.iter().find(|g| g.id == group_id);
                let bound = group_opt
                  .and_then(|g| g.thread_bindings.iter().find(|tb| &tb.member == member_key))
                  .map(|tb| tb.thread_url.clone())
                  .or_else(|| {
                    if !member_key.provider_id.is_cue() {
                      return None;
                    }
                    let aid = cue_role_uid_from_key(member_key).or_else(|| {
                      group_opt
                        .and_then(|g| g.member_roles.iter().find(|mr| &mr.member == member_key))
                        .and_then(|mr| mr.cue_agent_uid.as_deref())
                    })?;
                    acc
                      .cue_agents
                      .iter()
                      .find(|p| p.agent_uid == aid)
                      .map(|p| format!("https://cue.im/chat/{}", p.session_uid))
                  });
                Ok((true, proxy, acc.timezone.clone(), spec.info.entry_url, bound))
              }
            }
          }
        }
      }
    };
    let (enabled, proxy_url, timezone, entry_url, bound_thread_url) = match setup {
      Ok(val) => val,
      Err(SetupAbort::Fallback) => return None,
      Err(SetupAbort::MobileError(msg)) => {
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Error,
            None,
            Some(Some(msg)),
            true,
          )
          .await;
        return Some(None);
      }
    };
    if !enabled {
      return None;
    }
    let await_dispatch = member_key.provider_id.is_dot() && {
      let locked = self.inner.lock().await;
      locked.store.group_chats.iter().find(|group| group.id == group_id)
        .and_then(|group| group.messages.iter().find(|message| message.id == msg_id))
        .and_then(|message| message.task.as_ref())
        .is_some_and(|task| task.await_dispatch)
    };

    let inlined_stage = match attachment {
      Some(att) => {
        if let Some(fb) = fallback_stage_instruction.filter(|s| !s.trim().is_empty()) {
          Some(fb.to_string())
        } else {
          let clipped: String = att.content.trim().chars().take(6000).collect();
          let header = stage_instruction.unwrap_or("请完整阅读以下附加资料并给出回答：");
          Some(format!("{header}\n\n[{}]\n{clipped}", att.filename))
        }
      }
      None => stage_instruction.map(ToString::to_string),
    };

    let Some((_, _, base_prompt, fingerprint, context_ids)) = self
      .build_turn_prompt_for_member(
        group_id,
        member_key,
        0,
        msg_id,
        user_msg_id,
        raw_user_content,
        inlined_stage.as_deref(),
        hop_depth,
      )
      .await
    else {
      return None;
    };
    let followup_atts = crate::desktop_tools::take_group_followup_attachments(msg_id);
    let user_uploads: Vec<crate::protocol_client::DirectUploadAttachment> = if !followup_atts.is_empty() {
      followup_atts
    } else {
      let should_attach_uploads = self
        .should_attach_user_uploads_for_msg(group_id, msg_id, hop_depth, attachment.is_some())
        .await;
      if should_attach_uploads {
        self
          .load_user_turn_attachments(group_id, user_msg_id)
          .await
          .into_iter()
          .map(|(att, _)| att)
          .collect()
      } else {
        Vec::new()
      }
    };
    let prompt = if !user_uploads.is_empty()
      && !member_key.provider_id.is_hark()
      && !member_key.provider_id.is_muse()
    {
      let notes = user_uploads
        .iter()
        .map(|u| format!("[用户附件: {} ({}, {} bytes)]", u.name, u.mime_type, u.size))
        .collect::<Vec<_>>()
        .join("\n");
      format!("{}\n\n{notes}", base_prompt.trim())
    } else {
      base_prompt
    };
    if prompt.trim().is_empty() && user_uploads.is_empty() {
      #[cfg(not(desktop))]
      {
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Error,
            None,
            Some(Some(
              "消息内容为空或附件未能读取，请重新选择附件后发送".to_string(),
            )),
            true,
          )
          .await;
        return Some(None);
      }
      #[cfg(desktop)]
      return None;
    }

    let Ok(url) = Url::parse(&entry_url) else {
      return None;
    };
    let _ = &url;

    let dot_profile_dir = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.join("profiles").join(&base_key.uuid)
    };
    let cookie_header = self
      .read_protocol_cookie_header_for_key(app, &base_key)
      .await
      .unwrap_or_default();

    let missing_member_auth = if member_key.provider_id.is_dot() {
      !crate::protocol_dot::has_oauth_credentials(&dot_profile_dir)
        && !crate::protocol_dot::has_dot_auth_cookie(&cookie_header)
    } else {
      cookie_header.trim().is_empty()
        || (member_key.provider_id.is_xiaodou()
          && crate::protocol_xiaodou::extract_xiaodou_session(&cookie_header).is_none())
    };
    if missing_member_auth {
      if cfg!(not(desktop))
        || member_key.provider_id.is_cue()
        || member_key.provider_id.is_xiaodou()
        || member_key.provider_id.is_dot()
      {
        let msg = if member_key.provider_id.is_cue() {
          "未读取到 Cue 登录凭据，请重新授权"
        } else if member_key.provider_id.is_dot() {
          "请先在 Dot 账号页完成系统浏览器 OpenAI 授权"
        } else if member_key.provider_id.is_xiaodou() {
          "未读取到小豆登录 Cookie，请重新登录或导入 Cookie"
        } else if member_key.provider_id.is_muse() {
          "未读取到 Muse 登录 Cookie，请重新登录或同步登录态"
        } else if member_key.provider_id.is_hark() {
          "未读取到 Hark 登录 Cookie，请重新登录或同步登录态"
        } else {
          "未读取到账号登录 Cookie，请重新登录或同步登录态"
        };
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::NeedsAuth,
            None,
            Some(Some(msg.to_string())),
            true,
          )
          .await;
        return Some(None);
      }
      return None;
    }

    self
      .update_group_message_state(
        app,
        group_id,
        msg_id,
        GroupReplyStatus::Sending,
        None,
        None,
        false,
      )
      .await;

    let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let mgr_prog = Arc::clone(self);
    let app_prog = app.clone();
    let gid_prog = group_id.to_string();
    let mid_prog = msg_id.to_string();
    let fwd_handle = tauri::async_runtime::spawn(async move {
      while let Some(partial) = prog_rx.recv().await {
        let _ = mgr_prog
          .update_group_message_state(
            &app_prog,
            &gid_prog,
            &mid_prog,
            GroupReplyStatus::Streaming,
            Some(partial),
            None,
            false,
          )
          .await;
      }
    });

    let turn_started_ms = now_ms();
    let mut cue_followup_meta: Option<(Option<String>, Option<String>)> = None;
    let mut dot_followup_meta: Option<crate::protocol_dot::DotFollowupMeta> = None;
    let mut dot_complete = true;
    let checkpoint = |unconfirmed: bool| -> futures_util::future::BoxFuture<'_, Result<(), String>> {
      Box::pin(self.store_group_submission(
        group_id, msg_id, None, unconfirmed, unconfirmed.then_some(prompt.as_str()),
      ))
    };
    let initial_outcome = if member_key.provider_id.is_hark() {
      crate::protocol_hark::send_and_poll_reply(
        proxy_url.as_ref(),
        &cookie_header,
        timezone.as_deref(),
        &prompt,
        &user_uploads,
        bound_thread_url.as_deref(),
        Some(prog_tx.clone()),
        Some(&checkpoint),
      )
      .await
    } else if member_key.provider_id.is_cue() {
      self.cancel_group_cue_watcher_for_account(&base_key.uuid);
      let cue_lock = {
        let mut locks = self.cue_account_turn_locks.lock().unwrap();
        Arc::clone(
          locks
            .entry(base_key.uuid.clone())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
        )
      };
      let _cue_guard = cue_lock.lock().await;
      match crate::protocol_cue::send_and_stream_reply_with_meta(
        proxy_url.as_ref(),
        &cookie_header,
        timezone.as_deref(),
        &prompt,
        bound_thread_url.as_deref(),
        None,
        Some(prog_tx.clone()),
        Some(&checkpoint),
      )
      .await
      {
        crate::protocol_client::ProtocolOutcome::Ok(res) => {
          cue_followup_meta = Some((res.last_event_id, res.assistant_remote_id));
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
    } else if member_key.provider_id.is_xiaodou() {
      crate::protocol_xiaodou::send_and_stream_reply(
        proxy_url.as_ref(),
        &cookie_header,
        &prompt,
        false,
        Some(prog_tx.clone()),
        Some(&checkpoint),
      )
      .await
    } else if member_key.provider_id.is_dot() {
      self.cancel_dot_watcher(&format!("group:{group_id}:{msg_id}:{}", base_key.uuid));
      let dot_prompt = if await_dispatch {
        crate::group_orchestrator::dot_dispatch_instruction(&prompt)
      } else {
        prompt.clone()
      };
      let checkpoint = |receipt| -> futures_util::future::BoxFuture<'_, Result<(), String>> {
        Box::pin(self.store_group_submission(group_id, msg_id, receipt, true, None))
      };
      let result = crate::protocol_dot::send_and_stream_reply_with_meta(
        &dot_profile_dir,
        proxy_url.as_ref(),
        &cookie_header,
        &dot_prompt,
        bound_thread_url.as_deref(),
        Some(prog_tx.clone()),
        Some(&checkpoint),
        await_dispatch,
      ).await;
      match result {
        crate::protocol_client::ProtocolOutcome::Ok(res) => {
          dot_complete = res.complete;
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
      self
        .send_muse_protocol_with_tracking(
          &base_key,
          proxy_url.as_ref(),
          &cookie_header,
          &prompt,
          &user_uploads,
          Some(prog_tx.clone()),
          Some(&checkpoint),
          false,
        )
        .await
    };
    let outcome = auto_resolve_protocol_approvals(
      &member_key.provider_id,
      proxy_url.as_ref(),
      &cookie_header,
      bound_thread_url.as_deref(),
      &self.auto_approve,
      true,
      initial_outcome,
      Some(prog_tx),
    )
    .await;
    let _ = fwd_handle.await;

    match outcome {
      crate::protocol_client::ProtocolOutcome::Ok(reply) => {
        eprintln!(
          "[protocol] {:?} {} -> Ok (text_len={}, media={})",
          member_key.provider_id,
          member_key.uuid,
          reply.text.chars().count(),
          reply.media.len()
        );
        let reply_thread_url = reply.thread_url.clone();
        if let Some(new_thread_url) = reply.thread_url {
          self
            .save_group_thread_url_binding(app, group_id, member_key, new_thread_url)
            .await;
        }
        if member_key.provider_id.is_dot()
          && (!dot_complete || reply.text.trim().is_empty()
            || (await_dispatch && !crate::group_orchestrator::has_complete_dispatch(&reply.text)))
        {
          self.update_group_message_state(
            app, group_id, msg_id, GroupReplyStatus::Error, Some(reply.text),
            Some(Some(if await_dispatch {
              "派单超时，重试时会先同步原请求"
            } else {
              "原请求尚未返回回复，重试时会先同步原请求"
            }.to_string())), true,
          ).await;
          return Some(None);
        }
        self
          .record_group_context_delivery(group_id, member_key, msg_id, 0, fingerprint, context_ids)
          .await;
        if let Some((_, Some(ref remote_aid))) = cue_followup_meta {
          let mut locked = self.inner.lock().await;
          if let Some(g) = locked.store.group_chats.iter_mut().find(|g| g.id == group_id) {
            if let Some(m) = g.messages.iter_mut().find(|m| m.id == msg_id) {
              m.remote_id = Some(remote_aid.clone());
            }
          }
        }
        if let Some(ref dmeta) = dot_followup_meta {
          if dmeta.initial_remote_ids.len() == 1 {
            let mut locked = self.inner.lock().await;
            if let Some(g) = locked.store.group_chats.iter_mut().find(|g| g.id == group_id) {
              if let Some(m) = g.messages.iter_mut().find(|m| m.id == msg_id) {
                m.remote_id = Some(dmeta.initial_remote_ids[0].clone());
              }
            }
          }
        }
        let (clean_text, cached_media) = self
          .process_reply_text_and_media(
            reply.text,
            reply.media,
            &member_key.provider_id,
            proxy_url.as_ref(),
            &cookie_header,
          )
          .await;
        if !cached_media.is_empty() {
          self
            .update_group_message_media(app, group_id, msg_id, cached_media)
            .await;
        }
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Done,
            Some(clean_text.clone()),
            Some(None),
            true,
          )
          .await;
        if member_key.provider_id.is_cue() {
          let (last_eid, asst_rid) = cue_followup_meta.unwrap_or((None, None));
          self.spawn_group_cue_followup_watcher(
            app,
            group_id.to_string(),
            member_key.clone(),
            base_key.uuid.clone(),
            msg_id.to_string(),
            reply_thread_url.or(bound_thread_url),
            last_eid,
            asst_rid,
            turn_started_ms,
            proxy_url.clone(),
            cookie_header.clone(),
            timezone.clone(),
            hop_depth,
          );
          let mgr_q = Arc::clone(self);
          let app_q = app.clone();
          let uuid_q = base_key.uuid.clone();
          tauri::async_runtime::spawn(async move {
            let _ = mgr_q.refresh_cue_account_status(&app_q, &uuid_q).await;
          });
        } else if member_key.provider_id.is_dot() && !await_dispatch {
          if let Some(dmeta) = dot_followup_meta {
            if crate::desktop_tools::parse_desktop_action_blocks(&clean_text).is_empty() {
              self.spawn_group_dot_followup_watcher(
                app,
                group_id.to_string(),
                member_key.clone(),
                base_key.uuid.clone(),
                msg_id.to_string(),
                user_msg_id.to_string(),
                raw_user_content.to_string(),
                dot_profile_dir.clone(),
                proxy_url.clone(),
                cookie_header.clone(),
                hop_depth,
                dmeta,
              );
            }
          }
        } else if member_key.provider_id.is_xiaodou() {
          let mgr_q = Arc::clone(self);
          let app_q = app.clone();
          let key_q = member_key.clone();
          tauri::async_runtime::spawn(async move {
            let _ = mgr_q.refresh_lightweight_account_status(&app_q, key_q, false).await;
          });
        }
        Some(Some(clean_text))
      }
      crate::protocol_client::ProtocolOutcome::NeedsAuth(reason) => {
        if member_key.provider_id.is_dot() {
          let _ = self.store_group_submission(group_id, msg_id, None, false, None).await;
        }
        self.invalidate_windows_protocol_cookie_cache(&base_key);
        eprintln!(
          "[protocol] {:?} {} -> NeedsAuth: {}",
          member_key.provider_id, member_key.uuid, reason
        );
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::NeedsAuth,
            None,
            Some(Some(reason)),
            true,
          )
          .await;
        Some(None)
      }
      crate::protocol_client::ProtocolOutcome::NeedsApproval {
        partial_text,
        thread_url,
        approval,
      } => {
        if let Some(new_thread_url) = thread_url {
          self
            .save_group_thread_url_binding(app, group_id, member_key, new_thread_url)
            .await;
        }
        let partial_opt = if partial_text.trim().is_empty() {
          None
        } else {
          Some(partial_text)
        };
        self
          .update_group_message_approval_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::WaitingApproval,
            partial_opt,
            Some(None),
            Some(Some(approval)),
            true,
          )
          .await;
        Some(None)
      }
      crate::protocol_client::ProtocolOutcome::FallbackWebView(reason) => {
        eprintln!(
          "[protocol] {:?} {} -> FallbackWebView: {}",
          member_key.provider_id, member_key.uuid, reason
        );
        let submission_unconfirmed = {
          let locked = self.inner.lock().await;
          locked.store.group_chats.iter().find(|group| group.id == group_id)
            .and_then(|group| group.messages.iter().find(|message| message.id == msg_id))
            .and_then(|message| message.task.as_ref())
            .is_some_and(|task| task.submission_unconfirmed)
        };
        if submission_unconfirmed
          || cfg!(not(desktop))
          || member_key.provider_id.is_cue()
          || member_key.provider_id.is_xiaodou()
          || member_key.provider_id.is_dot()
        {
          self
            .update_group_message_state(
              app,
              group_id,
              msg_id,
              GroupReplyStatus::Error,
              None,
              Some(Some(reason)),
              true,
            )
            .await;
          return Some(None);
        }
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Queued,
            None,
            Some(None),
            false,
          )
          .await;
        None
      }
    }
  }

  #[cfg(desktop)]
  pub async fn run_protocol_smoke_test(&self, app: &AppHandle) {
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let only_cue = std::env::var("MAAM_PROTOCOL_SMOKE_TEST").as_deref() == Ok("cue");
    let targets = {
      let locked = self.inner.lock().await;
      let mut picked = Vec::new();
      let range = if only_cue { 1..2 } else { 0..5 };
      for idx_p in range {
        if let Some(acc) = locked.store.accounts.iter().find(|a| {
          a.auth_state == AuthState::Authenticated
            && match idx_p {
              0 => a.provider_id.is_hark(),
              1 => a.provider_id.is_cue(),
              2 => a.provider_id.is_xiaodou(),
              3 => a.provider_id.is_dot(),
              _ => a.provider_id.is_muse(),
            }
        }) {
          if let Some(spec) = resolve_provider(&acc.provider_id) {
            let proxy = Self::resolve_account_effective_proxy(&locked.store, acc).ok().flatten();
            picked.push((
              acc.provider_id.clone(),
              acc.uuid.clone(),
              acc.alias.clone(),
              acc.timezone.clone(),
              proxy,
              spec.info.entry_url,
            ));
          }
        }
      }
      picked
    };

    eprintln!("[smoke] found {} authenticated targets", targets.len());
    for (pid, uuid, alias, tz, proxy, entry_url) in targets {
      let Ok(url) = Url::parse(&entry_url) else { continue };
      #[cfg(not(target_os = "macos"))]
      let _ = &url;
      let cookie_header = {
        #[cfg(target_os = "macos")]
        {
          let Ok(u) = Uuid::parse_str(&uuid) else { continue };
          platform::read_macos_cookies_for_url(app, u, url)
            .await
            .map(|(h, _)| h)
            .unwrap_or_default()
        }
        #[cfg(not(target_os = "macos"))]
        {
          String::new()
        }
      };
      eprintln!(
        "[smoke] testing {:?} '{}' cookie_len={} proxy={:?}",
        pid,
        alias,
        cookie_header.len(),
        proxy.as_ref().map(|u| u.as_str())
      );
      if pid.is_hark() {
        let sess = crate::protocol_hark::check_session(proxy.as_ref(), &cookie_header).await;
        eprintln!("[smoke] hark check_session => {:?}", sess);
        let reply = crate::protocol_hark::send_and_poll_reply(
          proxy.as_ref(),
          &cookie_header,
          tz.as_deref(),
          "请只回复两个字母：OK",
          &[],
          None,
          None,
          None,
        )
        .await;
        eprintln!("[smoke] hark send_and_poll_reply => {:?}", reply);
      } else if pid.is_cue() {
        let cookie_all = {
          #[cfg(target_os = "macos")]
          {
            let Ok(u) = Uuid::parse_str(&uuid) else { continue };
            platform::read_macos_cookie_specs_for_hosts(
              app,
              u,
              vec!["cue.im".into(), "manus.im".into(), "api.manus.im".into()],
            )
            .await
            .map(|specs| {
              specs
                .into_iter()
                .filter(|c| !c.name.trim().is_empty())
                .map(|c| format!("{}={}", c.name.trim(), c.value))
                .collect::<Vec<_>>()
                .join("; ")
            })
            .unwrap_or_default()
          }
          #[cfg(not(target_os = "macos"))]
          {
            cookie_header.clone()
          }
        };
        let sess = crate::protocol_cue::check_session(proxy.as_ref(), &cookie_all).await;
        eprintln!("[smoke] cue check_session => {:?}", sess);
        let reply = crate::protocol_cue::send_and_stream_reply(
          proxy.as_ref(),
          &cookie_all,
          tz.as_deref(),
          "请只回复两个字母：OK",
          None,
          None,
        )
        .await;
        eprintln!("[smoke] cue send_and_stream_reply => {:?}", reply);
      } else if pid.is_xiaodou() {
        let key_xd = AccountKey {
          provider_id: pid.clone(),
          uuid: uuid.clone(),
        };
        let cookie_all = self
          .read_xiaodou_cookie_header_for_key(app, &key_xd)
          .await
          .unwrap_or(cookie_header);
        let st = crate::protocol_xiaodou::fetch_account_status(proxy.as_ref(), &cookie_all).await;
        eprintln!("[smoke] xiaodou status => {:?}", st);
        let reply = crate::protocol_xiaodou::send_and_stream_reply(
          proxy.as_ref(),
          &cookie_all,
          "请只回复两个字母：OK",
          false,
          None,
          None,
        )
        .await;
        eprintln!("[smoke] xiaodou send_and_stream_reply => {:?}", reply);
      } else if pid.is_dot() {
        let dot_pdir = {
          let locked = self.inner.lock().await;
          locked.app_data_dir.join("profiles").join(&uuid)
        };
        let sess = crate::protocol_dot::resolve_session_info(&dot_pdir, proxy.as_ref(), &cookie_header).await;
        eprintln!("[smoke] dot resolve_session_info => {:?}", sess);
        let reply = crate::protocol_dot::send_and_stream_reply_with_profile(
          &dot_pdir,
          proxy.as_ref(),
          &cookie_header,
          "请只回复两个字母：OK",
          None,
          None,
        )
        .await;
        eprintln!("[smoke] dot send_and_stream_reply => {:?}", reply);
      } else {
        let auth = crate::protocol_muse::auth_check(proxy.as_ref(), &cookie_header).await;
        eprintln!("[smoke] muse auth_check => {:?}", auth);
        let reply = crate::protocol_muse::send_and_stream_reply(
          proxy.as_ref(),
          &cookie_header,
          "请只回复两个字母：OK",
          &[],
          None,
        )
        .await;
        eprintln!("[smoke] muse send_and_stream_reply => {:?}", reply);
      }
    }
    eprintln!("[smoke] done, exiting");
    app.exit(0);
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn run_group_member_turn(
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
  ) -> Option<String> {
    self
      .run_group_member_turn_inner(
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
        true,
      )
      .await
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn run_group_member_turn_inner(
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
    allow_read_followup: bool,
  ) -> Option<String> {
    let transport = {
      let mut locked = self.inner.lock().await;
      let message = locked.store.group_chats.iter_mut().find(|group| group.id == group_id)?
        .messages.iter_mut().find(|message| message.id == msg_id)?;
      if message.task.is_none() {
        let mut task = GroupReplyTask::new(user_msg_id, raw_user_content, GroupTaskKind::Reply);
        task.instruction = stage_instruction.map(str::to_owned);
        task.fallback_instruction = fallback_stage_instruction.map(str::to_owned);
        task.attachment = attachment.cloned();
        message.task = Some(Box::new(task));
      }
      Self::resolve_member_transport_locked(&locked, member_key).await
    };

    let transport = match transport {
      Ok(t) => t,
      Err(err) => {
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Error,
            None,
            Some(Some(err)),
            true,
          )
          .await;
        return None;
      }
    };

    let member_guard = if matches!(&transport, ResolvedMemberTransport::WebView { .. }) {
      let member_lock = {
        let mut locked = self.inner.lock().await;
        Arc::clone(locked.group_member_locks.entry(base_account_key(member_key)).or_default())
      };
      Some(member_lock.lock_owned().await)
    } else {
      None
    };
    let reply_opt = match transport {
      ResolvedMemberTransport::WebView { .. } => {
        let mut proto_done: Option<Option<String>> = None;
        if member_key.provider_id.is_hark()
          || member_key.provider_id.is_muse()
          || member_key.provider_id.is_cue()
          || member_key.provider_id.is_xiaodou()
          || member_key.provider_id.is_dot()
        {
          proto_done = self
            .try_protocol_member_turn(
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
            .await;
          if proto_done.is_none() && (member_key.provider_id.is_cue() || member_key.provider_id.is_xiaodou()) {
            let msg = if member_key.provider_id.is_cue() {
              "Cue 原生协议调用未能启动，请检查账号凭据后重试"
            } else {
              "小豆原生协议调用未能启动，请检查账号 Cookie 后重试"
            };
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::Error,
                None,
                Some(Some(msg.to_string())),
                true,
              )
              .await;
            proto_done = Some(None);
          }
        }
        if let Some(res) = proto_done {
          res
        } else {
          #[cfg(desktop)]
          {
            {
              let mut locked = self.inner.lock().await;
              *locked
                .in_flight_group_members
                .entry(member_key.clone())
                .or_insert(0) += 1;
              Self::apply_desktop_layout_locked(app, &locked);
            }
            let reply = if let Ok(_permit) = Arc::clone(&self.group_worker_semaphore).acquire_owned().await {
              self
                .execute_webview_member_turn(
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
            } else {
              None
            };

            {
              let mut locked = self.inner.lock().await;
              if let Some(cnt) = locked.in_flight_group_members.get_mut(member_key) {
                *cnt = cnt.saturating_sub(1);
                if *cnt == 0 {
                  locked.in_flight_group_members.remove(member_key);
                }
              }
              if let Some(entry) = locked.warm_pool.get_mut(member_key) {
                entry.last_used_ms = now_ms();
              }
              Self::apply_desktop_layout_locked(app, &locked);
            }
            reply
          }
          #[cfg(not(desktop))]
          {
            let _ = (fallback_stage_instruction, attachment);
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::Error,
                None,
                Some(Some("移动端群聊仅支持协议直连成员（Muse / Hark / Cue / 小豆 / Dot）或 OpenAI API 成员，当前账号暂不支持移动端后台网页发送".to_string())),
                true,
              )
              .await;
            None
          }
        }
      }
      ResolvedMemberTransport::OpenAiApi { agent }
      | ResolvedMemberTransport::LocalCli { agent } => {
        self
          .execute_external_member_turn(
            app,
            group_id,
            member_key,
            &agent,
            msg_id,
            user_msg_id,
            raw_user_content,
            stage_instruction,
            hop_depth,
          )
          .await
      }
    };
    drop(member_guard);

    if let Some(ref reply_text) = reply_opt {
      if let Some(followup_prompt) = self
        .process_ai_note_actions_for_group(
          app,
          group_id,
          msg_id,
          reply_text,
          raw_user_content,
          allow_read_followup,
        )
        .await
      {
        if allow_read_followup {
          if let Some(followup_msg_id) = self
            .append_group_note_followup_message(app, group_id, msg_id, member_key, hop_depth)
            .await
          {
            let followup_res = Box::pin(self.run_group_member_turn_inner(
              app,
              group_id,
              member_key,
              &followup_msg_id,
              user_msg_id,
              raw_user_content,
              Some(followup_prompt.as_str()),
              None,
              None,
              hop_depth,
              false,
            ))
            .await;
            if followup_res.is_some() {
              return followup_res;
            }
          }
        }
      }
      if !member_key.provider_id.is_external() {
        if let Some((followup_prompt, followup_atts, aborted)) = self
          .process_desktop_actions_for_group(app, group_id, member_key, msg_id, reply_text)
          .await
        {
          if aborted {
            let combined = format!("{reply_text}\n\n---\n{followup_prompt}");
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::Done,
                Some(combined),
                Some(None),
                true,
              )
              .await;
          } else if let Some(followup_msg_id) = self
            .append_group_desktop_followup_message(
              app,
              group_id,
              msg_id,
              member_key,
              hop_depth,
              "已执行桌面操作，等待继续…",
            )
            .await
          {
            crate::desktop_tools::push_group_followup_attachments(
              followup_msg_id.clone(),
              followup_atts,
            );
            let followup_res = Box::pin(self.run_group_member_turn_inner(
              app,
              group_id,
              member_key,
              &followup_msg_id,
              user_msg_id,
              raw_user_content,
              Some(followup_prompt.as_str()),
              None,
              None,
              hop_depth,
              allow_read_followup,
            ))
            .await;
            if followup_res.is_some() {
              return followup_res;
            }
          }
        }
      }
    }

    reply_opt
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn execute_external_member_turn(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    member_key: &AccountKey,
    agent: &ExternalAgentRecord,
    msg_id: &str,
    user_msg_id: &str,
    raw_user_content: &str,
    stage_instruction: Option<&str>,
    hop_depth: u8,
  ) -> Option<String> {
    if !self
      .update_group_message_state(
        app,
        group_id,
        msg_id,
        GroupReplyStatus::Sending,
        None,
        Some(None),
        false,
      )
      .await
    {
      return None;
    }

    let Some((system_section, user_section, full_prompt, _, _)) = self
      .build_turn_prompt_for_member(
        group_id,
        member_key,
        0,
        msg_id,
        user_msg_id,
        raw_user_content,
        stage_instruction,
        hop_depth,
      )
      .await
    else {
      return None;
    };

    let should_attach_uploads = self
      .should_attach_user_uploads_for_msg(group_id, msg_id, hop_depth, false)
      .await;
    let user_uploads_with_paths = if should_attach_uploads {
      self.load_user_turn_attachments(group_id, user_msg_id).await
    } else {
      Vec::new()
    };

    if !self
      .update_group_message_state(
        app,
        group_id,
        msg_id,
        GroupReplyStatus::Streaming,
        None,
        Some(None),
        false,
      )
      .await
    {
      return None;
    }

    let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let mgr_prog = Arc::clone(self);
    let app_prog = app.clone();
    let gid_prog = group_id.to_string();
    let mid_prog = msg_id.to_string();
    let fwd_handle = tauri::async_runtime::spawn(async move {
      while let Some(partial) = prog_rx.recv().await {
        let _ = mgr_prog
          .update_group_message_state(
            &app_prog,
            &gid_prog,
            &mid_prog,
            GroupReplyStatus::Streaming,
            Some(partial),
            None,
            false,
          )
          .await;
      }
    });

    #[cfg_attr(not(desktop), allow(unused_variables))]
    let (cu_settings, mcp_servers) = {
      let guard = self.inner.lock().await;
      (
        guard.store.settings.computer_use.clone(),
        guard.store.settings.mcp_servers.clone(),
      )
    };
    let result = match agent.kind {
      ExternalAgentKind::OpenaiApi => {
        let uploads_only: Vec<crate::protocol_client::DirectUploadAttachment> = user_uploads_with_paths
          .iter()
          .map(|(att, _)| att.clone())
          .collect();
        #[cfg(desktop)]
        if agent.enable_computer_use && cu_settings.enabled {
          let app_prog_ev = app.clone();
          let agent_name_ev = agent.name.clone();
          let prog_tx_loop = prog_tx.clone();
          let mgr_ap = Arc::clone(self);
          let app_ap = app.clone();
          let gid_ap = group_id.to_string();
          let mid_ap = msg_id.to_string();
          let loop_res = group_transport::execute_openai_computer_use_loop(
            agent,
            &system_section,
            &user_section,
            &uploads_only,
            &cu_settings,
            &mcp_servers,
            move |step, max_steps, action, partial| {
              let _ = app_prog_ev.emit(
                "desktop-control-progress",
                crate::desktop_tools::DesktopControlProgress {
                  active: true,
                  step,
                  max_steps,
                  action,
                  target_name: agent_name_ev.clone(),
                },
              );
              if !partial.trim().is_empty() {
                let _ = prog_tx_loop.send(partial);
              }
            },
            move |req| {
              let mgr_in = Arc::clone(&mgr_ap);
              let app_in = app_ap.clone();
              let gid_in = gid_ap.clone();
              let mid_in = mid_ap.clone();
              Box::pin(async move {
                let rx =
                  crate::desktop_tools::register_approval_waiter(req.approval_id.clone());
                let _ = mgr_in
                  .update_group_message_approval_state(
                    &app_in,
                    &gid_in,
                    &mid_in,
                    GroupReplyStatus::WaitingApproval,
                    None,
                    Some(None),
                    Some(Some(req)),
                    true,
                  )
                  .await;
                Ok(rx.await.unwrap_or_else(|_| "deny".to_string()))
              })
            },
          )
          .await;
          let _ = app.emit(
            "desktop-control-progress",
            crate::desktop_tools::DesktopControlProgress {
              active: false,
              step: 0,
              max_steps: 0,
              action: String::new(),
              target_name: String::new(),
            },
          );
          loop_res
        } else {
          group_transport::execute_openai_api_turn_with_attachments(
            agent,
            &system_section,
            &user_section,
            &uploads_only,
            |partial| {
              let _ = prog_tx.send(partial);
            },
          )
          .await
        }
        #[cfg(not(desktop))]
        {
          let _ = &cu_settings;
          group_transport::execute_openai_api_turn_with_attachments(
            agent,
            &system_section,
            &user_section,
            &uploads_only,
            |partial| {
              let _ = prog_tx.send(partial);
            },
          )
          .await
        }
      }
      ExternalAgentKind::LocalCli => {
        #[cfg(desktop)]
        {
          let cli_prompt = if user_uploads_with_paths.is_empty() {
            full_prompt
          } else {
            let file_notes = user_uploads_with_paths
              .iter()
              .map(|(att, path)| {
                format!(
                  "[用户附加本地文件: {} ({}, {})]",
                  path.display(),
                  att.name,
                  att.mime_type
                )
              })
              .collect::<Vec<_>>()
              .join("\n");
            format!("{full_prompt}\n\n{file_notes}")
          };
          group_transport::execute_local_cli_turn(agent, &cli_prompt, |partial| {
            let _ = prog_tx.send(partial);
          })
          .await
        }
        #[cfg(not(desktop))]
        {
          let _ = (&full_prompt, &user_uploads_with_paths);
          Err("移动端暂不支持本地 CLI 成员".to_string())
        }
      }
    };

    drop(prog_tx);
    let _ = fwd_handle.await;

    match result {
      Ok(final_text) => {
        let dummy_pid = ProviderId::parse("api").unwrap_or_else(ProviderId::muse);
        let (clean_text, ext_media) = self
          .process_reply_text_and_media(final_text, Vec::new(), &dummy_pid, None, "")
          .await;
        if !ext_media.is_empty() {
          self
            .update_group_message_media(app, group_id, msg_id, ext_media)
            .await;
        }
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Done,
            Some(clean_text.clone()),
            Some(None),
            true,
          )
          .await;
        Some(clean_text)
      }
      Err(err_msg) => {
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Error,
            None,
            Some(Some(err_msg)),
            true,
          )
          .await;
        None
      }
    }
  }

  #[cfg(desktop)]
  pub(super) async fn wake_and_settle_group_webview(wv: &tauri::Webview) {
    let wake_js = r#"(() => {
      try {
        window.dispatchEvent(new Event('focus'));
        document.dispatchEvent(new Event('visibilitychange'));
        window.dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true }));
        const txt = (document.body && document.body.innerText) || '';
        const connecting = /(?:正在连接|连接中|正在预热|预热中|正在启动|初始化中|Connecting|Reconnecting|Warming up|Starting|离线|重连中)/i.test(txt.slice(0, 900));
        return JSON.stringify({ connecting });
      } catch (_) {
        return JSON.stringify({ connecting: false });
      }
    })()"#;
    let first = Self::eval_json_callback(wv, wake_js).await;
    tokio::time::sleep(std::time::Duration::from_millis(380)).await;
    if first
      .and_then(|v| v.get("connecting").and_then(|b| b.as_bool()))
      .unwrap_or(false)
    {
      for _ in 0..18 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let still = Self::eval_json_callback(wv, wake_js)
          .await
          .and_then(|v| v.get("connecting").and_then(|b| b.as_bool()))
          .unwrap_or(false);
        if !still {
          break;
        }
      }
    }
  }

  #[cfg(desktop)]
  pub(super) async fn discard_hung_group_webview(&self, app: &AppHandle, group_id: &str, key: &AccountKey) {
    let mut locked = self.inner.lock().await;
    locked
      .group_context_synced
      .remove(&(group_id.to_string(), key.clone()));
    if locked.active_slot.as_ref().map(|s| &s.account_key) != Some(key) {
      if let Some(entry) = locked.warm_pool.remove(key) {
        Self::close_warm_entry(app, entry);
      }
    }
  }

  #[cfg(desktop)]
  pub(super) async fn try_attach_binary_files_in_webview(
    wv: &tauri::Webview,
    adapter: &SiteAdapterConfig,
    uploads: &[crate::protocol_client::DirectUploadAttachment],
  ) -> bool {
    if uploads.is_empty() {
      return true;
    }
    use base64::Engine as _;
    let mut ready_uploads: Vec<crate::protocol_client::DirectUploadAttachment> = Vec::new();
    for att in uploads {
      if !att.data_base64.trim().is_empty() {
        if att.data_base64.len() <= 70_000_000 {
          ready_uploads.push(att.clone());
        }
        continue;
      }
      if let Some(lp) = att.local_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(meta) = std::fs::metadata(lp) {
          if meta.is_file() && meta.len() <= 50 * 1024 * 1024 {
            if let Ok(bytes) = std::fs::read(lp) {
              let mut cloned = att.clone();
              cloned.data_base64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
              cloned.size = bytes.len();
              ready_uploads.push(cloned);
            }
          }
        }
      }
    }
    if ready_uploads.is_empty() {
      return false;
    }

    let total_b64: usize = ready_uploads.iter().map(|u| u.data_base64.len()).sum();
    if ready_uploads.len() > 1 && total_b64 <= 36_000_000 {
      let batch_js = build_group_attach_binary_files_js(adapter, &ready_uploads);
      let dispatched = Self::eval_json_callback(wv, &batch_js)
        .await
        .and_then(|v| v.get("dispatched").and_then(|b| b.as_bool()))
        .unwrap_or(false);
      if dispatched {
        let last_name = ready_uploads
          .last()
          .map(|u| u.name.as_str())
          .unwrap_or("");
        let check_js = build_group_check_attached_js(adapter, last_name);
        for _ in 0..12 {
          tokio::time::sleep(std::time::Duration::from_millis(450)).await;
          if Self::eval_json_callback(wv, &check_js)
            .await
            .and_then(|v| v.get("ready").and_then(|b| b.as_bool()))
            .unwrap_or(false)
          {
            break;
          }
        }
        return true;
      }
    }

    let mut any_ok = false;
    for att in &ready_uploads {
      let attach_js = build_group_attach_binary_file_js(adapter, att);
      let dispatched = Self::eval_json_callback(wv, &attach_js)
        .await
        .and_then(|v| v.get("dispatched").and_then(|b| b.as_bool()))
        .unwrap_or(false);
      if dispatched {
        any_ok = true;
        let check_js = build_group_check_attached_js(adapter, &att.name);
        for _ in 0..8 {
          tokio::time::sleep(std::time::Duration::from_millis(450)).await;
          if Self::eval_json_callback(wv, &check_js)
            .await
            .and_then(|v| v.get("ready").and_then(|b| b.as_bool()))
            .unwrap_or(false)
          {
            break;
          }
        }
      }
    }
    any_ok
  }

  #[cfg(desktop)]
  pub(super) async fn try_attach_file_in_webview(
    wv: &tauri::Webview,
    adapter: &SiteAdapterConfig,
    attachment: &GroupAttachment,
  ) -> bool {
    let attach_js = build_group_attach_file_js(adapter, attachment);
    let dispatched = Self::eval_json_callback(wv, &attach_js)
      .await
      .and_then(|v| v.get("dispatched").and_then(|b| b.as_bool()))
      .unwrap_or(false);
    if !dispatched {
      return false;
    }
    let check_js = build_group_check_attached_js(adapter, &attachment.filename);
    for _ in 0..6 {
      tokio::time::sleep(std::time::Duration::from_millis(400)).await;
      if Self::eval_json_callback(wv, &check_js)
        .await
        .and_then(|v| v.get("ready").and_then(|b| b.as_bool()))
        .unwrap_or(false)
      {
        return true;
      }
    }
    false
  }

  #[cfg(desktop)]
  pub(super) async fn extract_hark_expanded_card_if_needed(
    &self,
    wv: &tauri::Webview,
    preview_text: &str,
  ) -> String {
    let click_js = build_hark_click_preview_card_js(preview_text);
    let Some(click_res) = Self::eval_json_callback(wv, &click_js).await else {
      return preview_text.to_string();
    };
    if !click_res
      .get("clicked")
      .and_then(|v| v.as_bool())
      .unwrap_or(false)
    {
      return preview_text.to_string();
    }

    let intro_prefix = click_res
      .get("introPrefix")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let card_preview = click_res
      .get("cardPreview")
      .and_then(|v| v.as_str())
      .unwrap_or(preview_text)
      .trim()
      .to_string();

    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    let read_js = build_hark_read_expanded_js(&card_preview);
    let mut best_expanded = String::new();
    let mut stable_hits = 0usize;
    for _ in 0..8 {
      if let Some(res) = Self::eval_json_callback(wv, &read_js).await {
        let cur = res
          .get("text")
          .and_then(|v| v.as_str())
          .map(Self::clean_extracted_reply_text)
          .unwrap_or_default();
        if cur.chars().count() > card_preview.chars().count() + 24 {
          if cur == best_expanded {
            stable_hits += 1;
            if stable_hits >= 1 {
              break;
            }
          } else {
            best_expanded = cur;
            stable_hits = 0;
          }
        }
      }
      tokio::time::sleep(std::time::Duration::from_millis(350)).await;
    }

    let _ = Self::eval_json_callback(wv, &build_hark_close_expanded_js()).await;
    tokio::time::sleep(std::time::Duration::from_millis(350)).await;

    if best_expanded.chars().count() <= card_preview.chars().count() + 24 {
      return preview_text.to_string();
    }
    if intro_prefix.is_empty() {
      best_expanded
    } else if best_expanded.starts_with(&intro_prefix) {
      best_expanded
    } else {
      format!("{intro_prefix}\n\n{best_expanded}")
    }
  }

  #[cfg(desktop)]
  #[allow(clippy::too_many_arguments)]
  pub(super) async fn execute_webview_member_turn(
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
  ) -> Option<String> {
    if !self
      .update_group_message_state(
        app,
        group_id,
        msg_id,
        GroupReplyStatus::Sending,
        None,
        Some(None),
        false,
      )
      .await
    {
      return None;
    }

    let (wv, view_instance_id) =
      match self.ensure_group_member_webview_ready(app, member_key).await {
        Ok(pair) => pair,
        Err(err) => {
          self
            .update_group_message_state(
              app,
              group_id,
              msg_id,
              GroupReplyStatus::Error,
              Some(String::new()),
              Some(Some(err)),
              true,
            )
            .await;
          return None;
        }
      };

    self
      .prepare_group_member_thread(group_id, member_key, &wv)
      .await;

    {
      Self::wake_and_settle_group_webview(&wv).await;

      let Some((_, _, prompt_text, mut fingerprint, mut context_ids)) = self
        .build_turn_prompt_for_member(
          group_id,
          member_key,
          view_instance_id,
          msg_id,
          user_msg_id,
          raw_user_content,
          stage_instruction,
          hop_depth,
        )
        .await
      else {
        return None;
      };

      let (adapter, pre_send_norm) = {
        let locked = self.inner.lock().await;
        let app_data_dir = locked.app_data_dir.clone();
        let url_opt = wv.url().ok();
        let host = url_opt
          .as_ref()
          .and_then(|u| u.host_str())
          .unwrap_or("")
          .to_string();
        let pre = url_opt.as_ref().map(Self::normalize_url_for_thread);
        (
          site_adapters::resolve_adapter_for_host(&app_data_dir, &host),
          pre,
        )
      };

      let mut effective_prompt_text = prompt_text;
      if let Some(att) = attachment {
        let attached_ok = Self::try_attach_file_in_webview(&wv, &adapter, att).await;
        if !attached_ok {
          if let Some(fb_stage) = fallback_stage_instruction {
            if let Some((_, _, fb_prompt, fb_fingerprint, fb_context_ids)) = self
              .build_turn_prompt_for_member(
                group_id,
                member_key,
                view_instance_id,
                msg_id,
                user_msg_id,
                raw_user_content,
                Some(fb_stage),
                hop_depth,
              )
              .await
            {
              effective_prompt_text = fb_prompt;
              fingerprint = fb_fingerprint;
              context_ids = fb_context_ids;
            }
          }
        }
      } else if self
        .should_attach_user_uploads_for_msg(group_id, msg_id, hop_depth, false)
        .await
      {
        let uploads: Vec<crate::protocol_client::DirectUploadAttachment> = self
          .load_user_turn_attachments(group_id, user_msg_id)
          .await
          .into_iter()
          .map(|(att, _)| att)
          .collect();
        if !uploads.is_empty() {
          let _ = Self::try_attach_binary_files_in_webview(&wv, &adapter, &uploads).await;
        }
      }

      if let Err(error) = self.store_group_submission(
        group_id, msg_id, None, true, Some(&effective_prompt_text),
      ).await {
        self.update_group_message_state(
          app, group_id, msg_id, GroupReplyStatus::Error, None, Some(Some(error)), true,
        ).await;
        return None;
      }
      let send_js = build_group_send_js(&adapter, msg_id, &effective_prompt_text);
      let mut send_res_opt = None;
      for attempt in 0..24 {
        let Some(send_res) = Self::eval_json_callback(&wv, &send_js).await else {
          break;
        };
        let ok = send_res.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        let status_str = send_res.get("status").and_then(|v| v.as_str()).unwrap_or("error");
        if ok || status_str != "no_composer" || attempt == 23 {
          send_res_opt = Some(send_res);
          break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
      }
      {
        let should_refocus_manager = {
          let locked = self.inner.lock().await;
          locked.active_slot.is_none() && self.main_window_focused.load(Ordering::Relaxed)
        };
        if should_refocus_manager {
          if let Some(mgr_wv) = app.get_webview("manager") {
            let _ = mgr_wv.set_focus();
          }
        }
      }
      if let Some(send_res) = send_res_opt.filter(|result| result.get("ok").and_then(|v| v.as_bool()) != Some(true)) {
        let status_str = send_res.get("status").and_then(|v| v.as_str()).unwrap_or("error");
        if matches!(status_str, "no_composer" | "logged_out" | "needs_auth" | "page_error") {
          let _ = self.store_group_submission(group_id, msg_id, None, false, None).await;
        }
        let err_msg = send_res
          .get("error")
          .and_then(|v| v.as_str())
          .filter(|error| !error.trim().is_empty())
          .unwrap_or("向该账号发送消息失败")
          .to_string();
        let final_status = if status_str == "logged_out" || status_str == "needs_auth" {
          self
            .apply_logged_out_state(app, member_key.clone(), view_instance_id)
            .await;
          GroupReplyStatus::NeedsAuth
        } else if status_str == "page_error" {
          self
            .apply_page_error_state(app, member_key.clone(), view_instance_id, err_msg.clone())
            .await;
          GroupReplyStatus::Error
        } else {
          GroupReplyStatus::Error
        };
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            final_status,
            Some(String::new()),
            Some(Some(err_msg)),
            true,
          )
          .await;
        return None;
      }

      if !self
        .update_group_message_state(
          app,
          group_id,
          msg_id,
          GroupReplyStatus::Streaming,
          Some(String::new()),
          Some(None),
          false,
        )
        .await
      {
        return None;
      }

      let poll_js = build_group_poll_js(&adapter, msg_id);
      let mut last_pushed_text = String::new();
      let mut last_pushed_is_transient = false;
      let mut poll_eval_misses = 0usize;
      let mut delivered_context = Some(context_ids);
      for _ in 0..420 {
        tokio::time::sleep(std::time::Duration::from_millis(450)).await;
        let res = match Self::eval_json_callback(&wv, &poll_js).await {
          Some(v) => {
            poll_eval_misses = 0;
            v
          }
          None => {
            poll_eval_misses += 1;
            if app.get_webview(wv.label()).is_some() && poll_eval_misses < 6 {
              continue;
            }
            self.discard_hung_group_webview(app, group_id, member_key).await;
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::Error,
                Some(if last_pushed_is_transient {
                  String::new()
                } else {
                  last_pushed_text
                }),
                Some(Some("页面视图已关闭或刷新，连接中断".to_string())),
                true,
              )
              .await;
            return None;
          }
        };

        let state = res.get("state").and_then(|v| v.as_str()).unwrap_or("streaming");
        let is_transient = res.get("transient").and_then(|v| v.as_bool()).unwrap_or(false);
        let raw_text = res
          .get("text")
          .and_then(|v| v.as_str())
          .unwrap_or("")
          .trim()
          .to_string();
        let text = if is_transient {
          raw_text
        } else {
          Self::clean_extracted_reply_text(&raw_text)
        };
        let err_opt = res
          .get("error")
          .and_then(|v| v.as_str())
          .map(|s| s.trim().to_string())
          .filter(|s| !s.is_empty());
        if state == "done" || (!is_transient && !text.is_empty() && state == "streaming") {
          if let Some(context_ids) = delivered_context.take() {
            self
              .record_group_context_delivery(group_id, member_key, msg_id, view_instance_id, fingerprint, context_ids)
              .await;
          }
        }

        match state {
          "stalled_retry" => {
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::Error,
                Some(String::new()),
                Some(Some("发送后页面仍在发送中未发出，请切换至该账号页面检查网络后重试".to_string())),
                true,
              )
              .await;
            return None;
          }
          "done" => {
            let mut final_text = if !text.is_empty() {
              text
            } else if !last_pushed_is_transient {
              last_pushed_text
            } else {
              String::new()
            };
            if adapter.id == "hark" && !final_text.trim().is_empty() {
              final_text = self.extract_hark_expanded_card_if_needed(&wv, &final_text).await;
            }
            let collected_media: Vec<GroupMediaAttachment> = res
              .get("media")
              .and_then(|v| v.as_array())
              .map(|arr| {
                arr
                  .iter()
                  .filter_map(|item| {
                    let url = item.get("url")?.as_str()?.trim();
                    if url.is_empty() {
                      return None;
                    }
                    let mime_type = item
                      .get("mimeType")
                      .and_then(|v| v.as_str())
                      .map(ToString::to_string);
                    let name = item
                      .get("name")
                      .and_then(|v| v.as_str())
                      .map(ToString::to_string);
                    let raw_kind = item
                      .get("kind")
                      .and_then(|v| v.as_str())
                      .unwrap_or("file");
                    let kind = crate::protocol_client::classify_media_kind(
                      url,
                      mime_type.as_deref(),
                      name.as_deref(),
                    );
                    let final_kind = if raw_kind != "file" { raw_kind } else { kind };
                    Some(GroupMediaAttachment {
                      kind: final_kind.to_string(),
                      url: url.to_string(),
                      mime_type,
                      name,
                      local_path: None,
                      text_preview: None,
                      size_bytes: None,
                      sync_blob_sha256: None,
                    })
                  })
                  .collect()
              })
              .unwrap_or_default();
            let base_key = base_account_key(member_key);
            let proxy_url = {
              let locked = self.inner.lock().await;
              Self::find_group_member_account_locked(&locked, member_key)
                .and_then(|acc| Self::resolve_account_effective_proxy(&locked.store, acc).ok().flatten())
            };
            let cookie_header = self
              .read_protocol_cookie_header_for_key(app, &base_key)
              .await
              .unwrap_or_default();
            let (clean_text, cached_media) = self
              .process_reply_text_and_media(
                final_text,
                collected_media,
                &base_key.provider_id,
                proxy_url.as_ref(),
                &cookie_header,
              )
              .await;
            if !cached_media.is_empty() {
              self
                .update_group_message_media(app, group_id, msg_id, cached_media)
                .await;
            }
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::Done,
                Some(clean_text.clone()),
                Some(None),
                true,
              )
              .await;
            let final_text = clean_text;
            self
              .persist_group_thread_binding(
                app,
                group_id,
                member_key,
                pre_send_norm.as_deref(),
                &wv,
                &adapter,
              )
              .await;
            return Some(final_text);
          }
          "waiting_approval" => {
            let ap_val = res.get("approval").cloned().unwrap_or(serde_json::Value::Null);
            let kind = ap_val
              .get("kind")
              .and_then(|v| v.as_str())
              .unwrap_or("webview_click")
              .to_string();
            let input_mode = ap_val
              .get("inputMode")
              .and_then(|v| v.as_str())
              .map(ToString::to_string);
            let input_placeholder = ap_val
              .get("inputPlaceholder")
              .and_then(|v| v.as_str())
              .map(ToString::to_string);
            let summary = ap_val
              .get("summary")
              .and_then(|v| v.as_str())
              .map(|s| s.trim().to_string())
              .filter(|s| !s.is_empty())
              .unwrap_or_else(|| "页面需要授权或输入确认信息以继续".to_string());
            let mut options: Vec<DirectApprovalOption> = ap_val
              .get("options")
              .and_then(|v| v.as_array())
              .map(|arr| {
                arr
                  .iter()
                  .filter_map(|o| {
                    Some(DirectApprovalOption {
                      label: o.get("label")?.as_str()?.to_string(),
                      decision: o.get("decision")?.as_str()?.to_string(),
                      destructive: o.get("destructive").and_then(|v| v.as_bool()).unwrap_or(false),
                    })
                  })
                  .collect()
              })
              .unwrap_or_default();
            if options.is_empty() {
              options.push(DirectApprovalOption {
                label: "继续".to_string(),
                decision: "click:allow".to_string(),
                destructive: false,
              });
            }
            let partial_opt = if !text.is_empty() {
              Some(text.clone())
            } else if !last_pushed_is_transient && !last_pushed_text.is_empty() {
              Some(last_pushed_text.clone())
            } else {
              None
            };
            let req = DirectApprovalRequest {
              provider: kind.clone(),
              approval_id: msg_id.to_string(),
              conversation_id: None,
              dispatch_id: None,
              display_hint: None,
              message_revision: None,
              allow_always_scope: None,
              input_mode,
              input_placeholder,
              summary,
              options,
            };
            self
              .update_group_message_approval_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::WaitingApproval,
                partial_opt,
                Some(None),
                Some(Some(req)),
                true,
              )
              .await;
            let (tx, rx) = tokio::sync::oneshot::channel::<(String, Option<String>)>();
            if let Ok(mut map) = self.group_webview_interactions.lock() {
              map.insert(msg_id.to_string(), tx);
            }
            let wait_res = tokio::time::timeout(std::time::Duration::from_secs(600), rx).await;
            if let Ok(mut map) = self.group_webview_interactions.lock() {
              map.remove(msg_id);
            }
            match wait_res {
              Ok(Ok((decision, input_text))) => {
                if kind == "webview_input" && decision == "deny" {
                  self
                    .update_group_message_state(
                      app,
                      group_id,
                      msg_id,
                      GroupReplyStatus::Error,
                      None,
                      Some(Some("已取消交互输入".to_string())),
                      true,
                    )
                    .await;
                  return None;
                }
                let act_js = build_webview_interaction_js(&kind, &decision, input_text.as_deref());
                let _ = Self::eval_json_callback(&wv, &act_js).await;
                self
                  .update_group_message_state(
                    app,
                    group_id,
                    msg_id,
                    GroupReplyStatus::Streaming,
                    None,
                    Some(None),
                    false,
                  )
                  .await;
                tokio::time::sleep(std::time::Duration::from_millis(700)).await;
                continue;
              }
              _ => {
                self
                  .update_group_message_state(
                    app,
                    group_id,
                    msg_id,
                    GroupReplyStatus::Error,
                    None,
                    Some(Some("等待交互确认超时，请重试或前往网页端处理".to_string())),
                    true,
                  )
                  .await;
                return None;
              }
            }
          }
          "needs_auth" => {
            let final_text = if !text.is_empty() {
              text
            } else if !last_pushed_is_transient {
              last_pushed_text
            } else {
              String::new()
            };
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::NeedsAuth,
                Some(final_text),
                Some(Some(
                  err_opt.unwrap_or_else(|| "检测到授权确认弹窗，请前往该账号页面点击允许".to_string()),
                )),
                true,
              )
              .await;
            return None;
          }
          "error" => {
            let final_text = if !text.is_empty() {
              text
            } else if !last_pushed_is_transient {
              last_pushed_text
            } else {
              String::new()
            };
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::Error,
                Some(final_text),
                Some(Some(err_opt.unwrap_or_else(|| "生成回复失败".to_string()))),
                true,
              )
              .await;
            return None;
          }
          _ => {
            if !is_transient && !text.is_empty() && text != last_pushed_text {
              last_pushed_text = text.clone();
              last_pushed_is_transient = false;
              if !self
                .update_group_message_state(
                  app,
                  group_id,
                  msg_id,
                  GroupReplyStatus::Streaming,
                  Some(text),
                  None,
                  false,
                )
                .await
              {
                return None;
              }
            }
          }
        }
      }

      if !last_pushed_text.is_empty() && !last_pushed_is_transient {
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Error,
            Some(last_pushed_text),
            Some(Some("回复尚未完成，请同步原请求".to_string())),
            true,
          )
          .await;
        return None;
      }
    }

    self
      .update_group_message_state(
        app,
        group_id,
        msg_id,
        GroupReplyStatus::Error,
        Some(String::new()),
        Some(Some("等待回复超时，请切换至该账号页面查看详情".to_string())),
        true,
      )
      .await;
    None
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn select_a2a_relay_targets(
    reply_text: &str,
    speaker: &AccountKey,
    eligible_members: &[(AccountKey, String)],
    visited: &[AccountKey],
    max_per_hop: usize,
  ) -> Vec<AccountKey> {
    let (mention_all, mentioned) = Self::parse_at_mentions(reply_text, eligible_members);
    let candidates: Vec<AccountKey> = if mention_all {
      eligible_members.iter().map(|(k, _)| k.clone()).collect()
    } else {
      mentioned
    };
    candidates
      .into_iter()
      .filter(|k| k != speaker && !visited.contains(k))
      .take(max_per_hop)
      .collect()
  }

  pub(super) fn is_group_review_stage(stage_label: Option<&str>) -> bool {
    matches!(stage_label, Some("方案初稿" | "交叉评审" | "综合定稿"))
  }

  pub(super) fn build_group_review_stage(
    member_key: &AccountKey,
    stage_label: Option<&str>,
    completed: &[(String, String)],
  ) -> (String, Option<String>, Option<GroupAttachment>) {
    let is_hark = member_key.provider_id.is_hark();
    if completed.is_empty() {
      let instruction = if is_hark {
        "请针对「当前问题」给出清晰完整的初始方案与关键依据，请直接在回复正文完整输出内容，不要省略。"
      } else {
        "请针对「当前问题」给出清晰完整的初始方案与关键依据。"
      };
      return (instruction.to_string(), None, None);
    }

    let full_prev_summary = completed
      .iter()
      .enumerate()
      .map(|(index, (speaker, text))| {
        let clean_label = if is_hark {
          format!("草稿要点{}", index + 1)
        } else if speaker.contains('@') {
          format!("阶段{}初稿", index + 1)
        } else {
          format!("前稿（{speaker}）")
        };
        format!("### {clean_label}\n{}", text.trim())
      })
      .collect::<Vec<_>>()
      .join("\n\n");
    let is_final = stage_label == Some("综合定稿");
    let format_with_body = |body: &str| match (is_hark, is_final) {
      (true, true) => format!("请结合以下待完善方案与修改建议，为我整理输出最终可直接落地的完整结论，请直接在回复正文完整输出内容，不要省略：\n{body}"),
      (true, false) => format!("以下是一份待完善的方案要点，请直接为我指出其中的漏洞、边界风险与遗漏并给出具体修改建议，请直接在回复正文完整输出内容，不要省略：\n{body}"),
      (false, true) => format!("请结合以下初稿与审阅意见，整合输出最终可直接落地的完整结论：\n{body}"),
      (false, false) => format!("请检查以下初稿中的漏洞、边界风险与遗漏，并给出具体修正建议：\n{body}"),
    };

    let char_count = full_prev_summary.chars().count();
    if member_key.provider_id.is_external() || char_count <= REVIEW_INLINE_CHAR_LIMIT {
      return (format_with_body(&full_prev_summary), None, None);
    }

    let filename = format!("review-stage-{}.md", completed.len());
    let attachment_note = match (is_hark, is_final) {
      (true, true) => format!("请完整阅读我附带的 `{filename}` 文档（内含前期方案与修改建议），为我整理输出最终可直接落地的完整结论，请直接在回复正文完整输出内容，不要省略。"),
      (true, false) => format!("请完整阅读我附带的 `{filename}` 文档（内含待完善的方案要点），直接为我指出其中的漏洞、边界风险与遗漏并给出具体修改建议，请直接在回复正文完整输出内容，不要省略。"),
      (false, true) => format!("请完整阅读附件 `{filename}` 中的初稿与审阅意见，整合输出最终可直接落地的完整结论。"),
      (false, false) => format!("请完整阅读附件 `{filename}` 中的前期方案内容，检查其中的漏洞、边界风险与遗漏，并给出具体修正建议。"),
    };
    let mut fallback_body: String = full_prev_summary.chars().take(REVIEW_FALLBACK_CHAR_LIMIT).collect();
    if char_count > REVIEW_FALLBACK_CHAR_LIMIT {
      fallback_body.push_str("\n...(后续超长内容已略)");
    }
    (
      attachment_note,
      Some(format_with_body(&fallback_body)),
      Some(GroupAttachment {
        filename,
        mime_type: "text/markdown".to_string(),
        content: full_prev_summary,
      }),
    )
  }

  pub(super) async fn run_group_review_pipeline(
    self: Arc<Self>,
    app: AppHandle,
    group_id: String,
    user_msg_id: String,
    raw_user_content: String,
    jobs: Vec<(usize, AccountKey, String, Option<String>, Option<ProviderId>)>,
  ) {
    let mut completed: Vec<(String, String)> = Vec::new();
    for (pos, (_, member_key, msg_id, stage_label, auto_ch)) in jobs.iter().enumerate() {
      let (stage_inst, fallback_stage_inst, attachment) =
        Self::build_group_review_stage(member_key, stage_label.as_deref(), &completed);

      let reply_opt = self
        .run_group_member_turn_with_failover(
          &app,
          &group_id,
          member_key,
          msg_id,
          &user_msg_id,
          &raw_user_content,
          Some(&stage_inst),
          fallback_stage_inst.as_deref(),
          attachment.as_ref(),
          0,
          auto_ch.as_ref(),
        )
        .await;

      if let Some((actual_key, reply_text)) = reply_opt {
        let alias = {
          let locked = self.inner.lock().await;
          Self::resolve_member_alias_locked(&locked, &actual_key)
            .unwrap_or_else(|| actual_key.uuid.chars().take(6).collect())
        };
        completed.push((alias, reply_text));
      } else {
        for (_, _, rem_msg_id, _, _) in &jobs[pos + 1..] {
          self
            .update_group_message_state(
              &app,
              &group_id,
              rem_msg_id,
              GroupReplyStatus::Error,
              None,
              Some(Some("前序评审阶段未完成，已中止后续流程".to_string())),
              true,
            )
            .await;
        }
        break;
      }
    }
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) fn run_group_a2a_chain(
    self: Arc<Self>,
    app: AppHandle,
    group_id: String,
    member_key: AccountKey,
    msg_id: String,
    user_msg_id: String,
    raw_user_content: String,
    hop_depth: u8,
    recovered_reply: Option<String>,
  ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    Box::pin(async move {
    let stage_hint = if hop_depth > 0 {
      Some(format!("A2A 接力第 {hop_depth} 跳"))
    } else {
      None
    };
    let auto_ch = if hop_depth == 0 {
      let locked = self.inner.lock().await;
      locked
        .store
        .group_chats
        .iter()
        .find(|g| g.id == group_id)
        .and_then(|g| g.messages.iter().find(|m| m.id == msg_id))
        .and_then(|m| m.auto_routed_channel.as_deref())
        .and_then(ProviderId::parse)
    } else {
      None
    };
    let (actual_key, reply_text) = if let Some(reply) = recovered_reply {
      (member_key, reply)
    } else {
      let Some(reply) = self
        .run_group_member_turn_with_failover(
          &app, &group_id, &member_key, &msg_id, &user_msg_id, &raw_user_content,
          stage_hint.as_deref(), None, None, hop_depth, auto_ch.as_ref(),
        )
        .await
      else {
        return;
      };
      reply
    };

    if reply_text.trim().is_empty() {
      return;
    }

    let next_hops = {
      let mut locked = self.inner.lock().await;
      let Some(g_idx) = locked
        .store
        .group_chats
        .iter()
        .position(|g| g.id == group_id)
      else {
        return;
      };
      if locked.store.group_chats[g_idx].workflow_mode != GroupWorkflowMode::A2aRelay
        || hop_depth >= locked.store.group_chats[g_idx].max_relay_hops.clamp(1, 3)
        || !locked.store.group_chats[g_idx].messages.iter().any(|message| message.id == msg_id)
      {
        return;
      }
      let eligible_members = Self::collect_group_eligible_members_locked(&locked, g_idx);
      let mut visited: Vec<AccountKey> = locked.store.group_chats[g_idx].messages.iter()
        .filter(|message| message.task.as_ref().is_some_and(|task| {
          task.kind == GroupTaskKind::A2aRelay && task.user_msg_id == user_msg_id
        }))
        .filter_map(|message| message.sender.clone())
        .collect();
      visited.push(actual_key.clone());
      let next_targets = Self::select_a2a_relay_targets(
        &reply_text,
        &actual_key,
        &eligible_members,
        &visited,
        2,
      );
      if next_targets.is_empty() {
        return;
      }

      let speaker_raw_alias = Self::resolve_member_alias_locked(&locked, &actual_key)
        .unwrap_or_else(|| actual_key.uuid.chars().take(6).collect());
      let speaker_alias = Self::format_disambiguated_member_mention_token(
        &actual_key,
        &speaker_raw_alias,
        &eligible_members,
      );
      let next_hop = hop_depth + 1;
      let stage_label = format!("A2A 接力 #{next_hop}");

      let ts = now_ms();
      let snippet: String = reply_text.trim().chars().take(2000).collect();
      let relay_prompt = format!(
        "请接力回应上一跳「{speaker_alias}」的协作结果：\n{snippet}"
      );
      let mut spawned = Vec::with_capacity(next_targets.len());
      let previous_len = locked.store.group_chats[g_idx].messages.len();
      for (offset, target_key) in next_targets.into_iter().enumerate() {
        let alias = Self::resolve_member_alias_locked(&locked, &target_key)
          .unwrap_or_else(|| target_key.uuid.chars().take(6).collect());
        let reply_msg_id = Uuid::new_v4().hyphenated().to_string();
        locked.store.group_chats[g_idx].messages.push(GroupChatMessage {
          id: reply_msg_id.clone(),
          role: "assistant".to_string(),
          sender: Some(target_key.clone()),
          sender_name: alias,
          content: String::new(),
          created_at_ms: ts + (offset as u64) + 1,
          status: GroupReplyStatus::Queued,
          targets: Vec::new(),
          error: None,
          stage_label: Some(stage_label.clone()),
          hop_depth: next_hop,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: None,
          task: Some(Box::new(GroupReplyTask::new(&user_msg_id, &relay_prompt, GroupTaskKind::A2aRelay))),
        });
        spawned.push((target_key, reply_msg_id, relay_prompt.clone()));
      }
      if locked.persist_metadata().is_err() {
        locked.store.group_chats[g_idx].messages.truncate(previous_len);
        return;
      }
      let snap = Self::snapshot_from_locked(&locked);
      Some((snap, spawned, next_hop))
    };

    if let Some((snap, spawned, next_hop)) = next_hops {
      self.emit_snapshot(&app, &snap);
      for (target_key, new_msg_id, relay_prompt) in spawned {
        let mgr = Arc::clone(&self);
        let app_h = app.clone();
        let gid = group_id.clone();
        let uid = user_msg_id.clone();
        tauri::async_runtime::spawn(mgr.run_group_a2a_chain(
          app_h,
          gid,
          target_key,
          new_msg_id,
          uid,
          relay_prompt,
          next_hop,
          None,
        ));
      }
    }
    })
  }

  pub(super) fn commander_workers(
    locked: &InnerState,
    group_index: usize,
    commander_key: &AccountKey,
  ) -> Vec<crate::group_orchestrator::CommanderWorker> {
      let group = &locked.store.group_chats[group_index];
      let eligible = Self::collect_group_eligible_members_locked(locked, group_index);
      let mut workers = Vec::new();
      for (wk, walias) in &eligible {
        if wk == commander_key {
          continue;
        }
        let slot = crate::group_orchestrator::slot_label(workers.len());
        let provider_short = Self::channel_display_label_locked(locked, &wk.provider_id);
        let display_tag =
          Self::format_disambiguated_member_mention_token(wk, walias, &eligible);
        let role_desc = group
          .member_roles
          .iter()
          .find(|mr| mr.member == *wk)
          .map(|mr| mr.role.trim().to_string())
          .filter(|r| !r.is_empty());
        workers.push(crate::group_orchestrator::CommanderWorker {
          key: wk.clone(),
          slot,
          alias: walias.clone(),
          provider_short,
          display_tag,
          role: role_desc,
        });
      }
      workers
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn run_group_commander_pipeline(
    self: Arc<Self>,
    app: AppHandle,
    group_id: String,
    user_msg_id: String,
    raw_user_content: String,
    commander_key: AccountKey,
    initial_cmd_msg_id: String,
    initial_auto_ch: Option<ProviderId>,
    recovered_reply: Option<(String, u8)>,
  ) {
    let run_lock = {
      let mut locked = self.inner.lock().await;
      locked.group_commander_locks.retain(|_, lock| lock.strong_count() > 0);
      let entry = locked.group_commander_locks.entry((group_id.clone(), user_msg_id.clone())).or_default();
      entry.upgrade().unwrap_or_else(|| {
        let lock = Arc::new(tokio::sync::Mutex::new(()));
        *entry = Arc::downgrade(&lock);
        lock
      })
    };
    let Ok(_run_guard) = run_lock.try_lock() else { return };
    let (max_rounds, commander_alias, workers, saved_instruction) = {
      let mut locked = self.inner.lock().await;
      let Some(group_index) = locked.store.group_chats.iter().position(|group| group.id == group_id)
      else {
        return;
      };
      let max_rounds = locked.store.group_chats[group_index].max_relay_hops.clamp(1, 3);
      let commander_alias = Self::resolve_member_alias_locked(&locked, &commander_key)
        .unwrap_or_else(|| "指挥官".to_string());
      let workers = Self::commander_workers(&locked, group_index, &commander_key);
      let Some(task) = locked.store.group_chats[group_index].messages.iter_mut()
        .find(|message| message.id == initial_cmd_msg_id)
        .and_then(|message| message.task.as_mut())
      else {
        return;
      };
      let max_rounds = *task.commander_round_limit.get_or_insert(max_rounds);
      if task.kind == GroupTaskKind::CommanderPlan && task.instruction.is_none() {
        task.await_dispatch = commander_key.provider_id.is_dot() && !workers.is_empty();
      }
      (max_rounds, commander_alias, workers, task.instruction.clone())
    };

    let init_stage = saved_instruction.unwrap_or_else(|| crate::group_orchestrator::build_commander_system_instruction(
      1,
      max_rounds,
      &raw_user_content,
      &workers,
      commander_key.provider_id.is_hark(),
    ));
    let (actual_cmd_key, first_reply, start_round) = if let Some((reply, completed_round)) = recovered_reply {
      (commander_key, reply, completed_round + 1)
    } else {
      let Some((actual_key, reply)) = self
        .run_group_member_turn_with_failover(
          &app, &group_id, &commander_key, &initial_cmd_msg_id, &user_msg_id, &raw_user_content,
          Some(&init_stage), None, None, 0, initial_auto_ch.as_ref(),
        ).await
      else {
        return;
      };
      (actual_key, reply, 1)
    };

    if actual_cmd_key.provider_id.is_hark() {
      let display_first =
        crate::group_orchestrator::replace_slot_mentions_for_display(&first_reply, &workers);
      if display_first != first_reply {
        self
          .update_group_message_state(
            &app,
            &group_id,
            &initial_cmd_msg_id,
            GroupReplyStatus::Done,
            Some(display_first),
            Some(None),
            true,
          )
          .await;
      }
    }

    let mut pending_plan =
      crate::group_orchestrator::parse_commander_plan(&first_reply, &workers, &actual_cmd_key);

    for round in start_round..=max_rounds {
      let tasks = match pending_plan {
        crate::group_orchestrator::CommanderPlan::Dispatch { tasks, .. } => tasks,
        crate::group_orchestrator::CommanderPlan::FinalAnswer(_) => Vec::new(),
      };

      let worker_jobs = {
        let mut locked = self.inner.lock().await;
        let Some(g_idx) = locked
          .store
          .group_chats
          .iter()
          .position(|g| g.id == group_id)
        else {
          return;
        };
        let messages = &locked.store.group_chats[g_idx].messages;
        if !messages.iter().any(|message| message.id == initial_cmd_msg_id) {
          return;
        }
        let same_round = |message: &GroupChatMessage, kind| {
          message.hop_depth == round && message.task.as_ref().is_some_and(|task| {
            task.kind == kind && task.user_msg_id == user_msg_id
          })
        };
        if messages.iter().any(|message| same_round(message, GroupTaskKind::CommanderSummary)) {
          return;
        }
        let already_dispatched = messages.iter().any(|message| same_round(message, GroupTaskKind::CommanderWorker));
        if already_dispatched && messages.iter().any(|message|
          same_round(message, GroupTaskKind::CommanderWorker) &&
            matches!(message.status, GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming)
        ) {
          return;
        }
        if already_dispatched {
          None
        } else {
        if tasks.is_empty() {
          break;
        }
        let previous_len = messages.len();
        let ts = now_ms();
        let stage_label = format!("指挥派单 · R{round}");
        let mut created = Vec::with_capacity(tasks.len());
        for (offset, task) in tasks.into_iter().enumerate() {
          let w_msg_id = Uuid::new_v4().hyphenated().to_string();
          let inst = crate::group_orchestrator::build_worker_task_instruction(
            &commander_alias,
            &raw_user_content,
            &task.instruction,
            task.target_member.provider_id.is_hark(),
          );
          let mut reply_task = GroupReplyTask::new(&user_msg_id, &raw_user_content, GroupTaskKind::CommanderWorker);
          reply_task.instruction = Some(inst.clone());
          reply_task.worker_label = Some((task.target_slot, task.target_display_tag));
          locked.store.group_chats[g_idx].messages.push(GroupChatMessage {
            id: w_msg_id.clone(),
            role: "assistant".to_string(),
            sender: Some(task.target_member.clone()),
            sender_name: task.target_alias.clone(),
            content: String::new(),
            created_at_ms: ts + (offset as u64) + 1,
            status: GroupReplyStatus::Queued,
            targets: Vec::new(),
            error: None,
            stage_label: Some(stage_label.clone()),
            hop_depth: round,
            auto_routed_channel: None,
            media: Vec::new(),
            pending_approval: None,
            remote_id: None,
            note_actions: Vec::new(),
            reply_to_id: None,
            task: Some(Box::new(reply_task)),
          });
          created.push((task.target_member, w_msg_id, inst));
        }
        if locked.persist_metadata().is_err() {
          locked.store.group_chats[g_idx].messages.truncate(previous_len);
          return;
        }
        Some((Self::snapshot_from_locked(&locked), created))
        }
      };

      if let Some((snapshot, jobs)) = worker_jobs {
        self.emit_snapshot(&app, &snapshot);
        let worker_futs = jobs.into_iter().map(|(member, msg_id, instruction)| {
          let manager = &self;
          let app = &app;
          let group_id = &group_id;
          let user_msg_id = &user_msg_id;
          let prompt = &raw_user_content;
        async move {
          manager
            .run_group_member_turn_with_failover(
              app, group_id, &member, &msg_id, user_msg_id, prompt,
              Some(&instruction),
              None,
              None,
              round,
              None,
            )
            .await
        }
        });
        futures_util::future::join_all(worker_futs).await;
      }

      let (synth_msg_id, synth_inst) = {
        let mut locked = self.inner.lock().await;
        let Some(g_idx) = locked
          .store
          .group_chats
          .iter()
          .position(|g| g.id == group_id)
        else {
          return;
        };
        let group = &locked.store.group_chats[g_idx];
        let Ok(worker_outcomes) = Self::commander_worker_results(group, &user_msg_id, round)
        else {
          return;
        };
        let synth_inst = crate::group_orchestrator::build_commander_synthesis_instruction(
          round, max_rounds, &raw_user_content, &worker_outcomes, actual_cmd_key.provider_id.is_hark(),
        );
        let sid = Uuid::new_v4().hyphenated().to_string();
        let stage_label = format!("指挥汇总 · R{round}");
        let mut task = GroupReplyTask::new(&user_msg_id, &raw_user_content, GroupTaskKind::CommanderSummary);
        task.instruction = Some(synth_inst.clone());
        task.await_dispatch = actual_cmd_key.provider_id.is_dot() && round < max_rounds;
        task.commander_round_limit = Some(max_rounds);
        locked.store.group_chats[g_idx].messages.push(GroupChatMessage {
          id: sid.clone(),
          role: "assistant".to_string(),
          sender: Some(actual_cmd_key.clone()),
          sender_name: commander_alias.clone(),
          content: String::new(),
          created_at_ms: now_ms(),
          status: GroupReplyStatus::Queued,
          targets: Vec::new(),
          error: None,
          stage_label: Some(stage_label),
          hop_depth: round,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: None,
          task: Some(Box::new(task)),
        });
        if locked.persist_metadata().is_err() {
          locked.store.group_chats[g_idx].messages.pop();
          return;
        }
        self.emit_snapshot(&app, &Self::snapshot_from_locked(&locked));
        (sid, synth_inst)
      };

      let Some((_, synth_reply)) = self
        .run_group_member_turn_with_failover(
          &app,
          &group_id,
          &actual_cmd_key,
          &synth_msg_id,
          &user_msg_id,
          &raw_user_content,
          Some(&synth_inst),
          None,
          None,
          round,
          None,
        )
        .await
      else {
        break;
      };

      if actual_cmd_key.provider_id.is_hark() {
        let display_synth =
          crate::group_orchestrator::replace_slot_mentions_for_display(&synth_reply, &workers);
        if display_synth != synth_reply {
          self
            .update_group_message_state(
              &app,
              &group_id,
              &synth_msg_id,
              GroupReplyStatus::Done,
              Some(display_synth),
              Some(None),
              true,
            )
            .await;
        }
      }

      if round >= max_rounds {
        break;
      }
      pending_plan =
        crate::group_orchestrator::parse_commander_plan(&synth_reply, &workers, &actual_cmd_key);
    }
  }
}
