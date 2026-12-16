use crate::protocol_client::{
  build_protocol_http_client, extract_markdown_media, ProtocolOutcome, ProtocolReply,
  SubmissionCheckpoint,
};
use crate::storage::QuotaDetail;
use base64::Engine as _;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use url::Url;
use uuid::Uuid;

const DOT_WEB_ORIGIN: &str = "https://chatgpt.com";
const DOT_SESSION_URL: &str = "https://chatgpt.com/api/auth/session";
const DOT_BACKEND_API_BASE: &str = "https://chatgpt.com/backend-api";
const DOT_WHAM_USAGE_URL: &str = "https://chatgpt.com/backend-api/wham/usage";
const DOT_ASB_GRPC_URL: &str = "https://codex-cloud-backend.chatgpt.com/grpc";
const DOT_THREAD_SERVICE: &str = "/oaiproto.codex_app_server_backend.ThreadService";
const DOT_PRODUCT_SKU: &str = "aeon";
const DOT_DESKTOP_USER_AGENT: &str = "Codex Desktop/26.1123.101703 (Mac OS; arm64)";
const DOT_DESKTOP_ORIGINATOR: &str = "Codex Desktop";

static DOT_DEVICE_ID: OnceLock<String> = OnceLock::new();

fn dot_device_id() -> &'static str {
  DOT_DEVICE_ID.get_or_init(|| Uuid::new_v4().to_string())
}

pub const DOT_OAUTH_CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
pub const DOT_OAUTH_ISSUER: &str = "https://auth.openai.com";
pub const DOT_OAUTH_PORTS: [u16; 2] = [1455, 1457];
pub const DOT_OAUTH_CALLBACK_PATH: &str = "/auth/callback";
pub const DOT_OAUTH_SCOPE: &str = "openid profile email offline_access";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DotOAuthCredentials {
  pub access_token: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub refresh_token: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub id_token: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub account_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub plan_type: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub email: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub display_name: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub avatar_url: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub expires_at_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DotManualCallbackInput {
  AuthCode {
    code: String,
    state: Option<String>,
  },
  AccessToken(String),
}

#[derive(Debug, Clone)]
pub struct DotSessionInfo {
  pub access_token: String,
  pub account_id: Option<String>,
  pub plan_type: Option<String>,
  pub display_name: Option<String>,
  pub email: Option<String>,
  pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DotRemoteMessage {
  pub id: String,
  pub role: String,
  pub content: String,
  pub created_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DotProfile {
  pub id: String,
  pub display_name: Option<String>,
  pub active_root_thread_id: Option<String>,
  pub messaging_room_id: Option<String>,
  pub aeon_kind: Option<String>,
  pub status: Option<String>,
  pub is_primary: bool,
  pub is_paused: bool,
  pub avatar_url: Option<String>,
  pub avatar_snapshot_pointer: Option<String>,
}

fn non_empty_str(val: Option<&Value>) -> Option<String> {
  val
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string)
}

fn extract_snapshot_asset_pointer(obj: &Value) -> Option<String> {
  non_empty_str(
    obj
      .get("avatar_manifest")
      .and_then(|m| m.get("snapshot"))
      .and_then(|s| s.get("asset_pointer")),
  )
}

fn parse_single_dot_profile(val: &Value) -> Option<DotProfile> {
  let obj = val.get("profile").filter(|v| v.is_object()).unwrap_or(val);
  let id = non_empty_str(obj.get("id"))?;
  Some(DotProfile {
    id,
    display_name: non_empty_str(obj.get("display_name")),
    active_root_thread_id: non_empty_str(obj.get("active_root_thread_id")),
    messaging_room_id: non_empty_str(obj.get("messaging_room_id")).or_else(|| {
      non_empty_str(
        obj
          .get("messaging_room_preview")
          .and_then(|p| p.get("id")),
      )
    }),
    aeon_kind: non_empty_str(obj.get("aeon_kind")),
    status: non_empty_str(obj.get("status")),
    is_primary: obj
      .get("is_primary")
      .and_then(|v| v.as_bool())
      .unwrap_or(false),
    is_paused: obj
      .get("is_paused")
      .and_then(|v| v.as_bool())
      .unwrap_or(false),
    avatar_url: non_empty_str(obj.get("avatar_url")),
    avatar_snapshot_pointer: extract_snapshot_asset_pointer(obj),
  })
}

pub fn parse_dot_profiles(val: &Value) -> Vec<DotProfile> {
  if let Some(items) = val.get("items").and_then(|v| v.as_array()) {
    return items.iter().filter_map(parse_single_dot_profile).collect();
  }
  if let Some(arr) = val.as_array() {
    return arr.iter().filter_map(parse_single_dot_profile).collect();
  }
  parse_single_dot_profile(val).into_iter().collect()
}

pub fn select_dot_profile(
  profiles: &[DotProfile],
  bound_thread_url: Option<&str>,
) -> Option<DotProfile> {
  let usable: Vec<&DotProfile> = profiles
    .iter()
    .filter(|p| {
      let st = p.status.as_deref().unwrap_or("");
      st != "deleting" && st != "disabled"
    })
    .collect();
  let pool: Vec<&DotProfile> = if usable.is_empty() {
    profiles.iter().collect()
  } else {
    usable
  };
  if pool.is_empty() {
    return None;
  }

  if let Some(bound_id) = bound_thread_url.and_then(extract_thread_id_from_url) {
    if let Some(matched) = pool.iter().find(|p| {
      p.id == bound_id
        || p.messaging_room_id.as_deref() == Some(bound_id.as_str())
        || p.active_root_thread_id.as_deref() == Some(bound_id.as_str())
    }) {
      return Some((*matched).clone());
    }
  }

  if let Some(primary) = pool.iter().find(|p| p.is_primary) {
    return Some((*primary).clone());
  }
  if let Some(active) = pool
    .iter()
    .find(|p| p.status.as_deref() == Some("active"))
  {
    return Some((*active).clone());
  }
  Some(pool[0].clone())
}

fn build_backend_api_headers(session: &DotSessionInfo) -> reqwest::header::HeaderMap {
  let mut h = reqwest::header::HeaderMap::new();
  h.insert(
    reqwest::header::USER_AGENT,
    reqwest::header::HeaderValue::from_static(DOT_DESKTOP_USER_AGENT),
  );
  h.insert(
    reqwest::header::HeaderName::from_static("originator"),
    reqwest::header::HeaderValue::from_static(DOT_DESKTOP_ORIGINATOR),
  );
  h.insert(
    reqwest::header::HeaderName::from_static("x-openai-web-frontend"),
    reqwest::header::HeaderValue::from_static("codex_webview"),
  );
  h.insert(
    reqwest::header::HeaderName::from_static("x-openai-codex-window-type"),
    reqwest::header::HeaderValue::from_static("electron"),
  );
  h.insert(
    reqwest::header::HeaderName::from_static("oai-language"),
    reqwest::header::HeaderValue::from_static("en"),
  );
  if let Ok(did) = reqwest::header::HeaderValue::from_str(dot_device_id()) {
    h.insert(reqwest::header::HeaderName::from_static("oai-did"), did);
  }
  h.insert(
    reqwest::header::ACCEPT,
    reqwest::header::HeaderValue::from_static("application/json"),
  );
  if let Ok(auth) =
    reqwest::header::HeaderValue::from_str(&format!("Bearer {}", session.access_token))
  {
    h.insert(reqwest::header::AUTHORIZATION, auth);
  }
  if let Some(ref aid) = session.account_id {
    if let Ok(v) = reqwest::header::HeaderValue::from_str(aid) {
      h.insert(
        reqwest::header::HeaderName::from_static("chatgpt-account-id"),
        v,
      );
    }
  }
  h
}

async fn backend_api_json(
  client: &reqwest::Client,
  proxy_url: Option<&Url>,
  session: &DotSessionInfo,
  method: reqwest::Method,
  path: &str,
  body: Option<Value>,
) -> ProtocolOutcome<Value> {
  let url = format!("{DOT_BACKEND_API_BASE}{path}");
  let send_with = |cli: &reqwest::Client| {
    let mut req = cli
      .request(method.clone(), &url)
      .headers(build_backend_api_headers(session));
    if let Some(ref json_body) = body {
      req = req.json(json_body);
    }
    req.send()
  };

  let resp = match send_with(client).await {
    Ok(r) => r,
    Err(first_err) => {
      let is_transport = first_err.is_connect()
        || first_err.is_request()
        || first_err.is_timeout()
        || first_err.is_body();
      let is_message_send = method == reqwest::Method::POST
        && path.starts_with("/messaging/rooms/") && path.ends_with("/messages");
      if is_transport {
        crate::protocol_client::evict_protocol_http_client(proxy_url);
      }
      if is_transport && !is_message_send {
        if let Ok(fresh_cli) =
          crate::protocol_client::build_fresh_protocol_http_client(proxy_url, 30)
        {
          match send_with(&fresh_cli).await {
            Ok(r) => r,
            Err(retry_err) => {
              return ProtocolOutcome::FallbackWebView(format!(
                "请求 Dot 接口失败: {}",
                crate::protocol_client::format_reqwest_error(&retry_err)
              ));
            }
          }
        } else {
          return ProtocolOutcome::FallbackWebView(format!(
            "请求 Dot 接口失败: {}",
            crate::protocol_client::format_reqwest_error(&first_err)
          ));
        }
      } else {
        return ProtocolOutcome::FallbackWebView(format!(
          "请求 Dot 接口失败: {}",
          crate::protocol_client::format_reqwest_error(&first_err)
        ));
      }
    }
  };
  let status = resp.status();
  let ctype = resp
    .headers()
    .get(reqwest::header::CONTENT_TYPE)
    .and_then(|v| v.to_str().ok())
    .unwrap_or("")
    .to_string();
  let raw = resp.text().await.unwrap_or_default();
  if is_cloudflare_html(status, &ctype, &raw) {
    return ProtocolOutcome::FallbackWebView("Dot 接口触发风控验证，请稍后重试".to_string());
  }
  let parsed: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
  if status.as_u16() == 401 {
    let msg = non_empty_str(
      parsed
        .get("detail")
        .and_then(|d| d.get("message").or(Some(d)))
        .or_else(|| parsed.get("message")),
    )
    .unwrap_or_else(|| "ChatGPT Dot 鉴权已过期，请重新登录".to_string());
    return ProtocolOutcome::NeedsAuth(msg);
  }
  if status.as_u16() == 403 {
    let msg = non_empty_str(
      parsed
        .get("detail")
        .and_then(|d| d.get("message").or(Some(d)))
        .or_else(|| parsed.get("message")),
    )
    .unwrap_or_else(|| "当前账号暂无 Dot 权限或需要 Plus / Pro 订阅".to_string());
    return ProtocolOutcome::FallbackWebView(msg);
  }
  if !status.is_success() {
    let snip: String = raw.trim().chars().take(180).collect();
    let msg = if snip.is_empty() {
      format!("Dot 接口 {path} 返回 HTTP {}", status.as_u16())
    } else {
      format!("Dot 接口 {path} 返回 HTTP {}: {snip}", status.as_u16())
    };
    return ProtocolOutcome::FallbackWebView(msg);
  }
  ProtocolOutcome::Ok(parsed)
}

async fn fetch_dot_profiles(
  client: &reqwest::Client,
  proxy_url: Option<&Url>,
  session: &DotSessionInfo,
) -> ProtocolOutcome<Vec<DotProfile>> {
  let val = match backend_api_json(
    client,
    proxy_url,
    session,
    reqwest::Method::GET,
    "/tbo?limit=25&include_room_preview=false",
    None,
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };
  ProtocolOutcome::Ok(parse_dot_profiles(&val))
}

async fn create_dot_profile(
  client: &reqwest::Client,
  proxy_url: Option<&Url>,
  session: &DotSessionInfo,
) -> ProtocolOutcome<DotProfile> {
  let val = match backend_api_json(
    client,
    proxy_url,
    session,
    reqwest::Method::POST,
    "/tbo",
    Some(serde_json::json!({
      "display_name": "Dot",
      "create_thread": true,
      "should_initialize": true,
    })),
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };
  match parse_single_dot_profile(&val) {
    Some(p) => ProtocolOutcome::Ok(p),
    None => ProtocolOutcome::FallbackWebView("创建 Dot 助手后未返回有效配置".to_string()),
  }
}

async fn ensure_dot_resumed(
  client: &reqwest::Client,
  proxy_url: Option<&Url>,
  session: &DotSessionInfo,
  profile: &mut DotProfile,
) {
  if !profile.is_paused {
    return;
  }
  if let ProtocolOutcome::Ok(val) = backend_api_json(
    client,
    proxy_url,
    session,
    reqwest::Method::POST,
    &format!("/tbo/{}/runtime/resume", profile.id),
    None,
  )
  .await
  {
    if let Some(tid) = non_empty_str(val.get("thread_id")) {
      profile.active_root_thread_id = Some(tid);
    }
    profile.is_paused = false;
  }
}

async fn ensure_dot_messaging_room(
  client: &reqwest::Client,
  proxy_url: Option<&Url>,
  session: &DotSessionInfo,
  profile: &mut DotProfile,
) -> ProtocolOutcome<String> {
  if let Some(ref rid) = profile.messaging_room_id {
    return ProtocolOutcome::Ok(rid.clone());
  }
  let val = match backend_api_json(
    client,
    proxy_url,
    session,
    reqwest::Method::POST,
    &format!("/tbo/{}/messaging-room", profile.id),
    None,
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };
  if let Some(updated) = parse_single_dot_profile(&val) {
    if let Some(rid) = updated.messaging_room_id {
      profile.messaging_room_id = Some(rid.clone());
      if updated.active_root_thread_id.is_some() {
        profile.active_root_thread_id = updated.active_root_thread_id;
      }
      return ProtocolOutcome::Ok(rid);
    }
  }
  if let Some(rid) = non_empty_str(val.get("messaging_room_id")) {
    profile.messaging_room_id = Some(rid.clone());
    return ProtocolOutcome::Ok(rid);
  }
  ProtocolOutcome::FallbackWebView("未能获取 Dot 聊天房间 ID".to_string())
}

pub fn extract_dot_avatar_candidates(
  profile: &DotProfile,
  room_val: Option<&Value>,
) -> Vec<String> {
  let mut out = Vec::new();
  let mut push_unique = |cand: Option<String>| {
    if let Some(s) = cand {
      if !out.contains(&s) {
        out.push(s);
      }
    }
  };

  push_unique(profile.avatar_snapshot_pointer.clone());
  push_unique(profile.avatar_url.clone());

  if let Some(members) = room_val.and_then(|v| v.get("members")).and_then(|m| m.as_array()) {
    let matched = members
      .iter()
      .find(|m| non_empty_str(m.get("aeon_id")).as_deref() == Some(profile.id.as_str()))
      .or_else(|| members.iter().find(|m| non_empty_str(m.get("aeon_id")).is_some()));

    if let Some(member) = matched {
      push_unique(extract_snapshot_asset_pointer(member));
      push_unique(non_empty_str(member.get("avatar_url")));
      if let Some(fid) = non_empty_str(member.get("avatar_file_id")) {
        if fid.starts_with("file-service://")
          || fid.starts_with("sediment://")
          || fid.starts_with("http://")
          || fid.starts_with("https://")
          || fid.starts_with('/')
        {
          push_unique(Some(fid));
        } else {
          push_unique(Some(format!("file-service://{fid}")));
        }
      }
    }
  }

  out
}

pub fn detect_image_mime(content_type: Option<&str>, bytes: &[u8]) -> Option<&'static str> {
  if let Some(ct) = content_type {
    let lower = ct
      .split(';')
      .next()
      .unwrap_or("")
      .trim()
      .to_ascii_lowercase();
    match lower.as_str() {
      "image/png" => return Some("image/png"),
      "image/webp" => return Some("image/webp"),
      "image/jpeg" | "image/jpg" => return Some("image/jpeg"),
      "image/gif" => return Some("image/gif"),
      "image/svg+xml" => return Some("image/svg+xml"),
      _ => {}
    }
  }
  if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
    return Some("image/png");
  }
  if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
    return Some("image/webp");
  }
  if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
    return Some("image/jpeg");
  }
  if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
    return Some("image/gif");
  }
  None
}

