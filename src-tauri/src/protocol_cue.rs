use crate::protocol_client::{
  build_protocol_http_client, extract_markdown_media, fetch_media_as_data_url, ProtocolOutcome,
  ProtocolReply, SubmissionCheckpoint,
};
use crate::storage::{GroupMediaAttachment, QuotaDetail};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio_tungstenite::tungstenite::{
  client::IntoClientRequest, http::HeaderValue, Message,
};
use uuid::Uuid;

const CUE_WEB_ORIGIN: &str = "https://cue.im";
const CUE_API_ORIGIN: &str = "https://api.manus.im";
const CUE_WS_URL: &str = "wss://api.manus.im/socket.io/";
const CUE_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct CueIdentity {
  pub user_id: String,
  pub email: Option<String>,
  pub name: Option<String>,
  pub avatar: Option<String>,
  pub quota_text: Option<String>,
  pub quota_percent: Option<u8>,
  pub quota_detail: Option<QuotaDetail>,
}

fn gen_cue_id22() -> String {
  use rand::Rng;
  const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
  let mut rng = rand::thread_rng();
  (0..22)
    .map(|_| ALPHABET[rng.gen_range(0..ALPHABET.len())] as char)
    .collect()
}

fn now_ms() -> u64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_millis() as u64)
    .unwrap_or(0)
}

fn decode_cookie_value(raw: &str) -> String {
  let bytes = raw.as_bytes();
  let mut out = Vec::with_capacity(bytes.len());
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] == b'%' && i + 2 < bytes.len() {
      if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
        if let Ok(val) = u8::from_str_radix(hex, 16) {
          out.push(val);
          i += 3;
          continue;
        }
      }
    }
    out.push(bytes[i]);
    i += 1;
  }
  String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

pub fn extract_cookie_value(cookie_header: &str, target_name: &str) -> Option<String> {
  for part in cookie_header.split(';') {
    let trimmed = part.trim();
    let Some((name, val)) = trimmed.split_once('=') else {
      continue;
    };
    if name.trim().eq_ignore_ascii_case(target_name) {
      let clean = val.trim().trim_matches('"');
      if !clean.is_empty() {
        return Some(decode_cookie_value(clean));
      }
    }
  }
  None
}

pub fn extract_cue_token(cookie_header: &str) -> Option<String> {
  extract_cookie_value(cookie_header, "cue_session_id")
    .or_else(|| extract_cookie_value(cookie_header, "session_id"))
}

pub fn extract_cue_callback_token(callback_url: &str, expected_nonce: Option<&str>) -> Result<String, String> {
  let parsed = url::Url::parse(callback_url.trim())
    .map_err(|_| "Cue 回调地址格式无效".to_string())?;
  if !matches!(parsed.scheme(), "cue" | "cuedev") {
    return Err("Cue 回调协议不匹配".to_string());
  }
  if let Some(err) = parsed
    .query_pairs()
    .find(|(k, _)| k == "error")
    .map(|(_, v)| v.trim().to_string())
    .filter(|s| !s.is_empty())
  {
    return Err(format!("Cue 登录未完成: {err}"));
  }
  if let Some(expected) = expected_nonce.filter(|s| !s.is_empty()) {
    let actual = parsed
      .query_pairs()
      .find(|(k, _)| k == "nonce")
      .map(|(_, v)| v.trim().to_string())
      .unwrap_or_default();
    if actual != expected {
      return Err("Cue 登录回调 nonce 校验失败".to_string());
    }
  }
  parsed
    .query_pairs()
    .find(|(k, _)| k == "token" || k == "login_code")
    .map(|(_, v)| decode_cookie_value(v.trim()))
    .filter(|s| !s.is_empty())
    .ok_or_else(|| "Cue 登录回调缺少 token".to_string())
}

pub fn extract_cue_token_from_input(raw: &str) -> Option<String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return None;
  }
  if trimmed.starts_with("cue://") || trimmed.starts_with("cuedev://") {
    return extract_cue_callback_token(trimmed, None).ok();
  }
  if let Some(tok) = extract_cue_token(trimmed) {
    return Some(tok);
  }
  if !trimmed.starts_with('[')
    && !trimmed.starts_with('{')
    && !trimmed.contains('\n')
    && !trimmed.contains('\t')
    && !trimmed.contains(' ')
    && !trimmed.contains(';')
    && !trimmed.contains('=')
    && trimmed.len() >= 16
  {
    return Some(trimmed.to_string());
  }
  None
}

pub fn build_cue_cookie_specs(token: &str) -> Vec<crate::platform::ImportedCookieSpec> {
  let clean = token.trim().to_string();
  let max_age = Some(90 * 86_400);
  vec![
    crate::platform::ImportedCookieSpec {
      name: "cue_session_id".to_string(),
      value: clean.clone(),
      domain: ".cue.im".to_string(),
      path: "/".to_string(),
      secure: true,
      http_only: false,
      same_site: Some("lax".to_string()),
      max_age_secs: max_age,
    },
    crate::platform::ImportedCookieSpec {
      name: "session_id".to_string(),
      value: clean.clone(),
      domain: ".manus.im".to_string(),
      path: "/".to_string(),
      secure: true,
      http_only: false,
      same_site: Some("lax".to_string()),
      max_age_secs: max_age,
    },
    crate::platform::ImportedCookieSpec {
      name: "session_id".to_string(),
      value: clean,
      domain: "api.manus.im".to_string(),
      path: "/".to_string(),
      secure: true,
      http_only: false,
      same_site: Some("lax".to_string()),
      max_age_secs: max_age,
    },
  ]
}

pub fn extract_session_uid_from_url(raw: &str) -> Option<String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return None;
  }
  if let Ok(parsed) = url::Url::parse(trimmed) {
    let segs: Vec<&str> = parsed
      .path_segments()
      .map(|s| s.filter(|p| !p.is_empty()).collect())
      .unwrap_or_default();
    if let Some(pos) = segs.iter().position(|s| *s == "chat" || *s == "session") {
      if let Some(uid) = segs.get(pos + 1) {
        if !uid.trim().is_empty() {
          return Some(uid.trim().to_string());
        }
      }
    }
    if let Some(q_uid) = parsed
      .query_pairs()
      .find(|(k, _)| k == "sessionId" || k == "sessionUid")
      .map(|(_, v)| v.trim().to_string())
      .filter(|v| !v.is_empty())
    {
      return Some(q_uid);
    }
  }
  if !trimmed.contains('/') && !trimmed.contains(':') && trimmed.len() >= 6 {
    return Some(trimmed.to_string());
  }
  None
}

fn cue_rpc_headers(cookie_header: &str, token: Option<&str>) -> reqwest::header::HeaderMap {
  let mut h = reqwest::header::HeaderMap::new();
  if !cookie_header.trim().is_empty() {
    if let Ok(v) = reqwest::header::HeaderValue::from_str(cookie_header) {
      h.insert(reqwest::header::COOKIE, v);
    }
  }
  if let Some(tok) = token.filter(|s| !s.trim().is_empty()) {
    if let Ok(v) = reqwest::header::HeaderValue::from_str(&format!("Bearer {tok}")) {
      h.insert(reqwest::header::AUTHORIZATION, v);
    }
  }
  h.insert(
    reqwest::header::ORIGIN,
    reqwest::header::HeaderValue::from_static(CUE_WEB_ORIGIN),
  );
  h.insert(
    reqwest::header::REFERER,
    reqwest::header::HeaderValue::from_static("https://cue.im/"),
  );
  h.insert(
    reqwest::header::CONTENT_TYPE,
    reqwest::header::HeaderValue::from_static("application/json"),
  );
  h.insert(
    reqwest::header::ACCEPT,
    reqwest::header::HeaderValue::from_static("application/json"),
  );
  h.insert(
    reqwest::header::USER_AGENT,
    reqwest::header::HeaderValue::from_static(CUE_UA),
  );
  h.insert(
    reqwest::header::HeaderName::from_static("connect-protocol-version"),
    reqwest::header::HeaderValue::from_static("1"),
  );
  h.insert(
    reqwest::header::HeaderName::from_static("x-product-name"),
    reqwest::header::HeaderValue::from_static("manus-agents"),
  );
  h.insert(
    reqwest::header::HeaderName::from_static("x-client-type"),
    reqwest::header::HeaderValue::from_static("web"),
  );
  h.insert(
    reqwest::header::HeaderName::from_static("x-client-locale"),
    reqwest::header::HeaderValue::from_static("zh-CN"),
  );
  if let Ok(cid) = reqwest::header::HeaderValue::from_str(&Uuid::new_v4().to_string()) {
    h.insert(reqwest::header::HeaderName::from_static("x-client-id"), cid);
  }
  h
}

