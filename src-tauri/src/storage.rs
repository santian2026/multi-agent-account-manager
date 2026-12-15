use crate::providers::ProviderId;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

mod database;
pub use database::{AccountStorage, MessageWrites};
pub const STORE_VERSION: u32 = 2;

/// Account-store sentinel files. Any one of them existing in a data
/// directory means that directory already holds account data (current
/// SQLite store, legacy JSON store, or the JSON backup left after the
/// JSON -> SQLite migration) and must never be overwritten or treated
/// as empty by portable/legacy migration.
pub const ACCOUNT_STORE_SENTINELS: [&str; 3] =
  ["accounts.db", "accounts.json", "accounts.json.bak"];

/// Marker written into the portable data dir when legacy migration was
/// needed but failed. While it exists and no sentinel file is present,
/// storage refuses to create a fresh empty store (which would seal the
/// legacy data out forever); the next launch retries the migration.
pub const PORTABLE_MIGRATION_FAILED_MARKER: &str = ".portable-migration-failed";

/// Marker written before portable migration lands any file, listing the
/// account-group files about to land; removed only after the whole group
/// is in place. If it survives to the next launch, landing was cut short
/// (power loss / kill) and the portable dir may hold a partial sentinel
/// set: that partial set must not seal the legacy data out, so startup
/// removes the listed files and retries the migration from legacy.
pub const PORTABLE_MIGRATION_INCOMPLETE_MARKER: &str = ".portable-migration-incomplete";

pub fn has_account_store_data(dir: &Path) -> bool {
  // A metadata error is treated as "data present": never migrate over,
  // and never fall through to creating an empty store, on uncertainty.
  ACCOUNT_STORE_SENTINELS
    .iter()
    .any(|name| dir.join(name).try_exists().unwrap_or(true))
}

fn default_true() -> bool {
  true
}

fn default_relay_hops() -> u8 {
  2
}

fn default_silent_sync_interval_mins() -> u16 {
  15
}

fn default_webdav_filename() -> String {
  "maam-sync.maam".to_string()
}