pub fn encode_avatar_data_url(content_type: Option<&str>, bytes: &[u8]) -> Option<String> {
  if bytes.is_empty() || bytes.len() > 340_000 {
    return None;
  }
  let mime = detect_image_mime(content_type, bytes)?;
  let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
  let data_url = format!("data:{mime};base64,{b64}");
  if data_url.len() < 480_000 {
    Some(data_url)
  } else {
    None
  }
}

async fn resolve_asset_pointer_download_url(
  client: &reqwest::Client,
  proxy_url: Option<&Url>,
  session: &DotSessionInfo,
  pointer: &str,
) -> Option<String> {
  let file_id = pointer
    .strip_prefix("file-service://")
    .or_else(|| pointer.strip_prefix("sediment://"))?
    .trim()
    .trim_start_matches('/');
  if file_id.is_empty() {
    return None;
  }
  let ProtocolOutcome::Ok(val) = backend_api_json(
    client,
    proxy_url,
    session,
    reqwest::Method::GET,
    &format!("/files/download/{file_id}"),
    None,
  )
  .await
  else {
    return None;
  };
  non_empty_str(val.get("download_url"))
}

async fn download_avatar_as_data_url(
  client: &reqwest::Client,
  proxy_url: Option<&Url>,
  session: &DotSessionInfo,
  raw_ref: &str,
) -> Option<String> {
  let trimmed = raw_ref.trim();
  if trimmed.is_empty() {
    return None;
  }
  if trimmed.starts_with("data:image/") {
    return if trimmed.len() < 480_000 {
      Some(trimmed.to_string())
    } else {
      None
    };
  }

  let resolved_url = if trimmed.starts_with("file-service://") || trimmed.starts_with("sediment://")
  {
    resolve_asset_pointer_download_url(client, proxy_url, session, trimmed).await?
  } else if trimmed.starts_with('/') {
    format!("{DOT_WEB_ORIGIN}{trimmed}")
  } else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
    trimmed.to_string()
  } else {
    return None;
  };

  let parsed = Url::parse(&resolved_url).ok()?;
  let is_openai_host = parsed
    .host_str()
    .map(|h| {
      let lower = h.to_ascii_lowercase();
      lower == "chatgpt.com"
        || lower.ends_with(".chatgpt.com")
        || lower == "openai.com"
        || lower.ends_with(".openai.com")
    })
    .unwrap_or(false);

  let mut req = client.get(resolved_url);
  if is_openai_host {
    req = req.headers(build_backend_api_headers(session));
  }
  let resp = req.send().await.ok()?;
  if !resp.status().is_success() {
    return None;
  }
  let ctype = resp
    .headers()
    .get(reqwest::header::CONTENT_TYPE)
    .and_then(|v| v.to_str().ok())
    .map(ToString::to_string);
  let bytes = resp.bytes().await.ok()?;
  encode_avatar_data_url(ctype.as_deref(), &bytes)
}

pub async fn fetch_dot_avatar_data_url(
  proxy_url: Option<&Url>,
  session: &DotSessionInfo,
  bound_thread_url: Option<&str>,
) -> Option<String> {
  let client = build_protocol_http_client(proxy_url, 20).ok()?;
  let ProtocolOutcome::Ok(profiles) = fetch_dot_profiles(&client, proxy_url, session).await else {
    return None;
  };
  let profile = select_dot_profile(&profiles, bound_thread_url)?;

  let mut tried = HashSet::new();
  for cand in extract_dot_avatar_candidates(&profile, None) {
    if !tried.insert(cand.clone()) {
      continue;
    }
    if let Some(data_url) = download_avatar_as_data_url(&client, proxy_url, session, &cand).await {
      return Some(data_url);
    }
  }

  let room_id = profile.messaging_room_id.as_deref()?;
  let ProtocolOutcome::Ok(room_val) = backend_api_json(
    &client,
    proxy_url,
    session,
    reqwest::Method::GET,
    &format!("/messaging/rooms/{room_id}"),
    None,
  )
  .await
  else {
    return None;
  };

  for cand in extract_dot_avatar_candidates(&profile, Some(&room_val)) {
    if !tried.insert(cand.clone()) {
      continue;
    }
    if let Some(data_url) = download_avatar_as_data_url(&client, proxy_url, session, &cand).await {
      return Some(data_url);
    }
  }

  None
}

#[derive(Debug, Default)]
struct RoomInfoSnapshot {
  dot_member_user_ids: HashSet<String>,
  baseline_msg_ids: HashSet<String>,
}

async fn fetch_room_info(
  client: &reqwest::Client,
  proxy_url: Option<&Url>,
  session: &DotSessionInfo,
  room_id: &str,
) -> ProtocolOutcome<RoomInfoSnapshot> {
  let val = match backend_api_json(
    client,
    proxy_url,
    session,
    reqwest::Method::GET,
    &format!("/messaging/rooms/{room_id}"),
    None,
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };
  let mut snap = RoomInfoSnapshot::default();
  if let Some(members) = val.get("members").and_then(|v| v.as_array()) {
    for m in members {
      if non_empty_str(m.get("aeon_id")).is_some() {
        if let Some(uid) = non_empty_str(m.get("account_user_id")) {
          snap.dot_member_user_ids.insert(uid);
        }
      }
    }
  }
  if let Some(latest) = val.get("latest_messages").and_then(|v| v.as_array()) {
    for msg in latest {
      if let Some(id) = non_empty_str(msg.get("id")) {
        snap.baseline_msg_ids.insert(id);
      }
    }
  }
  ProtocolOutcome::Ok(snap)
}