async fn cue_rpc_post(
  client: &reqwest::Client,
  cookie_header: &str,
  token: Option<&str>,
  service_method: &str,
  body: Value,
) -> ProtocolOutcome<Value> {
  let url = format!("{CUE_API_ORIGIN}/{service_method}");
  let resp = match client
    .post(&url)
    .headers(cue_rpc_headers(cookie_header, token))
    .json(&body)
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("Cue RPC 请求失败: {e}")),
  };

  let status = resp.status();
  let text = resp.text().await.unwrap_or_default();
  if status.as_u16() == 401 {
    return ProtocolOutcome::NeedsAuth(format!("Cue 登录已失效 (HTTP {})", status.as_u16()));
  }
  if matches!(status.as_u16(), 403 | 429) || status.is_server_error() {
    return ProtocolOutcome::FallbackWebView(format!("Cue 会话检查被限流/风控 (HTTP {})，未判定登出", status.as_u16()));
  }

  let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
  if !status.is_success() {
    let code = parsed
      .get("code")
      .and_then(|v| v.as_str())
      .unwrap_or("");
    let msg = parsed
      .get("message")
      .and_then(|v| v.as_str())
      .unwrap_or("");
    if code == "unauthenticated" || code == "permission_denied" {
      return ProtocolOutcome::NeedsAuth(if msg.is_empty() {
        format!("Cue 认证失效 ({code})")
      } else {
        format!("Cue 认证失效: {msg}")
      });
    }
    return ProtocolOutcome::FallbackWebView(if msg.is_empty() {
      format!("Cue RPC {service_method} 返回 HTTP {}", status.as_u16())
    } else {
      format!("Cue RPC {service_method}: {msg}")
    });
  }

  ProtocolOutcome::Ok(parsed)
}

#[cfg_attr(not(any(desktop, mobile)), allow(dead_code))]
pub async fn check_session(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
) -> ProtocolOutcome<CueIdentity> {
  if cookie_header.trim().is_empty() {
    return ProtocolOutcome::NeedsAuth("缺少 Cue 登录 Cookie".to_string());
  }
  let token = extract_cue_token(cookie_header);
  let client = match build_protocol_http_client(proxy_url, 20) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };
  let data = match cue_rpc_post(
    &client,
    cookie_header,
    token.as_deref(),
    "user.v1.UserService/UserInfo",
    serde_json::json!({}),
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  let user_id = data
    .get("userId")
    .or_else(|| data.get("user_id"))
    .and_then(|v| v.as_str())
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty());
  let Some(user_id) = user_id else {
    return ProtocolOutcome::NeedsAuth("Cue 用户登录态无效".to_string());
  };

  let email = data
    .get("email")
    .and_then(|v| v.as_str())
    .map(|s| s.trim().to_lowercase())
    .filter(|s| s.contains('@'));
  let name = data
    .get("displayname")
    .or_else(|| data.get("nickname"))
    .or_else(|| data.get("firstname"))
    .and_then(|v| v.as_str())
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty());
  let avatar = data
    .get("avatar")
    .and_then(|v| v.as_str())
    .map(|s| s.trim().to_string())
    .filter(|s| s.starts_with("http://") || s.starts_with("https://") || s.starts_with("data:"));

  let trace = std::env::var("MAAM_CUE_TRACE").as_deref() == Ok("1");
  let credits_val = match cue_rpc_post(
    &client,
    cookie_header,
    token.as_deref(),
    "user.v1.UserService/GetAvailableCredits",
    serde_json::json!({}),
  )
  .await
  {
    ProtocolOutcome::Ok(v) => Some(v),
    _ => None,
  };
  let free_quota_val = if credits_val.is_none() {
    match cue_rpc_post(
      &client,
      cookie_header,
      token.as_deref(),
      "user.v1.UserService/GetFreeQuota",
      serde_json::json!({}),
    )
    .await
    {
      ProtocolOutcome::Ok(v) => Some(v),
      _ => None,
    }
  } else {
    None
  };
  if trace {
    eprintln!("[cue-trace] UserInfo={data}");
    if let Some(ref cv) = credits_val {
      eprintln!("[cue-trace] GetAvailableCredits={cv}");
    }
    if let Some(ref fq) = free_quota_val {
      eprintln!("[cue-trace] GetFreeQuota={fq}");
    }
  }

  let (quota_text, quota_percent, quota_detail) =
    build_cue_quota(&data, credits_val.as_ref(), free_quota_val.as_ref());

  ProtocolOutcome::Ok(CueIdentity {
    user_id,
    email,
    name,
    avatar,
    quota_text,
    quota_percent,
    quota_detail,
  })
}

fn json_num(val: &Value, keys: &[&str]) -> Option<f64> {
  for k in keys {
    if let Some(v) = val.get(*k) {
      if let Some(n) = v.as_f64() {
        return Some(n);
      }
      if let Some(s) = v.as_str() {
        if let Ok(n) = s.trim().parse::<f64>() {
          return Some(n);
        }
      }
    }
  }
  None
}

fn build_cue_quota(
  user_info: &Value,
  credits: Option<&Value>,
  free_quota: Option<&Value>,
) -> (Option<String>, Option<u8>, Option<QuotaDetail>) {
  let Some(c) = credits else {
    if let Some(fq) = free_quota {
      if let Some(left) = json_num(fq, &["leftQuota", "left_quota"]) {
        let left_i = left.max(0.0).round() as i64;
        let used_pct = if left_i <= 0 { Some(100) } else { None };
        let plan_value = if left_i <= 0 {
          "已用尽（剩余 0）".to_string()
        } else {
          format!("余 {left_i} 积分")
        };
        let detail = QuotaDetail {
          plan_label: "免费额度".to_string(),
          plan_value: plan_value.clone(),
          plan_subtext: Some(format!("剩余 {left_i}")),
          plan_used_percent: used_pct,
          extra_label: None,
          extra_value: None,
          extra_subtext: None,
          extra_used_percent: None,
        };
        return (Some(plan_value), if left_i <= 0 { Some(0) } else { None }, Some(detail));
      }
    }
    return (None, None, None);
  };
  let total = json_num(c, &["totalCredits", "total_credits"]);
  let refresh = json_num(c, &["refreshCredits", "refresh_credits"]);
  let max_refresh = json_num(c, &["maxRefreshCredits", "max_refresh_credits"]);
  let periodic = json_num(
    c,
    &[
      "periodicCredits",
      "periodic_credits",
      "proMonthlyCredits",
      "pro_monthly_credits",
    ],
  );
  let free = json_num(c, &["freeCredits", "free_credits"]);
  let addon = json_num(
    c,
    &[
      "addonCredits",
      "addon_credits",
      "eventCredits",
      "event_credits",
      "giftCardCredits",
      "gift_card_credits",
    ],
  );
  let refresh_interval = c
    .get("refreshInterval")
    .or_else(|| c.get("refresh_interval"))
    .and_then(|v| v.as_str())
    .unwrap_or("")
    .trim();
  let membership = user_info
    .get("membershipVersion")
    .or_else(|| user_info.get("membership_version"))
    .and_then(|v| v.as_str())
    .unwrap_or("")
    .trim();

  let cap_daily = max_refresh.unwrap_or(0.0).max(0.0);
  if cap_daily > 0.0 {
    let rem_daily = refresh.unwrap_or(0.0).max(0.0);
    let used_pct = (((cap_daily - rem_daily).max(0.0) / cap_daily) * 100.0)
      .round()
      .clamp(0.0, 100.0) as u8;
    let rem_pct = 100u8.saturating_sub(used_pct);
    let rem_i = rem_daily.round() as i64;
    let cap_i = cap_daily.round() as i64;
    let plan_label = if refresh_interval == "daily" {
      "每日积分".to_string()
    } else if !membership.is_empty() {
      format!("{} 积分", membership.to_ascii_uppercase())
    } else {
      "周期积分".to_string()
    };
    let extra_pool = total
      .map(|t| (t - rem_daily).max(0.0))
      .unwrap_or_else(|| {
        (free.unwrap_or(0.0) + periodic.unwrap_or(0.0) + addon.unwrap_or(0.0)).max(0.0)
      });
    let extra_i = extra_pool.round() as i64;
    let plan_value = if rem_i <= 0 {
      "已用尽（剩余 0）".to_string()
    } else {
      format!("{used_pct}%（剩余 {rem_i}）")
    };
    let (extra_label, extra_value, extra_used_percent) = if extra_i > 0 {
      (
        Some("额外积分".to_string()),
        Some(format!("余 {extra_i}")),
        None,
      )
    } else {
      (None, None, None)
    };
    let detail = QuotaDetail {
      plan_label,
      plan_value: plan_value.clone(),
      plan_subtext: Some(format!("余 {rem_i}/{cap_i} 积分")),
      plan_used_percent: Some(used_pct),
      extra_label,
      extra_value,
      extra_subtext: total.map(|t| format!("总可用 {} 积分", t.round() as i64)),
      extra_used_percent,
    };
    return (Some(plan_value), Some(rem_pct), Some(detail));
  }

  let rem_total = total
    .unwrap_or_else(|| free.unwrap_or(0.0) + periodic.unwrap_or(0.0) + addon.unwrap_or(0.0))
    .max(0.0);
  if total.is_none() && free.is_none() && periodic.is_none() && addon.is_none() {
    return (None, None, None);
  }
  let rem_i = rem_total.round() as i64;
  let plan_label = if !membership.is_empty() {
    format!("{} 积分", membership.to_ascii_uppercase())
  } else {
    "可用积分".to_string()
  };
  let (plan_value, used_pct, rem_pct) = if rem_i <= 0 {
    ("已用尽（剩余 0）".to_string(), Some(100), Some(0))
  } else {
    (format!("余 {rem_i} 积分"), None, None)
  };
  let detail = QuotaDetail {
    plan_label,
    plan_value: plan_value.clone(),
    plan_subtext: Some(format!("剩余 {rem_i} 积分")),
    plan_used_percent: used_pct,
    extra_label: None,
    extra_value: None,
    extra_subtext: None,
    extra_used_percent: None,
  };
  (Some(plan_value), rem_pct, Some(detail))
}

