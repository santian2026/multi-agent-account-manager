  use super::*;
  use crate::storage::save_store_atomic;

  fn make_test_account(provider_id: ProviderId, uuid: &str, alias: &str) -> AccountRecord {
    AccountRecord {
      provider_id,
      uuid: uuid.to_string(),
      alias: alias.to_string(),
      created_at_ms: 1,
      auto_alias: false,
      proxy_url: None,
      proxy_via_relay: false,
      proxy_pool_id: None,
      proxy_pool_node_id: None,
      proxy_session_nonce: None,
      timezone: None,
      avatar_url: None,
      quota_text: None,
      quota_percent: None,
      quota_detail: None,
      auth_state: AuthState::Unknown,
      auth_updated_at_ms: 0,
      cookie_expires_at_ms: None,
      cookie_session_only: false,
      lightweight_chat: false,
      cue_agents: Vec::new(),
      active_cue_agent_uid: None,
    }
  }

  #[tokio::test]
  async fn reorder_accounts_updates_only_target_provider_and_validates() {
    let temp_dir = std::env::temp_dir().join(format!("maam-reorder-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let m1 = "00000000-0000-4000-8000-000000000001";
    let h1 = "00000000-0000-4000-8000-000000000002";
    let m2 = "00000000-0000-4000-8000-000000000003";
    let m3 = "00000000-0000-4000-8000-000000000004";
    let h2 = "00000000-0000-4000-8000-000000000005";

    let initial = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![
        make_test_account(ProviderId::muse(), m1, "m1"),
        make_test_account(ProviderId::hark(), h1, "h1"),
        make_test_account(ProviderId::muse(), m2, "m2"),
        make_test_account(ProviderId::muse(), m3, "m3"),
        make_test_account(ProviderId::hark(), h2, "h2"),
      ],
      last_committed: None,
      pending_cleanup: Vec::new(),
      group_chats: Vec::new(),
      external_agents: Vec::new(),
      cue_direct_chats: Vec::new(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      settings: AppSettings::default(),
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());
    let snap = mgr
      .reorder_accounts("muse", vec![m3.to_string(), m1.to_string(), m2.to_string()])
      .await
      .unwrap();
    let aliases: Vec<&str> = snap.accounts.iter().map(|a| a.alias.as_str()).collect();
    assert_eq!(aliases, vec!["m3", "h1", "m1", "m2", "h2"]);

    let reloaded = SessionManager::new(temp_dir.clone()).get_snapshot().await;
    let reloaded_aliases: Vec<&str> = reloaded.accounts.iter().map(|a| a.alias.as_str()).collect();
    assert_eq!(reloaded_aliases, vec!["m3", "h1", "m1", "m2", "h2"]);

    assert!(mgr
      .reorder_accounts("muse", vec![m1.to_string(), m2.to_string()])
      .await
      .is_err());
    assert!(mgr
      .reorder_accounts("muse", vec![m1.to_string(), m1.to_string(), m3.to_string()])
      .await
      .is_err());
    assert!(mgr
      .reorder_accounts("muse", vec![m1.to_string(), h1.to_string(), m3.to_string()])
      .await
      .is_err());

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn builtin_provider_navigation_policy() {
    let muse = resolve_provider(&ProviderId::muse()).unwrap();
    let google_oauth = Url::parse("https://accounts.google.com/o/oauth2/v2/auth").unwrap();
    assert_eq!(
      classify_top_level_url(&muse, &google_oauth, false),
      NavigationDecision::ExternalGoogleOAuth
    );
    let http_url = Url::parse("http://muse.ai/").unwrap();
    assert_eq!(
      classify_top_level_url(&muse, &http_url, false),
      NavigationDecision::Deny
    );
    let blob_null = Url::parse("blob:null/12345678-90ab-cdef-1234-567890abcdef").unwrap();
    assert_eq!(
      classify_top_level_url(&muse, &blob_null, false),
      NavigationDecision::AllowBlank
    );
    let space_asset = Url::parse("https://x.s.metaaiusercontent.com/a").unwrap();
    assert_eq!(
      classify_top_level_url(&muse, &space_asset, false),
      NavigationDecision::AllowHttps
    );
    let space_worker = Url::parse("https://app.meta-agents-apps.workers.dev/").unwrap();
    assert_eq!(
      classify_top_level_url(&muse, &space_worker, false),
      NavigationDecision::AllowHttps
    );
  }

  #[tokio::test]
  async fn group_chat_eligibility_and_member_validation() {
    let temp_dir = std::env::temp_dir().join(format!("maam-group-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let valid_uuid = "00000000-0000-4000-8000-000000000101";
    let expired_uuid = "00000000-0000-4000-8000-000000000102";
    let logged_out_uuid = "00000000-0000-4000-8000-000000000103";

    let mut valid_acc = make_test_account(ProviderId::muse(), valid_uuid, "Muse1");
    valid_acc.auth_state = AuthState::Authenticated;
    valid_acc.cookie_expires_at_ms = Some(now_ms() + 86_400_000);

    let mut expired_acc = make_test_account(ProviderId::hark(), expired_uuid, "HarkExpired");
    expired_acc.auth_state = AuthState::Authenticated;
    expired_acc.cookie_expires_at_ms = Some(1_000);

    let mut logged_out_acc = make_test_account(ProviderId::muse(), logged_out_uuid, "Out");
    logged_out_acc.auth_state = AuthState::LoggedOut;

    let initial = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![valid_acc.clone(), expired_acc.clone(), logged_out_acc.clone()],
      last_committed: None,
      pending_cleanup: Vec::new(),
      group_chats: Vec::new(),
      external_agents: Vec::new(),
      cue_direct_chats: Vec::new(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      settings: AppSettings::default(),
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());
    let locked = mgr.inner.lock().await;
    let valid_key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: valid_uuid.to_string(),
    };
    let expired_key = AccountKey {
      provider_id: ProviderId::hark(),
      uuid: expired_uuid.to_string(),
    };
    let out_key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: logged_out_uuid.to_string(),
    };

    let deduped = SessionManager::normalize_group_members(
      &locked,
      vec![valid_key.clone(), valid_key.clone()],
      None,
    )
    .unwrap();
    assert_eq!(deduped, vec![valid_key]);
    assert!(SessionManager::normalize_group_members(&locked, vec![expired_key], None).is_err());
    assert!(SessionManager::normalize_group_members(&locked, vec![out_key], None).is_err());
    assert!(SessionManager::normalize_group_members(&locked, vec![], None).is_err());

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn parse_at_mentions_resolves_order_longest_match_and_all() {
    let k1 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000001".to_string(),
    };
    let k2 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000002".to_string(),
    };
    let k3 = AccountKey {
      provider_id: ProviderId::hark(),
      uuid: "00000000-0000-4000-8000-000000000003".to_string(),
    };
    let members = vec![
      (k1.clone(), "m1".to_string()),
      (k2.clone(), "m10".to_string()),
      (k3.clone(), "小脑袋".to_string()),
    ];

    assert_eq!(
      SessionManager::parse_at_mentions("test @m10 请和 @小脑袋帮我看看 @m1 @m10", &members),
      (false, vec![k2.clone(), k3.clone(), k1.clone()])
    );
    assert_eq!(
      SessionManager::parse_at_mentions("email test@m1.com 不应触发", &members),
      (false, vec![])
    );
    assert_eq!(
      SessionManager::parse_at_mentions("请 @全体成员 给出结论", &members),
      (true, vec![])
    );
    assert_eq!(
      SessionManager::parse_at_mentions("@all 总结", &members),
      (true, vec![])
    );

    let dup_muse = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000004".to_string(),
    };
    let dup_cue = AccountKey {
      provider_id: ProviderId::cue(),
      uuid: "00000000-0000-4000-8000-000000000005".to_string(),
    };
    let dup_members = vec![
      (dup_muse.clone(), "same@gmail.com".to_string()),
      (dup_cue.clone(), "same@gmail.com".to_string()),
    ];
    assert_eq!(
      SessionManager::parse_at_mentions("@same@gmail.com(Cue) 你好", &dup_members),
      (false, vec![dup_cue.clone()])
    );
    assert_eq!(
      SessionManager::strip_routing_mentions("@same@gmail.com(Cue) 你好", &dup_members),
      "你好"
    );

    let m1 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "aa112233-0000-4000-8000-000000000001".to_string(),
    };
    let m2 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "bb445566-0000-4000-8000-000000000002".to_string(),
    };
    let same_provider_members = vec![
      (m1.clone(), "work@gmail.com".to_string()),
      (m2.clone(), "work@gmail.com".to_string()),
    ];
    let tok2 = SessionManager::format_disambiguated_member_mention_token(
      &m2,
      "work@gmail.com",
      &same_provider_members,
    );
    assert_eq!(tok2, "work@gmail.com(Muse#bb4455)");
    assert_eq!(
      SessionManager::parse_at_mentions(&format!("请 @{tok2} 执行任务"), &same_provider_members),
      (false, vec![m2.clone()])
    );
    assert_eq!(
      SessionManager::select_a2a_relay_targets(
        &format!("已完成，下一步交给 @{tok2} 复核"),
        &m1,
        &same_provider_members,
        &[],
        2,
      ),
      vec![m2]
    );
  }

  #[cfg(desktop)]
  #[tokio::test]
  async fn group_turn_prompt_differential_sync_relay_and_rename() {
    let temp_dir = std::env::temp_dir().join(format!("maam-group-prompt-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let u1 = "00000000-0000-4000-8000-000000000201";
    let u2 = "00000000-0000-4000-8000-000000000202";
    let u_removed = "00000000-0000-4000-8000-000000000203";

    let mut a1 = make_test_account(ProviderId::muse(), u1, "架构师-小明");
    a1.auth_state = AuthState::Authenticated;
    let mut a2 = make_test_account(ProviderId::hark(), u2, "代码审查-小红");
    a2.auth_state = AuthState::Authenticated;

    let k1 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: u1.to_string(),
    };
    let k2 = AccountKey {
      provider_id: ProviderId::hark(),
      uuid: u2.to_string(),
    };
    let k_removed = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: u_removed.to_string(),
    };

    let group_id = "grp-prompt-1".to_string();
    let group = GroupChatRecord {
      id: group_id.clone(),
      name: "架构评审群".to_string(),
      members: vec![k1.clone(), k2.clone()],
      created_at_ms: 100,
      shared_context: "核心约束：低内存，禁止写注释".to_string(),
      shared_skills: vec![
        GroupSharedSkill {
          id: "sk1".to_string(),
          name: "简洁输出".to_string(),
          description: String::new(),
          content: "只输出结论与风险".to_string(),
          enabled: true,
        },
        GroupSharedSkill {
          id: "sk2".to_string(),
          name: "已禁用".to_string(),
          description: String::new(),
          content: "不应注入此条技能".to_string(),
          enabled: false,
        },
      ],
      member_roles: vec![GroupMemberRole {
        member: k2.clone(),
        role: "审查并发与边界条件".to_string(),
        cue_agent_uid: None,
      }],
      workflow_mode: GroupWorkflowMode::Parallel,
      max_relay_hops: 2,
      commander: None,
      thread_bindings: Vec::new(),
      cross_member_context: true,
      messages: vec![
        GroupChatMessage {
          id: "msg-old-removed".to_string(),
          role: "assistant".to_string(),
          sender: Some(k_removed),
          sender_name: "离职成员-旧名".to_string(),
          content: "历史保留正文内容".to_string(),
          created_at_ms: 90,
          status: GroupReplyStatus::Done,
          targets: Vec::new(),
          error: None,
          stage_label: None,
          hop_depth: 0,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: None,
          task: None,
        },
        GroupChatMessage {
          id: "msg-u-1".to_string(),
          role: "user".to_string(),
          sender: None,
          sender_name: "我".to_string(),
          content: "@架构师-小明 @代码审查-小红 请评审".to_string(),
          created_at_ms: 100,
          status: GroupReplyStatus::Done,
          targets: vec![k1.clone(), k2.clone()],
          error: None,
          stage_label: None,
          hop_depth: 0,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: None,
          task: None,
        },
        GroupChatMessage {
          id: "msg-a-1".to_string(),
          role: "assistant".to_string(),
          sender: Some(k1.clone()),
          sender_name: "架构师-小明".to_string(),
          content: "建议保持上限 2 并发以控制内存".to_string(),
          created_at_ms: 101,
          status: GroupReplyStatus::Done,
          targets: Vec::new(),
          error: None,
          stage_label: None,
          hop_depth: 0,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: None,
          task: None,
        },
        GroupChatMessage {
          id: "msg-a-2".to_string(),
          role: "assistant".to_string(),
          sender: Some(k2.clone()),
          sender_name: "代码审查-小红".to_string(),
          content: String::new(),
          created_at_ms: 102,
          status: GroupReplyStatus::Queued,
          targets: Vec::new(),
          error: None,
          stage_label: None,
          hop_depth: 0,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: None,
          task: None,
        },
      ],
    };

    let initial = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![a1, a2],
      last_committed: None,
      pending_cleanup: Vec::new(),
      group_chats: vec![group],
      external_agents: Vec::new(),
      cue_direct_chats: Vec::new(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      settings: AppSettings::default(),
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());

    let (_, _, p1, fp1, delivered_ids) = mgr
      .build_turn_prompt_for_member(
        &group_id,
        &k2,
        11,
        "msg-a-2",
        "msg-u-1",
        "@架构师-小明 @代码审查-小红 请评审",
        None,
        0,
      )
      .await
      .unwrap();
    assert!(p1.contains("请侧重从「审查并发与边界条件」视角回答。"));
    assert!(p1.contains("参考背景：\n核心约束：低内存，禁止写注释"));
    assert!(p1.contains("回答要求：\n- 《简洁输出》：只输出结论与风险"));
    assert!(!p1.contains("不应注入此条技能"));
    assert!(!p1.contains("[上文纪要]"));
    assert!(p1.contains("问题：\n请评审"));
    assert!(!p1.contains("@架构师-小明"));
    assert!(!p1.contains("协同"));
    assert!(!p1.contains("分工"));

    let email_members = vec![
      (k1.clone(), "alice@example.com".to_string()),
      (k2.clone(), "bob@example.com".to_string()),
    ];
    let stripped = SessionManager::strip_routing_mentions(
      "@alice@example.com @bob@example.com 帮我分析一下市面上有哪些渠道可以免费试用该模型",
      &email_members,
    );
    assert_eq!(stripped, "帮我分析一下市面上有哪些渠道可以免费试用该模型");
    assert_eq!(SessionManager::sanitize_history_assistant_text("仍在发送中\n空闲中"), None);
    assert_eq!(
      SessionManager::sanitize_history_assistant_text("我不和其他账号的助手一起协作分工，但直接找我能查资料"),
      Some("直接找我能查资料".to_string())
    );

    {
      let mut locked = mgr.inner.lock().await;
      locked
        .group_context_synced
        .insert((group_id.clone(), k2.clone()), (11, fp1));
      locked
        .group_member_context_ids
        .insert((group_id.clone(), k2.clone()), delivered_ids.into_iter().collect());
    }
    let (_, _, p2, fp2, _) = mgr
      .build_turn_prompt_for_member(&group_id, &k2, 11, "msg-a-2", "msg-u-1", "继续确认", None, 0)
      .await
      .unwrap();
    assert_eq!(fp1, fp2);
    assert_eq!(p2, "继续确认");

    let (_, _, p3, _, _) = mgr
      .build_turn_prompt_for_member(&group_id, &k2, 22, "msg-a-2", "msg-u-1", "重连后继续", None, 0)
      .await
      .unwrap();
    assert!(p3.contains("参考背景：\n核心约束：低内存，禁止写注释"));

    let new_skill = vec![GroupSharedSkill {
      id: "sk1".to_string(),
      name: "简洁输出".to_string(),
      description: String::new(),
      content: "只输出结论与风险".to_string(),
      enabled: true,
    }];
    let new_roles = vec![GroupMemberRole {
      member: k2.clone(),
      role: "审查并发与边界条件".to_string(),
      cue_agent_uid: None,
    }];
    mgr
      .update_group_knowledge(
        group_id.clone(),
        "新上下文：已通过压力测试".to_string(),
        new_skill,
        new_roles,
      )
      .await
      .unwrap();
    let (_, _, p4, _, _) = mgr
      .build_turn_prompt_for_member(&group_id, &k2, 11, "msg-a-2", "msg-u-1", "检查新上下文", None, 0)
      .await
      .unwrap();
    assert!(p4.contains("参考背景：\n新上下文：已通过压力测试"));

    {
      let mut locked = mgr.inner.lock().await;
      locked.store.accounts[0].alias = "资深架构-大明".to_string();
    }
    let (_, _, p5, _, _) = mgr
      .build_turn_prompt_for_member(
        &group_id,
        &k2,
        11,
        "msg-a-2",
        "msg-u-1",
        "复核备注同步",
        Some("请做交叉评审"),
        0,
      )
      .await
      .unwrap();
    assert!(p5.contains("[阶段要求]\n请做交叉评审"));
    assert!(p5.contains("[背景资料]\n新上下文：已通过压力测试"));
    assert!(p5.contains("- 资深架构-大明: 建议保持上限 2 并发以控制内存"));
    assert!(p5.contains("- 离职成员-旧名: 历史保留正文内容"));

    let (_, _, p5_muse, _, _) = mgr
      .build_turn_prompt_for_member(
        &group_id,
        &k1,
        11,
        "msg-a-2",
        "msg-u-1",
        "复核备注同步",
        Some("请做交叉评审"),
        0,
      )
      .await
      .unwrap();
    assert!(p5_muse.contains("- 资深架构-大明: 建议保持上限 2 并发以控制内存"));
    assert!(p5_muse.contains("- 离职成员-旧名: 历史保留正文内容"));

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[cfg(desktop)]
  #[tokio::test]
  async fn hybrid_external_agents_a2a_anti_loop_and_thread_bindings() {
    let temp_dir = std::env::temp_dir().join(format!("maam-hybrid-group-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());

    let api_snap = mgr
      .upsert_external_agent(
        None,
        ExternalAgentKind::OpenaiApi,
        "DeepSeek-API".to_string(),
        "https://api.deepseek.com/v1".to_string(),
        "sk-demo".to_string(),
        "deepseek-chat".to_string(),
        String::new(),
        vec![],
        None,
        Some("deepseek".to_string()),
        Some(false),
        Some(false),
      )
      .await
      .expect("create api agent");
    assert_eq!(api_snap.external_agents.len(), 1);
    let api_key = api_snap.external_agents[0].account_key();

    let cli_snap = mgr
      .upsert_external_agent(
        None,
        ExternalAgentKind::LocalCli,
        "ClaudeCLI".to_string(),
        String::new(),
        String::new(),
        String::new(),
        "claude".to_string(),
        vec!["-p".to_string()],
        None,
        None,
        None,
        None,
      )
      .await
      .expect("create cli agent");
    assert_eq!(cli_snap.external_agents.len(), 2);
    let cli_key = cli_snap.external_agents[1].account_key();

    let k3 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000333".to_string(),
    };
    let members = vec![
      (api_key.clone(), "DeepSeek-API".to_string()),
      (cli_key.clone(), "ClaudeCLI".to_string()),
      (k3.clone(), "Muse-C".to_string()),
    ];
    let picked = SessionManager::select_a2a_relay_targets(
      "我先给出初稿，请 @DeepSeek-API 自查无意义，请 @ClaudeCLI 复核，也可问 @Muse-C",
      &api_key,
      &members,
      &[api_key.clone()],
      2,
    );
    assert_eq!(picked, vec![cli_key.clone(), k3.clone()]);

    let visited_blocked = SessionManager::select_a2a_relay_targets(
      "再交回 @DeepSeek-API 或 @ClaudeCLI",
      &k3,
      &members,
      &[api_key.clone(), cli_key.clone(), k3.clone()],
      2,
    );
    assert!(visited_blocked.is_empty());

    let mut acc = make_test_account(ProviderId::muse(), &k3.uuid, "Muse-C");
    acc.auth_state = AuthState::Authenticated;
    {
      let mut locked = mgr.inner.lock().await;
      locked.store.accounts.push(acc);
      locked.store.group_chats.push(GroupChatRecord {
        id: "g-hybrid-1".to_string(),
        name: "混合群".to_string(),
        members: vec![api_key.clone(), cli_key.clone(), k3.clone()],
        created_at_ms: 1,
        messages: vec![],
        shared_context: "背景约束：低功耗".to_string(),
        shared_skills: vec![],
        member_roles: vec![],
        workflow_mode: GroupWorkflowMode::A2aRelay,
        max_relay_hops: 2,
        commander: None,
        thread_bindings: vec![GroupThreadBinding {
          member: k3.clone(),
          thread_url: "https://muse.ai/c/bound-1".to_string(),
          updated_at_ms: 1,
        }],
        cross_member_context: true,
      });
    }

    let (sys, usr, full, _, _) = mgr
      .build_turn_prompt_for_member("g-hybrid-1", &api_key, 0, "m1", "u1", "开始评审", None, 0)
      .await
      .unwrap();
    assert!(sys.contains("[背景资料]\n背景约束：低功耗"));
    assert!(usr.contains("[接力标记说明]"));
    assert!(full.contains("ClaudeCLI"));

    let wf_snap = mgr
      .update_group_workflow("g-hybrid-1".to_string(), GroupWorkflowMode::Review, 3, None, None)
      .await
      .unwrap();
    assert_eq!(wf_snap.group_chats[0].workflow_mode, GroupWorkflowMode::Review);
    assert_eq!(wf_snap.group_chats[0].max_relay_hops, 3);

    let reset_snap = mgr
      .reset_group_thread_binding("g-hybrid-1".to_string(), k3.clone())
      .await
      .unwrap();
    assert!(reset_snap.group_chats[0].thread_bindings.is_empty());

    let del_snap = mgr.delete_external_agent(api_key.uuid).await.unwrap();
    assert_eq!(del_snap.external_agents.len(), 1);
    assert!(!del_snap.group_chats[0].members.iter().any(|m| m.provider_id.is_api()));

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[tokio::test]
  async fn evaluate_account_quota_handles_muse_extra_hark_caps_and_remaining_fallback() {
    let sanitized = SessionManager::sanitize_shared_context_for_prompt(
      "核心约束：低内存\n[本轮结论汇总 · 可以帮我做什么]\n- a@gmail.com: 回复一\n- b@x.com: 回复二\n- 备注: 保留",
    );
    assert_eq!(
      sanitized,
      "核心约束：低内存\n已有结论（议题：可以帮我做什么）\n- 观点1: 回复一\n- 观点2: 回复二\n- 备注: 保留"
    );
    let mut muse_healthy = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000401",
      "Muse-Healthy",
    );
    muse_healthy.quota_detail = Some(QuotaDetail {
      plan_label: "5小时".to_string(),
      plan_value: "剩余 80%".to_string(),
      plan_subtext: None,
      plan_used_percent: Some(20),
      extra_label: None,
      extra_value: None,
      extra_subtext: None,
      extra_used_percent: None,
    });
    let eval_healthy = evaluate_account_quota(&muse_healthy);
    assert!(!eval_healthy.depleted);
    assert!(eval_healthy.sticky_ok);
    assert_eq!(eval_healthy.tier, 0);
    assert_eq!(eval_healthy.effective_used_pct, 20);

    let mut muse_using_extra = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000402",
      "Muse-Extra",
    );
    muse_using_extra.quota_detail = Some(QuotaDetail {
      plan_label: "5小时".to_string(),
      plan_value: "用尽".to_string(),
      plan_subtext: None,
      plan_used_percent: Some(100),
      extra_label: Some("额外".to_string()),
      extra_value: Some("剩余 70%".to_string()),
      extra_subtext: None,
      extra_used_percent: Some(30),
    });
    let eval_extra = evaluate_account_quota(&muse_using_extra);
    assert!(!eval_extra.depleted);
    assert_eq!(eval_extra.tier, 1);
    assert_eq!(eval_extra.effective_used_pct, 30);

    let mut hark_monthly_full = make_test_account(
      ProviderId::hark(),
      "00000000-0000-4000-8000-000000000403",
      "Hark-MonthFull",
    );
    hark_monthly_full.quota_detail = Some(QuotaDetail {
      plan_label: "每日".to_string(),
      plan_value: "剩余 90%".to_string(),
      plan_subtext: None,
      plan_used_percent: Some(10),
      extra_label: Some("月上限".to_string()),
      extra_value: Some("已满".to_string()),
      extra_subtext: None,
      extra_used_percent: Some(100),
    });
    let eval_hark = evaluate_account_quota(&hark_monthly_full);
    assert!(eval_hark.depleted);
    assert!(!eval_hark.sticky_ok);

    let mut rem_fallback = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000404",
      "Muse-RemFallback",
    );
    rem_fallback.quota_percent = Some(10);
    let eval_rem = evaluate_account_quota(&rem_fallback);
    assert!(!eval_rem.depleted);
    assert!(!eval_rem.sticky_ok);
    assert_eq!(eval_rem.effective_used_pct, 90);
    assert_eq!(eval_rem.tier, 1);
  }

  #[tokio::test]
  async fn auto_channel_routing_sticky_quota_switch_cooldown_and_failover() {
    let temp_dir = std::env::temp_dir().join(format!("maam-auto-route-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());

    let k1 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000501".to_string(),
    };
    let k2 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000502".to_string(),
    };
    let k3 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000503".to_string(),
    };

    let mut a1 = make_test_account(ProviderId::muse(), &k1.uuid, "Muse-1");
    a1.auth_state = AuthState::Authenticated;
    a1.quota_percent = Some(60); // 40% used
    let mut a2 = make_test_account(ProviderId::muse(), &k2.uuid, "Muse-2");
    a2.auth_state = AuthState::Authenticated;
    a2.quota_percent = Some(90); // 10% used (highest remaining)
    let mut a3 = make_test_account(ProviderId::muse(), &k3.uuid, "Muse-3");
    a3.auth_state = AuthState::Authenticated;
    a3.quota_percent = Some(0); // depleted

    let mut locked = mgr.inner.lock().await;
    locked.store.accounts = vec![a1, a2, a3];
    locked.store.group_chats.push(GroupChatRecord {
      id: "g-auto-1".to_string(),
      name: "自动轮换群".to_string(),
      members: vec![k1.clone(), k2.clone(), k3.clone()],
      created_at_ms: 1,
      messages: Vec::new(),
      shared_context: String::new(),
      shared_skills: Vec::new(),
      member_roles: Vec::new(),
      workflow_mode: GroupWorkflowMode::Parallel,
      max_relay_hops: 2,
      commander: None,
      thread_bindings: Vec::new(),
      cross_member_context: true,
    });
    let eligible = SessionManager::collect_group_eligible_members_locked(&locked, 0);

    // 首次选择剩余额度最高的 Muse-2
    let (picked1, _) = SessionManager::select_auto_channel_account_locked(
      &locked,
      "g-auto-1",
      &ProviderId::muse(),
      &eligible,
      &[],
      1_000,
    )
    .unwrap();
    assert_eq!(picked1, k2);

    // 粘性复用：即使 Muse-2 用量涨到 70%（仍 <85%），且 Muse-1 更空闲，仍继续粘性复用 Muse-2
    locked
      .group_channel_last_account
      .insert(("g-auto-1".to_string(), ProviderId::muse()), k2.clone());
    locked.store.accounts[1].quota_percent = Some(30); // 70% used
    let (picked_sticky, _) = SessionManager::select_auto_channel_account_locked(
      &locked,
      "g-auto-1",
      &ProviderId::muse(),
      &eligible,
      &[],
      2_000,
    )
    .unwrap();
    assert_eq!(picked_sticky, k2);

    // 阈值切换：Muse-2 用量 >=85% 后自动切换到剩余最多的 Muse-1
    locked.store.accounts[1].quota_percent = Some(10); // 90% used
    let (picked_switch, _) = SessionManager::select_auto_channel_account_locked(
      &locked,
      "g-auto-1",
      &ProviderId::muse(),
      &eligible,
      &[],
      3_000,
    )
    .unwrap();
    assert_eq!(picked_switch, k1);

    // 冷却与故障转移排除：Muse-1 进入冷却后，即使 Muse-2 偏低也优先于冷却中的 Muse-1；且耗尽的 Muse-3 不会被选到
    locked
      .account_cooldown_until_ms
      .insert(k1.clone(), 50_000);
    let (picked_cooldown_avoid, _) = SessionManager::select_auto_channel_account_locked(
      &locked,
      "g-auto-1",
      &ProviderId::muse(),
      &eligible,
      &[],
      4_000,
    )
    .unwrap();
    assert_eq!(picked_cooldown_avoid, k2);

    // 仅剩耗尽账号时返回清晰错误
    let err = SessionManager::select_auto_channel_account_locked(
      &locked,
      "g-auto-1",
      &ProviderId::muse(),
      &eligible,
      &[k1, k2],
      5_000,
    )
    .unwrap_err();
    assert!(err.contains("耗尽") || err.contains("待授权"));

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[tokio::test]
  async fn resolve_group_dispatch_targets_enforces_same_channel_mutual_exclusion() {
    let temp_dir = std::env::temp_dir().join(format!("maam-auto-mutex-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());

    let m1 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000601".to_string(),
    };
    let m2 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000602".to_string(),
    };
    let h1 = AccountKey {
      provider_id: ProviderId::hark(),
      uuid: "00000000-0000-4000-8000-000000000603".to_string(),
    };
    let h2 = AccountKey {
      provider_id: ProviderId::hark(),
      uuid: "00000000-0000-4000-8000-000000000604".to_string(),
    };

    let mut am1 = make_test_account(ProviderId::muse(), &m1.uuid, "Muse1");
    am1.auth_state = AuthState::Authenticated;
    am1.quota_percent = Some(50);
    let mut am2 = make_test_account(ProviderId::muse(), &m2.uuid, "Muse2");
    am2.auth_state = AuthState::Authenticated;
    am2.quota_percent = Some(90);
    let mut ah1 = make_test_account(ProviderId::hark(), &h1.uuid, "Hark1");
    ah1.auth_state = AuthState::Authenticated;
    ah1.quota_percent = Some(20);
    let mut ah2 = make_test_account(ProviderId::hark(), &h2.uuid, "Hark2");
    ah2.auth_state = AuthState::Authenticated;
    ah2.quota_percent = Some(80);

    let mut locked = mgr.inner.lock().await;
    locked.store.accounts = vec![am1, am2, ah1, ah2];
    locked.store.group_chats.push(GroupChatRecord {
      id: "g-mutex-1".to_string(),
      name: "互斥测试群".to_string(),
      members: vec![m1.clone(), m2.clone(), h1.clone(), h2.clone()],
      created_at_ms: 1,
      messages: Vec::new(),
      shared_context: String::new(),
      shared_skills: Vec::new(),
      member_roles: Vec::new(),
      workflow_mode: GroupWorkflowMode::Parallel,
      max_relay_hops: 2,
      commander: None,
      thread_bindings: Vec::new(),
      cross_member_context: true,
    });
    let eligible = SessionManager::collect_group_eligible_members_locked(&locked, 0);

    // 显式点名 @Muse1 + 同时传 auto_channels=["muse", "hark"]：
    // Muse 渠道与 @Muse1 互斥被过滤；跨渠道的 Hark 自动按最高剩余额度选中 Hark2
    let routed = SessionManager::resolve_group_dispatch_targets_locked(
      &mut locked,
      "g-mutex-1",
      "@Muse1 请看下",
      &eligible,
      Some(vec![m2.clone()]),
      Some(vec!["muse".to_string(), "hark".to_string()]),
      10_000,
    )
    .unwrap();
    assert_eq!(routed.len(), 2);
    assert_eq!(routed[0].0, m1);
    assert_eq!(routed[0].2, None);
    assert_eq!(routed[1].0, h2);
    assert_eq!(routed[1].2, Some(ProviderId::hark()));

    // 无正文 @，仅传 target_members=[Muse1] + auto_channels=["muse", "hark"]
    let routed_chip = SessionManager::resolve_group_dispatch_targets_locked(
      &mut locked,
      "g-mutex-1",
      "对比这两种实现",
      &eligible,
      Some(vec![m1.clone()]),
      Some(vec!["muse".to_string(), "hark".to_string()]),
      11_000,
    )
    .unwrap();
    assert_eq!(routed_chip.len(), 2);
    assert_eq!(routed_chip[0].0, m1);
    assert_eq!(routed_chip[0].2, None);
    assert_eq!(routed_chip[1].0, h2);
    assert_eq!(routed_chip[1].2, Some(ProviderId::hark()));

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn clean_reply_text_and_hark_prompt_adaptation() {
    assert_eq!(
      SessionManager::clean_extracted_reply_text("Gemini 说\n收到！你好，有什么我可以帮你的吗？"),
      "收到！你好，有什么我可以帮你的吗？"
    );
    assert_eq!(
      SessionManager::clean_extracted_reply_text("Gemini said: Hello there"),
      "Hello there"
    );
    assert_eq!(
      SessionManager::clean_extracted_reply_text("Gemini 说"),
      ""
    );
    assert_eq!(
      SessionManager::clean_extracted_reply_text("Gemini 说的是对的，确实如此。"),
      "Gemini 说的是对的，确实如此。"
    );

    assert_eq!(
      SessionManager::adapt_question_for_hark("各位好，收到请回复"),
      "你好，收到请回复"
    );
    assert_eq!(
      SessionManager::adapt_question_for_hark("大家觉得这个方案怎么样"),
      "你觉得这个方案怎么样"
    );
    assert_eq!(
      SessionManager::adapt_question_for_hark("大部分情况不受影响"),
      "大部分情况不受影响"
    );

    let hark_ctx = SessionManager::sanitize_shared_context_for_hark(
      "[本轮结论汇总 · API方案]\n- a@gmail.com: 使用 REST\n- 约束: 低内存",
    );
    assert!(hark_ctx.contains("背景要点（API方案）："));
    assert!(hark_ctx.contains("- 使用 REST"));
    assert!(!hark_ctx.contains("观点1"));
  }

  #[tokio::test]
  async fn page_error_state_tracks_excludes_group_members_and_clears_on_recovery_or_logout() {
    let temp_dir = std::env::temp_dir().join(format!("maam-page-err-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let mut a1 = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000901",
      "Muse-Err",
    );
    a1.auth_state = AuthState::Authenticated;
    let mut a2 = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000902",
      "Muse-Ok",
    );
    a2.auth_state = AuthState::Authenticated;

    let k1 = AccountKey {
      provider_id: a1.provider_id.clone(),
      uuid: a1.uuid.clone(),
    };
    let k2 = AccountKey {
      provider_id: a2.provider_id.clone(),
      uuid: a2.uuid.clone(),
    };

    let initial = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![a1, a2],
      last_committed: None,
      pending_cleanup: Vec::new(),
      group_chats: vec![GroupChatRecord {
        id: "g-err-1".to_string(),
        name: "异常状态测试群".to_string(),
        members: vec![k1.clone(), k2.clone()],
        created_at_ms: 1,
        messages: vec![],
        shared_context: String::new(),
        shared_skills: vec![],
        member_roles: vec![],
        workflow_mode: GroupWorkflowMode::Parallel,
        max_relay_hops: 2,
        commander: None,
        thread_bindings: vec![],
        cross_member_context: true,
      }],
      external_agents: Vec::new(),
      cue_direct_chats: Vec::new(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      settings: AppSettings::default(),
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());
    let vid = 42u64;
    let mut locked = mgr.inner.lock().await;
    #[cfg(desktop)]
    locked.warm_pool.insert(
      k1.clone(),
      WarmDesktopEntry {
        account_key: k1.clone(),
        view_instance_id: vid,
        webview_label: "wv-err-test".to_string(),
        popup_label: None,
        paint_ready: true,
        readiness: tokio::sync::watch::channel(Ok(true)).0,
        staged_painted: true,
        navigation_reached: true,
        load_gen: Arc::new(AtomicU64::new(1)),
        last_url: None,
        captured_identity_hint: None,
        watcher_running: false,
        probe_notify: Arc::new(tokio::sync::Notify::new()),
        last_used_ms: 1,
        alive_flag: Arc::new(AtomicBool::new(true)),
      },
    );
    #[cfg(not(desktop))]
    {
      locked.active_slot = Some(ActiveSessionSlot {
        account_key: k1.clone(),
        view_instance_id: vid,
        switch_seq: 1,
        committed: true,
      });
    }

    let snap_err = SessionManager::apply_page_error_state_locked(
      &mut locked,
      k1.clone(),
      vid,
      "页面出错，请检查代理或清理重登",
    )
    .expect("should emit snapshot on page error");
    assert_eq!(snap_err.account_errors.len(), 1);
    assert_eq!(snap_err.account_errors[0].uuid, k1.uuid);
    assert_eq!(
      snap_err.account_errors[0].message,
      "页面出错，请检查代理或清理重登"
    );

    let eligible = SessionManager::collect_group_eligible_members_locked(&locked, 0);
    assert_eq!(eligible, vec![(k2.clone(), "Muse-Ok".to_string())]);

    let (snap_recovered, became_auth, _, _, _) = SessionManager::apply_detected_metadata_locked(
      &mut locked,
      &k1,
      vid,
      None,
      None,
      None,
      None,
      None,
      None,
    );
    assert!(!became_auth);
    let snap_recovered = snap_recovered.expect("should emit snapshot when clearing page error");
    assert!(snap_recovered.account_errors.is_empty());
    assert_eq!(
      SessionManager::collect_group_eligible_members_locked(&locked, 0).len(),
      2
    );

    SessionManager::apply_page_error_state_locked(
      &mut locked,
      k1.clone(),
      vid,
      "登录态异常，请退出或清理重登",
    )
    .expect("re-insert page error");
    let snap_logged_out = SessionManager::apply_logged_out_state_locked(&mut locked, &k1, vid)
      .expect("should emit snapshot when transitioning to logged_out");
    assert!(snap_logged_out.account_errors.is_empty());
    assert_eq!(
      snap_logged_out
        .accounts
        .iter()
        .find(|a| a.uuid == k1.uuid)
        .unwrap()
        .auth_state,
      AuthState::LoggedOut
    );

    let _ = SessionManager::apply_page_error_state_locked(
      &mut locked,
      k1.clone(),
      vid,
      "二次异常",
    )
    .expect("insert page error while already logged out");
    let snap_still_logged_out =
      SessionManager::apply_logged_out_state_locked(&mut locked, &k1, vid)
        .expect("clearing error on already logged_out account must still emit snapshot");
    assert!(snap_still_logged_out.account_errors.is_empty());

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[tokio::test]
  async fn soft_identity_upgrades_to_strong_email_and_reverts_placeholder_on_logout() {
    let temp_dir = std::env::temp_dir().join(format!("maam-soft-id-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let mut acc = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000903",
      "待登录账号",
    );
    acc.auto_alias = true;
    acc.auth_state = AuthState::Unknown;

    let key = AccountKey {
      provider_id: acc.provider_id.clone(),
      uuid: acc.uuid.clone(),
    };

    let initial = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![acc],
      last_committed: None,
      pending_cleanup: Vec::new(),
      group_chats: Vec::new(),
      external_agents: Vec::new(),
      cue_direct_chats: Vec::new(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      settings: AppSettings::default(),
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());
    let vid = 77u64;
    let mut locked = mgr.inner.lock().await;
    #[cfg(desktop)]
    locked.warm_pool.insert(
      key.clone(),
      WarmDesktopEntry {
        account_key: key.clone(),
        view_instance_id: vid,
        webview_label: "wv-soft-test".to_string(),
        popup_label: None,
        paint_ready: true,
        readiness: tokio::sync::watch::channel(Ok(true)).0,
        staged_painted: true,
        navigation_reached: true,
        load_gen: Arc::new(AtomicU64::new(1)),
        last_url: None,
        captured_identity_hint: None,
        watcher_running: false,
        probe_notify: Arc::new(tokio::sync::Notify::new()),
        last_used_ms: 1,
        alive_flag: Arc::new(AtomicBool::new(true)),
      },
    );
    #[cfg(not(desktop))]
    {
      locked.active_slot = Some(ActiveSessionSlot {
        account_key: key.clone(),
        view_instance_id: vid,
        switch_seq: 1,
        committed: true,
      });
    }

    // 1. Soft fallback updates alias to "已登录账号" while keeping auto_alias = true.
    let (snap1, became_auth1, _, _, _) = SessionManager::apply_detected_metadata_locked(
      &mut locked,
      &key,
      vid,
      None,
      Some("已登录账号".to_string()),
      None,
      None,
      None,
      None,
    );
    assert!(became_auth1);
    assert!(snap1.is_some());
    assert_eq!(locked.store.accounts[0].alias, "已登录账号");
    assert!(locked.store.accounts[0].auto_alias);

    // 2. Display name replaces generic "已登录账号" while still keeping auto_alias = true.
    let (snap2, _, _, _, _) = SessionManager::apply_detected_metadata_locked(
      &mut locked,
      &key,
      vid,
      None,
      Some("Alice Meta".to_string()),
      None,
      None,
      None,
      None,
    );
    assert!(snap2.is_some());
    assert_eq!(locked.store.accounts[0].alias, "Alice Meta");
    assert!(locked.store.accounts[0].auto_alias);

    // 3. Strong email overrides soft identity and clears auto_alias.
    let (snap3, _, _, _, _) = SessionManager::apply_detected_metadata_locked(
      &mut locked,
      &key,
      vid,
      Some("alice@gmail.com".to_string()),
      None,
      None,
      None,
      None,
      None,
    );
    assert!(snap3.is_some());
    assert_eq!(locked.store.accounts[0].alias, "alice@gmail.com");
    assert!(!locked.store.accounts[0].auto_alias);

    // 4. Logout on a soft-fallback placeholder reverts "已登录账号" -> "待登录账号".
    locked.store.accounts[0].alias = "已登录账号".to_string();
    locked.store.accounts[0].auto_alias = true;
    let snap_out = SessionManager::apply_logged_out_state_locked(&mut locked, &key, vid)
      .expect("logout should emit snapshot");
    let out_acc = &snap_out.accounts[0];
    assert_eq!(out_acc.auth_state, AuthState::LoggedOut);
    assert_eq!(out_acc.alias, "待登录账号");
    assert!(out_acc.auto_alias);

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn format_notification_preview_truncates_and_handles_media() {
    assert_eq!(
      SessionManager::format_notification_preview("  第一行\n\n第二行  ", false, false),
      "第一行 第二行"
    );
    assert_eq!(
      SessionManager::format_notification_preview("   ", true, false),
      "[收到图片/附件回复]"
    );
    let long = "啊".repeat(90);
    let out = SessionManager::format_notification_preview(&long, false, false);
    assert_eq!(out.chars().count(), 81);
    assert!(out.ends_with('…'));
  }

  #[cfg(desktop)]
  #[test]
  fn popup_url_helpers_unwrap_shims_titles_and_downloads() {
    let shim = Url::parse(
      "https://l.meta.ai/?u=https%3A%2F%2Fexample.com%2Freport.zip&e=abc",
    )
    .unwrap();
    let unwrapped = SessionManager::unwrap_link_shim_url(&shim).unwrap();
    assert_eq!(unwrapped.as_str(), "https://example.com/report.zip");

    let regular = Url::parse("https://muse.ai/chat/123").unwrap();
    assert!(SessionManager::unwrap_link_shim_url(&regular).is_none());

    assert_eq!(SessionManager::format_popup_title(&shim), "l.meta.ai");
    assert_eq!(
      SessionManager::format_popup_title(&Url::parse("https://accounts.google.com/o/oauth2").unwrap()),
      "登录认证 · accounts.google.com"
    );
    assert_eq!(
      SessionManager::format_popup_title(&Url::parse("https://muse.ai/login").unwrap()),
      "登录认证 · muse.ai"
    );

    assert!(SessionManager::is_probable_download_url(
      &Url::parse("https://cdn.example.com/files/doc.pdf").unwrap()
    ));
    assert!(SessionManager::is_probable_download_url(
      &Url::parse("https://bucket.example.com/obj?response-content-disposition=attachment").unwrap()
    ));
    assert!(SessionManager::is_probable_download_url(
      &Url::parse("https://s3.example.com/obj?X-Amz-Signature=deadbeef").unwrap()
    ));
    assert!(!SessionManager::is_probable_download_url(
      &Url::parse("https://example.com/docs/overview").unwrap()
    ));
  }

  #[test]
  fn auth_updated_timestamp_prevents_stale_overwrite() {
    use AuthState::{Authenticated, LoggedOut, Unknown};
    let accept = SessionManager::sync_should_accept_cookie;

    // 本地已登录且更新：旧同步不覆盖，新同步才接受。
    assert!(!accept(Authenticated, 2_000_000, 1_500_000));
    assert!(accept(Authenticated, 2_000_000, 2_500_000));
    assert!(!accept(Authenticated, 2_000_000, 2_000_000));
    assert!(!accept(Authenticated, 2_000_000, 0));

    // 探针误判为 Unknown/LoggedOut 但本地有登录记录：旧同步仍不覆盖，
    // 不能靠状态翻案冲掉本地登录态。
    assert!(!accept(Unknown, 2_000_000, 1_500_000));
    assert!(!accept(LoggedOut, 2_000_000, 1_500_000));
    assert!(accept(Unknown, 2_000_000, 2_500_000));
    assert!(accept(LoggedOut, 2_000_000, 2_500_000));

    // 双时间戳都为 0 无法证明同步更新：已有账号不覆盖，
    // 仅明确未登录且无登录记录的占位账号可恢复。
    assert!(!accept(Authenticated, 0, 0));
    assert!(!accept(Unknown, 0, 0));
    assert!(accept(LoggedOut, 0, 0));

    // 本地无登录记录、同步带时间戳：正常恢复登录态。
    assert!(accept(Unknown, 0, 1_500_000));
    assert!(accept(LoggedOut, 0, 1_500_000));
  }

  #[tokio::test]
  async fn synced_cookie_recovery_suppresses_pingpong_push() {
    let temp_dir = std::env::temp_dir().join(format!("maam-sync-pingpong-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let mut acc = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000988",
      "sync@example.com",
    );
    acc.auth_state = AuthState::Unknown;
    acc.auth_updated_at_ms = 1_234_567;
    let key = AccountKey {
      provider_id: acc.provider_id.clone(),
      uuid: acc.uuid.clone(),
    };

    let initial = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![acc],
      last_committed: None,
      pending_cleanup: Vec::new(),
      group_chats: Vec::new(),
      external_agents: Vec::new(),
      cue_direct_chats: Vec::new(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      settings: AppSettings::default(),
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());
    let vid = 88u64;
    let mut locked = mgr.inner.lock().await;
    #[cfg(desktop)]
    locked.warm_pool.insert(
      key.clone(),
      WarmDesktopEntry {
        account_key: key.clone(),
        view_instance_id: vid,
        webview_label: "wv-pingpong".to_string(),
        popup_label: None,
        paint_ready: true,
        readiness: tokio::sync::watch::channel(Ok(true)).0,
        staged_painted: true,
        navigation_reached: true,
        load_gen: Arc::new(AtomicU64::new(1)),
        last_url: None,
        captured_identity_hint: None,
        watcher_running: false,
        probe_notify: Arc::new(tokio::sync::Notify::new()),
        last_used_ms: 1,
        alive_flag: Arc::new(AtomicBool::new(true)),
      },
    );
    #[cfg(not(desktop))]
    {
      locked.active_slot = Some(ActiveSessionSlot {
        account_key: key.clone(),
        view_instance_id: vid,
        switch_seq: 1,
        committed: true,
      });
    }
    locked.recent_synced_cookie_keys.insert(key.clone(), now_ms());

    let (_, became_auth, _, _, should_push_auth) = SessionManager::apply_detected_metadata_locked(
      &mut locked,
      &key,
      vid,
      None,
      None,
      None,
      None,
      None,
      None,
    );
    assert!(became_auth);
    assert!(!should_push_auth);
    assert_eq!(locked.store.accounts[0].auth_updated_at_ms, 1_234_567);

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[tokio::test]
  async fn cue_multi_roles_in_group_and_commander_default_dispatch() {
    let temp_dir = std::env::temp_dir().join(format!("maam-cue-cmd-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());

    let mut cue_acc = make_test_account(ProviderId::cue(), "00000000-0000-4000-8000-000000000801", "Cue号");
    cue_acc.auth_state = AuthState::Authenticated;
    cue_acc.cue_agents = vec![
      crate::storage::CueAgentProfile {
        agent_uid: "r_arch".to_string(),
        session_uid: "s_arch".to_string(),
        name: "架构师".to_string(),
        description: None,
        avatar_url: None,
        is_manus: false,
        is_custom: true,
        role_prompt: Some("负责方案拆解".to_string()),
      },
      crate::storage::CueAgentProfile {
        agent_uid: "r_qa".to_string(),
        session_uid: "s_qa".to_string(),
        name: "测试官".to_string(),
        description: None,
        avatar_url: None,
        is_manus: false,
        is_custom: true,
        role_prompt: Some("负责测试用例".to_string()),
      },
    ];
    let k_arch = AccountKey {
      provider_id: ProviderId::cue(),
      uuid: format_cue_role_uuid(&cue_acc.uuid, "r_arch"),
    };
    let k_qa = AccountKey {
      provider_id: ProviderId::cue(),
      uuid: format_cue_role_uuid(&cue_acc.uuid, "r_qa"),
    };

    let mut locked = mgr.inner.lock().await;
    locked.store.accounts.push(cue_acc);
    let normalized = SessionManager::normalize_group_members(
      &locked,
      vec![k_arch.clone(), k_qa.clone()],
      None,
    )
    .expect("two cue roles from same account should normalize");
    assert_eq!(normalized.len(), 2);

    locked.store.group_chats.push(GroupChatRecord {
      id: "g-cmd-1".to_string(),
      name: "Cue多角色指挥群".to_string(),
      members: vec![k_arch.clone(), k_qa.clone()],
      created_at_ms: 1,
      messages: Vec::new(),
      shared_context: String::new(),
      shared_skills: Vec::new(),
      member_roles: Vec::new(),
      workflow_mode: GroupWorkflowMode::Commander,
      max_relay_hops: 2,
      commander: Some(k_arch.clone()),
      thread_bindings: Vec::new(),
      cross_member_context: true,
    });

    let eligible = SessionManager::collect_group_eligible_members_locked(&locked, 0);
    assert_eq!(eligible.len(), 2);
    assert_eq!(eligible[0].1, "架构师·Cue号");
    assert_eq!(eligible[1].1, "测试官·Cue号");

    let routed = SessionManager::resolve_group_dispatch_targets_locked(
      &mut locked,
      "g-cmd-1",
      "帮我设计登录模块并补充测试",
      &eligible,
      None,
      None,
      100,
    )
    .expect("commander default routing should succeed");
    assert_eq!(routed.len(), 1);
    assert_eq!(routed[0].0, k_arch);

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn ai_note_actions_create_append_confirm_and_undo() {
    let mut store = AccountsStoreFile::default();
    store.settings.ai_note_access_enabled = true;

    let reply_1 = r#"
```note_action
[
  {"action":"create","title":"项目进度","content":"已完成架构设计","tags":["设计"]},
  {"action":"append","title":"项目进度","content":"补充安全策略"},
  {"action":"read","title":"项目进度"}
]
```
"#;
    let parsed_1 = note_agent::parse_note_actions(reply_1);
    let (recs_1, reads_1, mutated_1) =
      SessionManager::apply_parsed_note_actions_locked(&mut store, parsed_1, "AI 单聊", true);
    assert!(mutated_1);
    assert_eq!(recs_1.len(), 3);
    assert_eq!(recs_1[0].status, AiNoteActionStatus::Executed);
    assert_eq!(recs_1[1].status, AiNoteActionStatus::Executed);
    assert_eq!(recs_1[2].kind, AiNoteActionKind::Read);
    assert_eq!(reads_1.len(), 1);
    assert_eq!(store.notes.len(), 1);
    let note_id = store.notes[0].id.clone();
    assert!(store.notes[0].content.contains("已完成架构设计"));
    assert!(store.notes[0].content.contains("补充安全策略"));

    let reply_2 = format!(
      "```note_action\n{{\"action\":\"replace\",\"noteId\":\"{note_id}\",\"content\":\"全新覆盖正文\"}}\n```\n```note_action\n{{\"action\":\"delete\",\"noteId\":\"{note_id}\"}}\n```"
    );
    let parsed_2 = note_agent::parse_note_actions(&reply_2);
    let (recs_2, reads_2, mutated_2) =
      SessionManager::apply_parsed_note_actions_locked(&mut store, parsed_2, "群聊", true);
    assert!(!mutated_2);
    assert!(reads_2.is_empty());
    assert_eq!(recs_2.len(), 2);
    assert_eq!(recs_2[0].status, AiNoteActionStatus::PendingApproval);
    assert_eq!(recs_2[1].status, AiNoteActionStatus::PendingApproval);

    let mut all_actions = recs_1;
    all_actions.extend(recs_2);
    let append_action_id = all_actions[1].id.clone();
    let replace_action_id = all_actions[3].id.clone();
    let delete_action_id = all_actions[4].id.clone();

    store.group_chats.push(GroupChatRecord {
      id: "g-note-test".to_string(),
      name: "笔记测试群".to_string(),
      members: Vec::new(),
      created_at_ms: 1,
      messages: vec![GroupChatMessage {
        id: "m-note-1".to_string(),
        role: "assistant".to_string(),
        sender: None,
        sender_name: "测试AI".to_string(),
        content: "已处理".to_string(),
        created_at_ms: 2,
        status: GroupReplyStatus::Done,
        targets: Vec::new(),
        error: None,
        stage_label: None,
        hop_depth: 0,
        auto_routed_channel: None,
        media: Vec::new(),
        pending_approval: None,
        remote_id: None,
        note_actions: all_actions,
        reply_to_id: None,
        task: None,
      }],
      shared_context: String::new(),
      shared_skills: Vec::new(),
      member_roles: Vec::new(),
      workflow_mode: GroupWorkflowMode::Parallel,
      max_relay_hops: 2,
      commander: None,
      thread_bindings: Vec::new(),
      cross_member_context: true,
    });

    // 撤销 append 恢复原文
    SessionManager::undo_ai_note_action_locked(
      &mut store,
      "group",
      "g-note-test",
      "m-note-1",
      &append_action_id,
    )
    .expect("undo append should succeed");
    assert_eq!(store.notes[0].content, "已完成架构设计");

    // 确认 replace -> 正文改写 -> 撤销恢复
    assert!(
      SessionManager::resolve_ai_note_action_locked(
        &mut store,
        "group",
        "g-note-test",
        "m-note-1",
        &replace_action_id,
        true,
      )
      .expect("approve replace should succeed")
    );
    assert_eq!(store.notes[0].content, "全新覆盖正文");
    SessionManager::undo_ai_note_action_locked(
      &mut store,
      "group",
      "g-note-test",
      "m-note-1",
      &replace_action_id,
    )
    .expect("undo replace should succeed");
    assert_eq!(store.notes[0].content, "已完成架构设计");

    // 确认 delete -> 笔记移除 -> 撤销恢复
    assert!(
      SessionManager::resolve_ai_note_action_locked(
        &mut store,
        "group",
        "g-note-test",
        "m-note-1",
        &delete_action_id,
        true,
      )
      .expect("approve delete should succeed")
    );
    assert!(store.notes.is_empty());
    SessionManager::undo_ai_note_action_locked(
      &mut store,
      "group",
      "g-note-test",
      "m-note-1",
      &delete_action_id,
    )
    .expect("undo delete should restore note");
    assert_eq!(store.notes.len(), 1);
    assert_eq!(store.notes[0].title, "项目进度");
  }

  #[test]
  fn auto_approve_protocol_handles_multilingual_upload_and_blocks_danger() {
    let make_req = |summary: &str, hint: Option<&str>, secret_decision: bool| DirectApprovalRequest {
      provider: "muse".to_string(),
      approval_id: "ap-1".to_string(),
      conversation_id: None,
      dispatch_id: None,
      display_hint: hint.map(ToString::to_string),
      message_revision: Some(1),
      allow_always_scope: None,
      input_mode: None,
      input_placeholder: None,
      summary: summary.to_string(),
      options: vec![
        DirectApprovalOption {
          label: "Allow".to_string(),
          decision: if secret_decision {
            r#"{"approved":true,"secretId":"sec_1"}"#.to_string()
          } else {
            "allow_once".to_string()
          },
          destructive: false,
        },
        DirectApprovalOption {
          label: "Deny".to_string(),
          decision: "deny".to_string(),
          destructive: true,
        },
      ],
    };

    for summary in [
      "Allow Muse to share information with upload.gofile.io?",
      "upload.gofile.io への情報共有を Muse に許可しますか？",
      "Izinkan Muse membagikan informasi dengan upload.gofile.io?",
    ] {
      let req = make_req(summary, Some("tool_consent | upload_file"), false);
      assert_eq!(
        pick_protocol_auto_approve_decision(&ProviderId::muse(), &req).as_deref(),
        Some("allow_once"),
        "expected safe multilingual approval to pass: {summary}"
      );
    }

    for (summary, hint, sec) in [
      ("Delete this file permanently", None, false),
      ("Proceed with payment checkout", None, false),
      ("Enter account password to continue", None, false),
      ("Fill saved card", Some("card_fill"), false),
      ("Use saved credential", Some("credential"), true),
    ] {
      let req = make_req(summary, hint, sec);
      assert_eq!(
        pick_protocol_auto_approve_decision(&ProviderId::muse(), &req),
        None,
        "expected dangerous approval to be blocked: {summary}"
      );
    }

    let mut ext_req = make_req("Allow Muse to fetch tool schema", Some("tool_consent"), false);
    ext_req.options = vec![
      DirectApprovalOption {
        label: "Approve".to_string(),
        decision: "approve_once".to_string(),
        destructive: false,
      },
      DirectApprovalOption {
        label: "Deny".to_string(),
        decision: "deny".to_string(),
        destructive: true,
      },
    ];
    assert_eq!(
      pick_protocol_auto_approve_decision(&ProviderId::muse(), &ext_req).as_deref(),
      Some("approve_once")
    );
  }

  #[test]
  fn media_cookie_origin_guard_and_cache_prune() {
    assert!(SessionManager::should_send_cookie_for_media_url(
      &ProviderId::cue(),
      "https://api.manus.im/files/1.png"
    ));
    assert!(SessionManager::should_send_cookie_for_media_url(
      &ProviderId::muse(),
      "https://muse.ai/fs/raw/out.pdf"
    ));
    assert!(SessionManager::should_send_cookie_for_media_url(
      &ProviderId::dot(),
      "https://sub.chatgpt.com/backend-api/file"
    ));
    assert!(SessionManager::should_send_cookie_for_media_url(
      &ProviderId::hark(),
      "https://cdn.hark.com/files/a.png"
    ));
    // 跨服务 Cookie 不得发送
    assert!(!SessionManager::should_send_cookie_for_media_url(
      &ProviderId::muse(),
      "https://api.manus.im/files/1.png"
    ));
    // 明文 HTTP 与内网地址不得发送 Cookie / 请求
    assert!(!SessionManager::should_send_cookie_for_media_url(
      &ProviderId::muse(),
      "http://muse.ai/fs/raw/out.pdf"
    ));
    assert!(!crate::protocol_client::is_safe_public_url(
      "http://127.0.0.1:8080/secret",
      false
    ));
    assert!(!crate::protocol_client::is_safe_public_url(
      "http://localhost./api",
      false
    ));
    assert!(!SessionManager::should_send_cookie_for_media_url(
      &ProviderId::cue(),
      "https://s3.amazonaws.com/bucket/presigned.png?X-Amz-Signature=abc"
    ));
    assert!(!SessionManager::should_send_cookie_for_media_url(
      &ProviderId::cue(),
      "https://evil-manus.im/leak.png"
    ));
    assert!(!SessionManager::should_send_cookie_for_media_url(
      &ProviderId::muse(),
      "ftp://muse.ai/a.png"
    ));

    let temp_dir = std::env::temp_dir().join(format!("maam-prune-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).expect("create prune dir");
    for i in 0..410 {
      let p = temp_dir.join(format!("old_{i}.bin"));
      std::fs::write(&p, b"x").expect("write test cache file");
    }
    // Fresh files within 10 minutes are preserved intentionally; verify prune runs without error
    SessionManager::prune_media_cache_dir(&temp_dir);
    assert_eq!(
      std::fs::read_dir(&temp_dir).expect("read_dir").count(),
      410
    );
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[cfg(desktop)]
  #[test]
  fn extract_and_cache_local_markdown_media_handles_common_formats() {
    let base_dir = std::env::temp_dir().join(format!("maam-local-media-{}", Uuid::new_v4()));
    let src_dir = base_dir.join("src");
    let app_dir = base_dir.join("app");
    std::fs::create_dir_all(&src_dir).expect("create src dir");
    std::fs::create_dir_all(&app_dir).expect("create app dir");

    let png_p = src_dir.join("home.png");
    let pdf_p = src_dir.join("report.pdf");
    let mp4_p = src_dir.join("demo.mp4");
    let zip_p = src_dir.join("bundle.zip");
    std::fs::write(&png_p, b"\x89PNG\r\n\x1a\n").expect("write png");
    std::fs::write(&pdf_p, b"%PDF-1.4\n").expect("write pdf");
    std::fs::write(&mp4_p, b"ftypmp42").expect("write mp4");
    std::fs::write(&zip_p, b"PK\x03\x04").expect("write zip");

    let md = format!(
      "![首页]({})\n[报告](file://{})\n![视频]({})\n[压缩包]({})\n[官网](https://example.com)",
      png_p.display(),
      pdf_p.display(),
      mp4_p.display(),
      zip_p.display()
    );
    let (cleaned, media) = SessionManager::extract_and_cache_local_markdown_media(&app_dir, &md);
    assert_eq!(media.len(), 4);
    assert_eq!(media[0].kind, "image");
    assert!(media[0].url.starts_with("data:image/png;base64,"));
    assert_eq!(media[1].kind, "document");
    assert_eq!(media[2].kind, "video");
    assert_eq!(media[3].kind, "file");
    assert!(cleaned.contains("https://example.com"));
    assert!(!cleaned.contains(&png_p.to_string_lossy().to_string()));
    assert!(cleaned.contains("报告"));
    assert!(cleaned.contains("压缩包"));

    let _ = std::fs::remove_dir_all(&base_dir);
  }

  #[tokio::test]
  async fn group_parallel_cross_member_context_mention_full_and_quote() {
    let temp_dir = std::env::temp_dir().join(format!("maam-cross-ctx-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let mut a_muse = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000701",
      "Muse1",
    );
    a_muse.auth_state = AuthState::Authenticated;
    let mut a_mail = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000702",
      "alice@example.com",
    );
    a_mail.auth_state = AuthState::Authenticated;
    let mut a_hark = make_test_account(
      ProviderId::hark(),
      "00000000-0000-4000-8000-000000000703",
      "Hark1",
    );
    a_hark.auth_state = AuthState::Authenticated;

    let k_muse = AccountKey {
      provider_id: a_muse.provider_id.clone(),
      uuid: a_muse.uuid.clone(),
    };
    let k_mail = AccountKey {
      provider_id: a_mail.provider_id.clone(),
      uuid: a_mail.uuid.clone(),
    };
    let k_hark = AccountKey {
      provider_id: a_hark.provider_id.clone(),
      uuid: a_hark.uuid.clone(),
    };

    let long_muse_reply = format!("{}结尾关键结论-M701", "方案细节".repeat(160));
    assert!(long_muse_reply.chars().count() > 600);

    let group_id = "grp-cross-1".to_string();
    let group = GroupChatRecord {
      id: group_id.clone(),
      name: "并行互看测试群".to_string(),
      members: vec![k_muse.clone(), k_mail.clone(), k_hark.clone()],
      created_at_ms: 100,
      shared_context: String::new(),
      shared_skills: Vec::new(),
      member_roles: Vec::new(),
      workflow_mode: GroupWorkflowMode::Parallel,
      max_relay_hops: 2,
      commander: None,
      thread_bindings: Vec::new(),
      cross_member_context: true,
      messages: vec![
        GroupChatMessage {
          id: "u1".to_string(),
          role: "user".to_string(),
          sender: None,
          sender_name: "我".to_string(),
          content: "给出实现方案".to_string(),
          created_at_ms: 100,
          status: GroupReplyStatus::Done,
          targets: vec![k_muse.clone()],
          error: None,
          stage_label: None,
          hop_depth: 0,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: None,
          task: None,
        },
        GroupChatMessage {
          id: "m1-muse".to_string(),
          role: "assistant".to_string(),
          sender: Some(k_muse.clone()),
          sender_name: "Muse1".to_string(),
          content: long_muse_reply.clone(),
          created_at_ms: 101,
          status: GroupReplyStatus::Done,
          targets: Vec::new(),
          error: None,
          stage_label: None,
          hop_depth: 0,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: None,
          task: None,
        },
        GroupChatMessage {
          id: "m2-mail".to_string(),
          role: "assistant".to_string(),
          sender: Some(k_mail.clone()),
          sender_name: "alice@example.com".to_string(),
          content: "邮箱成员建议补充超时重试".to_string(),
          created_at_ms: 102,
          status: GroupReplyStatus::Done,
          targets: Vec::new(),
          error: None,
          stage_label: None,
          hop_depth: 0,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: None,
          task: None,
        },
        GroupChatMessage {
          id: "u2-ask".to_string(),
          role: "user".to_string(),
          sender: None,
          sender_name: "我".to_string(),
          content: "@Hark1 请看下".to_string(),
          created_at_ms: 103,
          status: GroupReplyStatus::Done,
          targets: vec![k_hark.clone()],
          error: None,
          stage_label: None,
          hop_depth: 0,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: None,
          task: None,
        },
        GroupChatMessage {
          id: "a2-hark".to_string(),
          role: "assistant".to_string(),
          sender: Some(k_hark.clone()),
          sender_name: "Hark1".to_string(),
          content: String::new(),
          created_at_ms: 104,
          status: GroupReplyStatus::Queued,
          targets: Vec::new(),
          error: None,
          stage_label: None,
          hop_depth: 0,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: None,
          task: None,
        },
      ],
    };

    let initial = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![a_muse, a_mail, a_hark],
      last_committed: None,
      pending_cleanup: Vec::new(),
      group_chats: vec![group],
      external_agents: Vec::new(),
      cue_direct_chats: Vec::new(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      settings: AppSettings::default(),
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());

    let (_, _, p_delta, fp_delta, delivered_ids) = mgr
      .build_turn_prompt_for_member(&group_id, &k_hark, 1, "a2-hark", "u2-ask", "@Hark1 请看下", None, 0)
      .await
      .unwrap();
    assert!(p_delta.contains("群内其他成员最近回复："));
    assert!(p_delta.contains("- Muse1: "));
    assert!(p_delta.contains("- alice: 邮箱成员建议补充超时重试"));
    assert!(!p_delta.contains("@example.com"));

    let (_, _, p_mention, _, _) = mgr
      .build_turn_prompt_for_member(
        &group_id,
        &k_hark,
        1,
        "a2-hark",
        "u2-ask",
        "@Hark1 Muse1 说的合理吗",
        None,
        0,
      )
      .await
      .unwrap();
    assert!(p_mention.contains("Muse1 刚才的回复："));
    assert!(p_mention.contains("结尾关键结论-M701"));
    assert!(!p_mention.contains("- Muse1: "));
    assert!(p_mention.contains("- alice: 邮箱成员建议补充超时重试"));

    {
      let mut locked = mgr.inner.lock().await;
      locked
        .group_context_synced
        .insert((group_id.clone(), k_hark.clone()), (1, fp_delta));
      locked
        .group_member_context_ids
        .insert((group_id.clone(), k_hark.clone()), delivered_ids.into_iter().collect());
    }
    let (_, _, p_seen, _, _) = mgr
      .build_turn_prompt_for_member(&group_id, &k_hark, 1, "a2-hark", "u2-ask", "@Hark1 继续", None, 0)
      .await
      .unwrap();
    assert_eq!(p_seen, "继续");

    mgr
      .update_group_workflow(group_id.clone(), GroupWorkflowMode::Parallel, 2, None, Some(false))
      .await
      .unwrap();
    {
      let mut locked = mgr.inner.lock().await;
      locked.group_member_context_ids.clear();
    }
    let (_, _, p_closed, _, _) = mgr
      .build_turn_prompt_for_member(&group_id, &k_hark, 1, "a2-hark", "u2-ask", "@Hark1 Muse1 说的合理吗", None, 0)
      .await
      .unwrap();
    assert_eq!(p_closed, "Muse1 说的合理吗");

    {
      let mut locked = mgr.inner.lock().await;
      locked.store.group_chats[0]
        .messages
        .iter_mut()
        .find(|m| m.id == "u2-ask")
        .unwrap()
        .reply_to_id = Some("m1-muse".to_string());
    }
    let (_, _, p_quote, _, _) = mgr
      .build_turn_prompt_for_member(&group_id, &k_hark, 1, "a2-hark", "u2-ask", "@Hark1 评价一下", None, 0)
      .await
      .unwrap();
    assert!(p_quote.contains("引用内容（Muse1）："));
    assert!(p_quote.contains("结尾关键结论-M701"));
    assert!(!p_quote.contains("alice"));

    mgr
      .update_group_workflow(group_id.clone(), GroupWorkflowMode::Parallel, 2, None, Some(true))
      .await
      .unwrap();
    {
      let mut locked = mgr.inner.lock().await;
      locked.store.group_chats[0].messages.clear();
      locked.group_context_synced.clear();
      locked.group_member_context_ids.clear();
    }
    let (_, _, p_first_round, _, _) = mgr
      .build_turn_prompt_for_member(&group_id, &k_muse, 1, "a1-first", "u1-first", "首轮提问正文", None, 0)
      .await
      .unwrap();
    assert!(p_first_round.contains("[多方讨论背景] 讨论主题：并行互看测试群"));
    assert!(p_first_round.contains("同组其他参与方：alice、Hark1"));
    assert!(!p_first_round.contains("@example.com"));
    assert!(p_first_round.contains("问题：\n首轮提问正文"));

    let _ = std::fs::remove_dir_all(&temp_dir);
  }