fn extract_raw_message_text(msg: &Value) -> String {
  let hidden = msg
    .get("metadata")
    .and_then(|m| {
      m.get("is_hidden")
        .or_else(|| m.get("hidden"))
        .and_then(|v| v.as_bool())
    })
    .unwrap_or(false);
  if hidden {
    return String::new();
  }
  if msg.get("channel").and_then(|v| v.as_str()) == Some("analysis") {
    return String::new();
  }
  let author_role = msg
    .get("author")
    .and_then(|a| a.get("role"))
    .and_then(|v| v.as_str())
    .unwrap_or("");
  if author_role != "assistant" {
    return String::new();
  }
  let Some(content) = msg.get("content") else {
    return String::new();
  };
  let ctype = content.get("content_type").and_then(|v| v.as_str());
  if let Some(ct) = ctype {
    if ct != "text" && ct != "multimodal_text" {
      return String::new();
    }
  }
  let mut pieces = Vec::new();
  if let Some(parts) = content.get("parts").and_then(|v| v.as_array()) {
    for part in parts {
      if let Some(s) = part.as_str() {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
          pieces.push(trimmed.to_string());
        }
      } else if let Some(s) = non_empty_str(part.get("text")) {
        pieces.push(s);
      }
    }
  }
  if pieces.is_empty() {
    if let Some(s) = non_empty_str(content.get("text")) {
      pieces.push(s);
    }
  }
  pieces.join("\n")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DotRoomMessage {
  pub id: String,
  pub text: String,
  pub created_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DotFollowupMeta {
  pub room_id: String,
  pub sent_msg_id: Option<String>,
  pub sent_req_id: String,
  pub dot_member_user_ids: HashSet<String>,
  pub baseline_msg_ids: HashSet<String>,
  pub initial_remote_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct DotSendResult {
  pub reply: ProtocolReply,
  pub followup_meta: Option<DotFollowupMeta>,
  pub complete: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct RoomReplySnapshot {
  pub text: String,
  pub in_progress: bool,
  pub messages: Vec<DotRoomMessage>,
}

fn parse_iso8601_utc_ms(raw: &str) -> Option<u64> {
  let s = raw.trim();
  let (date_part, rest) = s.split_once('T')?;
  let mut dp = date_part.split('-');
  let y = dp.next()?.parse::<i64>().ok()?;
  let m = dp.next()?.parse::<i64>().ok()?;
  let d = dp.next()?.parse::<i64>().ok()?;
  if dp.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
    return None;
  }
  let time_core = rest.trim_end_matches('Z').split(['+', '-', '.']).next()?;
  let mut tp = time_core.split(':');
  let hh = tp.next()?.parse::<i64>().ok()?;
  let mm = tp.next()?.parse::<i64>().ok()?;
  let ss = tp.next().and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
  if !(0..=23).contains(&hh) || !(0..=59).contains(&mm) || !(0..=60).contains(&ss) {
    return None;
  }
  let y_adj = y - i64::from(m <= 2);
  let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
  let yoe = y_adj - era * 400;
  let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
  let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
  let days = era * 146_097 + doe - 719_468;
  let secs = days * 86_400 + hh * 3600 + mm * 60 + ss;
  if secs > 0 {
    Some((secs as u64) * 1000)
  } else {
    None
  }
}

fn parse_dot_item_created_at_ms(item: &Value) -> u64 {
  if let Some(n) = item
    .get("created_at_ms")
    .or_else(|| item.get("createdAtMs"))
    .and_then(|v| v.as_u64())
  {
    return if n < 10_000_000_000 { n * 1000 } else { n };
  }
  for key in ["created_at", "createdAt", "timestamp"] {
    if let Some(v) = item.get(key) {
      if let Some(n) = v.as_u64() {
        return if n < 10_000_000_000 { n * 1000 } else { n };
      }
      if let Some(f) = v.as_f64() {
        if f.is_finite() && f > 0.0 {
          let u = f as u64;
          return if u < 10_000_000_000 { (f * 1000.0) as u64 } else { u };
        }
      }
      if let Some(s) = v.as_str() {
        if let Some(ms) = parse_iso8601_utc_ms(s) {
          return ms;
        }
      }
    }
  }
  0
}

fn is_dot_room_user(item: &Value, dot_member_user_ids: &HashSet<String>) -> bool {
  match item.get("role").and_then(Value::as_str).unwrap_or("") {
    "user" => true,
    "" => non_empty_str(item.get("sender_aeon_id")).is_none()
      && !item.get("raw_messages").is_some_and(Value::is_array)
      && item.get("account_user_id").and_then(Value::as_str)
        .is_some_and(|user_id| !dot_member_user_ids.contains(user_id)),
    _ => false,
  }
}

pub fn extract_room_dot_reply(
  items: &[Value],
  sent_msg_id: Option<&str>,
  sent_req_id: &str,
  dot_member_user_ids: &HashSet<String>,
  baseline_msg_ids: &HashSet<String>,
) -> RoomReplySnapshot {
  extract_room_dot_reply_inner(
    items, sent_msg_id, sent_req_id, dot_member_user_ids, baseline_msg_ids, None,
  )
}

fn extract_room_dot_reply_inner(
  items: &[Value],
  sent_msg_id: Option<&str>,
  sent_req_id: &str,
  dot_member_user_ids: &HashSet<String>,
  baseline_msg_ids: &HashSet<String>,
  confirmed_after_query: Option<bool>,
) -> RoomReplySnapshot {
  let mut parts: Vec<String> = Vec::new();
  let mut messages: Vec<DotRoomMessage> = Vec::new();
  let mut seen_ids: HashSet<String> = HashSet::new();
  let mut in_progress = false;

  let is_descending = if items.len() >= 2 {
    let first_ts = parse_dot_item_created_at_ms(&items[0]);
    let last_ts = parse_dot_item_created_at_ms(&items[items.len() - 1]);
    first_ts > 0 && last_ts > 0 && first_ts > last_ts
  } else {
    false
  };

  let ordered: Vec<&Value> = if is_descending {
    items.iter().rev().collect()
  } else {
    items.iter().collect()
  };

  let contains_sent = sent_msg_id.is_some_and(|sid| {
    ordered
      .iter()
      .any(|item| non_empty_str(item.get("id")).as_deref() == Some(sid))
  });
  if confirmed_after_query == Some(false) && !contains_sent {
    return RoomReplySnapshot::default();
  }
  let mut after_sent = !contains_sent;
  let mut after_next_user = false;

  for (idx, item) in ordered.into_iter().enumerate() {
    let id = non_empty_str(item.get("id"));
    let req_id = non_empty_str(item.get("request_id"));

    if contains_sent && !after_sent {
      if id.as_deref() == sent_msg_id {
        after_sent = true;
      }
      continue;
    }

    if let Some(ref msg_id) = id {
      if sent_msg_id == Some(msg_id.as_str()) {
        continue;
      }
      if !contains_sent && baseline_msg_ids.contains(msg_id) {
        continue;
      }
      if !seen_ids.insert(msg_id.clone()) {
        continue;
      }
    }
    let role = item.get("role").and_then(Value::as_str).unwrap_or("");
    let account_user_id = item.get("account_user_id").and_then(Value::as_str);
    let is_dot_member = account_user_id.is_some_and(|uid| dot_member_user_ids.contains(uid));
    let has_aeon_sender = non_empty_str(item.get("sender_aeon_id")).is_some();
    if confirmed_after_query.is_some() {
      if is_dot_room_user(item, dot_member_user_ids) {
        after_next_user |= req_id.as_deref() != Some(sent_req_id);
        continue;
      }
      if after_next_user && req_id.as_deref() != Some(sent_req_id) {
        continue;
      }
    } else if req_id.as_deref() == Some(sent_req_id) {
      continue;
    }
    if item
      .get("deleted_at")
      .is_some_and(|v| !v.is_null() && v.as_str().is_none_or(|s| !s.is_empty()))
    {
      continue;
    }

    let gen_in_progress = item
      .get("generation")
      .and_then(|g| g.get("status"))
      .and_then(|s| s.as_str())
      .is_some_and(|st| {
        matches!(
          st,
          "in_progress" | "queued" | "pending" | "running" | "streaming"
        )
      });

    let created_at_ms = parse_dot_item_created_at_ms(item);

    if let Some(raw_msgs) = item.get("raw_messages").and_then(|v| v.as_array()) {
      if gen_in_progress {
        in_progress = true;
      }
      let segs: Vec<String> = raw_msgs
        .iter()
        .map(extract_raw_message_text)
        .filter(|s| !s.is_empty())
        .collect();
      if !segs.is_empty() {
        let joined = segs.join("\n\n");
        let msg_id = id.clone().unwrap_or_else(|| format!("dot-room-{idx}"));
        messages.push(DotRoomMessage {
          id: msg_id,
          text: joined.clone(),
          created_at_ms,
        });
        parts.push(joined);
      }
      continue;
    }

    if role == "assistant" || is_dot_member || has_aeon_sender {
      if gen_in_progress {
        in_progress = true;
      }
      if let Some(text) = non_empty_str(item.get("content").and_then(|c| c.get("text"))) {
        let msg_id = id.clone().unwrap_or_else(|| format!("dot-room-{idx}"));
        messages.push(DotRoomMessage {
          id: msg_id,
          text: text.clone(),
          created_at_ms,
        });
        parts.push(text);
      }
    }
  }

  RoomReplySnapshot {
    text: parts.join("\n\n"),
    in_progress,
    messages,
  }
}

async fn send_and_receive_via_messaging_room(
  client: &reqwest::Client,
  proxy_url: Option<&Url>,
  session: &DotSessionInfo,
  dot_id: &str,
  room_id: &str,
  prompt: &str,
  progress_tx: Option<&tokio::sync::mpsc::UnboundedSender<String>>,
  group_checkpoint: Option<SubmissionCheckpoint<'_, Option<DotFollowupMeta>>>,
  await_dispatch: bool,
) -> ProtocolOutcome<DotSendResult> {
  let canonical_url = format!("https://chatgpt.com/dots/{dot_id}");
  let room_info = match fetch_room_info(client, proxy_url, session, room_id).await {
    ProtocolOutcome::Ok(info) => info,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(_) => RoomInfoSnapshot::default(),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  let req_id = Uuid::new_v4().to_string();
  let mut receipt = DotFollowupMeta {
    room_id: room_id.to_string(),
    sent_msg_id: None,
    sent_req_id: req_id.clone(),
    dot_member_user_ids: room_info.dot_member_user_ids,
    baseline_msg_ids: room_info.baseline_msg_ids,
    initial_remote_ids: Vec::new(),
  };
  if let Some(checkpoint) = group_checkpoint {
    if let Err(error) = checkpoint(Some(receipt.clone())).await {
      return ProtocolOutcome::FallbackWebView(error);
    }
  }
  let send_val = match backend_api_json(
    client,
    proxy_url,
    session,
    reqwest::Method::POST,
    &format!("/messaging/rooms/{room_id}/messages"),
    Some(serde_json::json!({
      "content": { "text": prompt },
      "request_id": req_id,
      "idempotency_token": req_id,
      "timezone_offset_min": -480,
    })),
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(_) if group_checkpoint.is_some() => {
      return ProtocolOutcome::Ok(DotSendResult {
        reply: ProtocolReply { text: String::new(), media: Vec::new(), thread_url: Some(canonical_url) },
        followup_meta: Some(receipt),
        complete: false,
      });
    }
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  let sent_msg_id = non_empty_str(send_val.get("id"));
  receipt.sent_msg_id = sent_msg_id.clone();
  if let Some(checkpoint) = group_checkpoint {
    let _ = checkpoint(Some(receipt.clone())).await;
  }
  let started = Instant::now();
  let total_limit = Duration::from_secs(180);
  let mut last_pushed = String::new();
  let mut last_remote_ids: Vec<String> = Vec::new();
  let mut settled_polls: u8 = 0;
  let mut dispatch_deadline = None;

  let build_result = |text: String, remote_ids: Vec<String>, complete| {
    let mut meta = receipt.clone();
    meta.initial_remote_ids = remote_ids;
    DotSendResult {
      reply: ProtocolReply {
        media: extract_markdown_media(&text),
        text,
        thread_url: Some(canonical_url.clone()),
      },
      followup_meta: Some(meta),
      complete,
    }
  };

  loop {
    let deadline = dispatch_deadline.unwrap_or(started + total_limit);
    if Instant::now() >= deadline {
      break;
    }
    tokio::time::sleep(Duration::from_millis(900)).await;

    let query_path = if let Some(ref mid) = sent_msg_id {
      format!("/messaging/rooms/{room_id}/messages?after={mid}&limit=30")
    } else {
      format!("/messaging/rooms/{room_id}/messages?limit=20")
    };
    let reply = tokio::time::timeout_at(tokio::time::Instant::from_std(deadline), backend_api_json(
      client,
      proxy_url,
      session,
      reqwest::Method::GET,
      &query_path,
      None,
    )
    ).await;
    let mut items = match reply {
      Ok(ProtocolOutcome::Ok(v)) => v
        .get("items")
        .and_then(|a| a.as_array())
        .cloned()
        .unwrap_or_default(),
      Ok(ProtocolOutcome::NeedsAuth(_)) if group_checkpoint.is_some() => break,
      Ok(ProtocolOutcome::NeedsAuth(m)) => return ProtocolOutcome::NeedsAuth(m),
      Ok(ProtocolOutcome::FallbackWebView(_)) => continue,
      Ok(ProtocolOutcome::NeedsApproval { .. }) => unreachable!(),
      Err(_) => break,
    };

    let mut after_query = sent_msg_id.is_some();
    if items.is_empty() && after_query {
      if let Ok(ProtocolOutcome::Ok(v)) = tokio::time::timeout_at(
        tokio::time::Instant::from_std(deadline), backend_api_json(
        client,
        proxy_url,
        session,
        reqwest::Method::GET,
        &format!("/messaging/rooms/{room_id}/messages?limit=20"),
        None,
      )
      ).await
      {
        after_query = false;
        items = v
          .get("items")
          .and_then(|a| a.as_array())
          .cloned()
          .unwrap_or_default();
      }
    }

    let snap = if group_checkpoint.is_some() {
      extract_confirmed_room_reply(&items, &receipt, after_query)
    } else {
      extract_room_dot_reply(
        &items, sent_msg_id.as_deref(), &req_id, &receipt.dot_member_user_ids, &receipt.baseline_msg_ids,
      )
    };

    if !snap.text.is_empty() {
      last_remote_ids = snap.messages.iter().map(|m| m.id.clone()).collect();
    }
    if !snap.text.is_empty() && snap.text != last_pushed {
      last_pushed = snap.text.clone();
      settled_polls = 0;
      if await_dispatch {
        dispatch_deadline = Some((Instant::now() + Duration::from_secs(45)).min(started + total_limit));
      }
      if let Some(tx) = progress_tx {
        let _ = tx.send(last_pushed.clone());
      }
    }

    if !snap.in_progress && !snap.text.is_empty()
      && (!await_dispatch || crate::group_orchestrator::has_complete_dispatch(&last_pushed))
    {
      settled_polls = settled_polls.saturating_add(1);
      if settled_polls >= 2 {
        return ProtocolOutcome::Ok(build_result(last_pushed, last_remote_ids, true));
      }
    } else {
      settled_polls = 0;
    }
  }

  if !last_pushed.trim().is_empty() || group_checkpoint.is_some() {
    return ProtocolOutcome::Ok(build_result(last_pushed, last_remote_ids, false));
  }

  ProtocolOutcome::FallbackWebView("Dot 聊天房间暂未返回回复，请稍后重试".to_string())
}

fn extract_confirmed_room_reply(
  items: &[Value],
  meta: &DotFollowupMeta,
  after_query: bool,
) -> RoomReplySnapshot {
  let sent = meta.sent_msg_id.clone().or_else(|| {
    items.iter()
      .find(|item| {
        item.get("request_id").and_then(Value::as_str) == Some(meta.sent_req_id.as_str())
          && is_dot_room_user(item, &meta.dot_member_user_ids)
      })
      .and_then(|item| non_empty_str(item.get("id")))
  });
  let Some(sent) = sent else {
    return RoomReplySnapshot::default();
  };
  extract_room_dot_reply_inner(
    items, Some(&sent), &meta.sent_req_id, &meta.dot_member_user_ids, &meta.baseline_msg_ids,
    Some(after_query),
  )
}

pub async fn poll_room_dot_messages(
  profile_dir: &Path,
  proxy_url: Option<&Url>,
  cookie_header: &str,
  meta: &DotFollowupMeta,
  confirm_request: bool,
) -> ProtocolOutcome<RoomReplySnapshot> {
  let session = match resolve_session_info(profile_dir, proxy_url, cookie_header).await {
    ProtocolOutcome::Ok(s) => s,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };
  let client = match build_protocol_http_client(proxy_url, 25) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };

  let query_path = if let Some(ref mid) = meta.sent_msg_id {
    format!("/messaging/rooms/{}/messages?after={mid}&limit=30", meta.room_id)
  } else {
    format!("/messaging/rooms/{}/messages?limit=20", meta.room_id)
  };
  let mut items = match backend_api_json(
    &client,
    proxy_url,
    &session,
    reqwest::Method::GET,
    &query_path,
    None,
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v
      .get("items")
      .and_then(|a| a.as_array())
      .cloned()
      .unwrap_or_default(),
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  let mut after_query = meta.sent_msg_id.is_some();
  if items.is_empty() && after_query {
    if let ProtocolOutcome::Ok(v) = backend_api_json(
      &client,
      proxy_url,
      &session,
      reqwest::Method::GET,
      &format!("/messaging/rooms/{}/messages?limit=20", meta.room_id),
      None,
    )
    .await
    {
      after_query = false;
      items = v
        .get("items")
        .and_then(|a| a.as_array())
        .cloned()
        .unwrap_or_default();
    }
  }

  ProtocolOutcome::Ok(if confirm_request {
    extract_confirmed_room_reply(&items, meta, after_query)
  } else {
    extract_room_dot_reply(
    &items,
    meta.sent_msg_id.as_deref(),
    &meta.sent_req_id,
    &meta.dot_member_user_ids,
    &meta.baseline_msg_ids,
    )
  })
}

fn now_ms() -> u64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_millis() as u64)
    .unwrap_or(0)
}

pub fn has_dot_auth_cookie(cookie_header: &str) -> bool {
  for part in cookie_header.split(';') {
    let trimmed = part.trim();
    let Some((name, val)) = trimmed.split_once('=') else {
      continue;
    };
    let lower = name.trim().to_ascii_lowercase();
    if (lower.contains("next-auth.session-token")
      || lower.contains("authjs.session-token")
      || lower == "__secure-next-auth.session-token"
      || lower == "__secure-next-auth.session-token.0")
      && !val.trim().is_empty()
    {
      return true;
    }
  }
  false
}

pub fn decode_jwt_payload(jwt: &str) -> Option<Value> {
  let parts: Vec<&str> = jwt.trim().split('.').collect();
  if parts.len() < 2 {
    return None;
  }
  let payload_b64 = parts[1].trim();
  if payload_b64.is_empty() {
    return None;
  }
  let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
    .decode(payload_b64.as_bytes())
    .or_else(|_| {
      let std = payload_b64.replace('-', "+").replace('_', "/");
      let pad = (4 - (std.len() % 4)) % 4;
      base64::engine::general_purpose::STANDARD.decode(format!("{std}{}", "=".repeat(pad)).as_bytes())
    });
  let bytes = decoded.ok()?;
  serde_json::from_slice::<Value>(&bytes).ok()
}

pub fn parse_jwt_auth_claims(jwt: &str) -> (Option<String>, Option<String>) {
  let Some(val) = decode_jwt_payload(jwt) else {
    return (None, None);
  };
  let auth = val.get("https://api.openai.com/auth");
  let account_id = auth
    .and_then(|a| a.get("chatgpt_account_id"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string);
  let plan_type = auth
    .and_then(|a| a.get("chatgpt_plan_type"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string);
  (account_id, plan_type)
}

fn parse_jwt_profile_claims(jwt: &str) -> (Option<String>, Option<String>, Option<String>, Option<u64>) {
  let Some(val) = decode_jwt_payload(jwt) else {
    return (None, None, None, None);
  };
  let profile = val.get("https://api.openai.com/profile");
  let email = val
    .get("email")
    .or_else(|| profile.and_then(|p| p.get("email")))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(|s| s.to_ascii_lowercase());
  let display_name = val
    .get("name")
    .or_else(|| profile.and_then(|p| p.get("name")))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string);
  let avatar_url = val
    .get("picture")
    .or_else(|| profile.and_then(|p| p.get("picture")))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| s.starts_with("http://") || s.starts_with("https://") || s.starts_with("data:"))
    .map(ToString::to_string);
  let exp_ms = val.get("exp").and_then(|v| v.as_u64()).map(|s| s.saturating_mul(1000));
  (email, display_name, avatar_url, exp_ms)
}

impl DotOAuthCredentials {
  pub fn to_session_info(&self) -> DotSessionInfo {
    DotSessionInfo {
      access_token: self.access_token.clone(),
      account_id: self.account_id.clone(),
      plan_type: self.plan_type.clone(),
      display_name: self.display_name.clone(),
      email: self.email.clone(),
      avatar_url: self.avatar_url.clone(),
    }
  }
}

pub fn credentials_from_tokens(
  access_token: String,
  refresh_token: Option<String>,
  id_token: Option<String>,
  expires_in_secs: Option<u64>,
) -> DotOAuthCredentials {
  let clean_access = access_token.trim().to_string();
  let (acc_a, plan_a) = parse_jwt_auth_claims(&clean_access);
  let (acc_id, plan_id) = id_token
    .as_deref()
    .map(parse_jwt_auth_claims)
    .unwrap_or((None, None));
  let (email_id, name_id, pic_id, _) = id_token
    .as_deref()
    .map(parse_jwt_profile_claims)
    .unwrap_or((None, None, None, None));
  let (email_a, name_a, pic_a, exp_a) = parse_jwt_profile_claims(&clean_access);
  let expires_at_ms = expires_in_secs
    .map(|secs| now_ms().saturating_add(secs.saturating_mul(1000)))
    .or(exp_a);
  DotOAuthCredentials {
    access_token: clean_access,
    refresh_token: refresh_token
      .map(|s| s.trim().to_string())
      .filter(|s| !s.is_empty()),
    id_token: id_token
      .map(|s| s.trim().to_string())
      .filter(|s| !s.is_empty()),
    account_id: acc_a.or(acc_id),
    plan_type: plan_a.or(plan_id),
    email: email_id.or(email_a),
    display_name: name_id.or(name_a),
    avatar_url: pic_id.or(pic_a),
    expires_at_ms,
  }
}

pub fn oauth_credentials_path(profile_dir: &Path) -> PathBuf {
  profile_dir.join("dot_oauth.json")
}

pub fn has_oauth_credentials(profile_dir: &Path) -> bool {
  load_oauth_credentials(profile_dir).is_some()
}

pub fn load_oauth_credentials(profile_dir: &Path) -> Option<DotOAuthCredentials> {
  let path = oauth_credentials_path(profile_dir);
  let bytes = fs::read(path).ok()?;
  let creds = serde_json::from_slice::<DotOAuthCredentials>(&bytes).ok()?;
  if creds.access_token.trim().is_empty() {
    None
  } else {
    Some(creds)
  }
}

pub fn save_oauth_credentials(
  profile_dir: &Path,
  creds: &DotOAuthCredentials,
) -> Result<(), String> {
  fs::create_dir_all(profile_dir).map_err(|e| format!("创建 Dot 凭据目录失败: {e}"))?;
  let path = oauth_credentials_path(profile_dir);
  let tmp = profile_dir.join(format!("dot_oauth.{}.tmp", Uuid::new_v4().simple()));
  let json = serde_json::to_vec_pretty(creds).map_err(|e| format!("序列化 Dot 凭据失败: {e}"))?;
  fs::write(&tmp, &json).map_err(|e| format!("写入 Dot 凭据失败: {e}"))?;
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
  }
  fs::rename(&tmp, &path).map_err(|e| {
    let _ = fs::remove_file(&tmp);
    format!("保存 Dot 凭据失败: {e}")
  })
}

pub fn clear_oauth_credentials(profile_dir: &Path) {
  let _ = fs::remove_file(oauth_credentials_path(profile_dir));
}

pub fn generate_pkce_pair() -> (String, String) {
  let mut verifier_bytes = [0u8; 32];
  rand::rngs::OsRng.fill_bytes(&mut verifier_bytes);
  let verifier = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(verifier_bytes);
  let digest = Sha256::digest(verifier.as_bytes());
  let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest);
  (verifier, challenge)
}

