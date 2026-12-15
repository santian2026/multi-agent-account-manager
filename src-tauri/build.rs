const APP_COMMANDS: &[&str] = &[
  "get_manager_state",
  "select_provider",
  "add_account",
  "rename_account",
  "test_account_proxy",
  "update_relay_proxy_settings",
  "fetch_subscription_nodes",
  "check_accounts_proxy_health",
  "save_proxy_pool",
  "rotate_account_proxy_session",
  "delete_proxy_pool",
  "test_proxy_pool",
  "copy_account_cookie",
  "import_account_cookies",
  "start_cue_browser_login",
  "import_cue_token_or_cookies",
  "refresh_cue_account_status",
  "sync_cue_agents",
  "select_cue_agent",
  "save_cue_custom_role",
  "delete_cue_custom_role",
  "logout_cue_account",
  "start_xiaodou_qr_login",
  "poll_xiaodou_qr_login",
  "logout_xiaodou_account",
  "start_dot_browser_login",
  "cancel_dot_browser_login",
  "complete_dot_oauth_callback",
  "logout_dot_account",
  "send_xiaodou_sms_code",
  "login_xiaodou_sms_code",
  "open_xiaodou_sso_login",
  "check_xiaodou_login_status",
  "cancel_cue_browser_waiting",
  "reopen_hark_browser_login",
  "cancel_hark_browser_waiting",
  "send_cue_direct_message",
  "clear_cue_direct_chat",
  "set_account_lightweight_chat",
  "prewarm_account",
  "batch_set_lightweight_chat",
  "send_direct_message",
  "resolve_direct_approval",
  "clear_direct_chat",
  "cancel_direct_message",
  "retry_direct_message",
  "export_chat_markdown",
  "set_protocol_capture_enabled",
  "export_protocol_capture",
  "remove_account",
  "reorder_accounts",
  "reorder_providers",
  "reorder_group_chats",
  "reload_account",
  "clear_account_data",
  "reveal_downloaded_file",
  "pick_download_directory",
  "switch_account",
  "set_modal_active",
  "set_ui_zoom",
  "set_desktop_drawer_open",
  "set_desktop_left_pane_width",
  "set_app_theme",
  "set_app_language",
  "open_official_site",
  "resolve_uuid_conflict",
  "dismiss_notice",
  "trigger_quota_sync",
  "update_app_settings",
  "test_reply_notification",
  "switch_direct_chat_topic",
  "delete_direct_chat_topic",
  "save_prompt_template",
  "delete_prompt_template",
  "upsert_note",
  "delete_note",
  "export_note_markdown",
  "set_ai_note_access",
  "resolve_ai_note_action",
  "undo_ai_note_action",
  "add_custom_provider",
  "delete_custom_provider",
  "update_webdav_auto_sync",
  "update_cloud_sync_config",
  "export_cloud_sync_config_qr",
  "import_cloud_sync_config_uri",
  "select_group_chat",
  "create_group_chat",
  "update_group_chat",
  "delete_group_chat",
  "send_group_message",
  "retry_group_message",
  "resolve_group_approval",
  "load_cached_media",
  "load_chat_history",
  "save_cached_media_to_downloads",
  "sync_group_message_reply",
  "clear_group_messages",
  "start_group_new_topic",
  "update_group_knowledge",
  "append_group_shared_context",
  "upsert_external_agent",
  "delete_external_agent",
  "update_group_workflow",
  "reset_group_thread_binding",
  "get_site_adapters",
  "save_site_adapter_overrides",
  "reset_site_adapter_overrides",
  "check_for_updates",
  "download_and_install_update",
  "get_community_qr",
  "window_control",
  "open_external_url",
  "export_sync_bundle",
  "import_sync_bundle",
  "start_lan_sync_share",
  "start_relay_sync_share",
  "stop_lan_sync_share",
  "pull_lan_sync_share",
  "scan_sync_qr_code",
  "test_webdav_sync",
  "push_webdav_sync",
  "pull_webdav_sync",
  "test_cloud_sync",
  "push_cloud_sync",
  "pull_cloud_sync",
  "self_hosted_sync_auth",
  "self_hosted_sync_list_devices",
  "self_hosted_sync_revoke_device",
  "self_hosted_sync_logout",
  "self_hosted_sync_pull_events_now",
  "get_browser_bridge_status",
  "update_browser_bridge_config",
  "open_browser_extension_dir",
  "get_im_channel_statuses",
  "save_im_channel",
  "delete_im_channel",
  "get_dispatch_status",
  "save_dispatch_config",
  "get_autostart_enabled",
  "set_autostart_enabled",
  "start_wechat_ilink_qr_login",
  "poll_wechat_ilink_qr_login",
  "fetch_openai_models",
  "check_desktop_control_permissions",
  "open_desktop_permission_settings",
  "update_computer_use_settings",
  "stop_desktop_control",
  "resolve_desktop_approval",
  "get_local_mcp_status",
  "update_local_mcp_server",
  "upsert_mcp_server",
  "delete_mcp_server",
  "test_mcp_server",
  "pick_local_attachment_files",
];

fn main() {
  if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios") {
    let out_dir = std::env::var("OUT_DIR").expect("missing OUT_DIR");
    let target = std::env::var("TARGET").expect("missing TARGET");
    println!("cargo:rerun-if-changed=mobile-sing-box");
    println!("cargo:rerun-if-changed=mobile-sing-box/build.sh");
    println!("cargo:rerun-if-changed=mobile-sing-box/go.mod");
    println!("cargo:rerun-if-changed=mobile-sing-box/go.sum");
    println!("cargo:rerun-if-changed=mobile-sing-box/main.go");
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    let status = std::process::Command::new("bash")
      .args(["mobile-sing-box/build.sh", "ios", &out_dir, &target])
      .status()
      .expect("failed to execute the mobile sing-box build");
    assert!(status.success(), "failed to build mobile sing-box");
    println!("cargo:rustc-link-search=native={out_dir}");
    println!("cargo:rustc-link-lib=static=diehao_sing_box");
    println!("cargo:rustc-link-lib=framework=CoreFoundation");
    println!("cargo:rustc-link-lib=framework=Security");
    println!("cargo:rustc-link-lib=framework=SystemConfiguration");
    println!("cargo:rustc-link-lib=resolv");
  }
  println!("cargo:rustc-check-cfg=cfg(has_local_extensions)");
  println!("cargo:rerun-if-changed=src/extensions_local");
  println!("cargo:rerun-if-changed=src/extensions_local/mod.rs");
  println!("cargo:rerun-if-changed=src/extensions_local/commands.txt");

  let mut attributes = tauri_build::Attributes::new()
    .app_manifest(tauri_build::AppManifest::new().commands(APP_COMMANDS));

  if std::path::Path::new("src/extensions_local/mod.rs").exists() {
    println!("cargo:rustc-cfg=has_local_extensions");
    if let Ok(raw) = std::fs::read_to_string("src/extensions_local/commands.txt") {
      let refs: Vec<&'static str> = raw
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| -> &'static str { Box::leak(line.to_string().into_boxed_str()) })
        .collect();
      if !refs.is_empty() {
        let leaked: &'static [&'static str] = Box::leak(refs.into_boxed_slice());
        attributes = attributes.plugin(
          "pro",
          tauri_build::InlinedPlugin::new().commands(leaked),
        );
      }
    }
  }

  tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