fn default_auto_push_interval_mins() -> u16 {
  10
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloudSyncProvider {
  #[default]
  Webdav,
  Http,
  Cloudflare,
  GithubGist,
  SelfHosted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavConfig {
  #[serde(default)]
  pub provider: CloudSyncProvider,
  #[serde(default)]
  pub url: String,
  #[serde(default)]
  pub username: String,
  #[serde(default)]
  pub password: String,
  #[serde(default = "default_webdav_filename")]
  pub filename: String,
  #[serde(default)]
  pub auth_header_name: String,
  #[serde(default)]
  pub auth_token: String,
  #[serde(default)]
  pub gist_id: String,
  #[serde(default)]
  pub slot_id: String,
  #[serde(default)]
  pub sync_device_id: String,
  #[serde(default)]
  pub sync_events_cursor: u64,
  #[serde(default = "default_true")]
  pub sync_realtime_enabled: bool,
  #[serde(default)]
  pub auto_sync_enabled: bool,
  #[serde(default = "default_true")]
  pub auto_pull_on_startup: bool,
  #[serde(default = "default_true")]
  pub auto_push_on_auth: bool,
  #[serde(default = "default_true")]
  pub auto_pull_on_resume: bool,
  #[serde(default = "default_auto_push_interval_mins")]
  pub auto_push_interval_mins: u16,
  #[serde(default)]
  pub auto_include_proxy: bool,
  #[serde(default)]
  pub sync_passphrase: String,
  #[serde(default)]
  pub last_sync_at_ms: u64,
  #[serde(default)]
  pub last_remote_exported_at_ms: u64,
  #[serde(default)]
  pub last_sync_status: String,
}

impl WebDavConfig {
  pub fn ensure_device_id(&mut self) -> String {
    let clean = self.sync_device_id.trim();
    if clean.len() >= 8 {
      let id = clean.to_string();
      if self.sync_device_id != id {
        self.sync_device_id = id.clone();
      }
      return id;
    }
    let id = Uuid::new_v4().hyphenated().to_string();
    self.sync_device_id = id.clone();
    id
  }
}

impl Default for WebDavConfig {
  fn default() -> Self {
    Self {
      provider: CloudSyncProvider::Webdav,
      url: String::new(),
      username: String::new(),
      password: String::new(),
      filename: default_webdav_filename(),
      auth_header_name: String::new(),
      auth_token: String::new(),
      gist_id: String::new(),
      slot_id: "default".to_string(),
      sync_device_id: String::new(),
      sync_events_cursor: 0,
      sync_realtime_enabled: true,
      auto_sync_enabled: false,
      auto_pull_on_startup: true,
      auto_push_on_auth: true,
      auto_pull_on_resume: true,
      auto_push_interval_mins: default_auto_push_interval_mins(),
      auto_include_proxy: false,
      sync_passphrase: String::new(),
      last_sync_at_ms: 0,
      last_remote_exported_at_ms: 0,
      last_sync_status: String::new(),
    }
  }
}

pub fn default_global_shortcut() -> String {
  #[cfg(target_os = "macos")]
  {
    "CommandOrControl+Shift+M".to_string()
  }
  #[cfg(not(target_os = "macos"))]
  {
    "CommandOrControl+Shift+M".to_string()
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayProxyConfig {
  #[serde(default)]
  pub enabled: bool,
  #[serde(default)]
  pub pool_id: Option<String>,
  #[serde(default)]
  pub node_id: Option<String>,
  #[serde(default)]
  pub manual_url: Option<String>,
  #[serde(default = "default_true")]
  pub bypass_tun: bool,
  #[serde(default)]
  pub enable_ipv6: bool,
}

impl Default for RelayProxyConfig {
  fn default() -> Self {
    Self {
      enabled: false,
      pool_id: None,
      node_id: None,
      manual_url: None,
      bypass_tun: true,
      enable_ipv6: false,
    }
  }
}

pub const VALID_REPLY_SOUND_PRESETS: &[&str] = &["crystal", "pop", "marimba", "piano"];

pub fn normalize_reply_sound_preset(raw: &str) -> String {
  let normalized = raw.trim().to_ascii_lowercase();
  if VALID_REPLY_SOUND_PRESETS.contains(&normalized.as_str()) {
    normalized
  } else {
    "crystal".to_string()
  }
}

fn default_reply_sound_preset() -> String {
  "crystal".to_string()
}

pub const MIN_UI_ZOOM_PERCENT: u16 = 70;
pub const MAX_UI_ZOOM_PERCENT: u16 = 150;
pub const MIN_WARM_DESKTOP_VIEWS: u8 = 2;
pub const MAX_WARM_DESKTOP_VIEWS_LIMIT: u8 = 24;
pub const DEFAULT_WARM_DESKTOP_VIEWS: u8 = 10;
pub const DEFAULT_IDLE_RECLAIM_MINS: u16 = 30;
pub const MAX_IDLE_RECLAIM_MINS: u16 = 180;

pub fn normalize_max_warm_desktop_views(raw: u8) -> u8 {
  raw.clamp(MIN_WARM_DESKTOP_VIEWS, MAX_WARM_DESKTOP_VIEWS_LIMIT)
}

pub fn normalize_idle_reclaim_mins(raw: u16) -> u16 {
  raw.min(MAX_IDLE_RECLAIM_MINS)
}

fn default_max_warm_desktop_views() -> u8 {
  DEFAULT_WARM_DESKTOP_VIEWS
}

fn default_idle_reclaim_mins() -> u16 {
  DEFAULT_IDLE_RECLAIM_MINS
}

pub fn normalize_ui_zoom_percent(raw: u16) -> u16 {
  raw.clamp(MIN_UI_ZOOM_PERCENT, MAX_UI_ZOOM_PERCENT)
}

fn default_ui_zoom_percent() -> u16 {
  100
}

fn default_reply_sound_volume() -> u8 {
  85
}

pub const DEFAULT_BROWSER_BRIDGE_PORT: u16 = 17865;
pub const DEFAULT_BROWSER_BRIDGE_MAX_STEPS: u8 = 12;

fn default_browser_bridge_port() -> u16 {
  DEFAULT_BROWSER_BRIDGE_PORT
}

fn default_browser_bridge_max_steps() -> u8 {
  DEFAULT_BROWSER_BRIDGE_MAX_STEPS
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserBridgeConfig {
  #[serde(default)]
  pub enabled: bool,
  #[serde(default = "default_browser_bridge_port")]
  pub port: u16,
  #[serde(default)]
  pub token: String,
  #[serde(default = "default_browser_bridge_max_steps")]
  pub max_agent_steps: u8,
  #[serde(default = "default_true")]
  pub require_approval_for_sensitive: bool,
}

impl Default for BrowserBridgeConfig {
  fn default() -> Self {
    Self {
      enabled: false,
      port: DEFAULT_BROWSER_BRIDGE_PORT,
      token: String::new(),
      max_agent_steps: DEFAULT_BROWSER_BRIDGE_MAX_STEPS,
      require_approval_for_sensitive: true,
    }
  }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserBridgeStatus {
  pub supported: bool,
  pub enabled: bool,
  pub running: bool,
  pub port: u16,
  pub connected_clients: usize,
  pub last_error: Option<String>,
  pub extension_dir: Option<String>,
}

pub const DEFAULT_WECHAT_ILINK_BASE_URL: &str = "https://ilinkai.weixin.qq.com";

fn default_wechat_ilink_base_url() -> String {
  DEFAULT_WECHAT_ILINK_BASE_URL.to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImChannelKind {
  WechatIlink,
  QqBot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImChannelTargetKind {
  #[default]
  Group,
  Direct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImChannelReplyMode {
  #[default]
  Summary,
  All,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImChannelConfig {
  pub id: String,
  pub name: String,
  pub kind: ImChannelKind,
  #[serde(default)]
  pub enabled: bool,
  #[serde(default)]
  pub target_kind: ImChannelTargetKind,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub target_group_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub target_account: Option<AccountKey>,
  #[serde(default)]
  pub reply_mode: ImChannelReplyMode,
  #[serde(default)]
  pub allow_all_senders: bool,
  #[serde(default)]
  pub allowed_senders: Vec<String>,
  #[serde(default = "default_wechat_ilink_base_url")]
  pub wechat_base_url: String,
  #[serde(default)]
  pub wechat_bot_token: String,
  #[serde(default)]
  pub wechat_bot_id: String,
  #[serde(default)]
  pub wechat_user_id: String,
  #[serde(default)]
  pub wechat_updates_buf: String,
  #[serde(default)]
  pub qq_app_id: String,
  #[serde(default)]
  pub qq_client_secret: String,
  #[serde(default)]
  pub qq_sandbox: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImChannelRuntimeStatus {
  pub id: String,
  pub running: bool,
  pub connected: bool,
  pub state_label: String,
  pub last_error: Option<String>,
  pub last_inbound_at_ms: Option<u64>,
  pub last_sender_id: Option<String>,
  pub handled_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DispatchBridgeConfig {
  #[serde(default)]
  pub enabled: bool,
  #[serde(default)]
  pub server_url: String,
  // 桌面侧 token：只存本机设置文件（与 im 通道 token 同级存放）。
  // 同步/导出包（SyncBundlePayload）不包含 AppSettings，本字段不会进同步包。
  #[serde(default)]
  pub token: String,
  // Snapshot-only flag: true when a token is stored. Snapshot clears `token`
  // so the secret never reaches the frontend; UI uses this for placeholder.
  #[serde(default)]
  pub token_set: bool,
  // UI-only intent: clear the stored desktop token on save. Backend
  // consumes it and persists false; never stored as true.
  #[serde(default)]
  pub clear_token: bool,
  #[serde(default = "default_dispatch_poll_secs")]
  pub poll_interval_secs: u16,
}

pub fn default_dispatch_poll_secs() -> u16 {
  5
}

impl Default for DispatchBridgeConfig {
  fn default() -> Self {
    Self {
      enabled: false,
      server_url: String::new(),
      token: String::new(),
      token_set: false,
      clear_token: false,
      poll_interval_secs: default_dispatch_poll_secs(),
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DispatchBridgeStatus {
  pub running: bool,
  pub connected: bool,
  pub state_label: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub last_error: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub last_poll_at_ms: Option<u64>,
  pub handled_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImWechatQrStartResult {
  pub qrcode: String,
  pub qr_svg_data_url: String,
  pub qrcode_url: String,
  pub base_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImWechatQrPollResult {
  pub status: String,
  pub bot_token: Option<String>,
  pub bot_id: Option<String>,
  pub user_id: Option<String>,
  pub base_url: Option<String>,
  pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComputerUseApprovalMode {
  AlwaysAsk,
  AutoGuiAskShell,
  AutoAll,
}

impl Default for ComputerUseApprovalMode {
  fn default() -> Self {
    Self::AutoGuiAskShell
  }
}

pub fn default_computer_use_blocklist() -> Vec<String> {
  vec![
    "Keychain Access".to_string(),
    "1Password".to_string(),
    "Bitwarden".to_string(),
    "Passwords".to_string(),
    "System Settings".to_string(),
    "com.apple.keychainaccess".to_string(),
    "com.apple.Passwords".to_string(),
  ]
}

pub fn default_computer_use_max_steps() -> u8 {
  0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerUseSettings {
  #[serde(default)]
  pub enabled: bool,
  #[serde(default)]
  pub approval_mode: ComputerUseApprovalMode,
  #[serde(default = "default_computer_use_max_steps")]
  pub max_steps: u8,
  #[serde(default = "default_computer_use_blocklist")]
  pub app_blocklist: Vec<String>,
  #[serde(default)]
  pub app_allowlist: Vec<String>,
  #[serde(default)]
  pub allow_remote_control: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub local_brain_agent_id: Option<String>,
}

impl Default for ComputerUseSettings {
  fn default() -> Self {
    Self {
      enabled: false,
      approval_mode: ComputerUseApprovalMode::AutoGuiAskShell,
      max_steps: default_computer_use_max_steps(),
      app_blocklist: default_computer_use_blocklist(),
      app_allowlist: Vec::new(),
      allow_remote_control: false,
      local_brain_agent_id: None,
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteHostPresence {
  pub device_id: String,
  pub device_name: String,
  pub platform: String,
  pub remote_control_enabled: bool,
  #[serde(default)]
  pub hosted_agent_ids: Vec<String>,
  pub last_seen_ms: u64,
}

pub fn default_local_mcp_port() -> u16 {
  19732
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum McpTransportKind {
  #[default]
  Stdio,
  Http,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerConfig {
  pub id: String,
  pub name: String,
  #[serde(default = "default_true")]
  pub enabled: bool,
  #[serde(default)]
  pub transport: McpTransportKind,
  #[serde(default)]
  pub command: String,
  #[serde(default)]
  pub args: Vec<String>,
  #[serde(default)]
  pub url: String,
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub bearer_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMcpServerConfig {
  #[serde(default)]
  pub enabled: bool,
  #[serde(default = "default_local_mcp_port")]
  pub port: u16,
  #[serde(default)]
  pub token: String,
}

impl Default for LocalMcpServerConfig {
  fn default() -> Self {
    Self {
      enabled: false,
      port: default_local_mcp_port(),
      token: String::new(),
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMcpStatus {
  pub supported: bool,
  pub enabled: bool,
  pub running: bool,
  pub port: u16,
  pub token: String,
  pub endpoint: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpDiscoveredToolInfo {
  pub name: String,
  pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolTestResult {
  pub ok: bool,
  pub tools: Vec<McpDiscoveredToolInfo>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
  #[serde(default = "default_true")]
  pub minimize_to_tray: bool,
  // 开机自启意图（默认关）：每次启动按此 reconcile 系统注册（HKCU Run），
  // 治便携版挪目录后注册路径失效。实际注册由 tauri-plugin-autostart 驱动。
  #[serde(default)]
  pub autostart_enabled: bool,
  #[serde(default = "default_global_shortcut")]
  pub global_shortcut: String,
  #[serde(default = "default_ui_zoom_percent")]
  pub ui_zoom_percent: u16,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub download_directory: Option<PathBuf>,
  #[serde(default)]
  pub auto_approve: bool,
  #[serde(default)]
  pub isolate_same_proxy_keep_alive: bool,
  #[serde(default = "default_max_warm_desktop_views")]
  pub max_warm_desktop_views: u8,
  #[serde(default = "default_idle_reclaim_mins")]
  pub idle_reclaim_mins: u16,
  #[serde(default = "default_silent_sync_interval_mins")]
  pub silent_sync_interval_mins: u16,
  #[serde(default = "default_true")]
  pub enable_protocol_transport: bool,
  #[serde(default = "default_true")]
  pub reply_notification_enabled: bool,
  #[serde(default = "default_true")]
  pub reply_sound_enabled: bool,
  #[serde(default = "default_reply_sound_preset")]
  pub reply_sound_preset: String,
  #[serde(default = "default_reply_sound_volume")]
  pub reply_sound_volume: u8,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub reply_sound_custom_name: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub reply_sound_custom_data_url: Option<String>,
  #[serde(default)]
  pub notify_only_when_background: bool,
  #[serde(default)]
  pub ai_note_access_enabled: bool,
  #[serde(default)]
  pub relay_proxy: RelayProxyConfig,
  #[serde(default)]
  pub webdav: WebDavConfig,
  #[serde(default)]
  pub browser_bridge: BrowserBridgeConfig,
  #[serde(default)]
  pub computer_use: ComputerUseSettings,
  #[serde(default)]
  pub im_channels: Vec<ImChannelConfig>,
  #[serde(default)]
  pub dispatch_bridge: DispatchBridgeConfig,
  #[serde(default)]
  pub mcp_servers: Vec<McpServerConfig>,
  #[serde(default)]
  pub local_mcp: LocalMcpServerConfig,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub provider_order: Vec<String>,
}

impl Default for AppSettings {
  fn default() -> Self {
    Self {
      minimize_to_tray: true,
      autostart_enabled: false,
      global_shortcut: default_global_shortcut(),
      ui_zoom_percent: default_ui_zoom_percent(),
      download_directory: None,
      auto_approve: false,
      isolate_same_proxy_keep_alive: false,
      max_warm_desktop_views: default_max_warm_desktop_views(),
      idle_reclaim_mins: default_idle_reclaim_mins(),
      silent_sync_interval_mins: default_silent_sync_interval_mins(),
      enable_protocol_transport: true,
      reply_notification_enabled: true,
      reply_sound_enabled: true,
      reply_sound_preset: default_reply_sound_preset(),
      reply_sound_volume: default_reply_sound_volume(),
      reply_sound_custom_name: None,
      reply_sound_custom_data_url: None,
      notify_only_when_background: false,
      ai_note_access_enabled: false,
      relay_proxy: RelayProxyConfig::default(),
      webdav: WebDavConfig::default(),
      browser_bridge: BrowserBridgeConfig::default(),
      computer_use: ComputerUseSettings::default(),
      im_channels: Vec::new(),
      dispatch_bridge: DispatchBridgeConfig::default(),
      mcp_servers: Vec::new(),
      local_mcp: LocalMcpServerConfig::default(),
      provider_order: Vec::new(),
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountKey {
  pub provider_id: ProviderId,
  pub uuid: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct QuotaDetail {
  #[serde(default)]
  pub plan_label: String,
  #[serde(default)]
  pub plan_value: String,
  #[serde(default)]
  pub plan_subtext: Option<String>,
  #[serde(default)]
  pub plan_used_percent: Option<u8>,
  #[serde(default)]
  pub extra_label: Option<String>,
  #[serde(default)]
  pub extra_value: Option<String>,
  #[serde(default)]
  pub extra_subtext: Option<String>,
  #[serde(default)]
  pub extra_used_percent: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AuthState {
  #[default]
  Unknown,
  Authenticated,
  LoggedOut,
}

fn default_sub_node_enabled() -> bool {
  true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionNode {
  pub id: String,
  pub name: String,
  pub protocol: String,
  pub server: String,
  pub port: u16,
  pub outbound: serde_json::Value,
  #[serde(default = "default_sub_node_enabled")]
  pub enabled: bool,
}

fn default_proxy_pool_bypass_tun() -> bool {
  true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyPool {
  pub id: String,
  pub name: String,
  #[serde(default)]
  pub proxies: Vec<String>,
  #[serde(default)]
  pub timezone: Option<String>,
  #[serde(default)]
  pub subscription_url: Option<String>,
  #[serde(default)]
  pub node_filter: Option<String>,
  #[serde(default)]
  pub subscription_nodes: Vec<SubscriptionNode>,
  #[serde(default)]
  pub subscription_updated_at_ms: Option<u64>,
  #[serde(default = "default_proxy_pool_bypass_tun")]
  pub bypass_tun: bool,
  #[serde(default)]
  pub dynamic_rotating: bool,
  #[serde(default)]
  pub updated_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CueAgentProfile {
  pub agent_uid: String,
  pub session_uid: String,
  pub name: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub description: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub avatar_url: Option<String>,
  #[serde(default)]
  pub is_manus: bool,
  #[serde(default)]
  pub is_custom: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub role_prompt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountRecord {
  pub provider_id: ProviderId,
  pub uuid: String,
  pub alias: String,
  pub created_at_ms: u64,
  #[serde(default)]
  pub auto_alias: bool,
  #[serde(default)]
  pub proxy_url: Option<String>,
  #[serde(default)]
  pub proxy_via_relay: bool,
  #[serde(default)]
  pub proxy_pool_id: Option<String>,
  #[serde(default)]
  pub proxy_pool_node_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub proxy_session_nonce: Option<String>,
  #[serde(default)]
  pub timezone: Option<String>,
  #[serde(default)]
  pub avatar_url: Option<String>,
  #[serde(default)]
  pub quota_text: Option<String>,
  #[serde(default)]
  pub quota_percent: Option<u8>,
  #[serde(default)]
  pub quota_detail: Option<QuotaDetail>,
  #[serde(default)]
  pub auth_state: AuthState,
  #[serde(default)]
  pub auth_updated_at_ms: u64,
  #[serde(default)]
  pub cookie_expires_at_ms: Option<u64>,
  #[serde(default)]
  pub cookie_session_only: bool,
  #[serde(default)]
  pub lightweight_chat: bool,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub cue_agents: Vec<CueAgentProfile>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub active_cue_agent_uid: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictItem {
  pub uuid: String,
  pub providers: Vec<ProviderId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupReplyStatus {
  Queued,
  Sending,
  Streaming,
  WaitingApproval,
  #[default]
  Done,
  NeedsAuth,
  Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSharedSkill {
  pub id: String,
  pub name: String,
  #[serde(default)]
  pub description: String,
  #[serde(default)]
  pub content: String,
  #[serde(default = "default_true")]
  pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupMemberRole {
  pub member: AccountKey,
  #[serde(default)]
  pub role: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub cue_agent_uid: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupWorkflowMode {
  #[default]
  Parallel,
  Review,
  A2aRelay,
  Commander,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupThreadBinding {
  pub member: AccountKey,
  pub thread_url: String,
  #[serde(default)]
  pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalAgentKind {
  OpenaiApi,
  LocalCli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalAgentRecord {
  pub id: String,
  pub kind: ExternalAgentKind,
  pub name: String,
  #[serde(default)]
  pub base_url: String,
  #[serde(default)]
  pub api_key: String,
  #[serde(default)]
  pub model: String,
  #[serde(default)]
  pub command: String,
  #[serde(default)]
  pub args: Vec<String>,
  #[serde(default)]
  pub workdir: Option<String>,
  #[serde(default)]
  pub created_at_ms: u64,
  #[serde(default)]
  pub provider_preset: String,
  #[serde(default)]
  pub supports_vision: bool,
  #[serde(default)]
  pub enable_computer_use: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub host_device_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub host_device_name: Option<String>,
}

impl ExternalAgentRecord {
  pub fn is_local_only_endpoint(base_url: &str) -> bool {
    let raw = base_url.trim();
    if raw.is_empty() {
      return false;
    }
    let candidate = if raw.contains("://") {
      raw.to_string()
    } else {
      format!("https://{raw}")
    };
    let Ok(parsed) = url::Url::parse(&candidate) else {
      return false;
    };
    let Some(host) = parsed.host_str().map(|s| {
      s.trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase()
    }) else {
      return false;
    };
    if matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1" | "0.0.0.0")
      || host.ends_with(".local")
      || host.ends_with(".localhost")
    {
      return true;
    }
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
      return ip.is_private() || ip.is_loopback() || ip.is_link_local();
    }
    if let Ok(ip6) = host.parse::<std::net::Ipv6Addr>() {
      return ip6.is_loopback();
    }
    false
  }

  pub fn requires_host_binding(&self) -> bool {
    self.kind == ExternalAgentKind::LocalCli
      || self.enable_computer_use
      || Self::is_local_only_endpoint(&self.base_url)
  }

  pub fn account_key(&self) -> AccountKey {
    AccountKey {
      provider_id: match self.kind {
        ExternalAgentKind::OpenaiApi => ProviderId::api(),
        ExternalAgentKind::LocalCli => ProviderId::cli(),
      },
      uuid: self.id.clone(),
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupMediaAttachment {
  pub kind: String,
  pub url: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub mime_type: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub name: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub local_path: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub text_preview: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub size_bytes: Option<u64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub sync_blob_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectApprovalOption {
  pub label: String,
  pub decision: String,
  #[serde(default)]
  pub destructive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectApprovalRequest {
  pub provider: String,
  pub approval_id: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub conversation_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub dispatch_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub display_hint: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub message_revision: Option<i64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub allow_always_scope: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub input_mode: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub input_placeholder: Option<String>,
  pub summary: String,
  #[serde(default)]
  pub options: Vec<DirectApprovalOption>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiNoteActionKind {
  Create,
  Append,
  Replace,
  Delete,
  Read,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiNoteActionStatus {
  Executed,
  PendingApproval,
  Rejected,
  Undone,
  Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiNoteActionRecord {
  pub id: String,
  pub kind: AiNoteActionKind,
  pub status: AiNoteActionStatus,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub note_id: Option<String>,
  #[serde(default)]
  pub title: String,
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub content: String,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub tags: Vec<String>,
  #[serde(default)]
  pub pinned: Option<bool>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub previous_note: Option<NoteRecord>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub summary: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupAttachment {
  pub filename: String,
  pub mime_type: String,
  pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupTaskKind {
  #[default]
  Reply,
  A2aRelay,
  CommanderPlan,
  CommanderWorker,
  CommanderSummary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupReplyTask {
  pub user_msg_id: String,
  pub prompt: String,
  #[serde(default)]
  pub kind: GroupTaskKind,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub instruction: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub fallback_instruction: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub attachment: Option<GroupAttachment>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub dot_receipt: Option<crate::protocol_dot::DotFollowupMeta>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub submitted_prompt: Option<String>,
  #[serde(default)]
  pub submission_unconfirmed: bool,
  #[serde(default)]
  pub await_dispatch: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub commander_round_limit: Option<u8>,
  #[serde(default)]
  pub has_dispatch: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub worker_label: Option<(String, String)>,
}

impl GroupReplyTask {
  pub fn new(user_msg_id: &str, prompt: &str, kind: GroupTaskKind) -> Self {
    Self {
      user_msg_id: user_msg_id.to_string(),
      prompt: prompt.to_string(),
      kind,
      instruction: None,
      fallback_instruction: None,
      attachment: None,
      dot_receipt: None,
      submitted_prompt: None,
      submission_unconfirmed: false,
      await_dispatch: false,
      commander_round_limit: None,
      has_dispatch: false,
      worker_label: None,
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupChatMessage {
  pub id: String,
  pub role: String,
  #[serde(default)]
  pub sender: Option<AccountKey>,
  #[serde(default)]
  pub sender_name: String,
  #[serde(default)]
  pub content: String,
  #[serde(default)]
  pub created_at_ms: u64,
  #[serde(default)]
  pub status: GroupReplyStatus,
  #[serde(default)]
  pub targets: Vec<AccountKey>,
  #[serde(default)]
  pub error: Option<String>,
  #[serde(default)]
  pub stage_label: Option<String>,
  #[serde(default)]
  pub hop_depth: u8,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub auto_routed_channel: Option<String>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub media: Vec<GroupMediaAttachment>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub pending_approval: Option<DirectApprovalRequest>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub remote_id: Option<String>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub note_actions: Vec<AiNoteActionRecord>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub reply_to_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub task: Option<Box<GroupReplyTask>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupChatRecord {
  pub id: String,
  pub name: String,
  #[serde(default)]
  pub members: Vec<AccountKey>,
  #[serde(default)]
  pub created_at_ms: u64,
  #[serde(default)]
  pub messages: Vec<GroupChatMessage>,
  #[serde(default)]
  pub shared_context: String,
  #[serde(default)]
  pub shared_skills: Vec<GroupSharedSkill>,
  #[serde(default)]
  pub member_roles: Vec<GroupMemberRole>,
  #[serde(default)]
  pub workflow_mode: GroupWorkflowMode,
  #[serde(default = "default_relay_hops")]
  pub max_relay_hops: u8,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub commander: Option<AccountKey>,
  #[serde(default)]
  pub thread_bindings: Vec<GroupThreadBinding>,
  #[serde(default = "default_true")]
  pub cross_member_context: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteRecord {
  pub id: String,
  pub title: String,
  #[serde(default)]
  pub content: String,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub tags: Vec<String>,
  #[serde(default)]
  pub pinned: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub source_label: Option<String>,
  #[serde(default)]
  pub created_at_ms: u64,
  #[serde(default)]
  pub updated_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectChatTopic {
  pub id: String,
  pub title: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub thread_url: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub last_remote_event_id: Option<String>,
  #[serde(default)]
  pub updated_at_ms: u64,
  #[serde(default)]
  pub messages: Vec<GroupChatMessage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptTemplate {
  pub id: String,
  pub shortcut: String,
  pub title: String,
  pub content: String,
}

pub fn default_prompt_templates() -> Vec<PromptTemplate> {
  vec![
    PromptTemplate {
      id: "builtin-sum".to_string(),
      shortcut: "sum".to_string(),
      title: "总结核心要点".to_string(),
      content: "请用条理清晰的分点方式总结以上内容的核心结论、关键数据与待办事项：\n".to_string(),
    },
    PromptTemplate {
      id: "builtin-tr".to_string(),
      shortcut: "tr".to_string(),
      title: "中英专业翻译".to_string(),
      content: "请将以下内容自然准确地翻译为简体中文（如原文已是中文则译为地道英文），保留专业术语：\n".to_string(),
    },
    PromptTemplate {
      id: "builtin-code".to_string(),
      shortcut: "code".to_string(),
      title: "代码审查与优化".to_string(),
      content: "请审查以下代码或报错信息，指出潜在 bug、性能隐患并给出直接可运行的修改方案：\n".to_string(),
    },
    PromptTemplate {
      id: "builtin-polish".to_string(),
      shortcut: "polish".to_string(),
      title: "润色与精简表达".to_string(),
      content: "请在不改变原意的前提下润色以下文案，使表达更简洁、专业且重点突出：\n".to_string(),
    },
  ]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomProviderRecord {
  pub id: String,
  pub name: String,
  #[serde(default)]
  pub short_name: String,
  pub entry_url: String,
  #[serde(default)]
  pub allowed_hosts: Vec<String>,
  #[serde(default)]
  pub created_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CueDirectChatRecord {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub provider_id: Option<ProviderId>,
  pub account_uuid: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub thread_url: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub last_remote_event_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub active_topic_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub active_topic_title: Option<String>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub archived_topics: Vec<DirectChatTopic>,
  #[serde(default)]
  pub messages: Vec<GroupChatMessage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountsStoreFile {
  pub version: u32,
  pub accounts: Vec<AccountRecord>,
  pub last_committed: Option<AccountKey>,
  pub pending_cleanup: Vec<AccountKey>,
  #[serde(default)]
  pub group_chats: Vec<GroupChatRecord>,
  #[serde(default)]
  pub external_agents: Vec<ExternalAgentRecord>,
  #[serde(default)]
  pub cue_direct_chats: Vec<CueDirectChatRecord>,
  #[serde(default)]
  pub proxy_pools: Vec<ProxyPool>,
  #[serde(default)]
  pub custom_providers: Vec<CustomProviderRecord>,
  #[serde(default = "default_prompt_templates")]
  pub prompt_templates: Vec<PromptTemplate>,
  #[serde(default)]
  pub notes: Vec<NoteRecord>,
  #[serde(default)]
  pub settings: AppSettings,
}

impl Default for AccountsStoreFile {
  fn default() -> Self {
    Self {
      version: STORE_VERSION,
      accounts: Vec::new(),
      last_committed: None,
      pending_cleanup: Vec::new(),
      group_chats: Vec::new(),
      external_agents: Vec::new(),
      cue_direct_chats: Vec::new(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: default_prompt_templates(),
      notes: Vec::new(),
      settings: AppSettings::default(),
    }
  }
}

pub struct LoadedAccountsStore {
  pub storage: AccountStorage,
  pub store: AccountsStoreFile,
  pub conflicts: Vec<ConflictItem>,
  pub startup_notice: Option<String>,
}

pub fn now_ms() -> u64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_millis() as u64)
    .unwrap_or(0)
}

pub fn normalize_uuid(raw: &str) -> Option<String> {
  Uuid::parse_str(raw.trim()).ok().map(|u| u.hyphenated().to_string())
}

pub fn parse_cue_role_uuid(raw: &str) -> Option<(String, Option<String>)> {
  let trimmed = raw.trim();
  if let Some((acc_part, role_part)) = trimmed.split_once('#') {
    let base = normalize_uuid(acc_part)?;
    let role_uid = role_part.trim();
    if role_uid.is_empty()
      || role_uid.chars().count() > 128
      || role_uid.chars().any(char::is_whitespace)
    {
      return None;
    }
    Some((base, Some(role_uid.to_string())))
  } else {
    normalize_uuid(trimmed).map(|u| (u, None))
  }
}

pub fn format_cue_role_uuid(account_uuid: &str, agent_uid: &str) -> String {
  format!("{}#{}", account_uuid.trim(), agent_uid.trim())
}

pub fn base_account_key(key: &AccountKey) -> AccountKey {
  if key.provider_id.is_cue() {
    if let Some((base_uuid, _)) = parse_cue_role_uuid(&key.uuid) {
      return AccountKey {
        provider_id: key.provider_id.clone(),
        uuid: base_uuid,
      };
    }
  }
  key.clone()
}

pub fn cue_role_uid_from_key(key: &AccountKey) -> Option<&str> {
  if !key.provider_id.is_cue() {
    return None;
  }
  let (_, role_part) = key.uuid.split_once('#')?;
  let clean = role_part.trim();
  if clean.is_empty() {
    None
  } else {
    Some(clean)
  }
}

pub fn detect_conflicts(accounts: &[AccountRecord]) -> Vec<ConflictItem> {
  let mut by_uuid: BTreeMap<String, Vec<ProviderId>> = BTreeMap::new();
  for acc in accounts {
    let entry = by_uuid.entry(acc.uuid.clone()).or_default();
    if !entry.contains(&acc.provider_id) {
      entry.push(acc.provider_id.clone());
    }
  }
  let mut count_by_uuid: BTreeMap<String, usize> = BTreeMap::new();
  for acc in accounts {
    *count_by_uuid.entry(acc.uuid.clone()).or_insert(0) += 1;
  }
  let mut conflicts = Vec::new();
  for (uuid, providers) in by_uuid {
    let total = count_by_uuid.get(&uuid).copied().unwrap_or(0);
    if providers.len() > 1 || total > 1 {
      conflicts.push(ConflictItem { uuid, providers });
    }
  }
  conflicts
}

fn parse_key_or_legacy_muse(val: &Value) -> Option<AccountKey> {
  if let Some(raw_uuid) = val.as_str() {
    return normalize_uuid(raw_uuid).map(|uuid| AccountKey {
      provider_id: ProviderId::muse(),
      uuid,
    });
  }
  let obj = val.as_object()?;
  let raw_uuid = obj
    .get("uuid")
    .or_else(|| obj.get("accountUuid"))
    .or_else(|| obj.get("id"))
    .and_then(|v| v.as_str())?;
  let provider_id = match obj.get("providerId").or_else(|| obj.get("provider_id")) {
    Some(v) => ProviderId::parse(v.as_str()?)?,
    None => ProviderId::muse(),
  };
  let uuid = if provider_id.is_cue() {
    let (base, role) = parse_cue_role_uuid(raw_uuid)?;
    match role {
      Some(uid) => format_cue_role_uuid(&base, &uid),
      None => base,
    }
  } else {
    normalize_uuid(raw_uuid)?
  };
  Some(AccountKey { provider_id, uuid })
}

fn migrate_from_value(root: impl std::borrow::Borrow<Value>) -> Result<(AccountsStoreFile, bool), String> {
  let root = root.borrow();
  let obj = root
    .as_object()
    .ok_or_else(|| "accounts.json 根节点不是对象".to_string())?;

  let file_version = obj
    .get("version")
    .and_then(|v| v.as_u64())
    .map(|v| v as u32)
    .unwrap_or(1);

  let mut dirty = file_version < STORE_VERSION;
  let is_legacy = dirty;

  let mut custom_providers = Vec::new();
  let mut valid_custom_ids = HashSet::new();
  if let Some(cp_arr) = obj
    .get("customProviders")
    .or_else(|| obj.get("custom_providers"))
    .and_then(|v| v.as_array())
  {
    for cp_val in cp_arr {
      if custom_providers.len() >= 30 {
        dirty = true;
        break;
      }
      let Some(cp_obj) = cp_val.as_object() else {
        dirty = true;
        continue;
      };
      let raw_id = cp_obj.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
      let Some(pid) = ProviderId::parse(raw_id).filter(|p| p.is_custom()) else {
        dirty = true;
        continue;
      };
      if !valid_custom_ids.insert(pid.as_str().to_string()) {
        dirty = true;
        continue;
      }
      let name = cp_obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().chars().take(40).collect::<String>())
        .unwrap_or_default();
      let entry_url = cp_obj
        .get("entryUrl")
        .or_else(|| cp_obj.get("entry_url"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
      let Ok(parsed_url) = url::Url::parse(entry_url) else {
        valid_custom_ids.remove(pid.as_str());
        dirty = true;
        continue;
      };
      if parsed_url.scheme() != "https" || parsed_url.host_str().is_none_or(|h| h.trim().is_empty()) {
        valid_custom_ids.remove(pid.as_str());
        dirty = true;
        continue;
      }
      let short_name = cp_obj
        .get("shortName")
        .or_else(|| cp_obj.get("short_name"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().chars().take(16).collect::<String>())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| name.chars().take(12).collect());
      if name.is_empty() {
        valid_custom_ids.remove(pid.as_str());
        dirty = true;
        continue;
      }
      let allowed_hosts = cp_obj
        .get("allowedHosts")
        .or_else(|| cp_obj.get("allowed_hosts"))
        .and_then(|v| v.as_array())
        .map(|arr| {
          arr
            .iter()
            .filter_map(|v| v.as_str())
            .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
        })
        .unwrap_or_default();
      let created_at_ms = cp_obj
        .get("createdAtMs")
        .or_else(|| cp_obj.get("created_at_ms"))
        .and_then(|v| v.as_u64())
        .unwrap_or_else(now_ms);
      custom_providers.push(CustomProviderRecord {
        id: pid.as_str().to_string(),
        name,
        short_name,
        entry_url: parsed_url.to_string(),
        allowed_hosts,
        created_at_ms,
      });
    }
  }

  let mut accounts = Vec::new();

  if let Some(arr) = obj.get("accounts").and_then(|v| v.as_array()) {
    for item in arr {
      let item_obj = item
        .as_object()
        .ok_or_else(|| "账号条目格式错误".to_string())?;
      let raw_uuid = item_obj
        .get("uuid")
        .or_else(|| item_obj.get("id"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "账号缺少 UUID".to_string())?;
      let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "账号 UUID 非法".to_string())?;
      let provider_id = match item_obj.get("providerId").or_else(|| item_obj.get("provider_id")) {
        Some(v) => {
          let s = v.as_str().ok_or_else(|| "providerId 非法".to_string())?;
          match ProviderId::parse(s) {
            Some(pid) => pid,
            None if s.trim().to_ascii_lowercase().starts_with("custom-") => {
              dirty = true;
              continue;
            }
            None => return Err(format!("未知服务标识: {s}")),
          }
        }
        None if is_legacy => ProviderId::muse(),
        None => return Err("新版配置账号缺少 providerId".to_string()),
      };
      if !provider_id.is_builtin() && !valid_custom_ids.contains(provider_id.as_str()) {
        dirty = true;
        continue;
      }
      let alias = item_obj
        .get("alias")
        .or_else(|| item_obj.get("name"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("账号 {}", &uuid[..8]));
      let created_at_ms = item_obj
        .get("createdAtMs")
        .or_else(|| item_obj.get("created_at_ms"))
        .and_then(|v| v.as_u64())
        .unwrap_or_else(now_ms);

      let auto_alias = item_obj
        .get("autoAlias")
        .or_else(|| item_obj.get("auto_alias"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
      let proxy_url = item_obj
        .get("proxyUrl")
        .or_else(|| item_obj.get("proxy_url"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
      let timezone = item_obj
        .get("timezone")
        .or_else(|| item_obj.get("timeZone"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
      let avatar_url = item_obj
        .get("avatarUrl")
        .or_else(|| item_obj.get("avatar_url"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());
      let auth_state = item_obj
        .get("authState")
        .or_else(|| item_obj.get("auth_state"))
        .and_then(|v| serde_json::from_value::<AuthState>(v.clone()).ok())
        .unwrap_or_default();
      let mut quota_detail = item_obj
        .get("quotaDetail")
        .or_else(|| item_obj.get("quota_detail"))
        .and_then(|v| serde_json::from_value::<QuotaDetail>(v.clone()).ok())
        .filter(|d| !d.plan_label.trim().is_empty() || !d.plan_value.trim().is_empty());
      let mut quota_text = item_obj
        .get("quotaText")
        .or_else(|| item_obj.get("quota_text"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());
      let mut quota_percent = item_obj
        .get("quotaPercent")
        .or_else(|| item_obj.get("quota_percent"))
        .and_then(|v| v.as_u64())
        .map(|n| n.min(100) as u8);
      if quota_detail.is_none() && quota_text.as_deref() == Some("剩余额度 100%") {
        quota_text = None;
        quota_percent = None;
      }
      let mut cookie_expires_at_ms = item_obj
        .get("cookieExpiresAtMs")
        .or_else(|| item_obj.get("cookie_expires_at_ms"))
        .and_then(|v| v.as_u64());
      let mut cookie_session_only = item_obj
        .get("cookieSessionOnly")
        .or_else(|| item_obj.get("cookie_session_only"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
      let lightweight_chat = item_obj
        .get("lightweightChat")
        .or_else(|| item_obj.get("lightweight_chat"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
      if cookie_expires_at_ms.is_some() {
        cookie_session_only = false;
      }
      if auth_state == AuthState::LoggedOut {
        quota_detail = None;
        quota_text = None;
        quota_percent = None;
        cookie_expires_at_ms = None;
        cookie_session_only = false;
      }

      let proxy_pool_id = item_obj
        .get("proxyPoolId")
        .or_else(|| item_obj.get("proxy_pool_id"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
      let proxy_pool_node_id = if proxy_pool_id.is_some() {
        item_obj
          .get("proxyPoolNodeId")
          .or_else(|| item_obj.get("proxy_pool_node_id"))
          .and_then(|v| v.as_str())
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .map(ToString::to_string)
      } else {
        None
      };
      let proxy_session_nonce = item_obj
        .get("proxySessionNonce")
        .or_else(|| item_obj.get("proxy_session_nonce"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
      let proxy_via_relay = if proxy_pool_id.is_none() && proxy_url.is_some() {
        item_obj
          .get("proxyViaRelay")
          .or_else(|| item_obj.get("proxy_via_relay"))
          .and_then(|v| v.as_bool())
          .unwrap_or(false)
      } else {
        false
      };
      let cue_agents = item_obj
        .get("cueAgents")
        .or_else(|| item_obj.get("cue_agents"))
        .and_then(|v| serde_json::from_value::<Vec<CueAgentProfile>>(v.clone()).ok())
        .unwrap_or_default();
      let active_cue_agent_uid = item_obj
        .get("activeCueAgentUid")
        .or_else(|| item_obj.get("active_cue_agent_uid"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
      let auth_updated_at_ms = item_obj
        .get("authUpdatedAtMs")
        .or_else(|| item_obj.get("auth_updated_at_ms"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

      accounts.push(AccountRecord {
        provider_id,
        uuid,
        alias,
        created_at_ms,
        auto_alias,
        proxy_url,
        proxy_via_relay,
        proxy_pool_id,
        proxy_pool_node_id,
        proxy_session_nonce,
        timezone,
        avatar_url,
        quota_text,
        quota_percent,
        quota_detail,
        auth_state,
        auth_updated_at_ms,
        cookie_expires_at_ms,
        cookie_session_only,
        lightweight_chat,
        cue_agents,
        active_cue_agent_uid,
      });
    }
  }

  let last_committed_raw = obj
    .get("lastCommitted")
    .or_else(|| obj.get("last_committed"))
    .or_else(|| obj.get("lastOpened"))
    .or_else(|| obj.get("last_opened"))
    .filter(|v| !v.is_null());
  let last_committed = last_committed_raw
    .and_then(parse_key_or_legacy_muse)
    .filter(|k| k.provider_id.is_builtin() || valid_custom_ids.contains(k.provider_id.as_str()));
  if last_committed_raw.is_some() && last_committed.is_none() {
    dirty = true;
  }

  let mut pending_cleanup = Vec::new();
  if let Some(arr) = obj
    .get("pendingCleanup")
    .or_else(|| obj.get("pending_cleanup"))
    .and_then(|v| v.as_array())
  {
    for v in arr {
      if let Some(key) = parse_key_or_legacy_muse(v)
        .filter(|k| k.provider_id.is_builtin() || valid_custom_ids.contains(k.provider_id.as_str()))
      {
        if !pending_cleanup.contains(&key) {
          pending_cleanup.push(key);
        }
      } else if !v.is_null() {
        dirty = true;
      }
    }
  }

  let mut settings = AppSettings::default();
  if let Some(settings_obj) = obj.get("settings").and_then(|v| v.as_object()) {
    settings.download_directory = settings_obj
      .get("downloadDirectory")
      .and_then(|value| value.as_str())
      .map(PathBuf::from)
      .filter(|path| path.is_absolute());
    if let Some(minimize) = settings_obj
      .get("minimizeToTray")
      .or_else(|| settings_obj.get("minimize_to_tray"))
      .and_then(|v| v.as_bool())
    {
      settings.minimize_to_tray = minimize;
    }
    if let Some(autostart) = settings_obj
      .get("autostartEnabled")
      .or_else(|| settings_obj.get("autostart_enabled"))
      .and_then(|v| v.as_bool())
    {
      settings.autostart_enabled = autostart;
    }
    if let Some(shortcut) = settings_obj
      .get("globalShortcut")
      .or_else(|| settings_obj.get("global_shortcut"))
      .and_then(|v| v.as_str())
    {
      settings.global_shortcut = shortcut.trim().to_string();
    }
    if let Some(auto_approve) = settings_obj
      .get("autoApprove")
      .or_else(|| settings_obj.get("auto_approve"))
      .and_then(|v| v.as_bool())
    {
      settings.auto_approve = auto_approve;
    }
    if let Some(isolate) = settings_obj
      .get("isolateSameProxyKeepAlive")
      .or_else(|| settings_obj.get("isolate_same_proxy_keep_alive"))
      .and_then(|v| v.as_bool())
    {
      settings.isolate_same_proxy_keep_alive = isolate;
    }
    if let Some(max_warm) = settings_obj
      .get("maxWarmDesktopViews")
      .or_else(|| settings_obj.get("max_warm_desktop_views"))
      .and_then(|v| v.as_u64())
    {
      settings.max_warm_desktop_views = normalize_max_warm_desktop_views(max_warm.min(u8::MAX as u64) as u8);
    }
    if let Some(reclaim_mins) = settings_obj
      .get("idleReclaimMins")
      .or_else(|| settings_obj.get("idle_reclaim_mins"))
      .and_then(|v| v.as_u64())
    {
      settings.idle_reclaim_mins = normalize_idle_reclaim_mins(reclaim_mins.min(u16::MAX as u64) as u16);
    }
    if let Some(interval) = settings_obj
      .get("silentSyncIntervalMins")
      .or_else(|| settings_obj.get("silent_sync_interval_mins"))
      .and_then(|v| v.as_u64())
    {
      settings.silent_sync_interval_mins = interval.min(120) as u16;
    }
    if let Some(proto) = settings_obj
      .get("enableProtocolTransport")
      .or_else(|| settings_obj.get("enable_protocol_transport"))
      .and_then(|v| v.as_bool())
    {
      settings.enable_protocol_transport = proto;
    }
    if let Some(notif) = settings_obj
      .get("replyNotificationEnabled")
      .or_else(|| settings_obj.get("reply_notification_enabled"))
      .and_then(|v| v.as_bool())
    {
      settings.reply_notification_enabled = notif;
    }
    if let Some(sound) = settings_obj
      .get("replySoundEnabled")
      .or_else(|| settings_obj.get("reply_sound_enabled"))
      .and_then(|v| v.as_bool())
    {
      settings.reply_sound_enabled = sound;
    }
    if let Some(preset) = settings_obj
      .get("replySoundPreset")
      .or_else(|| settings_obj.get("reply_sound_preset"))
      .and_then(|v| v.as_str())
    {
      settings.reply_sound_preset = normalize_reply_sound_preset(preset);
    }
    if let Some(vol) = settings_obj
      .get("replySoundVolume")
      .or_else(|| settings_obj.get("reply_sound_volume"))
      .and_then(|v| v.as_u64())
    {
      settings.reply_sound_volume = vol.min(100) as u8;
    }
    if let Some(name) = settings_obj
      .get("replySoundCustomName")
      .or_else(|| settings_obj.get("reply_sound_custom_name"))
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      settings.reply_sound_custom_name = Some(name.chars().take(120).collect());
    }
    if let Some(data_url) = settings_obj
      .get("replySoundCustomDataUrl")
      .or_else(|| settings_obj.get("reply_sound_custom_data_url"))
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| s.starts_with("data:audio/") && s.len() <= 2_900_000)
    {
      settings.reply_sound_custom_data_url = Some(data_url.to_string());
    }
    if settings.reply_sound_custom_data_url.is_none() {
      settings.reply_sound_custom_name = None;
    }
    if let Some(zoom) = settings_obj
      .get("uiZoomPercent")
      .or_else(|| settings_obj.get("ui_zoom_percent"))
      .and_then(|v| v.as_u64())
    {
      settings.ui_zoom_percent = normalize_ui_zoom_percent(zoom.min(u16::MAX as u64) as u16);
    }
    if let Some(bg_only) = settings_obj
      .get("notifyOnlyWhenBackground")
      .or_else(|| settings_obj.get("notify_only_when_background"))
      .and_then(|v| v.as_bool())
    {
      settings.notify_only_when_background = bg_only;
    }
    if let Some(ai_notes) = settings_obj
      .get("aiNoteAccessEnabled")
      .or_else(|| settings_obj.get("ai_note_access_enabled"))
      .and_then(|v| v.as_bool())
    {
      settings.ai_note_access_enabled = ai_notes;
    }
    if let Some(relay_val) = settings_obj
      .get("relayProxy")
      .or_else(|| settings_obj.get("relay_proxy"))
    {
      if let Ok(parsed_relay) = serde_json::from_value::<RelayProxyConfig>(relay_val.clone()) {
        settings.relay_proxy = RelayProxyConfig {
          enabled: parsed_relay.enabled,
          pool_id: parsed_relay.pool_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
          node_id: parsed_relay.node_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
          manual_url: parsed_relay.manual_url.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
          bypass_tun: parsed_relay.bypass_tun,
          enable_ipv6: parsed_relay.enable_ipv6,
        };
      }
    }
    if let Some(webdav_obj) = settings_obj.get("webdav").and_then(|v| v.as_object()) {
      if let Some(p) = webdav_obj
        .get("provider")
        .and_then(|v| serde_json::from_value::<CloudSyncProvider>(v.clone()).ok())
      {
        settings.webdav.provider = p;
      }
      if let Some(u) = webdav_obj.get("url").and_then(|v| v.as_str()) {
        settings.webdav.url = u.trim().to_string();
      }
      if let Some(u) = webdav_obj.get("username").and_then(|v| v.as_str()) {
        settings.webdav.username = u.trim().to_string();
      }
      if let Some(p) = webdav_obj.get("password").and_then(|v| v.as_str()) {
        settings.webdav.password = p.to_string();
      }
      if let Some(h) = webdav_obj
        .get("authHeaderName")
        .or_else(|| webdav_obj.get("auth_header_name"))
        .and_then(|v| v.as_str())
      {
        settings.webdav.auth_header_name = h.trim().to_string();
      }
      if let Some(t) = webdav_obj
        .get("authToken")
        .or_else(|| webdav_obj.get("auth_token"))
        .and_then(|v| v.as_str())
      {
        settings.webdav.auth_token = t.to_string();
      }
      if let Some(g) = webdav_obj
        .get("gistId")
        .or_else(|| webdav_obj.get("gist_id"))
        .and_then(|v| v.as_str())
      {
        settings.webdav.gist_id = g.trim().to_string();
      }
      if let Some(s) = webdav_obj
        .get("slotId")
        .or_else(|| webdav_obj.get("slot_id"))
        .and_then(|v| v.as_str())
      {
        settings.webdav.slot_id = s.trim().to_string();
      }
      if let Some(v) = webdav_obj
        .get("syncDeviceId")
        .or_else(|| webdav_obj.get("sync_device_id"))
        .and_then(|v| v.as_str())
      {
        settings.webdav.sync_device_id = v.trim().to_string();
      }
      if let Some(v) = webdav_obj
        .get("syncEventsCursor")
        .or_else(|| webdav_obj.get("sync_events_cursor"))
        .and_then(|v| v.as_u64())
      {
        settings.webdav.sync_events_cursor = v;
      }
      if let Some(v) = webdav_obj
        .get("syncRealtimeEnabled")
        .or_else(|| webdav_obj.get("sync_realtime_enabled"))
        .and_then(|v| v.as_bool())
      {
        settings.webdav.sync_realtime_enabled = v;
      }
      if let Some(f) = webdav_obj
        .get("filename")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        settings.webdav.filename = f.to_string();
      }
      if let Some(v) = webdav_obj
        .get("autoSyncEnabled")
        .or_else(|| webdav_obj.get("auto_sync_enabled"))
        .and_then(|v| v.as_bool())
      {
        settings.webdav.auto_sync_enabled = v;
      }
      if let Some(v) = webdav_obj
        .get("autoPushOnAuth")
        .or_else(|| webdav_obj.get("auto_push_on_auth"))
        .and_then(|v| v.as_bool())
      {
        settings.webdav.auto_push_on_auth = v;
      }
      if let Some(v) = webdav_obj
        .get("autoPullOnStartup")
        .or_else(|| webdav_obj.get("auto_pull_on_startup"))
        .and_then(|v| v.as_bool())
      {
        settings.webdav.auto_pull_on_startup = v;
      }
      if let Some(v) = webdav_obj
        .get("autoPullOnResume")
        .or_else(|| webdav_obj.get("auto_pull_on_resume"))
        .and_then(|v| v.as_bool())
      {
        settings.webdav.auto_pull_on_resume = v;
      }
      if let Some(v) = webdav_obj
        .get("autoPushIntervalMins")
        .or_else(|| webdav_obj.get("auto_push_interval_mins"))
        .and_then(|v| v.as_u64())
      {
        settings.webdav.auto_push_interval_mins = v.clamp(1, 1440) as u16;
      }
      if let Some(v) = webdav_obj
        .get("autoIncludeProxy")
        .or_else(|| webdav_obj.get("auto_include_proxy"))
        .and_then(|v| v.as_bool())
      {
        settings.webdav.auto_include_proxy = v;
      }
      if let Some(v) = webdav_obj
        .get("syncPassphrase")
        .or_else(|| webdav_obj.get("sync_passphrase"))
        .and_then(|v| v.as_str())
      {
        settings.webdav.sync_passphrase = v.to_string();
      }
      if let Some(v) = webdav_obj
        .get("lastSyncAtMs")
        .or_else(|| webdav_obj.get("last_sync_at_ms"))
        .and_then(|v| v.as_u64())
      {
        settings.webdav.last_sync_at_ms = v;
      }
      if let Some(v) = webdav_obj
        .get("lastRemoteExportedAtMs")
        .or_else(|| webdav_obj.get("last_remote_exported_at_ms"))
        .and_then(|v| v.as_u64())
      {
        settings.webdav.last_remote_exported_at_ms = v;
      }
      if let Some(v) = webdav_obj
        .get("lastSyncStatus")
        .or_else(|| webdav_obj.get("last_sync_status"))
        .and_then(|v| v.as_str())
      {
        settings.webdav.last_sync_status = v.to_string();
      }
    }
    if let Some(bridge_obj) = settings_obj
      .get("browserBridge")
      .or_else(|| settings_obj.get("browser_bridge"))
      .and_then(|v| v.as_object())
    {
      if let Some(v) = bridge_obj.get("enabled").and_then(|v| v.as_bool()) {
        settings.browser_bridge.enabled = v;
      }
      if let Some(v) = bridge_obj.get("port").and_then(|v| v.as_u64()) {
        if (1024..=65535).contains(&v) {
          settings.browser_bridge.port = v as u16;
        }
      }
      if let Some(v) = bridge_obj.get("token").and_then(|v| v.as_str()) {
        settings.browser_bridge.token = v.trim().to_string();
      }
      if let Some(v) = bridge_obj
        .get("maxAgentSteps")
        .or_else(|| bridge_obj.get("max_agent_steps"))
        .and_then(|v| v.as_u64())
      {
        settings.browser_bridge.max_agent_steps = v.clamp(1, 30) as u8;
      }
      if let Some(v) = bridge_obj
        .get("requireApprovalForSensitive")
        .or_else(|| bridge_obj.get("require_approval_for_sensitive"))
        .and_then(|v| v.as_bool())
      {
        settings.browser_bridge.require_approval_for_sensitive = v;
      }
    }
    if let Some(cu_val) = settings_obj
      .get("computerUse")
      .or_else(|| settings_obj.get("computer_use"))
    {
      if let Ok(mut parsed_cu) = serde_json::from_value::<ComputerUseSettings>(cu_val.clone()) {
        parsed_cu.max_steps = parsed_cu.max_steps.clamp(0, 100);
        parsed_cu.app_blocklist = parsed_cu
          .app_blocklist
          .into_iter()
          .map(|s| s.trim().to_string())
          .filter(|s| !s.is_empty())
          .collect();
        parsed_cu.app_allowlist = parsed_cu
          .app_allowlist
          .into_iter()
          .map(|s| s.trim().to_string())
          .filter(|s| !s.is_empty())
          .collect();
        settings.computer_use = parsed_cu;
        settings.computer_use.local_brain_agent_id = settings
          .computer_use
          .local_brain_agent_id
          .as_deref()
          .and_then(normalize_uuid);
      }
    }
    if let Some(mcp_arr) = settings_obj
      .get("mcpServers")
      .or_else(|| settings_obj.get("mcp_servers"))
      .and_then(|v| v.as_array())
    {
      let mut seen_mcp = HashSet::new();
      for item in mcp_arr {
        if let Ok(mut srv) = serde_json::from_value::<McpServerConfig>(item.clone()) {
          srv.id = srv.id.trim().to_string();
          srv.name = srv.name.trim().to_string();
          srv.command = srv.command.trim().to_string();
          srv.url = srv.url.trim().to_string();
          srv.bearer_token = srv.bearer_token.trim().to_string();
          if srv.id.is_empty() || srv.name.is_empty() || !seen_mcp.insert(srv.id.clone()) {
            dirty = true;
            continue;
          }
          settings.mcp_servers.push(srv);
        }
      }
    }
    if let Some(lm_val) = settings_obj
      .get("localMcp")
      .or_else(|| settings_obj.get("local_mcp"))
    {
      if let Ok(mut parsed_lm) = serde_json::from_value::<LocalMcpServerConfig>(lm_val.clone()) {
        if parsed_lm.port < 1024 {
          parsed_lm.port = default_local_mcp_port();
        }
        parsed_lm.token = parsed_lm.token.trim().to_string();
        settings.local_mcp = parsed_lm;
      }
    }
    if let Some(im_arr) = settings_obj
      .get("imChannels")
      .or_else(|| settings_obj.get("im_channels"))
      .and_then(|v| v.as_array())
    {
      let mut seen_im_ids = HashSet::new();
      for item in im_arr {
        if let Ok(mut ch) = serde_json::from_value::<ImChannelConfig>(item.clone()) {
          ch.id = ch.id.trim().to_string();
          ch.name = ch.name.trim().to_string();
          if ch.id.is_empty() || !seen_im_ids.insert(ch.id.clone()) {
            dirty = true;
            continue;
          }
          if ch.wechat_base_url.trim().is_empty() {
            ch.wechat_base_url = DEFAULT_WECHAT_ILINK_BASE_URL.to_string();
          }
          ch.allowed_senders = ch
            .allowed_senders
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
          settings.im_channels.push(ch);
        } else {
          dirty = true;
        }
      }
    }
    if let Some(dispatch_val) = settings_obj
      .get("dispatchBridge")
      .or_else(|| settings_obj.get("dispatch_bridge"))
    {
      if let Some(dispatch_obj) = dispatch_val.as_object() {
        // Mirror save_dispatch_config normalization so a hand-migrated
        // config is indistinguishable from one saved through the UI,
        // but never validate URL/token length here: dropping or
        // disabling a stored config during migration would lose the
        // dispatch setup; runtime validation reports problems visibly.
        let mut cfg = DispatchBridgeConfig::default();
        if let Some(v) = dispatch_obj.get("enabled").and_then(|v| v.as_bool()) {
          cfg.enabled = v;
        }
        if let Some(v) = dispatch_obj
          .get("serverUrl")
          .or_else(|| dispatch_obj.get("server_url"))
          .and_then(|v| v.as_str())
        {
          cfg.server_url = v.trim().trim_end_matches('/').to_string();
        }
        if let Some(v) = dispatch_obj.get("token").and_then(|v| v.as_str()) {
          cfg.token = v.trim().to_string();
        }
        if let Some(v) = dispatch_obj
          .get("pollIntervalSecs")
          .or_else(|| dispatch_obj.get("poll_interval_secs"))
          .and_then(|v| v.as_u64())
        {
          cfg.poll_interval_secs = v.clamp(3, 60) as u16;
        }
        // clearToken is a UI-only intent that is never persisted as
        // true; if an old file carries it, consume it exactly like
        // the save path (drop token, disable) instead of reviving it.
        let clear_token = dispatch_obj
          .get("clearToken")
          .or_else(|| dispatch_obj.get("clear_token"))
          .and_then(|v| v.as_bool())
          .unwrap_or(false);
        if clear_token {
          cfg.token.clear();
          cfg.enabled = false;
        }
        cfg.clear_token = false;
        cfg.token_set = !cfg.token.is_empty();
        settings.dispatch_bridge = cfg;
      } else if !dispatch_val.is_null() {
        dirty = true;
      }
    }
    if let Some(order_arr) = settings_obj
      .get("providerOrder")
      .or_else(|| settings_obj.get("provider_order"))
      .and_then(|v| v.as_array())
    {
      let mut seen_provider_ids = HashSet::new();
      for item in order_arr {
        if let Some(id) = item
          .as_str()
          .map(|s| s.trim().to_ascii_lowercase())
          .filter(|s| !s.is_empty())
        {
          if seen_provider_ids.insert(id.clone()) {
            settings.provider_order.push(id);
          } else {
            dirty = true;
          }
        } else {
          dirty = true;
        }
      }
    }
  }

  let mut external_agents = Vec::new();
  let mut seen_external_ids = HashSet::new();
  if let Some(ext_arr) = obj
    .get("externalAgents")
    .or_else(|| obj.get("external_agents"))
    .and_then(|v| v.as_array())
  {
    for ext_val in ext_arr {
      let Some(ext_obj) = ext_val.as_object() else {
        dirty = true;
        continue;
      };
      let Some(kind) = ext_obj
        .get("kind")
        .and_then(|v| serde_json::from_value::<ExternalAgentKind>(v.clone()).ok())
      else {
        dirty = true;
        continue;
      };
      let raw_ext_id = ext_obj
        .get("id")
        .and_then(|v| v.as_str())
        .and_then(normalize_uuid);
      let ext_id = match raw_ext_id {
        Some(eid) if !seen_external_ids.contains(&eid) => eid,
        _ => {
          dirty = true;
          continue;
        }
      };
      let ext_name: String = ext_obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().chars().take(40).collect())
        .unwrap_or_default();
      if ext_name.is_empty() {
        dirty = true;
        continue;
      }
      seen_external_ids.insert(ext_id.clone());
      let base_url = ext_obj
        .get("baseUrl")
        .or_else(|| ext_obj.get("base_url"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
      let api_key = ext_obj
        .get("apiKey")
        .or_else(|| ext_obj.get("api_key"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
      let model = ext_obj
        .get("model")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().chars().take(120).collect())
        .unwrap_or_default();
      let command = ext_obj
        .get("command")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().chars().take(260).collect())
        .unwrap_or_default();
      let args = ext_obj
        .get("args")
        .and_then(|v| v.as_array())
        .map(|arr| {
          arr
            .iter()
            .filter_map(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .take(24)
            .collect::<Vec<_>>()
        })
        .unwrap_or_default();
      let workdir = ext_obj
        .get("workdir")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
      let ext_created = ext_obj
        .get("createdAtMs")
        .or_else(|| ext_obj.get("created_at_ms"))
        .and_then(|v| v.as_u64())
        .unwrap_or_else(now_ms);
      let provider_preset = ext_obj
        .get("providerPreset")
        .or_else(|| ext_obj.get("provider_preset"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
      let supports_vision = ext_obj
        .get("supportsVision")
        .or_else(|| ext_obj.get("supports_vision"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
      let enable_computer_use = ext_obj
        .get("enableComputerUse")
        .or_else(|| ext_obj.get("enable_computer_use"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
      let host_device_id = ext_obj
        .get("hostDeviceId")
        .or_else(|| ext_obj.get("host_device_id"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
      let host_device_name = ext_obj
        .get("hostDeviceName")
        .or_else(|| ext_obj.get("host_device_name"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
      external_agents.push(ExternalAgentRecord {
        id: ext_id,
        kind,
        name: ext_name,
        base_url,
        api_key,
        model,
        command,
        args,
        workdir,
        created_at_ms: ext_created,
        provider_preset,
        supports_vision,
        enable_computer_use,
        host_device_id,
        host_device_name,
      });
    }
  }

  let mut valid_account_keys: HashSet<(ProviderId, String)> = accounts
    .iter()
    .map(|a| (a.provider_id.clone(), a.uuid.clone()))
    .collect();
  for ext in &external_agents {
    let k = ext.account_key();
    valid_account_keys.insert((k.provider_id, k.uuid));
  }
  let mut group_chats = Vec::new();
  let mut seen_group_ids = HashSet::new();
  if let Some(arr) = obj
    .get("groupChats")
    .or_else(|| obj.get("group_chats"))
    .and_then(|v| v.as_array())
  {
    for item in arr {
      let Some(item_obj) = item.as_object() else {
        dirty = true;
        continue;
      };
      let raw_name = item_obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .unwrap_or("");
      if raw_name.is_empty() {
        dirty = true;
        continue;
      }
      let name: String = raw_name.chars().take(32).collect();
      let raw_id = item_obj
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
      let id = match raw_id {
        Some(existing) if !seen_group_ids.contains(&existing) => existing,
        _ => {
          dirty = true;
          Uuid::new_v4().hyphenated().to_string()
        }
      };
      seen_group_ids.insert(id.clone());

      let mut members = Vec::new();
      if let Some(m_arr) = item_obj.get("members").and_then(|v| v.as_array()) {
        for mv in m_arr {
          if let Some(key) = parse_key_or_legacy_muse(mv) {
            let base = base_account_key(&key);
            if valid_account_keys.contains(&(base.provider_id, base.uuid))
              && !members.contains(&key)
            {
              members.push(key);
            } else {
              dirty = true;
            }
          } else {
            dirty = true;
          }
        }
      }

      let created_at_ms = item_obj
        .get("createdAtMs")
        .or_else(|| item_obj.get("created_at_ms"))
        .and_then(|v| v.as_u64())
        .unwrap_or_else(now_ms);

      let mut messages = Vec::new();
      if let Some(msg_arr) = item_obj.get("messages").and_then(|v| v.as_array()) {
        for msg_val in msg_arr {
          let Some(msg_obj) = msg_val.as_object() else {
            dirty = true;
            continue;
          };
          let role = msg_obj
            .get("role")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| *s == "user" || *s == "assistant")
            .unwrap_or("assistant")
            .to_string();
          let msg_id = msg_obj
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| Uuid::new_v4().hyphenated().to_string());
          let sender = msg_obj
            .get("sender")
            .filter(|v| !v.is_null())
            .and_then(parse_key_or_legacy_muse);
          let sender_name = msg_obj
            .get("senderName")
            .or_else(|| msg_obj.get("sender_name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
          let content = msg_obj
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
          let msg_created = msg_obj
            .get("createdAtMs")
            .or_else(|| msg_obj.get("created_at_ms"))
            .and_then(|v| v.as_u64())
            .unwrap_or(created_at_ms);
          let raw_status = msg_obj
            .get("status")
            .and_then(|v| serde_json::from_value::<GroupReplyStatus>(v.clone()).ok())
            .unwrap_or(GroupReplyStatus::Done);
          let mut error = msg_obj
            .get("error")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());
          let mut task = msg_obj
            .get("task")
            .and_then(|value| serde_json::from_value::<Box<GroupReplyTask>>(value.clone()).ok());
          let status = match raw_status {
            GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming => {
              dirty = true;
              if let Some(task) = task.as_mut() {
                task.submission_unconfirmed |= raw_status == GroupReplyStatus::Streaming;
                error.get_or_insert_with(|| "上次应用退出时未完成生成".to_string());
                GroupReplyStatus::Error
              } else if content.trim().is_empty() {
                error.get_or_insert_with(|| "上次应用退出时未完成生成".to_string());
                GroupReplyStatus::Error
              } else {
                GroupReplyStatus::Done
              }
            }
            other => other,
          };
          let mut targets = Vec::new();
          if let Some(t_arr) = msg_obj.get("targets").and_then(|v| v.as_array()) {
            for tv in t_arr {
              if let Some(k) = parse_key_or_legacy_muse(tv) {
                if !targets.contains(&k) {
                  targets.push(k);
                }
              }
            }
          }
          let stage_label = msg_obj
            .get("stageLabel")
            .or_else(|| msg_obj.get("stage_label"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
          let hop_depth = msg_obj
            .get("hopDepth")
            .or_else(|| msg_obj.get("hop_depth"))
            .and_then(|v| v.as_u64())
            .map(|n| n.min(8) as u8)
            .unwrap_or(0);
          let auto_routed_channel = msg_obj
            .get("autoRoutedChannel")
            .or_else(|| msg_obj.get("auto_routed_channel"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
          let pending_approval = msg_obj
            .get("pendingApproval")
            .or_else(|| msg_obj.get("pending_approval"))
            .and_then(|v| serde_json::from_value::<DirectApprovalRequest>(v.clone()).ok());
          let note_actions = msg_obj
            .get("noteActions")
            .or_else(|| msg_obj.get("note_actions"))
            .and_then(|v| serde_json::from_value::<Vec<AiNoteActionRecord>>(v.clone()).ok())
            .unwrap_or_default();
          let mut media = Vec::new();
          if let Some(m_arr) = msg_obj.get("media").and_then(|v| v.as_array()) {
            for mv in m_arr {
              if media.len() >= 16 {
                dirty = true;
                break;
              }
              if let Ok(item) = serde_json::from_value::<GroupMediaAttachment>(mv.clone()) {
                let has_url = !item.url.trim().is_empty();
                let has_local = item
                  .local_path
                  .as_deref()
                  .is_some_and(|p| !p.trim().is_empty());
                if has_url || has_local {
                  media.push(item);
                } else {
                  dirty = true;
                }
              } else {
                dirty = true;
              }
            }
          }
          let remote_id = msg_obj
            .get("remoteId")
            .or_else(|| msg_obj.get("remote_id"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
          let reply_to_id = msg_obj
            .get("replyToId")
            .or_else(|| msg_obj.get("reply_to_id"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
          let status = if status == GroupReplyStatus::WaitingApproval && pending_approval.is_none() {
            dirty = true;
            error.get_or_insert_with(|| "上次授权请求状态不完整".to_string());
            GroupReplyStatus::Error
          } else {
            status
          };
          messages.push(GroupChatMessage {
            id: msg_id,
            role,
            sender,
            sender_name,
            content,
            created_at_ms: msg_created,
            status,
            targets,
            error,
            stage_label,
            hop_depth,
            auto_routed_channel,
            media,
            pending_approval,
            remote_id,
            note_actions,
            reply_to_id,
            task,
          });
        }
      }
      let shared_context: String = item_obj
        .get("sharedContext")
        .or_else(|| item_obj.get("shared_context"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().chars().take(8000).collect())
        .unwrap_or_default();

      let mut shared_skills = Vec::new();
      let mut seen_skill_ids = HashSet::new();
      if let Some(sk_arr) = item_obj
        .get("sharedSkills")
        .or_else(|| item_obj.get("shared_skills"))
        .and_then(|v| v.as_array())
      {
        for sk_val in sk_arr {
          if shared_skills.len() >= 30 {
            dirty = true;
            break;
          }
          let Some(sk_obj) = sk_val.as_object() else {
            dirty = true;
            continue;
          };
          let sk_name: String = sk_obj
            .get("name")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().chars().take(40).collect())
            .unwrap_or_default();
          let sk_content: String = sk_obj
            .get("content")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().chars().take(2000).collect())
            .unwrap_or_default();
          if sk_name.is_empty() || sk_content.is_empty() {
            dirty = true;
            continue;
          }
          let sk_desc: String = sk_obj
            .get("description")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().chars().take(120).collect())
            .unwrap_or_default();
          let sk_enabled = sk_obj
            .get("enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
          let raw_sk_id = sk_obj
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
          let sk_id = match raw_sk_id {
            Some(existing) if !seen_skill_ids.contains(&existing) => existing,
            _ => {
              dirty = true;
              Uuid::new_v4().hyphenated().to_string()
            }
          };
          seen_skill_ids.insert(sk_id.clone());
          shared_skills.push(GroupSharedSkill {
            id: sk_id,
            name: sk_name,
            description: sk_desc,
            content: sk_content,
            enabled: sk_enabled,
          });
        }
      }

      let mut member_roles = Vec::new();
      if let Some(r_arr) = item_obj
        .get("memberRoles")
        .or_else(|| item_obj.get("member_roles"))
        .and_then(|v| v.as_array())
      {
        for r_val in r_arr {
          let Some(r_obj) = r_val.as_object() else {
            dirty = true;
            continue;
          };
          let Some(m_key) = r_obj.get("member").and_then(parse_key_or_legacy_muse) else {
            dirty = true;
            continue;
          };
          if !members.contains(&m_key)
            || member_roles
              .iter()
              .any(|mr: &GroupMemberRole| mr.member == m_key)
          {
            dirty = true;
            continue;
          }
          let role_str: String = r_obj
            .get("role")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().chars().take(120).collect())
            .unwrap_or_default();
          let cue_agent_uid = r_obj
            .get("cueAgentUid")
            .or_else(|| r_obj.get("cue_agent_uid"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
          if !role_str.is_empty() || cue_agent_uid.is_some() {
            member_roles.push(GroupMemberRole {
              member: m_key,
              role: role_str,
              cue_agent_uid,
            });
          }
        }
      }

      let workflow_mode = item_obj
        .get("workflowMode")
        .or_else(|| item_obj.get("workflow_mode"))
        .and_then(|v| serde_json::from_value::<GroupWorkflowMode>(v.clone()).ok())
        .unwrap_or_default();
      let max_relay_hops = item_obj
        .get("maxRelayHops")
        .or_else(|| item_obj.get("max_relay_hops"))
        .and_then(|v| v.as_u64())
        .map(|n| n.clamp(1, 3) as u8)
        .unwrap_or_else(default_relay_hops);
      let commander = item_obj
        .get("commander")
        .filter(|v| !v.is_null())
        .and_then(parse_key_or_legacy_muse)
        .filter(|k| members.contains(k));

      let mut thread_bindings = Vec::new();
      if let Some(tb_arr) = item_obj
        .get("threadBindings")
        .or_else(|| item_obj.get("thread_bindings"))
        .and_then(|v| v.as_array())
      {
        for tb_val in tb_arr {
          let Some(tb_obj) = tb_val.as_object() else {
            dirty = true;
            continue;
          };
          let Some(m_key) = tb_obj.get("member").and_then(parse_key_or_legacy_muse) else {
            dirty = true;
            continue;
          };
          let thread_url = tb_obj
            .get("threadUrl")
            .or_else(|| tb_obj.get("thread_url"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
            .unwrap_or_default();
          if thread_url.is_empty()
            || !members.contains(&m_key)
            || thread_bindings
              .iter()
              .any(|tb: &GroupThreadBinding| tb.member == m_key)
          {
            dirty = true;
            continue;
          }
          let updated_at_ms = tb_obj
            .get("updatedAtMs")
            .or_else(|| tb_obj.get("updated_at_ms"))
            .and_then(|v| v.as_u64())
            .unwrap_or_else(now_ms);
          thread_bindings.push(GroupThreadBinding {
            member: m_key,
            thread_url,
            updated_at_ms,
          });
        }
      }

      if let Some(mm) = item_obj
        .get("memberModels")
        .or_else(|| item_obj.get("member_models"))
      {
        if mm.as_array().is_some_and(|a| !a.is_empty()) {
          dirty = true;
        }
      }

      let cross_member_context = item_obj
        .get("crossMemberContext")
        .or_else(|| item_obj.get("cross_member_context"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

      group_chats.push(GroupChatRecord {
        id,
        name,
        members,
        created_at_ms,
        messages,
        shared_context,
        shared_skills,
        member_roles,
        workflow_mode,
        max_relay_hops,
        commander,
        thread_bindings,
        cross_member_context,
      });
    }
  }

  let mut cue_direct_chats = root
    .get("cueDirectChats")
    .or_else(|| root.get("cue_direct_chats"))
    .and_then(|v| serde_json::from_value::<Vec<CueDirectChatRecord>>(v.clone()).ok())
    .unwrap_or_default();
  cue_direct_chats.retain(|chat| {
    let target_pid = chat.provider_id.clone().unwrap_or_else(ProviderId::cue);
    let keep = if target_pid.is_external() {
      external_agents.iter().any(|e| {
        e.account_key()
          == AccountKey {
            provider_id: target_pid.clone(),
            uuid: chat.account_uuid.clone(),
          }
      })
    } else {
      accounts
        .iter()
        .any(|a| a.provider_id == target_pid && a.uuid == chat.account_uuid)
    };
    if !keep {
      dirty = true;
    }
    keep
  });
  for chat in &mut cue_direct_chats {
    for msg in &mut chat.messages {
      if matches!(
        msg.status,
        GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
      ) {
        dirty = true;
        if msg.content.trim().is_empty() {
          msg.error.get_or_insert_with(|| "上次应用退出时未完成生成".to_string());
          msg.status = GroupReplyStatus::Error;
        } else {
          msg.status = GroupReplyStatus::Done;
        }
      } else if msg.status == GroupReplyStatus::WaitingApproval && msg.pending_approval.is_none() {
        dirty = true;
        msg.error.get_or_insert_with(|| "上次授权请求状态不完整".to_string());
        msg.status = GroupReplyStatus::Error;
      }
    }
    for topic in &mut chat.archived_topics {
      for msg in &mut topic.messages {
        if matches!(
          msg.status,
          GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
        ) {
          dirty = true;
          if msg.content.trim().is_empty() {
            msg.error.get_or_insert_with(|| "上次应用退出时未完成生成".to_string());
            msg.status = GroupReplyStatus::Error;
          } else {
            msg.status = GroupReplyStatus::Done;
          }
        }
      }
    }
    if chat.archived_topics.len() > 30 {
      chat.archived_topics.truncate(30);
      dirty = true;
    }
  }

  let proxy_pools = root
    .get("proxyPools")
    .or_else(|| root.get("proxy_pools"))
    .and_then(|v| serde_json::from_value::<Vec<ProxyPool>>(v.clone()).ok())
    .unwrap_or_default();

  let prompt_templates = root
    .get("promptTemplates")
    .or_else(|| root.get("prompt_templates"))
    .and_then(|v| serde_json::from_value::<Vec<PromptTemplate>>(v.clone()).ok())
    .unwrap_or_else(default_prompt_templates);

  let mut seen_note_ids = std::collections::HashSet::new();
  let mut notes: Vec<NoteRecord> = root
    .get("notes")
    .and_then(|v| v.as_array())
    .map(|arr| {
      arr
        .iter()
        .filter_map(|item| serde_json::from_value::<NoteRecord>(item.clone()).ok())
        .filter(|n| !n.id.trim().is_empty() && seen_note_ids.insert(n.id.clone()))
        .collect()
    })
    .unwrap_or_default();
  notes.sort_by(|a, b| {
    b.pinned
      .cmp(&a.pinned)
      .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
  });
  if notes.len() > 500 {
    notes.truncate(500);
  }

  Ok((
    AccountsStoreFile {
      version: STORE_VERSION,
      accounts,
      last_committed,
      pending_cleanup,
      group_chats,
      external_agents,
      cue_direct_chats,
      proxy_pools,
      custom_providers,
      prompt_templates,
      notes,
      settings,
    },
    dirty,
  ))
}

pub fn save_store_atomic(path: &Path, store: &AccountsStoreFile) -> Result<(), String> {
  if let Some(parent) = path.parent() {
    fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
  }
  let bytes = serde_json::to_vec_pretty(store).map_err(|e| format!("序列化配置失败: {e}"))?;
  let tmp_name = format!(
    ".accounts.json.tmp.{}",
    Uuid::new_v4().simple()
  );
  let tmp_path = path.with_file_name(tmp_name);

  {
    let mut file = File::create(&tmp_path).map_err(|e| format!("创建临时配置文件失败: {e}"))?;
    file
      .write_all(&bytes)
      .map_err(|e| format!("写入临时配置文件失败: {e}"))?;
    file
      .sync_all()
      .map_err(|e| format!("同步临时配置文件失败: {e}"))?;
  }

  fs::rename(&tmp_path, path).map_err(|e| {
    let _ = fs::remove_file(&tmp_path);
    format!("原子替换 accounts.json 失败: {e}")
  })
}

fn read_legacy(path: &Path) -> Result<AccountsStoreFile, String> {
  let bytes = fs::read(path).map_err(|error| format!("读取旧账号文件失败：{error}"))?;
  let raw: Value = serde_json::from_slice(&bytes).map_err(|error| format!("旧账号文件格式错误：{error}"))?;
  drop(bytes);
  let version = raw.get("version").map_or(Some(1), Value::as_u64)
    .ok_or_else(|| "旧账号文件版本无效".to_string())?;
  if version > u64::from(STORE_VERSION) || !raw.get("accounts").is_some_and(Value::is_array) {
    return Err("旧账号文件版本或账号列表无效".to_string());
  }
  let uses_legacy_keys = |value: &Value| value.as_object().is_some_and(|obj| {
    obj.keys().any(|name| name.contains('_'))
  });
  if version == u64::from(STORE_VERSION) && !uses_legacy_keys(&raw)
    && !raw.get("settings").is_some_and(uses_legacy_keys)
    && !raw["accounts"].as_array().is_some_and(|items| items.iter().any(uses_legacy_keys))
    && raw.get("lastOpened").is_none()
  {
    if let Ok(store) = AccountsStoreFile::deserialize(&raw) {
      if store.accounts.iter().all(|account| {
        normalize_uuid(&account.uuid).as_ref() == Some(&account.uuid)
          && ProviderId::parse(account.provider_id.as_str()).as_ref() == Some(&account.provider_id)
      }) {
        validate_legacy_counts(&raw, &store)?;
        return Ok(store);
      }
    }
  }
  let (store, _) = migrate_from_value(&raw)?;
  validate_legacy_counts(&raw, &store)?;
  Ok(store)
}

fn validate_legacy_counts(raw: &Value, store: &AccountsStoreFile) -> Result<(), String> {
  fn checked<'a>(raw: &'a Value, field: &str, alias: &str, count: usize) -> Result<&'a [Value], String> {
    let Some(records) = raw.get(field).or_else(|| raw.get(alias)) else {
      return Ok(&[]);
    };
    records.as_array().filter(|items| items.len() == count).map(Vec::as_slice)
      .ok_or_else(|| format!("旧数据 {field} 条数校验失败"))
  }

  for (field, alias, count) in [
    ("accounts", "accounts", store.accounts.len()),
    ("externalAgents", "external_agents", store.external_agents.len()),
    ("customProviders", "custom_providers", store.custom_providers.len()),
    ("notes", "notes", store.notes.len()),
    ("promptTemplates", "prompt_templates", store.prompt_templates.len()),
  ] {
    checked(raw, field, alias, count)?;
  }
  let groups = checked(raw, "groupChats", "group_chats", store.group_chats.len())?;
  for (item, group) in groups.iter().zip(&store.group_chats) {
    let messages = checked(item, "messages", "messages", group.messages.len())?;
    for (entry, message) in messages.iter().zip(&group.messages) {
      if entry.get("task").is_some_and(|task| !task.is_null()) && message.task.is_none() {
        return Err("旧数据群聊任务校验失败".to_string());
      }
    }
  }
  let chats = checked(raw, "cueDirectChats", "cue_direct_chats", store.cue_direct_chats.len())?;
  for (item, chat) in chats.iter().zip(&store.cue_direct_chats) {
    checked(item, "messages", "messages", chat.messages.len())?;
    let topics = checked(item, "archivedTopics", "archived_topics", chat.archived_topics.len())?;
    for (entry, topic) in topics.iter().zip(&chat.archived_topics) {
      checked(entry, "messages", "messages", topic.messages.len())?;
    }
  }
  let pools = checked(raw, "proxyPools", "proxy_pools", store.proxy_pools.len())?;
  for (item, pool) in pools.iter().zip(&store.proxy_pools) {
    checked(item, "subscriptionNodes", "subscription_nodes", pool.subscription_nodes.len())?;
  }
  Ok(())
}

pub fn load_or_migrate_store(path: &Path) -> LoadedAccountsStore {
  let (storage, mut store, mut startup_notice) = AccountStorage::open(path);
  let conflicts = detect_conflicts(&store.accounts);
  if !conflicts.is_empty() {
    store.last_committed = None;
    startup_notice = Some("检测到账号 UUID 归属冲突，已停留在管理页等待处理".to_string());
  }
  LoadedAccountsStore { storage, store, conflicts, startup_notice }
}

#[cfg(test)]
mod tests {
  use super::{
    format_cue_role_uuid, migrate_from_value, parse_cue_role_uuid, GroupWorkflowMode, STORE_VERSION,
  };
  use serde_json::json;

  #[test]
  fn migrate_proxy_url_accepts_camel_snake_and_malformed_types() {
    let raw = json!({
      "version": 2,
      "accounts": [
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000001",
          "alias": "camel",
          "proxyUrl": " http://127.0.0.1:7890 "
        },
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000002",
          "alias": "snake",
          "proxy_url": "http://127.0.0.1:8888"
        },
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000003",
          "alias": "null_and_empty",
          "proxyUrl": null,
          "proxy_url": "   "
        },
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000004",
          "alias": "bad_type",
          "proxyUrl": 12345
        }
      ]
    });

    let (store, _) = migrate_from_value(raw).expect("migrate should tolerate malformed proxyUrl");
    assert_eq!(store.accounts.len(), 4);
    assert_eq!(store.accounts[0].proxy_url.as_deref(), Some("http://127.0.0.1:7890"));
    assert_eq!(store.accounts[1].proxy_url.as_deref(), Some("http://127.0.0.1:8888"));
    assert_eq!(store.accounts[2].proxy_url, None);
    assert_eq!(store.accounts[3].proxy_url, None);
    assert!(store.settings.minimize_to_tray);
    assert!(!store.settings.global_shortcut.is_empty());
  }

  #[test]
  fn migrate_custom_providers_settings_and_drops_orphans() {
    let raw = json!({
      "version": 2,
      "customProviders": [
        {
          "id": "custom-abcd1234",
          "name": "Gemini",
          "entryUrl": "https://gemini.google.com/"
        }
      ],
      "lastCommitted": {
        "providerId": "custom-abcd1234",
        "uuid": "00000000-0000-4000-8000-000000000010"
      },
      "settings": {
        "minimizeToTray": false,
        "globalShortcut": "Alt+Space"
      },
      "accounts": [
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000001",
          "alias": "m1"
        },
        {
          "providerId": "custom-abcd1234",
          "uuid": "00000000-0000-4000-8000-000000000010",
          "alias": "gemini1"
        },
        {
          "providerId": "custom-deleted99",
          "uuid": "00000000-0000-4000-8000-000000000011",
          "alias": "orphan"
        }
      ]
    });

    let (store, dirty) = migrate_from_value(raw).expect("custom provider store should migrate cleanly");
    assert!(dirty);
    assert_eq!(store.custom_providers.len(), 1);
    assert_eq!(store.custom_providers[0].id, "custom-abcd1234");
    assert_eq!(
      store.last_committed.as_ref().map(|k| k.provider_id.as_str()),
      Some("custom-abcd1234")
    );
    assert_eq!(store.accounts.len(), 2);
    assert_eq!(store.accounts[0].alias, "m1");
    assert_eq!(store.accounts[1].alias, "gemini1");
    assert!(!store.settings.minimize_to_tray);
    assert_eq!(store.settings.global_shortcut, "Alt+Space");
  }

  #[test]
  fn migrate_topics_templates_and_webdav_auto_sync() {
    let raw = json!({
      "version": 2,
      "accounts": [
        {
          "providerId": "cue",
          "uuid": "00000000-0000-4000-8000-000000000077",
          "alias": "c1",
          "authState": "authenticated"
        }
      ],
      "cueDirectChats": [
        {
          "accountUuid": "00000000-0000-4000-8000-000000000077",
          "activeTopicId": "t-cur",
          "activeTopicTitle": "当前话题",
          "archivedTopics": [
            {
              "id": "t-1",
              "title": "旧话题",
              "updatedAtMs": 1700000000000u64,
              "messages": [
                {
                  "id": "m1",
                  "role": "user",
                  "content": "hello",
                  "createdAtMs": 1700000000000u64,
                  "status": "done"
                }
              ]
            }
          ],
          "messages": []
        }
      ],
      "promptTemplates": [
        {
          "id": "p1",
          "shortcut": "tldr",
          "title": "一句话总结",
          "content": "请总结："
        }
      ],
      "settings": {
        "webdav": {
          "url": "https://dav.example.com/dav/",
          "autoSyncEnabled": true,
          "autoPullOnStartup": false,
          "autoPushIntervalMins": 5,
          "autoIncludeProxy": true,
          "syncPassphrase": "secret"
        }
      }
    });
    let (store, _) = migrate_from_value(raw).expect("migrate topics/templates/webdav");
    assert_eq!(store.cue_direct_chats[0].active_topic_id.as_deref(), Some("t-cur"));
    assert_eq!(store.cue_direct_chats[0].archived_topics.len(), 1);
    assert_eq!(store.prompt_templates.len(), 1);
    assert_eq!(store.prompt_templates[0].shortcut, "tldr");
    assert!(store.settings.webdav.auto_sync_enabled);
    assert!(!store.settings.webdav.auto_pull_on_startup);
    assert_eq!(store.settings.webdav.auto_push_interval_mins, 5);
    assert!(store.settings.webdav.auto_include_proxy);
    assert_eq!(store.settings.webdav.sync_passphrase, "secret");
  }

  #[test]
  fn migrate_cookie_expiry_supports_camel_snake_and_clears_logged_out() {
    let raw = json!({
      "version": 2,
      "accounts": [
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000021",
          "alias": "auth_camel",
          "authState": "authenticated",
          "cookieExpiresAtMs": 1800000000000u64,
          "cookieSessionOnly": false
        },
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000022",
          "alias": "session_snake",
          "auth_state": "authenticated",
          "cookie_session_only": true
        },
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000023",
          "alias": "logged_out_cleared",
          "authState": "logged_out",
          "cookieExpiresAtMs": 1800000000000u64,
          "cookieSessionOnly": true
        }
      ]
    });

    let (store, _) = migrate_from_value(raw).expect("migrate cookie expiry should succeed");
    assert_eq!(store.accounts.len(), 3);
    assert_eq!(store.accounts[0].cookie_expires_at_ms, Some(1_800_000_000_000));
    assert!(!store.accounts[0].cookie_session_only);
    assert_eq!(store.accounts[1].cookie_expires_at_ms, None);
    assert!(store.accounts[1].cookie_session_only);
    assert_eq!(store.accounts[2].cookie_expires_at_ms, None);
    assert!(!store.accounts[2].cookie_session_only);
  }

  #[test]
  fn migrate_group_chats_prunes_orphans_and_recovers_inflight_messages() {
    use super::GroupReplyStatus;

    let raw = json!({
      "version": 2,
      "accounts": [
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000031",
          "alias": "m1",
          "authState": "authenticated"
        }
      ],
      "groupChats": [
        {
          "id": "g1",
          "name": "研究群",
          "members": [
            { "providerId": "muse", "uuid": "00000000-0000-4000-8000-000000000031" },
            { "providerId": "muse", "uuid": "00000000-0000-4000-8000-000000000031" },
            { "providerId": "hark", "uuid": "00000000-0000-4000-8000-000000000099" }
          ],
          "sharedContext": "  使用简体中文回答  ",
          "sharedSkills": [
            {
              "id": "sk1",
              "name": "严谨校验",
              "description": "检查边界条件",
              "content": "给出结论前说明前置条件",
              "enabled": true
            }
          ],
          "memberRoles": [
            {
              "member": { "providerId": "muse", "uuid": "00000000-0000-4000-8000-000000000031" },
              "role": "主架构师"
            },
            {
              "member": { "providerId": "hark", "uuid": "00000000-0000-4000-8000-000000000099" },
              "role": "已移除成员角色"
            }
          ],
          "messages": [
            {
              "id": "m_stream_partial",
              "role": "assistant",
              "senderName": "m1",
              "content": "partial reply",
              "status": "streaming"
            },
            {
              "id": "m_sending_empty",
              "role": "assistant",
              "senderName": "m1",
              "content": "",
              "status": "sending"
            },
            {
              "id": "m_queued_empty",
              "role": "assistant",
              "senderName": "m1",
              "content": "",
              "status": "queued"
            }
          ]
        }
      ]
    });

    let (store, dirty) = migrate_from_value(raw).expect("migrate groupChats should succeed");
    assert!(dirty);
    assert_eq!(store.group_chats.len(), 1);
    let g = &store.group_chats[0];
    assert_eq!(g.members.len(), 1);
    assert_eq!(g.members[0].uuid, "00000000-0000-4000-8000-000000000031");
    assert_eq!(g.shared_context, "使用简体中文回答");
    assert_eq!(g.shared_skills.len(), 1);
    assert_eq!(g.shared_skills[0].name, "严谨校验");
    assert_eq!(g.member_roles.len(), 1);
    assert_eq!(g.member_roles[0].role, "主架构师");
    assert_eq!(g.messages.len(), 3);
    assert_eq!(g.messages[0].status, GroupReplyStatus::Done);
    assert_eq!(g.messages[1].status, GroupReplyStatus::Error);
    assert!(g.messages[1].error.is_some());
    assert_eq!(g.messages[2].status, GroupReplyStatus::Error);
  }

  #[test]
  fn migrate_external_agents_workflow_and_thread_bindings_roundtrip() {
    use super::{ExternalAgentKind, GroupWorkflowMode};

    let raw = json!({
      "version": 2,
      "accounts": [
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000041",
          "alias": "m1",
          "authState": "authenticated"
        }
      ],
      "externalAgents": [
        {
          "id": "00000000-0000-4000-8000-000000000051",
          "kind": "openai_api",
          "name": "DeepSeek-R",
          "baseUrl": "https://api.deepseek.com/v1",
          "apiKey": "sk-test",
          "model": "deepseek-chat"
        },
        {
          "id": "00000000-0000-4000-8000-000000000052",
          "kind": "local_cli",
          "name": "ClaudeCLI",
          "command": "claude",
          "args": ["-p"],
          "workdir": "/tmp"
        },
        {
          "id": "invalid-id",
          "kind": "local_cli",
          "name": "BadAgent"
        }
      ],
      "groupChats": [
        {
          "id": "g_hybrid",
          "name": "混合协同群",
          "members": [
            { "providerId": "muse", "uuid": "00000000-0000-4000-8000-000000000041" },
            { "providerId": "api", "uuid": "00000000-0000-4000-8000-000000000051" },
            { "providerId": "cli", "uuid": "00000000-0000-4000-8000-000000000052" }
          ],
          "workflowMode": "review",
          "maxRelayHops": 9,
          "threadBindings": [
            {
              "member": { "providerId": "muse", "uuid": "00000000-0000-4000-8000-000000000041" },
              "threadUrl": "https://muse.ai/c/thread-123",
              "updatedAtMs": 12345
            },
            {
              "member": { "providerId": "hark", "uuid": "00000000-0000-4000-8000-000000000099" },
              "threadUrl": "https://app.hark.com/chat"
            }
          ],
          "messages": [
            {
              "id": "m1",
              "role": "assistant",
              "sender": { "providerId": "api", "uuid": "00000000-0000-4000-8000-000000000051" },
              "senderName": "DeepSeek-R",
              "content": "review ok",
              "stageLabel": "交叉评审",
              "hopDepth": 1
            }
          ]
        }
      ]
    });

    let (store, dirty) = migrate_from_value(raw).expect("migrate hybrid store should succeed");
    assert!(dirty);
    assert_eq!(store.external_agents.len(), 2);
    assert_eq!(store.external_agents[0].kind, ExternalAgentKind::OpenaiApi);
    assert_eq!(store.external_agents[1].kind, ExternalAgentKind::LocalCli);
    assert_eq!(store.group_chats.len(), 1);
    let g = &store.group_chats[0];
    assert_eq!(g.members.len(), 3);
    assert_eq!(g.workflow_mode, GroupWorkflowMode::Review);
    assert_eq!(g.max_relay_hops, 3);
    assert_eq!(g.thread_bindings.len(), 1);
    assert_eq!(g.thread_bindings[0].thread_url, "https://muse.ai/c/thread-123");
    assert_eq!(g.messages[0].stage_label.as_deref(), Some("交叉评审"));
    assert_eq!(g.messages[0].hop_depth, 1);

    let reserialized = serde_json::to_value(&store).expect("serialize store");
    let (roundtrip, dirty2) = migrate_from_value(reserialized).expect("roundtrip migrate");
    assert!(!dirty2);
    assert_eq!(roundtrip.external_agents, store.external_agents);
    assert_eq!(roundtrip.group_chats[0].workflow_mode, GroupWorkflowMode::Review);
    assert_eq!(roundtrip.group_chats[0].thread_bindings, g.thread_bindings);
    assert!(!roundtrip.settings.auto_approve);

    let with_auto = serde_json::json!({
      "version": 1,
      "accounts": [],
      "settings": { "minimizeToTray": false, "autoApprove": true }
    });
    let (migrated_auto, _) = migrate_from_value(with_auto).expect("migrate settings with autoApprove");
    assert!(!migrated_auto.settings.minimize_to_tray);
    assert!(migrated_auto.settings.auto_approve);
  }

  #[test]
  fn migrate_lightweight_chat_and_multi_provider_direct_chats() {
    let raw = json!({
      "version": 2,
      "accounts": [
        {
          "providerId": "cue",
          "uuid": "00000000-0000-4000-8000-000000000061",
          "alias": "c1",
          "authState": "authenticated"
        },
        {
          "providerId": "hark",
          "uuid": "00000000-0000-4000-8000-000000000062",
          "alias": "h1",
          "authState": "authenticated",
          "lightweightChat": true
        },
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000063",
          "alias": "m1",
          "authState": "authenticated",
          "lightweight_chat": true
        }
      ],
      "cueDirectChats": [
        {
          "accountUuid": "00000000-0000-4000-8000-000000000061",
          "messages": []
        },
        {
          "providerId": "hark",
          "accountUuid": "00000000-0000-4000-8000-000000000062",
          "threadUrl": "https://app.hark.com/chat/1",
          "messages": []
        },
        {
          "providerId": "muse",
          "accountUuid": "00000000-0000-4000-8000-000000000099",
          "messages": []
        }
      ]
    });

    let (store, _) = migrate_from_value(raw).expect("migrate lightweight direct chats");
    assert!(!store.accounts[0].lightweight_chat);
    assert!(store.accounts[1].lightweight_chat);
    assert!(store.accounts[2].lightweight_chat);
    assert_eq!(store.cue_direct_chats.len(), 2);
    assert_eq!(store.cue_direct_chats[0].provider_id, None);
    assert_eq!(
      store.cue_direct_chats[1].provider_id,
      Some(crate::providers::ProviderId::hark())
    );
  }

  #[test]
  fn migrate_notification_settings_defaults_and_preserves_overrides() {
    let legacy = json!({
      "version": 2,
      "accounts": [],
      "settings": { "minimizeToTray": true }
    });
    let (migrated, _) = migrate_from_value(legacy).expect("migrate legacy settings");
    assert!(migrated.settings.reply_notification_enabled);
    assert_eq!(migrated.settings.ui_zoom_percent, 100);
    assert!(migrated.settings.reply_sound_enabled);
    assert_eq!(migrated.settings.reply_sound_preset, "crystal");
    assert_eq!(migrated.settings.reply_sound_volume, 85);
    assert!(migrated.settings.reply_sound_custom_name.is_none());
    assert!(migrated.settings.reply_sound_custom_data_url.is_none());
    assert!(!migrated.settings.notify_only_when_background);

    let custom = json!({
      "version": 2,
      "accounts": [],
      "settings": {
        "uiZoomPercent": 85,
        "replyNotificationEnabled": false,
        "replySoundEnabled": false,
        "replySoundPreset": "marimba",
        "replySoundVolume": 95,
        "replySoundCustomName": "ding.wav",
        "replySoundCustomDataUrl": "data:audio/wav;base64,AAAA",
        "notifyOnlyWhenBackground": true
      }
    });
    let (migrated_custom, _) = migrate_from_value(custom).expect("migrate custom notification settings");
    assert!(!migrated_custom.settings.reply_notification_enabled);
    assert_eq!(migrated_custom.settings.ui_zoom_percent, 85);
    assert!(!migrated_custom.settings.reply_sound_enabled);
    assert_eq!(migrated_custom.settings.reply_sound_preset, "marimba");
    assert_eq!(migrated_custom.settings.reply_sound_volume, 95);
    assert_eq!(migrated_custom.settings.reply_sound_custom_name.as_deref(), Some("ding.wav"));
    assert_eq!(
      migrated_custom.settings.reply_sound_custom_data_url.as_deref(),
      Some("data:audio/wav;base64,AAAA")
    );
    assert!(migrated_custom.settings.notify_only_when_background);

    let invalid_preset = json!({
      "version": 2,
      "accounts": [],
      "settings": {
        "replySoundPreset": "unknown-tone"
      }
    });
    let (migrated_invalid, _) = migrate_from_value(invalid_preset).expect("migrate invalid preset");
    assert_eq!(migrated_invalid.settings.reply_sound_preset, "crystal");

    let bridge_cfg = json!({
      "version": 2,
      "accounts": [],
      "settings": {
        "browserBridge": {
          "enabled": true,
          "port": 18888,
          "token": "abc123token",
          "maxAgentSteps": 20,
          "requireApprovalForSensitive": false
        },
        "imChannels": [{
          "id": "im_wx_1",
          "name": "微信个人助手",
          "kind": "wechat_ilink",
          "enabled": true,
          "targetKind": "group",
          "targetGroupId": "g1",
          "replyMode": "summary",
          "allowedSenders": ["o9cq@im.wechat"],
          "wechatBotToken": "wx_tok_1"
        }]
      }
    });
    let (migrated_bridge, _) = migrate_from_value(bridge_cfg).expect("migrate browser bridge settings");
    assert!(migrated_bridge.settings.browser_bridge.enabled);
    assert_eq!(migrated_bridge.settings.browser_bridge.port, 18888);
    assert_eq!(migrated_bridge.settings.browser_bridge.token, "abc123token");
    assert_eq!(migrated_bridge.settings.browser_bridge.max_agent_steps, 20);
    assert!(!migrated_bridge.settings.browser_bridge.require_approval_for_sensitive);
    assert_eq!(migrated_bridge.settings.im_channels.len(), 1);
    assert_eq!(migrated_bridge.settings.im_channels[0].kind, super::ImChannelKind::WechatIlink);
    assert_eq!(migrated_bridge.settings.im_channels[0].wechat_bot_token, "wx_tok_1");

    let zoom_clamp = json!({
      "version": 2,
      "accounts": [],
      "settings": { "uiZoomPercent": 40 }
    });
    let (migrated_low, _) = migrate_from_value(zoom_clamp).expect("migrate low zoom");
    assert_eq!(migrated_low.settings.ui_zoom_percent, 70);
    let zoom_high = json!({
      "version": 2,
      "accounts": [],
      "settings": { "uiZoomPercent": 220 }
    });
    let (migrated_high, _) = migrate_from_value(zoom_high).expect("migrate high zoom");
    assert_eq!(migrated_high.settings.ui_zoom_percent, 150);
  }

  #[test]
  fn migrate_dispatch_bridge_and_autostart_camel_and_snake() {
    let camel = json!({
      "version": 1,
      "accounts": [],
      "settings": {
        "autostartEnabled": true,
        "dispatchBridge": {
          "enabled": true,
          "serverUrl": " https://dispatch.example.com/ ",
          "token": " desktop-token-123 ",
          "tokenSet": false,
          "clearToken": false,
          "pollIntervalSecs": 999
        }
      }
    });
    let (migrated, _) = migrate_from_value(camel).expect("migrate dispatch camel");
    assert!(migrated.settings.autostart_enabled);
    assert!(migrated.settings.dispatch_bridge.enabled);
    assert_eq!(migrated.settings.dispatch_bridge.server_url, "https://dispatch.example.com");
    assert_eq!(migrated.settings.dispatch_bridge.token, "desktop-token-123");
    assert!(migrated.settings.dispatch_bridge.token_set);
    assert!(!migrated.settings.dispatch_bridge.clear_token);
    assert_eq!(migrated.settings.dispatch_bridge.poll_interval_secs, 60);

    let snake = json!({
      "version": 1,
      "accounts": [],
      "settings": {
        "autostart_enabled": true,
        "dispatch_bridge": {
          "enabled": true,
          "server_url": "https://dispatch.example.com",
          "token": "desktop-token-456",
          "clear_token": true,
          "poll_interval_secs": 1
        }
      }
    });
    let (migrated_snake, _) = migrate_from_value(snake).expect("migrate dispatch snake");
    assert!(migrated_snake.settings.autostart_enabled);
    // Persisted clear_token is consumed like the save path, not revived.
    assert!(!migrated_snake.settings.dispatch_bridge.enabled);
    assert!(migrated_snake.settings.dispatch_bridge.token.is_empty());
    assert!(!migrated_snake.settings.dispatch_bridge.token_set);
    assert!(!migrated_snake.settings.dispatch_bridge.clear_token);
    assert_eq!(migrated_snake.settings.dispatch_bridge.poll_interval_secs, 3);
  }

  #[test]
  fn parse_cue_role_uuid_commander_and_notes_roundtrip() {
    let base = "11111111-1111-4111-8111-111111111111";
    assert_eq!(
      parse_cue_role_uuid(base),
      Some((base.to_string(), None))
    );
    let composite = format_cue_role_uuid(base, "agent_writer");
    assert_eq!(
      parse_cue_role_uuid(&composite),
      Some((base.to_string(), Some("agent_writer".to_string())))
    );
    assert!(parse_cue_role_uuid(&format!("{base}#")).is_none());

    let val = json!({
      "version": STORE_VERSION,
      "accounts": [{
        "providerId": "cue",
        "uuid": base,
        "alias": "Cue主号",
        "authState": "authenticated"
      }],
      "groupChats": [{
        "id": "g1",
        "name": "指挥团",
        "members": [
          { "providerId": "cue", "uuid": format!("{base}#role_a") },
          { "providerId": "cue", "uuid": format!("{base}#role_b") }
        ],
        "workflowMode": "commander",
        "commander": { "providerId": "cue", "uuid": format!("{base}#role_a") }
      }],
      "notes": [{
        "id": "n1",
        "title": "项目备忘",
        "content": "# 正文",
        "tags": ["arch"],
        "pinned": true,
        "createdAtMs": 100,
        "updatedAtMs": 200
      }]
    });
    let (migrated, _) = migrate_from_value(val).expect("migrate cue roles & notes");
    assert_eq!(migrated.group_chats.len(), 1);
    assert_eq!(migrated.group_chats[0].members.len(), 2);
    assert_eq!(migrated.group_chats[0].workflow_mode, GroupWorkflowMode::Commander);
    assert_eq!(
      migrated.group_chats[0]
        .commander
        .as_ref()
        .map(|k| k.uuid.as_str()),
      Some("11111111-1111-4111-8111-111111111111#role_a")
    );
    assert_eq!(migrated.notes.len(), 1);
    assert_eq!(migrated.notes[0].title, "项目备忘");
  }

  #[test]
  fn group_chat_message_media_and_remote_id_roundtrip() {
    use super::*;
    let base = "11111111-1111-4111-8111-111111111111";
    let temp_dir = std::env::temp_dir().join(format!("maam-storage-media-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).expect("create temp dir");
    let store_path = temp_dir.join("accounts.json");

    let expected_media = vec![
      GroupMediaAttachment {
        kind: "image".to_string(),
        url: String::new(),
        mime_type: Some("image/png".to_string()),
        name: Some("paris_photo.png".to_string()),
        local_path: Some("abc.png".to_string()),
        text_preview: None,
        size_bytes: Some(5529730),
        sync_blob_sha256: None,
      },
      GroupMediaAttachment {
        kind: "document".to_string(),
        url: String::new(),
        mime_type: Some("application/pdf".to_string()),
        name: Some("测试文档.pdf".to_string()),
        local_path: Some("def.pdf".to_string()),
        text_preview: None,
        size_bytes: Some(134867),
        sync_blob_sha256: None,
      },
    ];
    let val = json!({
      "version": STORE_VERSION,
      "accounts": [{
        "providerId": "cue",
        "uuid": base,
        "alias": "Cue测试"
      }],
      "groupChats": [{
        "id": "grp-media-1",
        "name": "测试群",
        "members": [{ "providerId": "cue", "uuid": base }],
        "createdAtMs": 100,
        "messages": [{
          "id": "msg-media-1",
          "role": "assistant",
          "sender": { "providerId": "cue", "uuid": base },
          "senderName": "Cue测试",
          "content": "已生成",
          "createdAtMs": 200,
          "status": "done",
          "media": expected_media,
          "remoteId": "LIXVTg5yhUo24pyKHNNdei"
        }]
      }]
    });

    let (migrated, _) = migrate_from_value(val).expect("migrate_from_value");
    let mig_msg = &migrated.group_chats[0].messages[0];
    assert_eq!(mig_msg.media, expected_media);
    assert_eq!(mig_msg.remote_id.as_deref(), Some("LIXVTg5yhUo24pyKHNNdei"));

    save_store_atomic(&store_path, &migrated).expect("save store");
    let reloaded = load_or_migrate_store(&store_path).store;
    let msg = &reloaded.group_chats[0].messages[0];
    assert_eq!(msg.media, expected_media);
    assert_eq!(msg.remote_id.as_deref(), Some("LIXVTg5yhUo24pyKHNNdei"));

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn migrate_keep_alive_settings_defaults_and_clamps() {
    let empty_val = json!({
      "version": STORE_VERSION,
      "accounts": [],
      "settings": {}
    });
    let (def_store, _) = migrate_from_value(empty_val).expect("migrate defaults");
    assert_eq!(def_store.settings.max_warm_desktop_views, 10);
    assert_eq!(def_store.settings.idle_reclaim_mins, 30);

    let low_val = json!({
      "version": STORE_VERSION,
      "accounts": [],
      "settings": {
        "maxWarmDesktopViews": 1,
        "idleReclaimMins": 0
      }
    });
    let (low_store, _) = migrate_from_value(low_val).expect("migrate low");
    assert_eq!(low_store.settings.max_warm_desktop_views, 2);
    assert_eq!(low_store.settings.idle_reclaim_mins, 0);

    let high_val = json!({
      "version": STORE_VERSION,
      "accounts": [],
      "settings": {
        "max_warm_desktop_views": 99,
        "idle_reclaim_mins": 300
      }
    });
    let (high_store, _) = migrate_from_value(high_val).expect("migrate high");
    assert_eq!(high_store.settings.max_warm_desktop_views, 24);
    assert_eq!(high_store.settings.idle_reclaim_mins, 180);
  }

  #[test]
  fn migrate_webdav_extra_fields_and_corrupt_note_resilience() {
    let val = json!({
      "version": STORE_VERSION,
      "accounts": [],
      "settings": {
        "webdav": {
          "provider": "github_gist",
          "url": "https://api.github.com",
          "authHeaderName": "X-Custom-Auth",
          "authToken": "tok_secret_123",
          "gistId": "gist_456",
          "slotId": "slot_789",
          "autoPushOnAuth": false,
          "autoPullOnResume": true
        }
      },
      "notes": [
        {
          "id": "n1",
          "title": "Valid Note",
          "content": "hello",
          "tags": [],
          "pinned": true,
          "createdAtMs": 100,
          "updatedAtMs": 200
        },
        {
          "broken": "missing required fields"
        }
      ]
    });
    let (store, _) = migrate_from_value(val).expect("migrate_from_value");
    assert_eq!(store.settings.webdav.provider, super::CloudSyncProvider::GithubGist);
    assert_eq!(store.settings.webdav.auth_header_name, "X-Custom-Auth");
    assert_eq!(store.settings.webdav.auth_token, "tok_secret_123");
    assert_eq!(store.settings.webdav.gist_id, "gist_456");
    assert_eq!(store.settings.webdav.slot_id, "slot_789");
    assert!(!store.settings.webdav.auto_push_on_auth);
    assert!(store.settings.webdav.auto_pull_on_resume);
    assert_eq!(store.notes.len(), 1);
    assert_eq!(store.notes[0].id, "n1");
  }

  #[test]
  fn external_agent_local_only_endpoint_detection() {
    use super::ExternalAgentRecord;
    assert!(ExternalAgentRecord::is_local_only_endpoint("http://127.0.0.1:3425/v1"));
    assert!(ExternalAgentRecord::is_local_only_endpoint("http://localhost:11434/v1"));
    assert!(ExternalAgentRecord::is_local_only_endpoint("http://192.168.1.10:8080/v1"));
    assert!(ExternalAgentRecord::is_local_only_endpoint("http://mac.local:3000/v1"));
    assert!(!ExternalAgentRecord::is_local_only_endpoint("https://api.openai.com/v1"));
    assert!(!ExternalAgentRecord::is_local_only_endpoint("https://openrouter.ai/api/v1"));
    assert!(!ExternalAgentRecord::is_local_only_endpoint(""));
  }
}