pub fn generate_oauth_state() -> String {
  let mut state_bytes = [0u8; 24];
  rand::rngs::OsRng.fill_bytes(&mut state_bytes);
  base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(state_bytes)
}

pub fn build_oauth_authorize_url(redirect_uri: &str, code_challenge: &str, state: &str) -> String {
  let mut u = Url::parse(&format!("{DOT_OAUTH_ISSUER}/oauth/authorize"))
    .expect("valid OpenAI OAuth authorize URL");
  u.query_pairs_mut()
    .append_pair("response_type", "code")
    .append_pair("client_id", DOT_OAUTH_CLIENT_ID)
    .append_pair("redirect_uri", redirect_uri)
    .append_pair("scope", DOT_OAUTH_SCOPE)
    .append_pair("code_challenge", code_challenge)
    .append_pair("code_challenge_method", "S256")
    .append_pair("id_token_add_organizations", "true")
    .append_pair("codex_cli_simplified_flow", "true")
    .append_pair("originator", "codex_cli_rs")
    .append_pair("state", state);
  u.to_string()
}

pub fn parse_manual_callback_input(raw: &str) -> Result<DotManualCallbackInput, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Err("请输入回调 URL 或 Access Token".to_string());
  }
  if let Ok(u) = Url::parse(trimmed) {
    if u.scheme() == "http" || u.scheme() == "https" {
      let mut code: Option<String> = None;
      let mut state: Option<String> = None;
      let mut err_desc: Option<String> = None;
      for (k, v) in u.query_pairs() {
        if k == "code" && !v.trim().is_empty() {
          code = Some(v.trim().to_string());
        } else if k == "state" && !v.trim().is_empty() {
          state = Some(v.trim().to_string());
        } else if (k == "error_description" || k == "error") && !v.trim().is_empty() {
          err_desc = Some(v.trim().to_string());
        }
      }
      if let Some(c) = code {
        return Ok(DotManualCallbackInput::AuthCode { code: c, state });
      }
      if let Some(desc) = err_desc {
        return Err(format!("OpenAI 授权返回错误: {desc}"));
      }
    }
  }
  let stripped = trimmed
    .strip_prefix("Bearer ")
    .or_else(|| trimmed.strip_prefix("bearer "))
    .unwrap_or(trimmed)
    .trim();
  let segs: Vec<&str> = stripped.split('.').collect();
  if segs.len() == 3 && !segs.iter().any(|s| s.is_empty()) && decode_jwt_payload(stripped).is_some() {
    return Ok(DotManualCallbackInput::AccessToken(stripped.to_string()));
  }
  Err("未识别到有效的回调 URL（含 ?code=）或 OpenAI Access Token".to_string())
}

fn parse_token_endpoint_response(
  status: reqwest::StatusCode,
  body: &str,
  fallback: Option<&DotOAuthCredentials>,
) -> Result<DotOAuthCredentials, String> {
  let val: Value = serde_json::from_str(body).unwrap_or(Value::Null);
  if !status.is_success() {
    let err_msg = val
      .get("error_description")
      .or_else(|| val.get("error").and_then(|e| e.get("message").or(Some(e))))
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToString::to_string)
      .unwrap_or_else(|| {
        let snip: String = body.trim().chars().take(160).collect();
        if snip.is_empty() {
          format!("OpenAI OAuth Token 接口返回 HTTP {}", status.as_u16())
        } else {
          format!("OpenAI OAuth Token 接口返回 HTTP {}: {snip}", status.as_u16())
        }
      });
    return Err(err_msg);
  }
  let access_token = val
    .get("access_token")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .ok_or_else(|| "OpenAI Token 响应缺少 access_token".to_string())?
    .to_string();
  let refresh_token = val
    .get("refresh_token")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string)
    .or_else(|| fallback.and_then(|c| c.refresh_token.clone()));
  let id_token = val
    .get("id_token")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string)
    .or_else(|| fallback.and_then(|c| c.id_token.clone()));
  let expires_in = val.get("expires_in").and_then(|v| v.as_u64());
  let mut creds = credentials_from_tokens(access_token, refresh_token, id_token, expires_in);
  if let Some(prev) = fallback {
    if creds.account_id.is_none() {
      creds.account_id = prev.account_id.clone();
    }
    if creds.plan_type.is_none() {
      creds.plan_type = prev.plan_type.clone();
    }
    if creds.email.is_none() {
      creds.email = prev.email.clone();
    }
    if creds.display_name.is_none() {
      creds.display_name = prev.display_name.clone();
    }
    if creds.avatar_url.is_none() {
      creds.avatar_url = prev.avatar_url.clone();
    }
  }
  Ok(creds)
}

pub async fn exchange_oauth_code(
  proxy_url: Option<&Url>,
  code: &str,
  code_verifier: &str,
  redirect_uri: &str,
) -> Result<DotOAuthCredentials, String> {
  let client = build_protocol_http_client(proxy_url, 30)?;
  let form_body = url::form_urlencoded::Serializer::new(String::new())
    .extend_pairs([
      ("grant_type", "authorization_code"),
      ("code", code),
      ("redirect_uri", redirect_uri),
      ("client_id", DOT_OAUTH_CLIENT_ID),
      ("code_verifier", code_verifier),
    ])
    .finish();
  let resp = client
    .post(format!("{DOT_OAUTH_ISSUER}/oauth/token"))
    .header(
      reqwest::header::CONTENT_TYPE,
      "application/x-www-form-urlencoded",
    )
    .body(form_body)
    .send()
    .await
    .map_err(|e| format!("换取 OpenAI Token 失败: {e}"))?;
  let status = resp.status();
  let body = resp.text().await.unwrap_or_default();
  parse_token_endpoint_response(status, &body, None)
}

pub async fn refresh_oauth_token(
  proxy_url: Option<&Url>,
  refresh_token: &str,
  existing: Option<&DotOAuthCredentials>,
) -> Result<DotOAuthCredentials, String> {
  let client = build_protocol_http_client(proxy_url, 30)?;
  let form_body = url::form_urlencoded::Serializer::new(String::new())
    .extend_pairs([
      ("grant_type", "refresh_token"),
      ("refresh_token", refresh_token),
      ("client_id", DOT_OAUTH_CLIENT_ID),
    ])
    .finish();
  let resp = client
    .post(format!("{DOT_OAUTH_ISSUER}/oauth/token"))
    .header(
      reqwest::header::CONTENT_TYPE,
      "application/x-www-form-urlencoded",
    )
    .body(form_body)
    .send()
    .await
    .map_err(|e| format!("刷新 OpenAI Token 失败: {e}"))?;
  let status = resp.status();
  let body = resp.text().await.unwrap_or_default();
  parse_token_endpoint_response(status, &body, existing)
}

pub async fn resolve_session_info(
  profile_dir: &Path,
  proxy_url: Option<&Url>,
  cookie_header: &str,
) -> ProtocolOutcome<DotSessionInfo> {
  if let Some(creds) = load_oauth_credentials(profile_dir) {
    let needs_refresh = creds
      .expires_at_ms
      .map(|exp| exp <= now_ms().saturating_add(300_000))
      .unwrap_or(false);
    if needs_refresh {
      if let Some(ref rt) = creds.refresh_token {
        match refresh_oauth_token(proxy_url, rt, Some(&creds)).await {
          Ok(refreshed) => {
            let _ = save_oauth_credentials(profile_dir, &refreshed);
            return ProtocolOutcome::Ok(refreshed.to_session_info());
          }
          Err(err) => {
            if creds.expires_at_ms.map(|exp| exp <= now_ms()).unwrap_or(true) {
              return ProtocolOutcome::NeedsAuth(format!("OpenAI 登录态已过期: {err}"));
            }
          }
        }
      }
    }
    return ProtocolOutcome::Ok(creds.to_session_info());
  }
  if has_dot_auth_cookie(cookie_header) {
    return fetch_session_info(proxy_url, cookie_header).await;
  }
  ProtocolOutcome::NeedsAuth("请点击「打开系统浏览器登录」完成 OpenAI 授权".to_string())
}

pub fn extract_thread_id_from_url(raw_url: &str) -> Option<String> {
  let trimmed = raw_url.trim();
  if trimmed.is_empty() {
    return None;
  }
  if let Some(id) = trimmed.strip_prefix("dot://") {
    let clean = id.split(['?', '#']).next().unwrap_or("").trim();
    if !clean.is_empty() {
      return Some(clean.to_string());
    }
    return None;
  }
  let Ok(u) = Url::parse(trimmed) else {
    return None;
  };
  let segs: Vec<&str> = u.path().split('/').filter(|s| !s.is_empty()).collect();
  if segs.len() >= 2 && (segs[0] == "dots" || segs[0] == "c") {
    let candidate = segs[1].trim();
    if !candidate.is_empty() {
      return Some(candidate.to_string());
    }
  }
  None
}

pub fn format_dot_quota(plan_type: Option<&str>) -> (Option<String>, Option<QuotaDetail>) {
  let clean = plan_type
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(|s| s.to_ascii_lowercase());
  let label = match clean.as_deref() {
    Some("plus") => "Plus",
    Some("pro") => "Pro",
    Some("team") => "Team",
    Some("enterprise") => "Enterprise",
    Some("edu") => "Edu",
    Some("free") => "Free",
    Some(other) => other,
    None => return (Some("Dot 已连接".to_string()), None),
  };
  let pretty = if label == label.to_ascii_lowercase() {
    let mut chars = label.chars();
    match chars.next() {
      Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
      None => "Dot".to_string(),
    }
  } else {
    label.to_string()
  };
  let summary = format!("{pretty} · Dot");
  let detail = QuotaDetail {
    plan_label: "ChatGPT 订阅".to_string(),
    plan_value: summary.clone(),
    plan_subtext: Some("ChatGPT Dot 原生通道".to_string()),
    plan_used_percent: None,
    extra_label: None,
    extra_value: None,
    extra_subtext: None,
    extra_used_percent: None,
  };
  (Some(summary), Some(detail))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DotQuotaSnapshot {
  pub summary: Option<String>,
  pub remaining_percent: Option<u8>,
  pub detail: Option<QuotaDetail>,
}

fn format_dot_plan_pretty(plan_type: Option<&str>) -> Option<String> {
  let clean = plan_type
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(|s| s.to_ascii_lowercase());
  let label = match clean.as_deref()? {
    "plus" => "Plus".to_string(),
    "pro" => "Pro".to_string(),
    "prolite" => "Pro Lite".to_string(),
    "team" | "self_serve_business_prolite" | "self_serve_business_usage_based" => "Team".to_string(),
    "business" | "ent26" => "Business".to_string(),
    "enterprise" | "hc" | "hc_consumption" => "Enterprise".to_string(),
    "edu" | "education" | "edu_plus" | "edu_pro" => "Edu".to_string(),
    "free" => "Free".to_string(),
    other => {
      let mut chars = other.chars();
      match chars.next() {
        Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
        None => return None,
      }
    }
  };
  Some(label)
}

fn parse_u8_percent(v: Option<&Value>) -> Option<u8> {
  let num = v.and_then(|x| x.as_f64().or_else(|| x.as_u64().map(|u| u as f64)))?;
  if !num.is_finite() {
    return None;
  }
  Some(num.clamp(0.0, 100.0).round() as u8)
}

fn parse_i64_field(v: Option<&Value>) -> Option<i64> {
  v.and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f.round() as i64)))
}

fn format_dot_window_labels(window_seconds: Option<u64>, is_secondary: bool) -> (&'static str, &'static str) {
  match window_seconds {
    Some(s) if s <= 21_600 => ("5小时", "5h"),
    Some(s) if s <= 90_000 => ("今日", "日"),
    Some(s) if s <= 691_200 => ("周限额", "周"),
    Some(_) => ("月限额", "月"),
    None if is_secondary => ("周限额", "周"),
    None => ("5小时", "5h"),
  }
}