fn parse_cue_agent_object(a: &Value) -> Option<crate::storage::CueAgentProfile> {
  let obj = a.as_object()?;
  let session_uid = obj
    .get("sessionUid")
    .or_else(|| obj.get("session_uid"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())?
    .to_string();
  let agent_uid = obj
    .get("uid")
    .or_else(|| obj.get("agentUid"))
    .or_else(|| obj.get("agent_uid"))
    .or_else(|| obj.get("id"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or(&session_uid)
    .to_string();
  let is_manus = obj
    .get("isManus")
    .or_else(|| obj.get("is_manus"))
    .and_then(|v| v.as_bool())
    .unwrap_or(false);
  let name = obj
    .get("name")
    .or_else(|| obj.get("displayName"))
    .or_else(|| obj.get("display_name"))
    .or_else(|| obj.get("title"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(|s| s.chars().take(48).collect::<String>())
    .unwrap_or_else(|| {
      if is_manus {
        "Manus".to_string()
      } else {
        "Cue Agent".to_string()
      }
    });
  let description = obj
    .get("description")
    .or_else(|| obj.get("bio"))
    .or_else(|| obj.get("role"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(|s| s.chars().take(160).collect::<String>());
  let avatar_url = obj
    .get("avatarUrl")
    .or_else(|| obj.get("avatar_url"))
    .or_else(|| obj.get("avatar"))
    .or_else(|| obj.get("iconUrl"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| s.starts_with("http://") || s.starts_with("https://") || s.starts_with("data:"))
    .map(ToString::to_string);
  Some(crate::storage::CueAgentProfile {
    agent_uid,
    session_uid,
    name,
    description,
    avatar_url,
    is_manus,
    is_custom: false,
    role_prompt: None,
  })
}

pub fn parse_cue_agents_list(list_val: &Value) -> Vec<crate::storage::CueAgentProfile> {
  let mut out: Vec<crate::storage::CueAgentProfile> = Vec::new();
  let mut seen_sessions = HashSet::new();
  if let Some(arr) = list_val.get("agents").and_then(|v| v.as_array()) {
    for item in arr {
      if let Some(prof) = parse_cue_agent_object(item) {
        if seen_sessions.insert(prof.agent_uid.clone()) {
          out.push(prof);
        }
      }
    }
  }
  out.sort_by_key(|p| !p.is_manus);
  out
}

pub async fn list_cue_agents(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
) -> ProtocolOutcome<Vec<crate::storage::CueAgentProfile>> {
  let token = extract_cue_token(cookie_header);
  if token.is_none() && cookie_header.trim().is_empty() {
    return ProtocolOutcome::NeedsAuth("未找到有效的 Cue 登录凭据".to_string());
  }
  let client = match build_protocol_http_client(proxy_url, 20) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };
  let list_val = match cue_rpc_post(
    &client,
    cookie_header,
    token.as_deref(),
    "agents.v1.AgentsService/ListAgentsV2",
    serde_json::json!({
      "agentsOffset": 0,
      "agentsLimit": 100,
      "channelsOffset": 0,
      "channelsLimit": 1
    }),
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  let mut agents = parse_cue_agents_list(&list_val);
  if agents.is_empty() {
    if let ProtocolOutcome::Ok(init_val) = cue_rpc_post(
      &client,
      cookie_header,
      token.as_deref(),
      "agents.v1.AgentsService/InitManusAgent",
      serde_json::json!({}),
    )
    .await
    {
      if let Some(prof) = init_val.get("agent").and_then(parse_cue_agent_object) {
        agents.push(prof);
      }
    }
  }
  ProtocolOutcome::Ok(agents)
}

async fn resolve_session_uid(
  client: &reqwest::Client,
  cookie_header: &str,
  token: Option<&str>,
  bound_thread_url: Option<&str>,
) -> ProtocolOutcome<(String, String)> {
  if let Some(bound) = bound_thread_url.and_then(extract_session_uid_from_url) {
    let url = format!("{CUE_WEB_ORIGIN}/chat/{bound}");
    return ProtocolOutcome::Ok((bound, url));
  }

  let list_val = match cue_rpc_post(
    client,
    cookie_header,
    token,
    "agents.v1.AgentsService/ListAgentsV2",
    serde_json::json!({
      "agentsOffset": 0,
      "agentsLimit": 100,
      "channelsOffset": 0,
      "channelsLimit": 1
    }),
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  let agents = list_val
    .get("agents")
    .and_then(|v| v.as_array())
    .cloned()
    .unwrap_or_default();
  let preferred = agents
    .iter()
    .find(|a| {
      a.get("isManus").and_then(|v| v.as_bool()).unwrap_or(false)
        && a
          .get("sessionUid")
          .and_then(|v| v.as_str())
          .map(|s| !s.trim().is_empty())
          .unwrap_or(false)
    })
    .or_else(|| {
      agents.iter().find(|a| {
        a.get("sessionUid")
          .and_then(|v| v.as_str())
          .map(|s| !s.trim().is_empty())
          .unwrap_or(false)
      })
    });

  if let Some(uid) = preferred
    .and_then(|a| a.get("sessionUid"))
    .and_then(|v| v.as_str())
    .map(|s| s.trim().to_string())
  {
    let url = format!("{CUE_WEB_ORIGIN}/chat/{uid}");
    return ProtocolOutcome::Ok((uid, url));
  }

  let init_val = match cue_rpc_post(
    client,
    cookie_header,
    token,
    "agents.v1.AgentsService/InitManusAgent",
    serde_json::json!({}),
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  if let Some(uid) = init_val
    .get("agent")
    .and_then(|a| a.get("sessionUid"))
    .and_then(|v| v.as_str())
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty())
  {
    let url = format!("{CUE_WEB_ORIGIN}/chat/{uid}");
    return ProtocolOutcome::Ok((uid, url));
  }

  ProtocolOutcome::FallbackWebView("Cue 未找到可用 Agent 会话".to_string())
}

#[derive(Debug, Clone)]
pub struct CueRemoteMessage {
  pub id: String,
  pub role: String,
  pub content: String,
  pub created_at_ms: u64,
  pub attachments: Vec<(String, Option<String>, Option<String>)>,
}

#[derive(Debug, Clone)]
pub struct CueSendResult {
  pub reply: ProtocolReply,
  pub last_event_id: Option<String>,
  pub user_remote_id: Option<String>,
  pub assistant_remote_id: Option<String>,
}

fn extract_event_content(ev: &serde_json::Map<String, Value>) -> String {
  let raw = ev.get("content").and_then(|v| v.as_str()).unwrap_or("");
  if !raw.is_empty() {
    return raw.to_string();
  }
  if let Some(arr) = ev.get("contents").and_then(|v| v.as_array()) {
    let mut parts = Vec::new();
    for item in arr {
      if item.get("noRender").and_then(|v| v.as_bool()).unwrap_or(false) {
        continue;
      }
      if let Some(val) = item.get("value").or_else(|| item.get("text")).and_then(|v| v.as_str()) {
        let clean = val.trim();
        if !clean.is_empty() {
          parts.push(clean);
        }
      }
    }
    if !parts.is_empty() {
      return parts.join("\n");
    }
  }
  String::new()
}

fn extract_event_attachments(
  ev: &serde_json::Map<String, Value>,
) -> Vec<(String, Option<String>, Option<String>)> {
  fn str_field<'a>(att: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| {
      att.get(*k)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty())
    })
  }
  let mut out = Vec::new();
  // Attachments may sit under several container keys, not only
  // `attachments` (files/artifacts/media variants seen in agent events).
  for container_key in ["attachments", "files", "artifacts", "media", "outputs"] {
    let Some(atts) = ev.get(container_key).and_then(|v| v.as_array()) else {
      continue;
    };
    for att in atts {
      let raw_url = str_field(
        att,
        &[
          "publicUrl", "public_url", "downloadUrl", "download_url", "signedUrl",
          "signed_url", "fileUrl", "file_url", "videoUrl", "video_url", "url", "href",
        ],
      )
      .or_else(|| att.get("file").and_then(|f| str_field(f, &["url", "downloadUrl", "publicUrl"])));
      let Some(raw_url) = raw_url else { continue };
      let url = if raw_url.starts_with("http://") || raw_url.starts_with("https://") {
        raw_url.to_string()
      } else if raw_url.starts_with('/') {
        format!("https://cue.im{raw_url}")
      } else {
        continue;
      };
      let name = str_field(att, &["filename", "fileName", "file_name", "name", "title"])
        .map(ToString::to_string);
      let mime = str_field(att, &["mimeType", "mime_type", "contentType", "content_type"])
        .map(ToString::to_string);
      if !out.iter().any(|(u, _, _)| u == &url) {
        out.push((url, mime, name));
      }
    }
  }
  out
}

#[derive(Debug, Default)]
pub(crate) struct CueStreamAccumulator {
  streams: BTreeMap<String, String>,
  active_order: Vec<String>,
  seen_deltas: HashSet<String>,
  seen_attachments: HashSet<String>,
  attachments: Vec<(String, Option<String>, Option<String>)>,
  expected_user_msg_id: Option<String>,
  send_started_ms: u64,
  user_msg_acked: bool,
  user_msg_ack_ts: Option<u64>,
  last_event_id: Option<String>,
  assistant_msg_ids: Vec<String>,
  seen_running: bool,
  settled: bool,
  error_msg: Option<String>,
}

impl CueStreamAccumulator {
  fn record_event_id(&mut self, ev: &serde_json::Map<String, Value>, top_id: Option<&str>) {
    if let Some(eid) = ev
      .get("id")
      .and_then(|v| v.as_str())
      .or(top_id)
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      self.last_event_id = Some(eid.to_string());
    }
  }

  fn push_single_event(&mut self, ev: &serde_json::Map<String, Value>, top_id: Option<&str>) -> bool {
    let ev_type = ev.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let ev_ts = ev.get("timestamp").and_then(|v| v.as_u64());
    let awaiting_ack = self.expected_user_msg_id.is_some() && !self.user_msg_acked;
    let stale_before_send = self.send_started_ms > 0
      && ev_ts.is_some_and(|ts| ts < self.send_started_ms.saturating_sub(2_000));
    match ev_type {
      "chatDelta" => {
        if awaiting_ack || stale_before_send {
          return false;
        }
        if let (Some(ack_ts), Some(ts)) = (self.user_msg_ack_ts, ev_ts) {
          if ts < ack_ts {
            return false;
          }
        }
        let delta_id = ev.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if !delta_id.is_empty() && !self.seen_deltas.insert(delta_id.to_string()) {
          return false;
        }
        let sender = ev.get("sender").and_then(|v| v.as_str()).unwrap_or("assistant");
        if sender != "assistant" {
          return false;
        }
        let target_id = ev
          .get("targetEventId")
          .and_then(|v| v.as_str())
          .unwrap_or("_default")
          .to_string();
        let chunk = ev
          .get("delta")
          .and_then(|d| d.get("content"))
          .and_then(|c| c.as_str())
          .unwrap_or("");
        if chunk.is_empty() {
          return false;
        }
        self.seen_running = true;
        self.settled = false;
        if target_id != "_default" && !self.assistant_msg_ids.contains(&target_id) {
          self.assistant_msg_ids.push(target_id.clone());
        }
        if !self.streams.contains_key(&target_id) {
          self.active_order.push(target_id.clone());
        }
        self.streams.entry(target_id).or_default().push_str(chunk);
        true
      }
      "chat" => {
        let sender = ev.get("sender").and_then(|v| v.as_str()).unwrap_or("");
        if sender == "user" {
          let ev_id = ev.get("id").and_then(|v| v.as_str()).unwrap_or("");
          if self.expected_user_msg_id.as_deref() == Some(ev_id) && !ev_id.is_empty() {
            self.user_msg_acked = true;
            if let Some(ts) = ev_ts {
              self.user_msg_ack_ts = Some(ts);
            }
            self.record_event_id(ev, top_id);
          } else if !awaiting_ack && !stale_before_send {
            self.record_event_id(ev, top_id);
          }
          return false;
        }
        if awaiting_ack || stale_before_send || sender != "assistant" {
          return false;
        }
        self.record_event_id(ev, top_id);
        if ev.get("noRender").and_then(|v| v.as_bool()).unwrap_or(false)
          || ev.get("userCanceled").and_then(|v| v.as_bool()).unwrap_or(false)
          || ev.get("fromSnapshot").and_then(|v| v.as_bool()).unwrap_or(false)
        {
          return false;
        }
        if let (Some(ack_ts), Some(ts)) = (self.user_msg_ack_ts, ev_ts) {
          if ts < ack_ts {
            return false;
          }
        }
        let msg_id = ev
          .get("id")
          .and_then(|v| v.as_str())
          .or(top_id)
          .unwrap_or("_default")
          .to_string();
        let content = extract_event_content(ev);
        let mut changed = false;
        if !content.is_empty() {
          self.seen_running = true;
          self.settled = false;
          if msg_id != "_default" && !self.assistant_msg_ids.contains(&msg_id) {
            self.assistant_msg_ids.push(msg_id.clone());
          }
          if !self.streams.contains_key(&msg_id) {
            self.active_order.push(msg_id.clone());
          }
          let entry = self.streams.entry(msg_id).or_default();
          if content != entry.as_str() {
            *entry = content;
            changed = true;
          }
        }
        for (u, mime, name) in extract_event_attachments(ev) {
          if self.seen_attachments.insert(u.clone()) {
            self.settled = false;
            self.attachments.push((u, mime, name));
            changed = true;
          }
        }
        if let Some(err_type) = ev.get("errorType").and_then(|v| v.as_str()) {
          if !err_type.trim().is_empty() && self.error_msg.is_none() {
            self.error_msg = Some(format!("Cue 响应异常: {err_type}"));
          }
        }
        changed
      }
      "statusUpdate" => {
        if awaiting_ack || stale_before_send {
          return false;
        }
        self.record_event_id(ev, top_id);
        if ev.get("fromSnapshot").and_then(|v| v.as_bool()).unwrap_or(false) {
          return false;
        }
        let st = ev.get("agentStatus").and_then(|v| v.as_str()).unwrap_or("");
        if matches!(st, "running" | "thinking" | "working" | "pending") {
          self.seen_running = true;
          self.settled = false;
          return false;
        }
        if matches!(st, "stopped" | "error") {
          if let (Some(ack_ts), Some(ts)) = (self.user_msg_ack_ts, ev_ts) {
            if ts < ack_ts {
              return false;
            }
          }
          if st == "error" {
            let desc = ev
              .get("description")
              .and_then(|v| v.as_str())
              .unwrap_or("Cue 任务运行出错")
              .trim()
              .to_string();
            if !desc.is_empty() {
              self.error_msg = Some(desc);
            }
            self.settled = true;
            return true;
          }
          if self.seen_running
            || self.user_msg_acked
            || !self.streams.is_empty()
            || !self.attachments.is_empty()
          {
            self.settled = true;
            return true;
          }
          return false;
        }
        false
      }
      _ => false,
    }
  }

  pub fn push_frame(&mut self, json_payload: &Value, target_session_id: &str) -> bool {
    let Some(obj) = json_payload.as_object() else {
      return false;
    };
    if let Some(sid) = obj.get("sessionId").and_then(|v| v.as_str()) {
      if !sid.is_empty() && sid != target_session_id {
        return false;
      }
    }

    let top_type = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if top_type == "agent_error" {
      let msg = obj
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("Cue Agent 返回错误")
        .trim()
        .to_string();
      if !msg.is_empty() {
        self.error_msg = Some(msg);
      }
      self.settled = true;
      return true;
    }

    if top_type != "event" {
      return false;
    }

    let top_id = obj.get("id").and_then(|v| v.as_str());
    let Some(ev) = obj.get("event").and_then(|v| v.as_object()) else {
      return false;
    };
    let ev_type = ev.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if ev_type == "eventsNotifyEventsAfter" {
      let mut any_changed = false;
      if let Some(arr) = ev
        .get("events")
        .or_else(|| ev.get("items"))
        .and_then(|v| v.as_array())
      {
        for item in arr {
          let inner_obj = item
            .get("event")
            .and_then(|v| v.as_object())
            .or_else(|| item.as_object());
          if let Some(inner) = inner_obj {
            let inner_top_id = item.get("id").and_then(|v| v.as_str());
            if self.push_single_event(inner, inner_top_id) {
              any_changed = true;
            }
          }
        }
      }
      return any_changed;
    }
    self.push_single_event(ev, top_id)
  }

  pub fn combined_text(&self) -> String {
    let parts: Vec<&str> = self
      .active_order
      .iter()
      .filter_map(|id| self.streams.get(id))
      .map(|s| s.trim())
      .filter(|s| !s.is_empty())
      .collect();
    parts.join("\n\n")
  }
}

pub(crate) fn parse_socketio_event_payload(text: &str) -> Option<(&str, Value)> {
  let rest = text.strip_prefix("42")?;
  let json_start = rest.find('[')?;
  let arr = serde_json::from_str::<Vec<Value>>(&rest[json_start..]).ok()?;
  if arr.len() >= 2 {
    let ev_name = arr[0].as_str()?;
    let ev_box = match ev_name {
      "message" => ("message", arr[1].clone()),
      _ => return None,
    };
    return Some(ev_box);
  }
  None
}

type CueWsStream = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

fn cue_should_send_cookie(target_url: &str) -> bool {
  crate::protocol_client::is_provider_first_party_media_url(&crate::providers::ProviderId::cue(), target_url)
}

fn classify_cue_attachment_kind(
  url: &str,
  mime: Option<&str>,
  name: Option<&str>,
) -> &'static str {
  let classified = crate::protocol_client::classify_media_kind(url, mime, name);
  if classified != "file" {
    return classified;
  }
  let has_non_image_mime = mime
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .is_some_and(|m| !m.to_ascii_lowercase().starts_with("image/"));
  let path_low = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
  let name_low = name.unwrap_or("").trim().to_ascii_lowercase();
  let has_known_non_image_ext = [
    ".pdf", ".doc", ".docx", ".xls", ".xlsx", ".ppt", ".pptx", ".txt", ".md", ".csv",
    ".json", ".zip", ".tar", ".gz", ".tgz", ".7z", ".rar",
  ]
  .iter()
  .any(|ext| path_low.ends_with(ext) || name_low.ends_with(ext));
  if has_non_image_mime || has_known_non_image_ext {
    "file"
  } else {
    "image"
  }
}

pub async fn convert_attachments_to_media(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  text: &str,
  attachments: Vec<(String, Option<String>, Option<String>)>,
) -> Vec<GroupMediaAttachment> {
  let mut media: Vec<GroupMediaAttachment> = Vec::new();
  for (url, mut mime, name) in attachments {
    let kind = classify_cue_attachment_kind(&url, mime.as_deref(), name.as_deref());
    let final_url = if kind == "image" {
      let fetch_cookie = if cue_should_send_cookie(&url) {
        cookie_header
      } else {
        ""
      };
      fetch_media_as_data_url(
        proxy_url,
        &crate::providers::ProviderId::cue(),
        fetch_cookie,
        &url,
        mime.as_deref().unwrap_or("image/png"),
        12 * 1024 * 1024,
      )
      .await
      .unwrap_or_else(|| url.clone())
    } else {
      url.clone()
    };
    if mime.is_none() {
      if let Some(rest) = final_url.strip_prefix("data:") {
        if let Some((ct, _)) = rest.split_once(";base64,") {
          let ct = ct.trim();
          if !ct.is_empty() {
            mime = Some(ct.to_string());
          }
        }
      }
    }
    media.push(GroupMediaAttachment {
      kind: kind.to_string(),
      url: final_url,
      mime_type: mime,
      name,
      local_path: None,
      text_preview: None,
      size_bytes: None,
      sync_blob_sha256: None,
    });
  }
  for item in extract_markdown_media(text) {
    if !media.iter().any(|m| m.url == item.url) {
      media.push(item);
    }
  }
  media
}

async fn open_cue_socketio_ws(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  token: Option<&str>,
  timezone: Option<&str>,
  session_uid: &str,
  last_remote_event_id: Option<&str>,
) -> ProtocolOutcome<CueWsStream> {
  let mut ws_url = url::Url::parse(CUE_WS_URL).unwrap();
  {
    let tz = timezone
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .unwrap_or("Asia/Shanghai");
    let mut q = ws_url.query_pairs_mut();
    q.append_pair("EIO", "4");
    q.append_pair("transport", "websocket");
    q.append_pair("locale", "zh-CN");
    q.append_pair("tz", tz);
    q.append_pair("clientType", "web");
    q.append_pair("x-product-name", "manus-agents");
    q.append_pair("branch", "");
    q.append_pair("maxSessionSubscriptions", "16");
    q.append_pair("sessionViewUpdates", "1");
  }

  let mut req = match ws_url.as_str().into_client_request() {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("Cue WS 请求构造失败: {e}")),
  };
  {
    let headers = req.headers_mut();
    if let Ok(v) = HeaderValue::from_str(cookie_header) {
      headers.insert("Cookie", v);
    }
    headers.insert("Origin", HeaderValue::from_static(CUE_WEB_ORIGIN));
    headers.insert("User-Agent", HeaderValue::from_static(CUE_UA));
  }

  let tcp_stream = match crate::proxy_bridge::connect_proxied_tcp(proxy_url, "api.manus.im", 443).await
  {
    Ok(s) => s,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("Cue WS 代理连接失败: {e}")),
  };

  let (mut ws, _) = match tokio::time::timeout(
    Duration::from_secs(15),
    tokio_tungstenite::client_async_tls(req, tcp_stream),
  )
  .await
  {
    Ok(Ok(pair)) => pair,
    Ok(Err(e)) => return ProtocolOutcome::FallbackWebView(format!("Cue WS 握手失败: {e}")),
    Err(_) => return ProtocolOutcome::FallbackWebView("Cue WS 握手超时".to_string()),
  };

  let open_deadline = Instant::now() + Duration::from_secs(10);
  loop {
    let rem = open_deadline.saturating_duration_since(Instant::now());
    if rem.is_zero() {
      return ProtocolOutcome::FallbackWebView("Cue Engine.IO open 超时".to_string());
    }
    match tokio::time::timeout(rem, ws.next()).await {
      Ok(Some(Ok(Message::Text(t)))) => {
        if t.starts_with('0') {
          break;
        }
        if t == "2" {
          let _ = ws.send(Message::Text("3".into())).await;
        }
      }
      Ok(Some(Ok(Message::Ping(p)))) => {
        let _ = ws.send(Message::Pong(p)).await;
      }
      Ok(Some(Ok(_))) => continue,
      _ => return ProtocolOutcome::FallbackWebView("Cue Engine.IO open 读取失败".to_string()),
    }
  }

  let connect_pkt = if let Some(tok) = token {
    format!("40{}", serde_json::json!({ "token": tok }))
  } else {
    "40".to_string()
  };
  if ws.send(Message::Text(connect_pkt.into())).await.is_err() {
    return ProtocolOutcome::FallbackWebView("Cue Socket.IO CONNECT 发送失败".to_string());
  }

  let ack_deadline = Instant::now() + Duration::from_secs(10);
  loop {
    let rem = ack_deadline.saturating_duration_since(Instant::now());
    if rem.is_zero() {
      return ProtocolOutcome::FallbackWebView("Cue Socket.IO CONNECT 确认超时".to_string());
    }
    match tokio::time::timeout(rem, ws.next()).await {
      Ok(Some(Ok(Message::Text(t)))) => {
        if t == "2" {
          let _ = ws.send(Message::Text("3".into())).await;
          continue;
        }
        if t.starts_with("40") {
          break;
        }
        if t.starts_with("44") {
          return ProtocolOutcome::NeedsAuth(format!("Cue Socket.IO 鉴权失败: {t}"));
        }
      }
      Ok(Some(Ok(Message::Ping(p)))) => {
        let _ = ws.send(Message::Pong(p)).await;
      }
      Ok(Some(Ok(_))) => continue,
      _ => return ProtocolOutcome::FallbackWebView("Cue Socket.IO CONNECT Ack 失败".to_string()),
    }
  }

  let last_msg_id = last_remote_event_id
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or("new_session");
  let join_pkt = serde_json::json!([
    "message",
    {
      "id": gen_cue_id22(),
      "type": "join_session",
      "sessionId": session_uid,
      "lastMessageId": last_msg_id,
      "version": 2,
      "timestamp": now_ms()
    }
  ]);
  if ws
    .send(Message::Text(format!("42{join_pkt}").into()))
    .await
    .is_err()
  {
    return ProtocolOutcome::FallbackWebView("Cue join_session 发送失败".to_string());
  }

  ProtocolOutcome::Ok(ws)
}

pub async fn send_and_stream_reply(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  timezone: Option<&str>,
  prompt: &str,
  bound_thread_url: Option<&str>,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
) -> ProtocolOutcome<ProtocolReply> {
  match send_and_stream_reply_with_meta(
    proxy_url,
    cookie_header,
    timezone,
    prompt,
    bound_thread_url,
    None,
    progress_tx,
    None,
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

pub async fn send_and_stream_reply_with_meta(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  timezone: Option<&str>,
  prompt: &str,
  bound_thread_url: Option<&str>,
  last_remote_event_id: Option<&str>,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
  checkpoint: Option<SubmissionCheckpoint<'_, bool>>,
) -> ProtocolOutcome<CueSendResult> {
  if cookie_header.trim().is_empty() {
    return ProtocolOutcome::NeedsAuth("缺少 Cue 登录 Cookie".to_string());
  }
  let token = extract_cue_token(cookie_header);
  let client = match build_protocol_http_client(proxy_url, 25) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };

  let (session_uid, thread_url) =
    match resolve_session_uid(&client, cookie_header, token.as_deref(), bound_thread_url).await {
      ProtocolOutcome::Ok(pair) => pair,
      ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
      ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
      ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
    };
  let trace = std::env::var("MAAM_CUE_TRACE").as_deref() == Ok("1");
  if trace {
    eprintln!(
      "[cue-trace] session_uid={} thread_url={} token_len={}",
      session_uid,
      thread_url,
      token.as_deref().map_or(0, |s| s.len())
    );
  }

  let mut ws = match open_cue_socketio_ws(
    proxy_url,
    cookie_header,
    token.as_deref(),
    timezone,
    &session_uid,
    last_remote_event_id,
  )
  .await
  {
    ProtocolOutcome::Ok(s) => s,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  let msg_id = gen_cue_id22();
  let sent_at_ms = now_ms();
  let user_msg_pkt = serde_json::json!([
    "message",
    {
      "id": msg_id,
      "type": "user_message",
      "sessionId": session_uid,
      "timestamp": sent_at_ms,
      "agentVersion": "agent",
      "messageType": "text",
      "content": prompt
    }
  ]);
  if let Some(checkpoint) = checkpoint {
    if let Err(error) = checkpoint(true).await {
      return ProtocolOutcome::FallbackWebView(error);
    }
  }
  if ws
    .send(Message::Text(format!("42{user_msg_pkt}").into()))
    .await
    .is_err()
  {
    return ProtocolOutcome::FallbackWebView("Cue user_message 发送失败".to_string());
  }

  let mut acc = CueStreamAccumulator {
    expected_user_msg_id: Some(msg_id.clone()),
    send_started_ms: sent_at_ms,
    ..CueStreamAccumulator::default()
  };
  let total_deadline = Instant::now() + Duration::from_secs(600);
  let mut settle_grace_deadline: Option<Instant> = None;
  let mut last_activity = Instant::now();
  let mut last_emitted = String::new();

  loop {
    let now = Instant::now();
    if now >= total_deadline {
      break;
    }
    let step_timeout = if let Some(grace) = settle_grace_deadline {
      if now >= grace {
        break;
      }
      grace.saturating_duration_since(now)
    } else {
      total_deadline.saturating_duration_since(now).min(Duration::from_secs(30))
    };

    match tokio::time::timeout(step_timeout, ws.next()).await {
      Ok(Some(Ok(Message::Text(t)))) => {
        last_activity = Instant::now();
        if trace {
          eprintln!("[cue-trace] ws-in: {}", &t[..t.len().min(500)]);
        }
        if t == "2" {
          let _ = ws.send(Message::Text("3".into())).await;
          continue;
        }
        if let Some(("message", payload)) = parse_socketio_event_payload(&t) {
          let changed = acc.push_frame(&payload, &session_uid);
          if changed {
            let cur = acc.combined_text();
            if !cur.is_empty() && cur != last_emitted {
              last_emitted = cur.clone();
              if let Some(ref tx) = progress_tx {
                let _ = tx.send(cur);
              }
            }
          }
          if acc.settled {
            if settle_grace_deadline.is_none() {
              let cur = acc.combined_text();
              if cur.is_empty() && acc.attachments.is_empty() {
                settle_grace_deadline = Some(Instant::now() + Duration::from_millis(800));
              } else {
                settle_grace_deadline = Some(Instant::now() + Duration::from_millis(600));
              }
            }
          } else {
            settle_grace_deadline = None;
          }
        }
      }
      Ok(Some(Ok(Message::Ping(p)))) => {
        last_activity = Instant::now();
        let _ = ws.send(Message::Pong(p)).await;
      }
      Ok(Some(Ok(Message::Pong(_)))) => {
        last_activity = Instant::now();
        continue;
      }
      Ok(Some(Ok(Message::Close(_)))) | Ok(None) => break,
      Ok(Some(Ok(_))) => continue,
      Ok(Some(Err(_))) => break,
      Err(_) => {
        if settle_grace_deadline.is_some() {
          break;
        }
        if last_activity.elapsed() >= Duration::from_secs(90) {
          break;
        }
      }
    }
  }

  let _ = ws.close(None).await;

  let text = acc.combined_text();
  if text.is_empty() && acc.attachments.is_empty() {
    if let Some(err) = acc.error_msg {
      return ProtocolOutcome::FallbackWebView(err);
    }
    eprintln!(
      "[cue-ws] empty reply for session={} user_acked={} seen_running={} settled={}",
      session_uid, acc.user_msg_acked, acc.seen_running, acc.settled
    );
    return ProtocolOutcome::FallbackWebView("Cue 未返回有效回复".to_string());
  }

  let last_event_id = acc.last_event_id.clone();
  let assistant_remote_id = acc.assistant_msg_ids.last().cloned();
  let media = convert_attachments_to_media(proxy_url, cookie_header, &text, acc.attachments).await;

  ProtocolOutcome::Ok(CueSendResult {
    reply: ProtocolReply {
      text,
      media,
      thread_url: Some(thread_url),
    },
    last_event_id,
    user_remote_id: acc.expected_user_msg_id,
    assistant_remote_id,
  })
}

fn scan_session_view_node(
  node: &Value,
  msgs: &mut BTreeMap<String, CueRemoteMessage>,
  latest_event_id: &mut Option<String>,
  latest_ts: &mut u64,
  pending_parent: bool,
) {
  match node {
    Value::Array(arr) => {
      for item in arr {
        scan_session_view_node(item, msgs, latest_event_id, latest_ts, pending_parent);
      }
    }
    Value::Object(map) => {
      let msg_status = map
        .get("messageStatus")
        .and_then(|v| v.as_str())
        .unwrap_or("");
      let is_pending = pending_parent || msg_status == "pending";
      let ev_type = map.get("type").and_then(|v| v.as_str()).unwrap_or("");
      let ev_ts = map.get("timestamp").and_then(|v| v.as_u64()).unwrap_or(0);
      if let Some(id) = map
        .get("id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        if ev_type != "chatDelta" && ev_ts >= *latest_ts && ev_type != "" {
          *latest_ts = ev_ts;
          *latest_event_id = Some(id.to_string());
        }
      }
      if ev_type == "chat" && !is_pending {
        let sender = map.get("sender").and_then(|v| v.as_str()).unwrap_or("");
        let role = if sender == "user" {
          Some("user")
        } else if sender == "assistant" {
          Some("assistant")
        } else {
          None
        };
        let hidden = map.get("noRender").and_then(|v| v.as_bool()).unwrap_or(false)
          || map.get("userCanceled").and_then(|v| v.as_bool()).unwrap_or(false);
        if let (Some(role_str), Some(id)) = (
          role,
          map
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        ) {
          if !hidden {
            let content = extract_event_content(map);
            let attachments = extract_event_attachments(map);
            if !content.trim().is_empty() || !attachments.is_empty() {
              let replace = match msgs.get(id) {
                None => true,
                Some(prev) => {
                  content.len() > prev.content.len()
                    || attachments.len() > prev.attachments.len()
                    || ev_ts > prev.created_at_ms
                }
              };
              if replace {
                msgs.insert(
                  id.to_string(),
                  CueRemoteMessage {
                    id: id.to_string(),
                    role: role_str.to_string(),
                    content,
                    created_at_ms: ev_ts,
                    attachments,
                  },
                );
              }
            }
          }
        }
      }
      for (k, v) in map {
        if k == "turns" || k == "events" || k == "event" || k == "blocks" || k == "items" || k == "page" || k == "result" || k == "results" {
          scan_session_view_node(v, msgs, latest_event_id, latest_ts, is_pending);
        }
      }
    }
    _ => {}
  }
}

pub fn parse_session_view_messages(root: &Value) -> (Vec<CueRemoteMessage>, Option<String>) {
  let mut by_id: BTreeMap<String, CueRemoteMessage> = BTreeMap::new();
  let mut latest_event_id: Option<String> = None;
  let mut latest_ts: u64 = 0;
  scan_session_view_node(root, &mut by_id, &mut latest_event_id, &mut latest_ts, false);
  let mut list: Vec<CueRemoteMessage> = by_id.into_values().collect();
  list.sort_by(|a, b| {
    a.created_at_ms
      .cmp(&b.created_at_ms)
      .then_with(|| a.id.cmp(&b.id))
  });
  (list, latest_event_id)
}

pub async fn fetch_session_messages(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  bound_thread_url: Option<&str>,
) -> ProtocolOutcome<(String, String, Vec<CueRemoteMessage>, Option<String>)> {
  if cookie_header.trim().is_empty() {
    return ProtocolOutcome::NeedsAuth("缺少 Cue 登录 Cookie".to_string());
  }
  let token = extract_cue_token(cookie_header);
  let client = match build_protocol_http_client(proxy_url, 20) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };

  let (session_uid, thread_url) =
    match resolve_session_uid(&client, cookie_header, token.as_deref(), bound_thread_url).await {
      ProtocolOutcome::Ok(pair) => pair,
      ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
      ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
      ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
    };

  let mut last_err = None;
  for suffix in ["&layout=events", ""] {
    let url = format!(
      "{CUE_API_ORIGIN}/api/chat/getSessionView?sessionId={session_uid}&type=private{suffix}"
    );
    let resp = match client
      .get(&url)
      .headers(cue_rpc_headers(cookie_header, token.as_deref()))
      .send()
      .await
    {
      Ok(r) => r,
      Err(e) => {
        last_err = Some(format!("Cue 会话拉取失败: {e}"));
        continue;
      }
    };
    let status = resp.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
      return ProtocolOutcome::NeedsAuth(format!("Cue 登录已失效 (HTTP {})", status.as_u16()));
    }
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
      last_err = Some(format!("Cue getSessionView HTTP {}", status.as_u16()));
      continue;
    }
    let Ok(parsed) = serde_json::from_str::<Value>(&text) else {
      last_err = Some("Cue getSessionView JSON 无效".to_string());
      continue;
    };
    let (msgs, latest_event_id) = parse_session_view_messages(&parsed);
    if !msgs.is_empty() || suffix.is_empty() {
      return ProtocolOutcome::Ok((session_uid, thread_url, msgs, latest_event_id));
    }
  }

  ProtocolOutcome::FallbackWebView(last_err.unwrap_or_else(|| "Cue getSessionView 请求失败".to_string()))
}