fn format_dot_reset_text(reset_after_seconds: Option<i64>, reset_at: Option<i64>) -> Option<String> {
  let remaining_secs = match reset_after_seconds {
    Some(secs) if secs > 0 => secs,
    _ => {
      let at = reset_at?;
      let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
      let diff = at - now_secs;
      if diff <= 0 {
        return Some("即将重置".to_string());
      }
      diff
    }
  };
  let total_mins = (remaining_secs + 59) / 60;
  let days = total_mins / (60 * 24);
  let hours = (total_mins % (60 * 24)) / 60;
  let mins = total_mins % 60;
  if days > 0 {
    if hours > 0 {
      Some(format!("约 {days}天{hours}小时后重置"))
    } else {
      Some(format!("约 {days}天后重置"))
    }
  } else if hours > 0 {
    if mins > 0 {
      Some(format!("约 {hours}小时{mins}分后重置"))
    } else {
      Some(format!("约 {hours}小时后重置"))
    }
  } else {
    Some(format!("约 {}分钟后重置", total_mins.max(1)))
  }
}

pub fn parse_dot_wham_usage(val: &Value, fallback_plan_type: Option<&str>) -> Option<DotQuotaSnapshot> {
  let plan_raw = non_empty_str(val.get("plan_type")).or_else(|| {
    fallback_plan_type
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToString::to_string)
  });
  let plan_pretty = format_dot_plan_pretty(plan_raw.as_deref());

  let extra_dot_bucket = val
    .get("additional_rate_limits")
    .and_then(|v| v.as_array())
    .and_then(|arr| {
      arr.iter().find(|entry| {
        let matches = |key: &str| {
          non_empty_str(entry.get(key))
            .map(|s| s.to_ascii_lowercase())
            .is_some_and(|s| s.contains("aeon") || s.contains("dot") || s.contains("orbit"))
        };
        matches("limit_name") || matches("metered_feature")
      })
    });

  let rate_limit = extra_dot_bucket
    .and_then(|b| b.get("rate_limit"))
    .filter(|v| v.is_object())
    .or_else(|| val.get("rate_limit").filter(|v| v.is_object()));

  let bucket_blocked = rate_limit
    .map(|rl| {
      rl.get("limit_reached").and_then(|v| v.as_bool()) == Some(true)
        || rl.get("allowed").and_then(|v| v.as_bool()) == Some(false)
    })
    .unwrap_or(false)
    || val
      .get("spend_control")
      .and_then(|sc| sc.get("reached"))
      .and_then(|v| v.as_bool())
      == Some(true);

  let parse_win = |win: &Value| {
    let used = parse_u8_percent(win.get("used_percent"))?;
    let window_secs = win.get("limit_window_seconds").and_then(|v| v.as_u64());
    let reset_after = parse_i64_field(win.get("reset_after_seconds"));
    let reset_at = parse_i64_field(win.get("reset_at"));
    Some((
      used,
      window_secs,
      format_dot_reset_text(reset_after, reset_at),
    ))
  };

  let mut primary = rate_limit
    .and_then(|rl| rl.get("primary_window"))
    .and_then(parse_win);
  let mut secondary = rate_limit
    .and_then(|rl| rl.get("secondary_window"))
    .and_then(parse_win);

  if bucket_blocked
    && primary.as_ref().is_none_or(|p| p.0 < 100)
    && secondary.as_ref().is_none_or(|s| s.0 < 100)
  {
    if let Some(ref mut p) = primary {
      p.0 = 100;
    } else if let Some(ref mut s) = secondary {
      s.0 = 100;
    }
  }

  let credits_obj = val.get("credits").filter(|v| v.is_object());
  let unlimited = credits_obj
    .and_then(|c| c.get("unlimited"))
    .and_then(|v| v.as_bool())
    == Some(true);
  let has_credits = credits_obj
    .and_then(|c| c.get("has_credits"))
    .and_then(|v| v.as_bool())
    == Some(true);
  let credits_balance = credits_obj.and_then(|c| c.get("balance")).and_then(|b| {
    b.as_str()
      .map(|s| s.trim().to_string())
      .filter(|s| !s.is_empty())
      .or_else(|| b.as_f64().map(|f| format!("{f:.2}")))
  });
  let credits_note = if unlimited {
    Some("Credits 无限".to_string())
  } else if let Some(ref bal) = credits_balance {
    if has_credits || bal != "0" && bal != "0.00" {
      Some(format!("Credits 余额 {bal}"))
    } else {
      None
    }
  } else if has_credits {
    Some("Credits 可用".to_string())
  } else {
    None
  };

  if let Some((p_used, p_secs, p_reset)) = primary {
    let (p_label_base, p_short) = format_dot_window_labels(p_secs, false);
    let plan_label = match plan_pretty.as_deref() {
      Some(p) => format!("{p} · {p_label_base}"),
      None => p_label_base.to_string(),
    };
    let plan_value = if p_used >= 100 {
      "已限额 (100%)".to_string()
    } else {
      format!("已使用 {p_used}%")
    };

    let (extra_label, extra_value, extra_subtext, extra_used_percent, s_summary_part, max_used) =
      if let Some((s_used, s_secs, s_reset)) = secondary {
        let (s_label_base, s_short) = format_dot_window_labels(s_secs, true);
        let e_val = if s_used >= 100 {
          "已限额 (100%)".to_string()
        } else {
          format!("已使用 {s_used}%")
        };
        let mut sub_parts = Vec::new();
        if let Some(sr) = s_reset {
          sub_parts.push(sr);
        }
        if let Some(ref cn) = credits_note {
          sub_parts.push(cn.clone());
        }
        let e_sub = if sub_parts.is_empty() {
          None
        } else {
          Some(sub_parts.join(" · "))
        };
        (
          Some(s_label_base.to_string()),
          Some(e_val),
          e_sub,
          Some(s_used),
          Some(format!("{s_short} {s_used}%")),
          p_used.max(s_used),
        )
      } else if let Some(ref cn) = credits_note {
        let e_val = if unlimited {
          "无限".to_string()
        } else {
          credits_balance
            .clone()
            .unwrap_or_else(|| "可用".to_string())
        };
        (
          Some("Credits".to_string()),
          Some(e_val),
          Some(cn.clone()),
          Some(0),
          None,
          p_used,
        )
      } else {
        (None, None, None, None, None, p_used)
      };

    let mut summary_parts = Vec::new();
    if let Some(ref p) = plan_pretty {
      summary_parts.push(p.clone());
    }
    if max_used >= 100 {
      summary_parts.push("已限额".to_string());
    } else {
      summary_parts.push(format!("{p_short} {p_used}%"));
      if let Some(sp) = s_summary_part {
        summary_parts.push(sp);
      }
    }
    let summary = Some(summary_parts.join(" · "));
    let remaining_percent = if (max_used >= 100 || bucket_blocked) && !unlimited && !has_credits {
      Some(0)
    } else {
      Some(100u8.saturating_sub(max_used))
    };

    return Some(DotQuotaSnapshot {
      summary,
      remaining_percent,
      detail: Some(QuotaDetail {
        plan_label,
        plan_value,
        plan_subtext: p_reset,
        plan_used_percent: Some(p_used),
        extra_label,
        extra_value,
        extra_subtext,
        extra_used_percent,
      }),
    });
  }

  if let Some((s_used, s_secs, s_reset)) = secondary {
    let (s_label_base, s_short) = format_dot_window_labels(s_secs, true);
    let plan_label = match plan_pretty.as_deref() {
      Some(p) => format!("{p} · {s_label_base}"),
      None => s_label_base.to_string(),
    };
    let plan_value = if s_used >= 100 {
      "已限额 (100%)".to_string()
    } else {
      format!("已使用 {s_used}%")
    };
    let mut parts = Vec::new();
    if let Some(ref p) = plan_pretty {
      parts.push(p.clone());
    }
    parts.push(if s_used >= 100 {
      "已限额".to_string()
    } else {
      format!("{s_short} {s_used}%")
    });
    return Some(DotQuotaSnapshot {
      summary: Some(parts.join(" · ")),
      remaining_percent: Some(100u8.saturating_sub(s_used)),
      detail: Some(QuotaDetail {
        plan_label,
        plan_value,
        plan_subtext: s_reset,
        plan_used_percent: Some(s_used),
        extra_label: credits_note.as_ref().map(|_| "Credits".to_string()),
        extra_value: credits_note.clone(),
        extra_subtext: None,
        extra_used_percent: credits_note.as_ref().map(|_| 0),
      }),
    });
  }

  if let Some(cn) = credits_note {
    let summary = match plan_pretty.as_deref() {
      Some(p) => format!("{p} · {cn}"),
      None => cn.clone(),
    };
    return Some(DotQuotaSnapshot {
      summary: Some(summary.clone()),
      remaining_percent: None,
      detail: Some(QuotaDetail {
        plan_label: plan_pretty.unwrap_or_else(|| "ChatGPT 订阅".to_string()),
        plan_value: cn,
        plan_subtext: Some("ChatGPT Dot 原生通道".to_string()),
        plan_used_percent: None,
        extra_label: None,
        extra_value: None,
        extra_subtext: None,
        extra_used_percent: None,
      }),
    });
  }

  None
}

pub async fn fetch_dot_quota(proxy_url: Option<&Url>, session: &DotSessionInfo) -> DotQuotaSnapshot {
  let fallback = || {
    let (summary, detail) = format_dot_quota(session.plan_type.as_deref());
    DotQuotaSnapshot {
      summary,
      remaining_percent: None,
      detail,
    }
  };
  let Ok(client) = build_protocol_http_client(proxy_url, 20) else {
    return fallback();
  };
  let build_headers = || {
    let mut headers = build_backend_api_headers(session);
    headers.insert(
      reqwest::header::HeaderName::from_static("oai-app-brand"),
      reqwest::header::HeaderValue::from_static("codex"),
    );
    headers.insert(
      reqwest::header::HeaderName::from_static("x-openai-codex-pricing-chooser"),
      reqwest::header::HeaderValue::from_static("1"),
    );
    headers
  };
  let resp = match client
    .get(DOT_WHAM_USAGE_URL)
    .headers(build_headers())
    .send()
    .await
  {
    Ok(r) => r,
    Err(err) if err.is_connect() || err.is_request() || err.is_timeout() || err.is_body() => {
      crate::protocol_client::evict_protocol_http_client(proxy_url);
      let Ok(fresh_cli) = crate::protocol_client::build_fresh_protocol_http_client(proxy_url, 20)
      else {
        return fallback();
      };
      match fresh_cli
        .get(DOT_WHAM_USAGE_URL)
        .headers(build_headers())
        .send()
        .await
      {
        Ok(r) => r,
        Err(_) => return fallback(),
      }
    }
    Err(_) => return fallback(),
  };
  if !resp.status().is_success() {
    return fallback();
  }
  let val: Value = match resp.json().await {
    Ok(v) => v,
    Err(_) => return fallback(),
  };
  parse_dot_wham_usage(&val, session.plan_type.as_deref()).unwrap_or_else(fallback)
}

fn is_cloudflare_html(status: reqwest::StatusCode, content_type: &str, body: &str) -> bool {
  if status.as_u16() == 403 && content_type.to_ascii_lowercase().contains("text/html") {
    return true;
  }
  let lower = body.to_ascii_lowercase();
  lower.contains("just a moment")
    || lower.contains("cf-browser-verification")
    || lower.contains("challenge-platform")
}

pub async fn fetch_session_info(
  proxy_url: Option<&Url>,
  cookie_header: &str,
) -> ProtocolOutcome<DotSessionInfo> {
  if cookie_header.trim().is_empty() {
    return ProtocolOutcome::NeedsAuth("未读取到 ChatGPT 登录 Cookie，请先完成登录".to_string());
  }
  let client = match build_protocol_http_client(proxy_url, 20) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };
  let resp = match client
    .get(DOT_SESSION_URL)
    .header(reqwest::header::COOKIE, cookie_header)
    .header(reqwest::header::ACCEPT, "application/json")
    .header(reqwest::header::REFERER, "https://chatgpt.com/dots")
    .header(reqwest::header::ORIGIN, DOT_WEB_ORIGIN)
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("请求 ChatGPT 会话失败: {e}")),
  };

  let status = resp.status();
  let ctype = resp
    .headers()
    .get(reqwest::header::CONTENT_TYPE)
    .and_then(|v| v.to_str().ok())
    .unwrap_or("")
    .to_string();
  let body = resp.text().await.unwrap_or_default();

  if is_cloudflare_html(status, &ctype, &body) {
    return ProtocolOutcome::FallbackWebView(
      "ChatGPT 触发风控验证，请切回网页端窗口手动完成验证".to_string(),
    );
  }
  if status.as_u16() == 401 || status.as_u16() == 403 {
    return ProtocolOutcome::NeedsAuth(format!("ChatGPT 登录已失效 (HTTP {})", status.as_u16()));
  }
  if !status.is_success() {
    return ProtocolOutcome::FallbackWebView(format!(
      "获取 ChatGPT 会话失败 (HTTP {})",
      status.as_u16()
    ));
  }

  let val: Value = match serde_json::from_str(&body) {
    Ok(v) => v,
    Err(_) => {
      return ProtocolOutcome::FallbackWebView("ChatGPT 会话响应格式异常".to_string());
    }
  };
  let access_token = val
    .get("accessToken")
    .or_else(|| val.get("access_token"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string);
  let Some(access_token) = access_token else {
    return ProtocolOutcome::NeedsAuth("ChatGPT 当前未登录，请重新授权登录".to_string());
  };

  let (jwt_acc, jwt_plan) = parse_jwt_auth_claims(&access_token);
  let account_id = val
    .get("account")
    .and_then(|a| a.get("id"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string)
    .or(jwt_acc);
  let plan_type = val
    .get("account")
    .and_then(|a| a.get("planType").or_else(|| a.get("plan_type")))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string)
    .or(jwt_plan);

  let user_obj = val.get("user");
  let display_name = user_obj
    .and_then(|u| u.get("name"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string);
  let email = user_obj
    .and_then(|u| u.get("email"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(|s| s.to_ascii_lowercase());
  let avatar_url = user_obj
    .and_then(|u| u.get("image").or_else(|| u.get("picture")))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| s.starts_with("http://") || s.starts_with("https://") || s.starts_with("data:"))
    .map(ToString::to_string);

  ProtocolOutcome::Ok(DotSessionInfo {
    access_token,
    account_id,
    plan_type,
    display_name,
    email,
    avatar_url,
  })
}

fn build_asb_headers(session: &DotSessionInfo, accept: &str) -> reqwest::header::HeaderMap {
  let mut h = reqwest::header::HeaderMap::new();
  h.insert(
    reqwest::header::USER_AGENT,
    reqwest::header::HeaderValue::from_static(DOT_DESKTOP_USER_AGENT),
  );
  h.insert(
    reqwest::header::HeaderName::from_static("originator"),
    reqwest::header::HeaderValue::from_static(DOT_DESKTOP_ORIGINATOR),
  );
  h.insert(
    reqwest::header::CONTENT_TYPE,
    reqwest::header::HeaderValue::from_static("application/json"),
  );
  if let Ok(av) = reqwest::header::HeaderValue::from_str(accept) {
    h.insert(reqwest::header::ACCEPT, av);
  }
  if let Ok(auth) = reqwest::header::HeaderValue::from_str(&format!("Bearer {}", session.access_token)) {
    h.insert(reqwest::header::AUTHORIZATION, auth);
  }
  if let Some(ref aid) = session.account_id {
    if let Ok(v) = reqwest::header::HeaderValue::from_str(aid) {
      h.insert(reqwest::header::HeaderName::from_static("chatgpt-account-id"), v);
    }
  }
  h.insert(
    reqwest::header::HeaderName::from_static("x-openai-product-sku"),
    reqwest::header::HeaderValue::from_static(DOT_PRODUCT_SKU),
  );
  h
}

fn map_asb_error<T>(status_code: u16, body: &Value, raw_text: &str) -> ProtocolOutcome<T> {
  let code = body.get("code").and_then(|v| v.as_u64());
  let msg = body
    .get("message")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string);
  if status_code == 401 || code == Some(16) {
    return ProtocolOutcome::NeedsAuth(
      msg.unwrap_or_else(|| "ChatGPT Dot 鉴权已过期，请重新登录".to_string()),
    );
  }
  if status_code == 403 || code == Some(7) {
    return ProtocolOutcome::FallbackWebView(
      msg.unwrap_or_else(|| "当前账号暂无 Dot 权限或需要 Plus / Pro 订阅".to_string()),
    );
  }
  let detail = msg.unwrap_or_else(|| {
    let snip: String = raw_text.trim().chars().take(180).collect();
    if snip.is_empty() {
      format!("Dot RPC 返回 HTTP {status_code}")
    } else {
      format!("Dot RPC 返回 HTTP {status_code}: {snip}")
    }
  });
  ProtocolOutcome::FallbackWebView(detail)
}

async fn asb_unary_rpc(
  client: &reqwest::Client,
  session: &DotSessionInfo,
  method: &str,
  request: Value,
) -> ProtocolOutcome<Value> {
  let payload = serde_json::json!({
    "method": format!("{DOT_THREAD_SERVICE}/{method}"),
    "request": request,
  });
  let resp = match client
    .post(DOT_ASB_GRPC_URL)
    .headers(build_asb_headers(session, "application/json"))
    .json(&payload)
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("Dot {method} 请求失败: {e}")),
  };
  let status = resp.status();
  let ctype = resp
    .headers()
    .get(reqwest::header::CONTENT_TYPE)
    .and_then(|v| v.to_str().ok())
    .unwrap_or("")
    .to_string();
  let raw = resp.text().await.unwrap_or_default();
  if is_cloudflare_html(status, &ctype, &raw) {
    return ProtocolOutcome::FallbackWebView("Dot 接口返回验证页，请切回网页端处理".to_string());
  }
  let parsed: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
  if !status.is_success() {
    return map_asb_error(status.as_u16(), &parsed, &raw);
  }
  ProtocolOutcome::Ok(parsed)
}

pub fn pick_aeon_thread_from_list(val: &Value) -> Option<String> {
  let items = val
    .get("data")
    .and_then(|d| d.get("values").or_else(|| d.as_array().map(|_| d)))
    .and_then(|v| v.as_array())?;
  for item in items {
    let source = item
      .get("threadSource")
      .or_else(|| item.get("thread_source"))
      .and_then(|v| v.as_str())
      .map(str::trim);
    let product = item
      .get("product")
      .and_then(|v| v.as_str())
      .map(str::trim);
    let is_aeon = source == Some("aeon") || product == Some("PRODUCT_DOT");
    if is_aeon {
      if let Some(tid) = non_empty_str(item.get("id")) {
        return Some(tid);
      }
    }
  }
  None
}

async fn resolve_aeon_thread_via_asb(
  client: &reqwest::Client,
  session: &DotSessionInfo,
) -> ProtocolOutcome<(String, String)> {
  let list_res = asb_unary_rpc(
    client,
    session,
    "ListThreads",
    serde_json::json!({ "limit": 20, "archived": false }),
  )
  .await;
  match list_res {
    ProtocolOutcome::Ok(lval) => {
      if let Some(tid) = pick_aeon_thread_from_list(&lval) {
        return ProtocolOutcome::Ok((tid.clone(), format!("https://chatgpt.com/dots/{tid}")));
      }
    }
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
    ProtocolOutcome::FallbackWebView(_) => {}
  }

  let start_res = asb_unary_rpc(
    client,
    session,
    "StartCanonicalAeonThread",
    serde_json::json!({ "threadSource": "aeon" }),
  )
  .await;
  match start_res {
    ProtocolOutcome::Ok(val) => {
      if let Some(tid) = non_empty_str(val.get("thread").and_then(|t| t.get("id"))) {
        return ProtocolOutcome::Ok((tid.clone(), format!("https://chatgpt.com/dots/{tid}")));
      }
    }
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
    ProtocolOutcome::FallbackWebView(err) => return ProtocolOutcome::FallbackWebView(err),
  }

  ProtocolOutcome::FallbackWebView("未能创建或定位 ChatGPT Dot 会话线程".to_string())
}

fn extract_user_input_text(content_val: &Value) -> String {
  let values = content_val
    .get("values")
    .and_then(|v| v.as_array())
    .or_else(|| content_val.as_array());
  let Some(arr) = values else {
    return String::new();
  };
  let mut parts = Vec::new();
  for item in arr {
    if let Some(t) = item
      .get("text")
      .and_then(|tv| tv.get("text").or(Some(tv)))
      .and_then(|v| v.as_str())
    {
      let clean = t.trim();
      if !clean.is_empty() {
        parts.push(clean);
      }
    }
  }
  parts.join("\n")
}

pub fn parse_read_thread_messages(val: &Value) -> Vec<DotRemoteMessage> {
  let mut out = Vec::new();
  let thread = val.get("thread").unwrap_or(val);
  let turns_arr = thread
    .get("turns")
    .and_then(|t| t.get("values").and_then(|v| v.as_array()).or_else(|| t.as_array()))
    .cloned()
    .unwrap_or_default();

  for (t_idx, turn) in turns_arr.iter().enumerate() {
    let base_ts = turn
      .get("startedAt")
      .or_else(|| turn.get("started_at"))
      .and_then(|v| v.as_u64())
      .map(|s| if s < 10_000_000_000 { s * 1000 } else { s })
      .unwrap_or_else(|| now_ms().saturating_add(t_idx as u64 * 10));
    let items_arr = turn
      .get("items")
      .and_then(|it| it.get("values").and_then(|v| v.as_array()).or_else(|| it.as_array()))
      .cloned()
      .unwrap_or_default();
    for (i_idx, item) in items_arr.iter().enumerate() {
      if let Some(um) = item.get("userMessage").or_else(|| item.get("user_message")) {
        let text = um
          .get("content")
          .map(extract_user_input_text)
          .unwrap_or_default();
        if !text.trim().is_empty() {
          let id = um
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("dot-u-{t_idx}-{i_idx}"));
          out.push(DotRemoteMessage {
            id,
            role: "user".to_string(),
            content: text,
            created_at_ms: base_ts.saturating_add(i_idx as u64),
          });
        }
      } else if let Some(am) = item.get("agentMessage").or_else(|| item.get("agent_message")) {
        let text = am
          .get("text")
          .and_then(|v| v.as_str())
          .map(str::trim)
          .unwrap_or("")
          .to_string();
        if !text.is_empty() {
          let id = am
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("dot-a-{t_idx}-{i_idx}"));
          out.push(DotRemoteMessage {
            id,
            role: "assistant".to_string(),
            content: text,
            created_at_ms: base_ts.saturating_add(i_idx as u64),
          });
        }
      }
    }
  }
  out
}

#[derive(Debug, PartialEq, Eq)]
pub enum DotAttachEvent {
  Delta { turn_id: Option<String>, delta: String },
  ItemText { turn_id: Option<String>, text: String },
  TurnCompleted { turn_id: Option<String>, error: Option<String> },
  Error(String),
  AuthError(String),
}

pub fn parse_attach_ndjson_line(line: &str) -> Option<DotAttachEvent> {
  let trimmed = line.trim();
  if trimmed.is_empty() {
    return None;
  }
  let val: Value = serde_json::from_str(trimmed).ok()?;
  if let Some(err) = val.get("error") {
    let code = err.get("code").and_then(|v| v.as_u64());
    let msg = err
      .get("message")
      .and_then(|v| v.as_str())
      .unwrap_or("Dot 流式连接出错")
      .to_string();
    if code == Some(16) {
      return Some(DotAttachEvent::AuthError(msg));
    }
    return Some(DotAttachEvent::Error(msg));
  }
  let notif = val.get("result")?.get("notification")?;

  if let Some(wrapper) = notif
    .get("itemAgentMessageDelta")
    .or_else(|| notif.get("item_agent_message_delta"))
  {
    let params = wrapper.get("params").unwrap_or(wrapper);
    let delta = params
      .get("delta")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .to_string();
    if !delta.is_empty() {
      let turn_id = params
        .get("turnId")
        .or_else(|| params.get("turn_id"))
        .and_then(|v| v.as_str())
        .map(ToString::to_string);
      return Some(DotAttachEvent::Delta { turn_id, delta });
    }
  }

  if let Some(wrapper) = notif
    .get("itemCompleted")
    .or_else(|| notif.get("item_completed"))
  {
    let params = wrapper.get("params").unwrap_or(wrapper);
    let item = params.get("item").unwrap_or(params);
    if let Some(am) = item.get("agentMessage").or_else(|| item.get("agent_message")) {
      let text = am
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
      if !text.is_empty() {
        let turn_id = params
          .get("turnId")
          .or_else(|| params.get("turn_id"))
          .and_then(|v| v.as_str())
          .map(ToString::to_string);
        return Some(DotAttachEvent::ItemText { turn_id, text });
      }
    }
  }

  if let Some(wrapper) = notif
    .get("turnCompleted")
    .or_else(|| notif.get("turn_completed"))
  {
    let params = wrapper.get("params").unwrap_or(wrapper);
    let turn = params.get("turn").unwrap_or(params);
    let turn_id = turn
      .get("id")
      .and_then(|v| v.as_str())
      .map(ToString::to_string);
    let error = turn
      .get("error")
      .and_then(|e| e.get("message").or(Some(e)))
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToString::to_string);
    return Some(DotAttachEvent::TurnCompleted { turn_id, error });
  }

  if let Some(wrapper) = notif.get("error") {
    let params = wrapper.get("params").unwrap_or(wrapper);
    let will_retry = params
      .get("willRetry")
      .or_else(|| params.get("will_retry"))
      .and_then(|v| v.as_bool())
      .unwrap_or(false);
    if !will_retry {
      let msg = params
        .get("error")
        .and_then(|e| e.get("message").or(Some(e)))
        .and_then(|v| v.as_str())
        .unwrap_or("Dot 生成失败")
        .to_string();
      return Some(DotAttachEvent::Error(msg));
    }
  }

  None
}

#[allow(dead_code)]
pub async fn fetch_thread_messages(
  proxy_url: Option<&Url>,
  cookie_header: &str,
  bound_thread_url: Option<&str>,
) -> ProtocolOutcome<(String, Vec<DotRemoteMessage>)> {
  let session = match fetch_session_info(proxy_url, cookie_header).await {
    ProtocolOutcome::Ok(s) => s,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };
  let Some(tid) = bound_thread_url.and_then(extract_thread_id_from_url) else {
    return ProtocolOutcome::Ok((String::new(), Vec::new()));
  };
  let client = match build_protocol_http_client(proxy_url, 25) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };
  let resp = match asb_unary_rpc(
    &client,
    &session,
    "ReadThread",
    serde_json::json!({ "threadId": tid, "includeTurns": true }),
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };
  let thread_url = format!("https://chatgpt.com/dots/{tid}");
  ProtocolOutcome::Ok((thread_url, parse_read_thread_messages(&resp)))
}

pub fn assemble_asb_turn_text(completed: &[String], current_delta: &str) -> String {
  let mut parts: Vec<String> = Vec::with_capacity(completed.len() + 1);
  for item in completed {
    let clean = item.trim();
    if !clean.is_empty() {
      parts.push(clean.to_string());
    }
  }
  let delta_trim = current_delta.trim();
  if !delta_trim.is_empty() && parts.last().map(String::as_str) != Some(delta_trim) {
    parts.push(delta_trim.to_string());
  }
  parts.join("\n\n")
}