#[allow(dead_code)]
pub enum CueListenerOutcome {
  Stopped,
  NeedsAuth(String),
  Disconnected(String),
}

pub async fn run_cue_session_listener(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  timezone: Option<&str>,
  bound_thread_url: Option<&str>,
  last_remote_event_id: Option<&str>,
  mut cancel_rx: tokio::sync::watch::Receiver<bool>,
  event_tx: tokio::sync::mpsc::UnboundedSender<(String, Option<String>, Vec<CueRemoteMessage>)>,
) -> CueListenerOutcome {
  if cookie_header.trim().is_empty() {
    return CueListenerOutcome::NeedsAuth("缺少 Cue 登录 Cookie".to_string());
  }
  let token = extract_cue_token(cookie_header);
  let client = match build_protocol_http_client(proxy_url, 20) {
    Ok(c) => c,
    Err(e) => return CueListenerOutcome::Disconnected(e),
  };

  let (session_uid, thread_url) =
    match resolve_session_uid(&client, cookie_header, token.as_deref(), bound_thread_url).await {
      ProtocolOutcome::Ok(pair) => pair,
      ProtocolOutcome::NeedsAuth(m) => return CueListenerOutcome::NeedsAuth(m),
      ProtocolOutcome::FallbackWebView(m) => return CueListenerOutcome::Disconnected(m),
      ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
    };

  let mut ws = match open_cue_socketio_ws(
    proxy_url,
    cookie_header,
    token.as_deref(),
    timezone,
    &session_uid,
    last_remote_event_id,
  )
  .await
  {
    ProtocolOutcome::Ok(s) => s,
    ProtocolOutcome::NeedsAuth(m) => return CueListenerOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return CueListenerOutcome::Disconnected(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  let mut acc = CueStreamAccumulator::default();
  let mut emitted_sigs: std::collections::HashMap<String, (usize, usize)> =
    std::collections::HashMap::new();
  let mut delta_ts: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
  let mut last_activity = Instant::now();

  loop {
    if *cancel_rx.borrow() {
      let _ = ws.close(None).await;
      return CueListenerOutcome::Stopped;
    }
    tokio::select! {
      _ = cancel_rx.changed() => {
        if *cancel_rx.borrow() {
          let _ = ws.close(None).await;
          return CueListenerOutcome::Stopped;
        }
      }
      frame = tokio::time::timeout(Duration::from_secs(35), ws.next()) => {
        match frame {
          Ok(Some(Ok(Message::Text(t)))) => {
            last_activity = Instant::now();
            if t == "2" {
              let _ = ws.send(Message::Text("3".into())).await;
              continue;
            }
            if let Some(("message", payload)) = parse_socketio_event_payload(&t) {
              let mut direct_msgs: BTreeMap<String, CueRemoteMessage> = BTreeMap::new();
              let mut latest_id = acc.last_event_id.clone();
              let mut latest_ts = 0u64;
              if let Some(sid) = payload.get("sessionId").and_then(|v| v.as_str()) {
                if !sid.is_empty() && sid != session_uid {
                  continue;
                }
              }
              if let Some(ev) = payload.get("event").and_then(|v| v.as_object()) {
                if ev.get("type").and_then(|v| v.as_str()) == Some("chatDelta") {
                  if let (Some(tid), Some(ts)) = (
                    ev.get("targetEventId").and_then(|v| v.as_str()),
                    ev.get("timestamp").and_then(|v| v.as_u64()),
                  ) {
                    delta_ts.entry(tid.to_string()).or_insert(ts);
                  }
                }
              }
              acc.push_frame(&payload, &session_uid);
              if let Some(id) = acc.last_event_id.as_ref() {
                latest_id = Some(id.clone());
              }
              scan_session_view_node(&payload, &mut direct_msgs, &mut latest_id, &mut latest_ts, false);

              let mut out_batch: Vec<CueRemoteMessage> = Vec::new();
              for (_, msg) in direct_msgs {
                if msg.role == "assistant" {
                  let sig = (msg.content.len(), msg.attachments.len());
                  if emitted_sigs.get(&msg.id) != Some(&sig) {
                    emitted_sigs.insert(msg.id.clone(), sig);
                    out_batch.push(msg);
                  }
                }
              }
              if acc.settled {
                for id in &acc.active_order {
                  if id == "_default" || emitted_sigs.contains_key(id) {
                    continue;
                  }
                  if let Some(txt) = acc.streams.get(id) {
                    let clean = txt.trim();
                    if !clean.is_empty() {
                      emitted_sigs.insert(id.clone(), (clean.len(), 0));
                      out_batch.push(CueRemoteMessage {
                        id: id.clone(),
                        role: "assistant".to_string(),
                        content: clean.to_string(),
                        created_at_ms: delta_ts.get(id).copied().unwrap_or_else(now_ms),
                        attachments: Vec::new(),
                      });
                    }
                  }
                }
                acc.streams.clear();
                acc.active_order.clear();
                acc.settled = false;
              }
              if !out_batch.is_empty() {
                if event_tx.send((thread_url.clone(), latest_id, out_batch)).is_err() {
                  let _ = ws.close(None).await;
                  return CueListenerOutcome::Stopped;
                }
              }
            }
          }
          Ok(Some(Ok(Message::Ping(p)))) => {
            last_activity = Instant::now();
            let _ = ws.send(Message::Pong(p)).await;
          }
          Ok(Some(Ok(Message::Pong(_)))) => {
            last_activity = Instant::now();
          }
          Ok(Some(Ok(Message::Close(_)))) | Ok(None) => {
            return CueListenerOutcome::Disconnected("Cue WS 已关闭".to_string());
          }
          Ok(Some(Ok(_))) => {}
          Ok(Some(Err(e))) => {
            return CueListenerOutcome::Disconnected(format!("Cue WS 读取出错: {e}"));
          }
          Err(_) => {
            if last_activity.elapsed() >= Duration::from_secs(90) {
              let _ = ws.close(None).await;
              return CueListenerOutcome::Disconnected("Cue WS 心跳超时".to_string());
            }
          }
        }
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn extract_event_attachments_field_variants() {
    let ev = serde_json::json!({
      "files": [{ "downloadUrl": "https://cdn.example.com/a.mp4", "fileName": "a.mp4", "mime_type": "video/mp4" }],
      "artifacts": [{ "url": "/files/b.pdf", "name": "b.pdf" }],
      "attachments": [{ "publicUrl": "https://cdn.example.com/a.mp4" }]
    });
    let out = extract_event_attachments(ev.as_object().unwrap());
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].1.as_deref(), Some("video/mp4"));
    assert_eq!(out[1].0, "https://cue.im/files/b.pdf");
  }

  #[test]
  fn extracts_session_id_cookie_and_uid_from_url() {
    assert_eq!(
      extract_cue_token("foo=1; cue_session_id=tok_cue%3D1; bar=2").as_deref(),
      Some("tok_cue=1")
    );
    assert_eq!(
      extract_cue_token("foo=1; session_id=tok_abc123; bar=2").as_deref(),
      Some("tok_abc123")
    );
    assert_eq!(
      extract_cue_callback_token(
        "cue://oauth/desktop-callback?token=tok_xyz&nonce=n123",
        Some("n123")
      )
      .unwrap(),
      "tok_xyz"
    );
    assert!(
      extract_cue_callback_token("cue://oauth/desktop-callback?token=tok_xyz&nonce=wrong", Some("n123")).is_err()
    );
    assert_eq!(
      extract_cue_token_from_input("eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.abc.def").as_deref(),
      Some("eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.abc.def")
    );
    assert_eq!(
      extract_session_uid_from_url("https://cue.im/chat/sess_987").as_deref(),
      Some("sess_987")
    );
    assert_eq!(
      extract_session_uid_from_url("sess_987").as_deref(),
      Some("sess_987")
    );
  }

  #[test]
  fn parses_socketio_message_and_accumulates_deltas() {
    let delta_pkt = r#"42["message",{"type":"event","sessionId":"s1","event":{"type":"chatDelta","id":"d1","targetEventId":"m1","sender":"assistant","delta":{"content":"Hello"}}}]"#;
    let (_, val1) = parse_socketio_event_payload(delta_pkt).unwrap();
    let delta_pkt2 = r#"42["message",{"type":"event","sessionId":"s1","event":{"type":"chatDelta","id":"d2","targetEventId":"m1","sender":"assistant","delta":{"content":" Cue"}}}]"#;
    let (_, val2) = parse_socketio_event_payload(delta_pkt2).unwrap();
    let done_pkt = r#"42["message",{"type":"event","sessionId":"s1","event":{"type":"statusUpdate","agentStatus":"stopped"}}]"#;
    let (_, val3) = parse_socketio_event_payload(done_pkt).unwrap();

    let mut acc = CueStreamAccumulator::default();
    assert!(acc.push_frame(&val1, "s1"));
    assert!(!acc.push_frame(&val1, "s1"));
    assert!(acc.push_frame(&val2, "s1"));
    assert_eq!(acc.combined_text(), "Hello Cue");
    assert!(acc.push_frame(&val3, "s1"));
    assert!(acc.settled);
  }

  #[test]
  fn ignores_waiting_snapshot_and_stale_status_updates() {
    let mut acc = CueStreamAccumulator {
      expected_user_msg_id: Some("u1".to_string()),
      ..CueStreamAccumulator::default()
    };
    let ack = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "chat", "id": "u1", "sender": "user", "timestamp": 2000, "content": "hi" }
    });
    assert!(!acc.push_frame(&ack, "s1"));
    assert!(acc.user_msg_acked);
    assert_eq!(acc.user_msg_ack_ts, Some(2000));

    let stale_stop = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "statusUpdate", "id": "st0", "agentStatus": "stopped", "timestamp": 1500 }
    });
    assert!(!acc.push_frame(&stale_stop, "s1"));
    assert!(!acc.settled);

    let snapshot_stop = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "statusUpdate", "id": "st1", "agentStatus": "stopped", "fromSnapshot": true, "timestamp": 2100 }
    });
    assert!(!acc.push_frame(&snapshot_stop, "s1"));
    assert!(!acc.settled);

    let waiting = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "statusUpdate", "id": "st2", "agentStatus": "waiting", "timestamp": 2200 }
    });
    assert!(!acc.push_frame(&waiting, "s1"));
    assert!(!acc.settled);

    let notify = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": {
        "type": "eventsNotifyEventsAfter",
        "events": [
          { "type": "chat", "id": "a1", "sender": "assistant", "timestamp": 2300, "content": "详细结果已送达" }
        ]
      }
    });
    assert!(acc.push_frame(&notify, "s1"));
    assert_eq!(acc.combined_text(), "详细结果已送达");

    let real_stop = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "statusUpdate", "id": "st3", "agentStatus": "stopped", "timestamp": 2400 }
    });
    assert!(acc.push_frame(&real_stop, "s1"));
    assert!(acc.settled);
    assert_eq!(acc.last_event_id.as_deref(), Some("st3"));
  }

  #[test]
  fn parses_session_view_events_and_turns_deduped_sorted() {
    let payload = serde_json::json!({
      "status": "ready",
      "events": [
        { "id": "m2", "type": "chat", "sender": "assistant", "timestamp": 200, "content": "还没完全整理完。" },
        { "id": "m2", "type": "chat", "sender": "assistant", "timestamp": 200, "content": "还没完全整理完。" },
        { "id": "m_hid", "type": "chat", "sender": "assistant", "timestamp": 250, "noRender": true, "content": "internal" },
        { "id": "m1", "type": "chat", "sender": "user", "timestamp": 100, "content": "看完了吗" }
      ],
      "turns": [
        {
          "events": [
            { "id": "m3", "type": "chat", "sender": "assistant", "timestamp": 300, "content": "整理完毕的详细结果" }
          ]
        }
      ]
    });
    let (msgs, latest) = parse_session_view_messages(&payload);
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[0].id, "m1");
    assert_eq!(msgs[1].id, "m2");
    assert_eq!(msgs[2].id, "m3");
    assert_eq!(latest.as_deref(), Some("m3"));
  }

  #[test]
  fn parses_list_agents_v2_profiles() {
    let payload = serde_json::json!({
      "agents": [
        {
          "uid": "ag-research",
          "sessionUid": "sess-research",
          "name": "调研助手",
          "description": "负责深挖资料",
          "isManus": false
        },
        {
          "uid": "ag-manus",
          "sessionUid": "sess-manus",
          "name": "Manus 主角",
          "isManus": true
        },
        {
          "uid": "ag-empty",
          "sessionUid": "   ",
          "name": "无效"
        }
      ]
    });
    let list = parse_cue_agents_list(&payload);
    assert_eq!(list.len(), 2);
    assert!(list[0].is_manus);
    assert_eq!(list[0].agent_uid, "ag-manus");
    assert_eq!(list[1].agent_uid, "ag-research");
    assert_eq!(list[1].description.as_deref(), Some("负责深挖资料"));
  }

  #[test]
  fn ignores_replayed_history_before_user_msg_ack() {
    let mut acc = CueStreamAccumulator {
      expected_user_msg_id: Some("u_new".to_string()),
      send_started_ms: 50_000,
      ..CueStreamAccumulator::default()
    };

    // Snapshot / history replay pushed right after join_session("new_session") before user_msg ack
    let replay = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": {
        "type": "eventsNotifyEventsAfter",
        "events": [
          { "type": "chat", "id": "old_a1", "sender": "assistant", "timestamp": 10_000, "content": "历史回复 A" },
          { "type": "chat", "id": "old_a2", "sender": "assistant", "timestamp": 20_000, "content": "历史回复 B" },
          { "type": "statusUpdate", "id": "old_st", "agentStatus": "stopped", "timestamp": 20_001 }
        ]
      }
    });
    assert!(!acc.push_frame(&replay, "s1"));
    assert_eq!(acc.combined_text(), "");
    assert!(!acc.settled);
    assert!(acc.last_event_id.is_none());

    // Actual ack of newly sent user message
    let ack = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "chat", "id": "u_new", "sender": "user", "timestamp": 50_100, "content": "你好" }
    });
    assert!(!acc.push_frame(&ack, "s1"));
    assert!(acc.user_msg_acked);

    // Current turn reply after ack
    let delta = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": {
        "type": "chatDelta",
        "id": "d_new",
        "targetEventId": "a_new",
        "sender": "assistant",
        "timestamp": 50_200,
        "delta": { "content": "新角色当前回复" }
      }
    });
    assert!(acc.push_frame(&delta, "s1"));
    assert_eq!(acc.combined_text(), "新角色当前回复");
  }

  #[test]
  fn cue_cookie_origin_and_attachment_kind_classification() {
    assert!(cue_should_send_cookie("https://api.manus.im/files/img.png"));
    assert!(cue_should_send_cookie("https://cue.im/assets/a.png"));
    assert!(cue_should_send_cookie("https://files.cue.ai/a.png"));
    assert!(!cue_should_send_cookie("https://s3.amazonaws.com/bucket/a.png?X-Amz-Signature=123"));

    assert_eq!(
      classify_cue_attachment_kind("https://cdn.example.com/signed-blob-no-ext", None, None),
      "image"
    );
    assert_eq!(
      classify_cue_attachment_kind("https://cdn.example.com/report.pdf", Some("application/pdf"), Some("report.pdf")),
      "document"
    );
    assert_eq!(
      classify_cue_attachment_kind("https://cdn.example.com/clip.mp4", Some("video/mp4"), Some("clip.mp4")),
      "video"
    );
  }
}