async fn send_and_stream_via_asb(
  client: &reqwest::Client,
  session: &DotSessionInfo,
  thread_id: &str,
  canonical_url: &str,
  prompt: &str,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
  group_checkpoint: Option<SubmissionCheckpoint<'_, Option<DotFollowupMeta>>>,
) -> ProtocolOutcome<DotSendResult> {
  let attach_payload = serde_json::json!({
    "method": format!("{DOT_THREAD_SERVICE}/Attach"),
    "request": { "threadId": thread_id },
  });
  let mut attach_resp = match client
    .post(DOT_ASB_GRPC_URL)
    .headers(build_asb_headers(session, "application/x-ndjson"))
    .json(&attach_payload)
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("建立 Dot 流式订阅失败: {e}")),
  };
  if !attach_resp.status().is_success() {
    let st = attach_resp.status().as_u16();
    let raw = attach_resp.text().await.unwrap_or_default();
    let val: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    return map_asb_error(st, &val, &raw);
  }

  if let Some(checkpoint) = group_checkpoint {
    if let Err(error) = checkpoint(None).await {
      return ProtocolOutcome::FallbackWebView(error);
    }
  }
  let add_res = asb_unary_rpc(
    client,
    session,
    "AddUserMessage",
    serde_json::json!({
      "threadId": thread_id,
      "clientUserMessageId": Uuid::new_v4().to_string(),
      "input": {
        "values": [
          {
            "text": { "text": prompt }
          }
        ]
      }
    }),
  )
  .await;

  let target_turn_id = match add_res {
    ProtocolOutcome::Ok(val) => val
      .get("turn")
      .and_then(|t| t.get("id"))
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToString::to_string),
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };
  if group_checkpoint.is_some() && target_turn_id.is_none() {
    return ProtocolOutcome::FallbackWebView("未能确认 Dot 原请求的会话轮次".to_string());
  }

  let mut buf = String::new();
  let mut completed_items: Vec<String> = Vec::new();
  let mut current_delta = String::new();
  let started = Instant::now();
  let total_limit = Duration::from_secs(240);
  let idle_limit = Duration::from_secs(90);

  let ok_result = |text: String, complete| DotSendResult {
    reply: ProtocolReply {
      media: extract_markdown_media(&text),
      text,
      thread_url: Some(canonical_url.to_string()),
    },
    followup_meta: None,
    complete,
  };
  let belongs_to_turn = |turn_id: Option<&str>| {
    turn_id == target_turn_id.as_deref()
      || (group_checkpoint.is_none() && (target_turn_id.is_none() || turn_id.is_none()))
  };

  loop {
    let elapsed = started.elapsed();
    if elapsed >= total_limit {
      break;
    }
    let wait_dur = idle_limit.min(total_limit - elapsed);
    let next_chunk = match tokio::time::timeout(wait_dur, attach_resp.chunk()).await {
      Ok(Ok(item)) => item,
      _ => break,
    };
    let Some(bytes) = next_chunk else {
      break;
    };
    buf.push_str(&String::from_utf8_lossy(&bytes));
    while let Some(nl) = buf.find('\n') {
      let line = buf[..nl].to_string();
      buf.drain(..=nl);
      if let Some(evt) = parse_attach_ndjson_line(&line) {
        match evt {
          DotAttachEvent::Delta { turn_id, delta } => {
            if belongs_to_turn(turn_id.as_deref()) {
              current_delta.push_str(&delta);
              let joined = assemble_asb_turn_text(&completed_items, &current_delta);
              if !joined.is_empty() {
                if let Some(ref tx) = progress_tx {
                  let _ = tx.send(joined);
                }
              }
            }
          }
          DotAttachEvent::ItemText { turn_id, text } => {
            if belongs_to_turn(turn_id.as_deref()) {
              let clean = text.trim();
              if !clean.is_empty() {
                if completed_items.last().map(|s| s.trim()) != Some(clean) {
                  completed_items.push(clean.to_string());
                }
                current_delta.clear();
                let joined = assemble_asb_turn_text(&completed_items, &current_delta);
                if let Some(ref tx) = progress_tx {
                  let _ = tx.send(joined);
                }
              }
            }
          }
          DotAttachEvent::TurnCompleted { turn_id, error } => {
            if belongs_to_turn(turn_id.as_deref()) {
              let joined = assemble_asb_turn_text(&completed_items, &current_delta);
              if let Some(err_msg) = error {
                if group_checkpoint.is_some() || joined.trim().is_empty() {
                  return ProtocolOutcome::FallbackWebView(err_msg);
                }
              }
              return ProtocolOutcome::Ok(ok_result(joined, true));
            }
          }
          DotAttachEvent::AuthError(m) if group_checkpoint.is_some() => {
            return ProtocolOutcome::FallbackWebView(m);
          }
          DotAttachEvent::AuthError(m) => return ProtocolOutcome::NeedsAuth(m),
          DotAttachEvent::Error(m) => {
            let joined = assemble_asb_turn_text(&completed_items, &current_delta);
            if joined.trim().is_empty() {
              return ProtocolOutcome::FallbackWebView(m);
            }
            return ProtocolOutcome::Ok(ok_result(joined, false));
          }
        }
      }
    }
  }

  let mut accumulated = assemble_asb_turn_text(&completed_items, &current_delta);
  if accumulated.trim().is_empty() && group_checkpoint.is_none() {
    if let ProtocolOutcome::Ok(read_val) = asb_unary_rpc(
      &client,
      session,
      "ReadThread",
      serde_json::json!({ "threadId": thread_id, "includeTurns": true }),
    )
    .await
    {
      let msgs = parse_read_thread_messages(&read_val);
      let after_last_user_start = msgs
        .iter()
        .rposition(|m| m.role == "user")
        .map(|pos| pos + 1)
        .unwrap_or(0);
      let asst_parts: Vec<String> = msgs[after_last_user_start..]
        .iter()
        .filter(|m| m.role == "assistant" && !m.content.trim().is_empty())
        .map(|m| m.content.trim().to_string())
        .collect();
      if !asst_parts.is_empty() {
        accumulated = asst_parts.join("\n\n");
      }
    }
  }

  if accumulated.trim().is_empty() {
    return ProtocolOutcome::FallbackWebView("Dot 暂未返回有效回复，建议稍后重试".to_string());
  }

  ProtocolOutcome::Ok(ok_result(accumulated, false))
}

async fn send_and_stream_with_session(
  proxy_url: Option<&Url>,
  session: &DotSessionInfo,
  prompt: &str,
  bound_thread_url: Option<&str>,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
  group_checkpoint: Option<SubmissionCheckpoint<'_, Option<DotFollowupMeta>>>,
  await_dispatch: bool,
) -> ProtocolOutcome<DotSendResult> {
  let client = match build_protocol_http_client(proxy_url, 240) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };

  match fetch_dot_profiles(&client, proxy_url, session).await {
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
    ProtocolOutcome::Ok(profiles) => {
      let mut selected = match select_dot_profile(&profiles, bound_thread_url) {
        Some(p) => p,
        None => match create_dot_profile(&client, proxy_url, session).await {
          ProtocolOutcome::Ok(p) => p,
          ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
          ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
          ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
        },
      };

      ensure_dot_resumed(&client, proxy_url, session, &mut selected).await;
      let canonical_url = format!("https://chatgpt.com/dots/{}", selected.id);

      let room_outcome = ensure_dot_messaging_room(&client, proxy_url, session, &mut selected).await;
      if let ProtocolOutcome::NeedsAuth(m) = room_outcome {
        return ProtocolOutcome::NeedsAuth(m);
      }

      if let ProtocolOutcome::Ok(room_id) = room_outcome {
        let room_reply = send_and_receive_via_messaging_room(
          &client,
          proxy_url,
          session,
          &selected.id,
          &room_id,
          prompt,
          progress_tx.as_ref(),
          group_checkpoint,
          await_dispatch,
        )
        .await;
        match room_reply {
          ProtocolOutcome::Ok(res) => return ProtocolOutcome::Ok(res),
          ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
          ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
          ProtocolOutcome::FallbackWebView(error) if group_checkpoint.is_some() => {
            return ProtocolOutcome::FallbackWebView(error);
          }
          ProtocolOutcome::FallbackWebView(err) => {
            if let Some(ref root_tid) = selected.active_root_thread_id {
              return send_and_stream_via_asb(
                &client,
                session,
                root_tid,
                &canonical_url,
                prompt,
                progress_tx,
                None,
              )
              .await;
            }
            return ProtocolOutcome::FallbackWebView(err);
          }
        }
      }

      if let Some(ref root_tid) = selected.active_root_thread_id {
        return send_and_stream_via_asb(
          &client,
          session,
          root_tid,
          &canonical_url,
          prompt,
          progress_tx,
          group_checkpoint,
        )
        .await;
      }
      return ProtocolOutcome::FallbackWebView("未能定位当前 Dot 助手的聊天房间".to_string());
    }
    ProtocolOutcome::FallbackWebView(tbo_err) => {
      let (thread_id, canonical_url) = match resolve_aeon_thread_via_asb(&client, session).await {
        ProtocolOutcome::Ok(pair) => pair,
        ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
        ProtocolOutcome::FallbackWebView(_) => return ProtocolOutcome::FallbackWebView(tbo_err),
        ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
      };
      return send_and_stream_via_asb(
        &client,
        session,
        &thread_id,
        &canonical_url,
        prompt,
        progress_tx,
        group_checkpoint,
      )
      .await;
    }
  }
}

pub async fn send_and_stream_reply_with_meta(
  profile_dir: &Path,
  proxy_url: Option<&Url>,
  cookie_header: &str,
  prompt: &str,
  bound_thread_url: Option<&str>,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
  group_checkpoint: Option<SubmissionCheckpoint<'_, Option<DotFollowupMeta>>>,
  await_dispatch: bool,
) -> ProtocolOutcome<DotSendResult> {
  let session = match resolve_session_info(profile_dir, proxy_url, cookie_header).await {
    ProtocolOutcome::Ok(s) => s,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  let first = send_and_stream_with_session(
    proxy_url,
    &session,
    prompt,
    bound_thread_url,
    progress_tx.clone(),
    group_checkpoint,
    await_dispatch,
  )
  .await;
  if let ProtocolOutcome::NeedsAuth(_) = &first {
    if let Some(creds) = load_oauth_credentials(profile_dir) {
      if let Some(ref rt) = creds.refresh_token {
        if let Ok(refreshed) = refresh_oauth_token(proxy_url, rt, Some(&creds)).await {
          let _ = save_oauth_credentials(profile_dir, &refreshed);
          return send_and_stream_with_session(
            proxy_url,
            &refreshed.to_session_info(),
            prompt,
            bound_thread_url,
            progress_tx,
            group_checkpoint,
            await_dispatch,
          )
          .await;
        }
      }
    }
  }
  first
}

pub async fn send_and_stream_reply_with_profile(
  profile_dir: &Path,
  proxy_url: Option<&Url>,
  cookie_header: &str,
  prompt: &str,
  bound_thread_url: Option<&str>,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
) -> ProtocolOutcome<ProtocolReply> {
  match send_and_stream_reply_with_meta(
    profile_dir,
    proxy_url,
    cookie_header,
    prompt,
    bound_thread_url,
    progress_tx,
    None,
    false,
  )
  .await
  {
    ProtocolOutcome::Ok(res) => ProtocolOutcome::Ok(res.reply),
    ProtocolOutcome::NeedsAuth(m) => ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval {
      partial_text,
      thread_url,
      approval,
    } => ProtocolOutcome::NeedsApproval {
      partial_text,
      thread_url,
      approval,
    },
  }
}

#[allow(dead_code)]
pub async fn send_and_stream_reply(
  proxy_url: Option<&Url>,
  cookie_header: &str,
  prompt: &str,
  bound_thread_url: Option<&str>,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
) -> ProtocolOutcome<ProtocolReply> {
  let session = match fetch_session_info(proxy_url, cookie_header).await {
    ProtocolOutcome::Ok(s) => s,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };
  match send_and_stream_with_session(proxy_url, &session, prompt, bound_thread_url, progress_tx, None, false).await {
    ProtocolOutcome::Ok(res) => ProtocolOutcome::Ok(res.reply),
    ProtocolOutcome::NeedsAuth(m) => ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval {
      partial_text,
      thread_url,
      approval,
    } => ProtocolOutcome::NeedsApproval {
      partial_text,
      thread_url,
      approval,
    },
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_jwt_chatgpt_claims_and_thread_urls() {
    let payload = serde_json::json!({
      "https://api.openai.com/auth": {
        "chatgpt_account_id": "acc_123456",
        "chatgpt_plan_type": "plus"
      }
    });
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD
      .encode(payload.to_string().as_bytes());
    let jwt = format!("hdr.{b64}.sig");
    let (aid, plan) = parse_jwt_auth_claims(&jwt);
    assert_eq!(aid.as_deref(), Some("acc_123456"));
    assert_eq!(plan.as_deref(), Some("plus"));

    let (summary, detail) = format_dot_quota(plan.as_deref());
    assert_eq!(summary.as_deref(), Some("Plus · Dot"));
    assert_eq!(detail.unwrap().plan_value, "Plus · Dot");

    assert_eq!(
      extract_thread_id_from_url("https://chatgpt.com/dots/th_abc123?foo=bar").as_deref(),
      Some("th_abc123")
    );
    assert_eq!(
      extract_thread_id_from_url("dot://th_xyz").as_deref(),
      Some("th_xyz")
    );
  }

  #[test]
  fn parses_attach_ndjson_camel_and_snake_envelopes() {
    let line1 = r#"{"result":{"notification":{"itemAgentMessageDelta":{"params":{"turnId":"t1","delta":"Hello "}}}}}"#;
    let line2 = r#"{"result":{"notification":{"item_agent_message_delta":{"params":{"turn_id":"t1","delta":"Dot"}}}}}"#;
    let line3 = r#"{"result":{"notification":{"itemCompleted":{"params":{"turnId":"t1","item":{"agentMessage":{"text":"Hello Dot!"}}}}}}}"#;
    let line4 = r#"{"result":{"notification":{"turnCompleted":{"params":{"turn":{"id":"t1"}}}}}}"#;

    assert_eq!(
      parse_attach_ndjson_line(line1),
      Some(DotAttachEvent::Delta {
        turn_id: Some("t1".to_string()),
        delta: "Hello ".to_string(),
      })
    );
    assert_eq!(
      parse_attach_ndjson_line(line2),
      Some(DotAttachEvent::Delta {
        turn_id: Some("t1".to_string()),
        delta: "Dot".to_string(),
      })
    );
    assert_eq!(
      parse_attach_ndjson_line(line3),
      Some(DotAttachEvent::ItemText {
        turn_id: Some("t1".to_string()),
        text: "Hello Dot!".to_string(),
      })
    );
    assert_eq!(
      parse_attach_ndjson_line(line4),
      Some(DotAttachEvent::TurnCompleted {
        turn_id: Some("t1".to_string()),
        error: None,
      })
    );
  }

  #[test]
  fn parses_read_thread_history_messages() {
    let raw = serde_json::json!({
      "thread": {
        "id": "th_1",
        "turns": {
          "values": [
            {
              "id": "turn_1",
              "startedAt": 1730000000u64,
              "items": {
                "values": [
                  {
                    "userMessage": {
                      "id": "u1",
                      "content": { "values": [ { "text": { "text": "你好 Dot" } } ] }
                    }
                  },
                  {
                    "agentMessage": {
                      "id": "a1",
                      "text": "你好！我是 ChatGPT Dot。"
                    }
                  }
                ]
              }
            }
          ]
        }
      }
    });
    let msgs = parse_read_thread_messages(&raw);
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0].role, "user");
    assert_eq!(msgs[0].content, "你好 Dot");
    assert_eq!(msgs[1].role, "assistant");
    assert_eq!(msgs[1].content, "你好！我是 ChatGPT Dot。");
  }

  #[test]
  fn generates_pkce_authorize_url_and_parses_callback_inputs() {
    let (verifier, challenge) = generate_pkce_pair();
    assert!(verifier.len() >= 40);
    assert!(challenge.len() >= 40);
    assert_ne!(verifier, challenge);

    let state = generate_oauth_state();
    assert!(state.len() >= 30);

    let auth_url = build_oauth_authorize_url("http://localhost:1455/auth/callback", &challenge, &state);
    assert!(auth_url.starts_with("https://auth.openai.com/oauth/authorize?"));
    assert!(auth_url.contains("client_id=app_EMoamEEZ73f0CkXaXp7hrann"));
    assert!(auth_url.contains("codex_cli_simplified_flow=true"));
    assert!(auth_url.contains("id_token_add_organizations=true"));
    assert!(auth_url.contains("originator=codex_cli_rs"));

    assert_eq!(
      parse_manual_callback_input("http://localhost:1455/auth/callback?code=ac_test_123&state=st_xyz").unwrap(),
      DotManualCallbackInput::AuthCode {
        code: "ac_test_123".to_string(),
        state: Some("st_xyz".to_string()),
      }
    );

    let payload = serde_json::json!({
      "exp": 1999999999u64,
      "https://api.openai.com/auth": {
        "chatgpt_account_id": "acc_999",
        "chatgpt_plan_type": "pro"
      }
    });
    let id_payload = serde_json::json!({
      "email": "User@Example.com",
      "name": "Alice"
    });
    let b64_a = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(payload.to_string().as_bytes());
    let b64_id = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(id_payload.to_string().as_bytes());
    let access_jwt = format!("h.{b64_a}.s");
    let id_jwt = format!("h.{b64_id}.s");
    assert_eq!(
      parse_manual_callback_input(&format!("Bearer {access_jwt}")).unwrap(),
      DotManualCallbackInput::AccessToken(access_jwt.clone())
    );
    let creds = credentials_from_tokens(access_jwt, Some("rt_1".to_string()), Some(id_jwt), None);
    assert_eq!(creds.account_id.as_deref(), Some("acc_999"));
    assert_eq!(creds.plan_type.as_deref(), Some("pro"));
    assert_eq!(creds.email.as_deref(), Some("user@example.com"));
    assert_eq!(creds.display_name.as_deref(), Some("Alice"));
    assert_eq!(creds.refresh_token.as_deref(), Some("rt_1"));
    assert_eq!(creds.expires_at_ms, Some(1999999999u64 * 1000));
  }

  #[test]
  fn selects_aeon_dot_profile_and_rejects_codex_fallback() {
    assert_eq!(DOT_PRODUCT_SKU, "aeon");

    let tbo_resp = serde_json::json!({
      "items": [
        {
          "id": "dot_secondary",
          "display_name": "Helper",
          "active_root_thread_id": "th_sec",
          "messaging_room_id": "room_sec",
          "aeon_kind": "orbit",
          "status": "active",
          "is_primary": false,
          "is_paused": false
        },
        {
          "id": "dot_primary",
          "display_name": "dot",
          "active_root_thread_id": "th_prim",
          "messaging_room_id": "room_prim",
          "aeon_kind": "orbit",
          "status": "active",
          "is_primary": true,
          "is_paused": true
        }
      ]
    });
    let profiles = parse_dot_profiles(&tbo_resp);
    assert_eq!(profiles.len(), 2);

    // Matching by bound ID picks the secondary dot
    let sec = select_dot_profile(&profiles, Some("https://chatgpt.com/dots/dot_secondary")).unwrap();
    assert_eq!(sec.id, "dot_secondary");

    // Stale Codex thread URL falls back to primary Dot (dot_primary)
    let fixed = select_dot_profile(&profiles, Some("https://chatgpt.com/dots/th_old_codex")).unwrap();
    assert_eq!(fixed.id, "dot_primary");
    assert!(fixed.is_paused);

    // ListThreads strict filter must ignore non-aeon (Codex) threads
    let only_codex = serde_json::json!({
      "data": {
        "values": [
          { "id": "th_codex_1", "threadSource": "codex" },
          { "id": "th_codex_2", "product": "PRODUCT_CODEX" }
        ]
      }
    });
    assert_eq!(pick_aeon_thread_from_list(&only_codex), None);

    let with_aeon = serde_json::json!({
      "data": {
        "values": [
          { "id": "th_codex_1", "threadSource": "codex" },
          { "id": "th_aeon_1", "threadSource": "aeon" }
        ]
      }
    });
    assert_eq!(
      pick_aeon_thread_from_list(&with_aeon).as_deref(),
      Some("th_aeon_1")
    );
  }

  #[test]
  fn extracts_room_dot_reply_and_filters_hidden_analysis_or_self() {
    let mut dot_uids = HashSet::new();
    dot_uids.insert("au_dot".to_string());
    let mut baseline = HashSet::new();
    baseline.insert("msg_old".to_string());

    let items = vec![
      serde_json::json!({
        "id": "msg_old",
        "role": "assistant",
        "content": { "text": "旧回复" }
      }),
      serde_json::json!({
        "id": "msg_user",
        "role": "user",
        "account_user_id": "au_user",
        "request_id": "req_1",
        "content": { "text": "你是谁" }
      }),
      serde_json::json!({
        "id": "msg_dot_deleted",
        "deleted_at": "2026-12-04T00:00:00Z",
        "role": "assistant",
        "content": { "text": "已删除" }
      }),
      serde_json::json!({
        "id": "msg_dot_1",
        "generation": { "status": "completed" },
        "raw_messages": [
          {
            "author": { "role": "assistant" },
            "channel": "analysis",
            "content": { "content_type": "text", "parts": ["内部思考"] }
          },
          {
            "author": { "role": "assistant" },
            "metadata": { "is_hidden": true },
            "content": { "content_type": "text", "parts": ["隐藏内容"] }
          },
          {
            "author": { "role": "assistant" },
            "content": { "content_type": "text", "parts": ["你好，我是 dot！"] }
          }
        ]
      }),
      serde_json::json!({
        "id": "msg_dot_2",
        "account_user_id": "au_dot",
        "content": { "text": "有什么可以帮你的？" }
      }),
    ];

    let snap = extract_room_dot_reply(&items, Some("msg_user"), "req_1", &dot_uids, &baseline);
    assert_eq!(snap.text, "你好，我是 dot！\n\n有什么可以帮你的？");
    assert!(!snap.in_progress);

    // Without msg_user present in list, baseline prevents old message leakage
    let snap2 = extract_room_dot_reply(&items, Some("msg_missing"), "req_1", &dot_uids, &baseline);
    assert_eq!(snap2.text, "你好，我是 dot！\n\n有什么可以帮你的？");
    assert_eq!(snap2.messages.len(), 2);
    assert_eq!(snap2.messages[0].id, "msg_dot_1");
    assert_eq!(snap2.messages[1].id, "msg_dot_2");

    let descending_items = vec![
      serde_json::json!({
        "id": "msg_dot_2",
        "created_at": "2026-12-10T07:01:03Z",
        "account_user_id": "au_dot",
        "generation": { "status": "running" },
        "content": { "text": "第二条总结消息" }
      }),
      serde_json::json!({
        "id": "msg_dot_1",
        "created_at": "2026-12-10T07:01:02Z",
        "account_user_id": "au_dot",
        "generation": { "status": "completed" },
        "content": { "text": "第一条回复消息" }
      }),
      serde_json::json!({
        "id": "msg_user",
        "created_at": "2026-12-10T07:01:01Z",
        "role": "user",
        "account_user_id": "au_user",
        "request_id": "req_desc",
        "content": { "text": "请分段回复" }
      }),
    ];
    let snap_desc = extract_room_dot_reply(
      &descending_items,
      Some("msg_user"),
      "req_desc",
      &dot_uids,
      &baseline,
    );
    assert_eq!(snap_desc.text, "第一条回复消息\n\n第二条总结消息");
    assert!(snap_desc.in_progress);
    assert_eq!(snap_desc.messages.len(), 2);
    assert_eq!(snap_desc.messages[0].id, "msg_dot_1");
    assert_eq!(snap_desc.messages[1].id, "msg_dot_2");

    let asb_multi = assemble_asb_turn_text(
      &["第一段已完成回复".to_string(), "第二段已完成回复".to_string()],
      "第三段流式内容",
    );
    assert_eq!(
      asb_multi,
      "第一段已完成回复\n\n第二段已完成回复\n\n第三段流式内容"
    );
    let asb_dedup = assemble_asb_turn_text(&["同一段已完成".to_string()], "同一段已完成");
    assert_eq!(asb_dedup, "同一段已完成");
  }

  #[test]
  fn extracts_dot_avatar_candidates_and_encodes_data_url() {
    let tbo_item = serde_json::json!({
      "id": "dot_1",
      "avatar_url": "https://cdn.example.com/dot.png",
      "avatar_manifest": {
        "snapshot": {
          "asset_pointer": "sediment://file_snap_123"
        }
      }
    });
    let profiles = parse_dot_profiles(&tbo_item);
    assert_eq!(profiles.len(), 1);
    assert_eq!(
      profiles[0].avatar_snapshot_pointer.as_deref(),
      Some("sediment://file_snap_123")
    );
    assert_eq!(
      profiles[0].avatar_url.as_deref(),
      Some("https://cdn.example.com/dot.png")
    );

    let room = serde_json::json!({
      "members": [
        {
          "account_user_id": "au_user",
          "avatar_url": "https://cdn.example.com/user.png"
        },
        {
          "account_user_id": "au_dot",
          "aeon_id": "dot_1",
          "avatar_manifest": {
            "snapshot": {
              "asset_pointer": "file-service://file_member_snap"
            }
          },
          "avatar_url": "https://cdn.example.com/member.png",
          "avatar_file_id": "file_raw_id"
        }
      ]
    });
    let cands = extract_dot_avatar_candidates(&profiles[0], Some(&room));
    assert_eq!(
      cands,
      vec![
        "sediment://file_snap_123".to_string(),
        "https://cdn.example.com/dot.png".to_string(),
        "file-service://file_member_snap".to_string(),
        "https://cdn.example.com/member.png".to_string(),
        "file-service://file_raw_id".to_string(),
      ]
    );

    let png_magic = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";
    assert_eq!(detect_image_mime(None, png_magic), Some("image/png"));
    assert_eq!(
      detect_image_mime(Some("image/webp; charset=binary"), b"1234"),
      Some("image/webp")
    );
    let data_url = encode_avatar_data_url(None, png_magic).unwrap();
    assert!(data_url.starts_with("data:image/png;base64,"));
  }

  #[test]
  fn builds_desktop_headers_for_backend_api_and_asb() {
    let sess = DotSessionInfo {
      access_token: "tok_test".to_string(),
      account_id: Some("acc_test".to_string()),
      plan_type: Some("plus".to_string()),
      display_name: None,
      email: None,
      avatar_url: None,
    };

    let backend_headers = build_backend_api_headers(&sess);
    assert_eq!(
      backend_headers
        .get(reqwest::header::USER_AGENT)
        .and_then(|v| v.to_str().ok()),
      Some(DOT_DESKTOP_USER_AGENT)
    );
    assert_eq!(
      backend_headers
        .get("originator")
        .and_then(|v| v.to_str().ok()),
      Some(DOT_DESKTOP_ORIGINATOR)
    );
    assert_eq!(
      backend_headers
        .get("x-openai-web-frontend")
        .and_then(|v| v.to_str().ok()),
      Some("codex_webview")
    );
    assert!(backend_headers
      .get("oai-did")
      .and_then(|v| v.to_str().ok())
      .is_some_and(|s| !s.is_empty()));
    assert!(backend_headers.get(reqwest::header::ORIGIN).is_none());
    assert!(backend_headers.get(reqwest::header::REFERER).is_none());
    assert!(backend_headers.get("x-openai-use-sheep").is_none());
    assert!(backend_headers.get(reqwest::header::CONTENT_TYPE).is_none());

    let asb_headers = build_asb_headers(&sess, "application/json");
    assert_eq!(
      asb_headers
        .get(reqwest::header::USER_AGENT)
        .and_then(|v| v.to_str().ok()),
      Some(DOT_DESKTOP_USER_AGENT)
    );
    assert_eq!(
      asb_headers
        .get("x-openai-product-sku")
        .and_then(|v| v.to_str().ok()),
      Some("aeon")
    );
  }

  #[test]
  fn parses_wham_usage_windows_credits_and_dot_bucket() {
    let dual_window = serde_json::json!({
      "plan_type": "plus",
      "rate_limit": {
        "allowed": true,
        "limit_reached": false,
        "primary_window": {
          "used_percent": 25,
          "limit_window_seconds": 18000,
          "reset_after_seconds": 7500
        },
        "secondary_window": {
          "used_percent": 12,
          "limit_window_seconds": 604800,
          "reset_after_seconds": 259200
        }
      }
    });
    let snap = parse_dot_wham_usage(&dual_window, None).expect("dual window quota");
    assert_eq!(snap.summary.as_deref(), Some("Plus · 5h 25% · 周 12%"));
    assert_eq!(snap.remaining_percent, Some(75));
    let detail = snap.detail.expect("quota detail");
    assert_eq!(detail.plan_label, "Plus · 5小时");
    assert_eq!(detail.plan_value, "已使用 25%");
    assert_eq!(detail.plan_used_percent, Some(25));
    assert_eq!(detail.extra_label.as_deref(), Some("周限额"));
    assert_eq!(detail.extra_value.as_deref(), Some("已使用 12%"));
    assert_eq!(detail.extra_used_percent, Some(12));

    let limited = serde_json::json!({
      "plan_type": "free",
      "rate_limit": {
        "allowed": false,
        "limit_reached": true,
        "primary_window": {
          "used_percent": 80,
          "limit_window_seconds": 18000,
          "reset_after_seconds": 3600
        }
      }
    });
    let lim_snap = parse_dot_wham_usage(&limited, None).expect("limited quota");
    assert_eq!(lim_snap.remaining_percent, Some(0));
    assert_eq!(lim_snap.summary.as_deref(), Some("Free · 已限额"));
    assert_eq!(lim_snap.detail.unwrap().plan_used_percent, Some(100));

    let dot_bucket = serde_json::json!({
      "plan_type": "pro",
      "rate_limit": {
        "allowed": true,
        "primary_window": { "used_percent": 5, "limit_window_seconds": 18000 }
      },
      "additional_rate_limits": [
        {
          "limit_name": "aeon",
          "metered_feature": "orbit_chat",
          "rate_limit": {
            "allowed": true,
            "limit_reached": false,
            "primary_window": {
              "used_percent": 42,
              "limit_window_seconds": 86400,
              "reset_after_seconds": 1800
            }
          }
        }
      ],
      "credits": {
        "has_credits": true,
        "unlimited": false,
        "balance": "18.50"
      }
    });
    let aeon_snap = parse_dot_wham_usage(&dot_bucket, None).expect("aeon bucket quota");
    assert_eq!(aeon_snap.remaining_percent, Some(58));
    let aeon_detail = aeon_snap.detail.expect("aeon detail");
    assert_eq!(aeon_detail.plan_label, "Pro · 今日");
    assert_eq!(aeon_detail.plan_used_percent, Some(42));
    assert_eq!(aeon_detail.extra_label.as_deref(), Some("Credits"));
    assert_eq!(aeon_detail.extra_value.as_deref(), Some("18.50"));
  }
}
