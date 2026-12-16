use crate::platform::{new_reqwest_client_builder, ImportedCookieSpec};
use crate::protocol_client::{
  build_protocol_http_client, classify_media_kind, extract_markdown_media, ProtocolOutcome,
  ProtocolReply, CHROME_UA,
};
use crate::storage::{GroupMediaAttachment, QuotaDetail};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, CONTENT_TYPE, COOKIE, SET_COOKIE, USER_AGENT};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const XIAODOU_AID: &str = "1068172";
/// Web aid: imported login state is a web session; sending chat through
/// the Android aid/device_platform made the server reject it with
/// "Ineligible user" (0.8.9 live test). Web completion uses aid 497858
/// with samantha_web=1; msToken stays empty (forged values trip risk
/// control) and no a_bogus signature is fabricated.
const XIAODOU_WEB_AID: &str = "497858";
const XIAODOU_VERSION_CODE: &str = "16000040";
const XIAODOU_DEFAULT_BOT_ID: &str = "7234781073513644036";
const XIAODOU_LOCAL_CONV_ID: &str = "gateway_source_conversation:xiaodou_chat";
const XIAODOU_UA: &str = "com.larus.doubaom/16000040 (Linux; U; Android 14; zh_CN)";
const XIAODOU_API_ORIGIN: &str = "https://api-normal.doubao.com";
const XIAODOU_WEB_ORIGIN: &str = "https://www.doubao.com";
const XIAODOU_ACCOUNTS_ORIGIN: &str = "https://accounts.doubao.com";
const XIAODOU_PASSPORT_APP_KEY: &str = "2094abfcccefaeaffd24c622475fba10";

#[derive(Debug, Clone)]
pub struct XiaodouAccountStatus {
  #[allow(dead_code)]
  pub user_id: String,
  pub name: Option<String>,
  pub mobile: Option<String>,
  pub avatar_url: Option<String>,
  #[allow(dead_code)]
  pub bot_id: String,
  pub quota_text: Option<String>,
  pub quota_percent: Option<u8>,
  pub quota_detail: Option<QuotaDetail>,
}

/// 豆包登录会话 Cookie 名（按优先级）。sessionid 是 HttpOnly，
/// 部分导出工具只导出非 HttpOnly Cookie 时只剩 sid_guard / sid_ucp_v1 /
/// multi_sids 等同源会话标记，只认 sessionid/sid_tt/sessionid_ss 会误报
/// 「缺少登录 Cookie」。sid_guard 形如 token|时间戳|…，multi_sids 形如
/// uid:token|uid2:token2，取其中的 token 段。服务端仍会验活，
/// 放宽识别不会把假登录态当真。
const XIAODOU_SESSION_KEYS: &[&str] = &[
  "sessionid",
  "sid_tt",
  "sessionid_ss",
  "sid_ucp_v1",
  "ssid_ucp_v1",
  "sid_guard",
  "multi_sids",
  "session_id",
];

/// 豆包网页端登录票据（Gemini 核对 + 用户导出实见 d_ticket）。
/// 只作「有登录态」标记：其值与 sessionid 不是一回事，绝不能拿它
/// 冒充 sessionid 补齐三件套，导入时原样写入、服务端验活兜底。
const XIAODOU_TICKET_KEYS: &[&str] = &["d_ticket", "d_session_id"];

fn clean_session_value(raw: &str) -> Option<String> {
  let decoded = raw
    .trim()
    .trim_matches('"')
    .trim()
    .replace("%7C", "|")
    .replace("%7c", "|")
    .replace("%3A", ":")
    .replace("%3a", ":");
  // multi_sids: uid:token|uid2:token2 -> token；sid_guard: token|ts|.. -> token
  let first = decoded.split('|').next().unwrap_or("").trim();
  let token = match first.rsplit_once(':') {
    Some((uid, tok))
      if !uid.is_empty()
        && uid.bytes().all(|b| b.is_ascii_digit())
        && !tok.trim().is_empty() =>
    {
      tok.trim()
    }
    _ => first,
  };
  if token.is_empty()
    || token.eq_ignore_ascii_case("null")
    || token.eq_ignore_ascii_case("undefined")
  {
    None
  } else {
    Some(token.to_string())
  }
}

fn extract_session_by_keys(cookie_header: &str, keys: &[&str]) -> Option<String> {
  for key in keys {
    for part in cookie_header.split([';', '\n', '\r']) {
      let trimmed = part.trim().trim_start_matches("Cookie:").trim();
      if let Some((k, v)) = trimmed.split_once('=') {
        if k.trim().eq_ignore_ascii_case(key) {
          if let Some(val) = clean_session_value(v) {
            return Some(val);
          }
        }
      }
    }
  }
  None
}

/// 真会话 token（可同值补齐 sessionid/sid_tt/sessionid_ss 三件套）。
pub fn extract_xiaodou_canonical_session(cookie_header: &str) -> Option<String> {
  extract_session_by_keys(cookie_header, XIAODOU_SESSION_KEYS)
}

/// 有无登录态：真会话优先，其次 d_ticket/d_session_id 票据标记。
pub fn extract_xiaodou_session(cookie_header: &str) -> Option<String> {
  extract_xiaodou_canonical_session(cookie_header)
    .or_else(|| extract_session_by_keys(cookie_header, XIAODOU_TICKET_KEYS))
}

/// 已读到的 Cookie 名清单（只记名不记值），供「缺少登录 Cookie」报错定位：
/// 导出里到底有没有 sessionid，一眼能看清，不用再猜。
pub fn xiaodou_cookie_names(cookie_header: &str) -> Vec<String> {
  let mut names: Vec<String> = Vec::new();
  for part in cookie_header.split([';', '\n', '\r']) {
    if let Some((k, _)) = part.trim().split_once('=') {
      let name = k.trim().trim_start_matches("Cookie:").trim().to_string();
      if !name.is_empty() && !names.contains(&name) {
        names.push(name);
      }
    }
  }
  names.truncate(40);
  names
}

pub fn missing_xiaodou_session_message(cookie_header: &str) -> String {
  let names = xiaodou_cookie_names(cookie_header);
  if names.is_empty() {
    "缺少小豆（豆包）登录 Cookie（未读到任何 Cookie）".to_string()
  } else {
    format!(
      "缺少小豆（豆包）登录 Cookie（已读到 {} 个 Cookie 名：{}；导出里需含 sessionid 或 d_ticket，请确认 Chrome 已登录豆包后重新 Copy 全部 Cookie）",
      names.len(),
      names.join(",")
    )
  }
}

fn common_headers(cookie_header: &str, content_type: &str, accept: &str, ua: &str) -> HeaderMap {
  let mut h = HeaderMap::new();
  if let Ok(v) = HeaderValue::from_str(cookie_header) {
    h.insert(COOKIE, v);
  }
  if let Ok(v) = HeaderValue::from_str(content_type) {
    h.insert(CONTENT_TYPE, v);
  }
  if let Ok(v) = HeaderValue::from_str(accept) {
    h.insert(ACCEPT, v);
  }
  if let Ok(v) = HeaderValue::from_str(ua) {
    h.insert(USER_AGENT, v);
  }
  h.insert(
    HeaderName::from_static("agw-js-conv"),
    HeaderValue::from_static("str"),
  );
  h
}

fn im_headers(cookie_header: &str) -> HeaderMap {
  common_headers(
    cookie_header,
    "application/json; encoding=utf-8",
    "application/json",
    XIAODOU_UA,
  )
}

fn json_headers(cookie_header: &str, accept: &str) -> HeaderMap {
  common_headers(cookie_header, "application/json", accept, XIAODOU_UA)
}

fn web_headers(cookie_header: &str) -> HeaderMap {
  common_headers(cookie_header, "application/json", "application/json", CHROME_UA)
}

fn xiaodou_cookie_value(cookie_header: &str, name: &str) -> Option<String> {
  cookie_header.split(';').find_map(|pair| {
    let (k, v) = pair.trim().split_once('=')?;
    if k.trim() == name && !v.trim().is_empty() {
      Some(v.trim().to_string())
    } else {
      None
    }
  })
}

/// Web chat completion URL matching the imported web login state.
/// device_id/web_id come from the user's own cookies when present
/// (s_v_web_id / device_id); omitted otherwise rather than invented.
fn xiaodou_web_chat_url(cookie_header: &str) -> String {
  let mut url = format!(
    "{XIAODOU_WEB_ORIGIN}/chat/completion?aid={XIAODOU_WEB_AID}&samantha_web=1&msToken="
  );
  if let Some(device_id) = xiaodou_cookie_value(cookie_header, "device_id") {
    url.push_str(&format!("&device_id={device_id}"));
  }
  if let Some(web_id) = xiaodou_cookie_value(cookie_header, "s_v_web_id")
    .or_else(|| xiaodou_cookie_value(cookie_header, "web_id"))
  {
    url.push_str(&format!("&web_id={web_id}"));
  }
  url
}

fn web_chat_headers(cookie_header: &str) -> HeaderMap {
  let mut h = common_headers(cookie_header, "application/json", "text/event-stream", CHROME_UA);
  h.insert(
    HeaderName::from_static("origin"),
    HeaderValue::from_static(XIAODOU_WEB_ORIGIN),
  );
  h.insert(
    HeaderName::from_static("referer"),
    HeaderValue::from_static("https://www.doubao.com/chat/"),
  );
  h
}

fn parse_comma_int(raw: Option<&Value>) -> Option<u64> {
  let v = raw?;
  if let Some(n) = v.as_u64() {
    return Some(n);
  }
  let s = v.as_str()?.trim().replace(',', "");
  if s.is_empty() {
    return None;
  }
  s.parse::<u64>().ok()
}

fn format_unix_ms_date(ms: i64) -> Option<String> {
  if ms <= 0 {
    return None;
  }
  let secs = (ms / 1000) + 8 * 3600;
  let days = secs.div_euclid(86_400);
  let z = days + 719_468;
  let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
  let doe = z - era * 146_097;
  let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
  let y = yoe + era * 400;
  let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
  let mp = (5 * doy + 2) / 153;
  let d = doy - (153 * mp + 2) / 5 + 1;
  let m = mp + if mp < 10 { 3 } else { -9 };
  let year = y + if m <= 2 { 1 } else { 0 };
  Some(format!("{year:04}-{m:02}-{d:02}"))
}

fn first_window_end_ms(section: Option<&Value>) -> Option<i64> {
  let groups = section?.get("window_limit_groups")?.as_array()?;
  for g in groups {
    if let Some(limits) = g.get("window_limits").and_then(|v| v.as_array()) {
      for lim in limits {
        if let Some(ts) = lim.get("end_time").and_then(|v| v.as_i64()) {
          if ts > 0 {
            return Some(ts);
          }
        }
      }
    }
  }
  None
}

pub fn parse_quota_summary(
  val: &Value,
) -> (Option<String>, Option<u8>, Option<QuotaDetail>) {
  let Some(data) = val.get("data").filter(|v| v.is_object()) else {
    return (None, None, None);
  };

  let plan_name = data
    .get("current_subscription")
    .and_then(|s| s.get("display"))
    .and_then(|d| d.get("short_name").or_else(|| d.get("name")))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or("小豆额度")
    .to_string();

  let remaining_raw = data
    .get("quota_remaining_amount")
    .and_then(|v| {
      v.as_str()
        .map(|s| s.trim().to_string())
        .or_else(|| v.as_u64().map(|n| n.to_string()))
    })
    .filter(|s| !s.is_empty());
  let remaining_num = parse_comma_int(data.get("quota_remaining_amount"));

  let usage_arr = data
    .get("quota_blance_usage")
    .or_else(|| data.get("quota_balance_usage"))
    .and_then(|v| v.as_array());

  let mut primary_item: Option<&Value> = None;
  let mut extra_item: Option<&Value> = None;
  if let Some(arr) = usage_arr {
    for item in arr {
      let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("").trim();
      let cat = item.get("category").and_then(|v| v.as_i64()).unwrap_or(0);
      if primary_item.is_none() && (title == "套餐" || cat == 1) {
        primary_item = Some(item);
      } else if extra_item.is_none() && (title == "赠送" || (cat != 1 && !title.is_empty())) {
        extra_item = Some(item);
      }
    }
    if primary_item.is_none() {
      primary_item = arr.first();
    }
    if extra_item.is_none() && arr.len() > 1 {
      extra_item = arr.iter().find(|it| !std::ptr::eq(*it, primary_item.unwrap()));
    }
  }

  let primary_total_str = primary_item
    .and_then(|i| i.get("total_amount"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty());
  let primary_used_str = primary_item
    .and_then(|i| i.get("used_amount"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty());
  let primary_pct = primary_item
    .and_then(|i| i.get("used_percent"))
    .and_then(|v| v.as_u64())
    .map(|n| n.min(100) as u8);

  let extra_title = extra_item
    .and_then(|i| i.get("title"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(|s| format!("{s}额度"));
  let extra_total_str = extra_item
    .and_then(|i| i.get("total_amount"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty());
  let extra_used_str = extra_item
    .and_then(|i| i.get("used_amount"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty());
  let extra_pct = extra_item
    .and_then(|i| i.get("used_percent"))
    .and_then(|v| v.as_u64())
    .map(|n| n.min(100) as u8);

  let window_exhausted = data
    .get("window_limit_section")
    .and_then(|s| s.get("usage_exhausted"))
    .and_then(|v| v.as_bool())
    .unwrap_or(false);
  let incentive_exhausted = data
    .get("incentive_quota_section")
    .and_then(|s| s.get("usage_exhausted"))
    .and_then(|v| v.as_bool())
    .unwrap_or(false);
  let exhausted = remaining_num == Some(0) && (window_exhausted || incentive_exhausted);

  let end_date = first_window_end_ms(data.get("window_limit_section"))
    .or_else(|| first_window_end_ms(data.get("incentive_quota_section")))
    .and_then(format_unix_ms_date)
    .map(|d| format!("有效期至 {d}"));

  let total_sum: u64 = usage_arr
    .map(|arr| {
      arr
        .iter()
        .filter_map(|i| parse_comma_int(i.get("total_amount")))
        .sum()
    })
    .unwrap_or(0);
  let used_sum: u64 = usage_arr
    .map(|arr| {
      arr
        .iter()
        .filter_map(|i| parse_comma_int(i.get("used_amount")))
        .sum()
    })
    .unwrap_or(0);

  let computed_pct = if exhausted {
    Some(100)
  } else if total_sum > 0 {
    Some(((used_sum.saturating_mul(100)) / total_sum).min(100) as u8)
  } else {
    primary_pct
  };

  let quota_text = if exhausted {
    Some("已限额".to_string())
  } else if let Some(ref rem) = remaining_raw {
    Some(format!("剩余 {rem}"))
  } else {
    computed_pct.map(|p| format!("已用 {p}%"))
  };

  let plan_value = match (primary_used_str, primary_total_str) {
    (Some(u), Some(t)) => format!("已用 {u} / {t}"),
    _ => remaining_raw
      .as_ref()
      .map(|r| format!("剩余 {r}"))
      .unwrap_or_else(|| "正常".to_string()),
  };

  let extra_value = match (extra_used_str, extra_total_str) {
    (Some(u), Some(t)) => Some(format!("已用 {u} / {t}")),
    _ => None,
  };

  let detail = Some(QuotaDetail {
    plan_label: plan_name,
    plan_value,
    plan_subtext: end_date,
    plan_used_percent: primary_pct.or(computed_pct),
    extra_label: if extra_value.is_some() { extra_title } else { None },
    extra_value,
    extra_subtext: None,
    extra_used_percent: extra_pct,
  });

  (quota_text, computed_pct, detail)
}

async fn fetch_launch_bot_id(client: &reqwest::Client, cookie_header: &str) -> String {
  let url = format!("{XIAODOU_API_ORIGIN}/alice/user/launch/core?aid={XIAODOU_AID}");
  let Ok(resp) = client
    .post(url)
    .headers(json_headers(cookie_header, "application/json"))
    .json(&json!({}))
    .send()
    .await
  else {
    return XIAODOU_DEFAULT_BOT_ID.to_string();
  };
  let Ok(val) = resp.json::<Value>().await else {
    return XIAODOU_DEFAULT_BOT_ID.to_string();
  };
  val
    .get("data")
    .and_then(|d| d.get("assistant_bot_id"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or(XIAODOU_DEFAULT_BOT_ID)
    .to_string()
}

pub async fn fetch_account_status(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
) -> ProtocolOutcome<XiaodouAccountStatus> {
  if extract_xiaodou_session(cookie_header).is_none() {
    return ProtocolOutcome::NeedsAuth(missing_xiaodou_session_message(cookie_header));
  }
  let client = match build_protocol_http_client(proxy_url, 15) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };

  let info_url = format!("{XIAODOU_WEB_ORIGIN}/passport/account/info/v2/?aid={XIAODOU_AID}");
  let resp = match client
    .get(info_url)
    .headers(web_headers(cookie_header))
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("小豆身份校验请求失败: {e}")),
  };
  let status = resp.status().as_u16();
  if status == 401 {
    return ProtocolOutcome::NeedsAuth(format!("小豆登录态已失效 (HTTP {status})"));
  }
  if matches!(status, 403 | 429) || status >= 500 {
    return ProtocolOutcome::FallbackWebView(format!("小豆身份校验被限流/风控 (HTTP {status})，未判定登出"));
  }
  let info_val: Value = match resp.json().await {
    Ok(v) => v,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("解析小豆账户信息失败: {e}")),
  };

  let msg = info_val
    .get("message")
    .and_then(|v| v.as_str())
    .unwrap_or("");
  let data = info_val.get("data").unwrap_or(&Value::Null);
  let user_id = data
    .get("user_id_str")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .unwrap_or("")
    .to_string();
  if !msg.eq_ignore_ascii_case("success") || user_id.is_empty() {
    return ProtocolOutcome::NeedsAuth("小豆登录态已失效，请重新登录或导入 Cookie".to_string());
  }

  let name = data
    .get("screen_name")
    .or_else(|| data.get("name"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string);
  let mobile = data
    .get("mobile")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string);
  let avatar_url = data
    .get("avatar_url")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
    .map(ToString::to_string);

  let quota_url =
    format!("{XIAODOU_API_ORIGIN}/alice/commerce/sale/subscription/quota/summary/?aid={XIAODOU_AID}");
  let (bot_res, quota_res) = tokio::join!(
    fetch_launch_bot_id(&client, cookie_header),
    client
      .post(quota_url)
      .headers(json_headers(cookie_header, "application/json"))
      .json(&json!({}))
      .send()
  );

  let mut quota_text = None;
  let mut quota_percent = None;
  let mut quota_detail = None;
  if let Ok(q_resp) = quota_res {
    if q_resp.status().is_success() {
      if let Ok(q_val) = q_resp.json::<Value>().await {
        let code = q_val.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
        if code == 710012001 {
          return ProtocolOutcome::NeedsAuth("小豆会话已失效 (710012001)".to_string());
        }
        if code == 0 {
          let (qt, qp, qd) = parse_quota_summary(&q_val);
          quota_text = qt;
          quota_percent = qp;
          quota_detail = qd;
        }
      }
    }
  }

  ProtocolOutcome::Ok(XiaodouAccountStatus {
    user_id,
    name,
    mobile,
    avatar_url,
    bot_id: bot_res,
    quota_text,
    quota_percent,
    quota_detail,
  })
}

#[derive(Debug, Clone)]
struct RecentConvSnapshot {
  conversation_id: String,
  section_id: String,
  bot_id: String,
  messages: Vec<Value>,
}

async fn pull_recent_conv(
  client: &reqwest::Client,
  cookie_header: &str,
  limit: usize,
) -> ProtocolOutcome<RecentConvSnapshot> {
  let url = format!(
    "{XIAODOU_API_ORIGIN}/im/chain/recent_conv?aid={XIAODOU_AID}&device_platform=android&version_code={XIAODOU_VERSION_CODE}"
  );
  let body = json!({
    "cmd": 3200,
    "sequence_id": Uuid::new_v4().to_string(),
    "version": "1",
    "channel": 1,
    "uplink_body": {
      "pull_recent_conv_chain_uplink_body": {
        "limit": limit
      }
    }
  });
  let resp = match client
    .post(url)
    .headers(im_headers(cookie_header))
    .json(&body)
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("拉取小豆会话失败: {e}")),
  };
  let status = resp.status().as_u16();
  if status == 401 || status == 403 {
    return ProtocolOutcome::NeedsAuth(format!("小豆会话已失效 (HTTP {status})"));
  }
  let val: Value = match resp.json().await {
    Ok(v) => v,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("解析小豆会话响应失败: {e}")),
  };

  let status_code = val
    .get("status_code")
    .or_else(|| val.get("code"))
    .and_then(|v| v.as_i64())
    .unwrap_or(0);
  if status_code == 710012001 || status_code == 710012002 {
    return ProtocolOutcome::NeedsAuth(format!("小豆登录态已失效 ({status_code})"));
  }
  if status_code != 0 {
    let msg = val
      .get("status_message")
      .or_else(|| val.get("message"))
      .and_then(|v| v.as_str())
      .unwrap_or("拉取会话失败");
    return ProtocolOutcome::FallbackWebView(format!("小豆会话接口异常 ({status_code}): {msg}"));
  }

  let messages = val
    .get("downlink_body")
    .and_then(|d| d.get("pull_recent_conv_chain_downlink_body"))
    .and_then(|b| b.get("messages"))
    .and_then(|v| v.as_array())
    .cloned()
    .unwrap_or_default();

  let mut conv_id = String::new();
  let mut section_id = String::new();
  let mut bot_id = String::new();

  for msg in &messages {
    if conv_id.is_empty() {
      if let Some(c) = msg
        .get("conversation_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "0")
      {
        conv_id = c.to_string();
      }
    }
    if section_id.is_empty() {
      if let Some(s) = msg
        .get("section_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "0")
      {
        section_id = s.to_string();
      }
    }
    if bot_id.is_empty() && msg.get("user_type").and_then(|v| v.as_i64()) == Some(2) {
      if let Some(b) = msg
        .get("sender_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "0")
      {
        bot_id = b.to_string();
      }
    }
  }

  if bot_id.is_empty() {
    bot_id = fetch_launch_bot_id(client, cookie_header).await;
  }

  ProtocolOutcome::Ok(RecentConvSnapshot {
    conversation_id: conv_id,
    section_id,
    bot_id,
    messages,
  })
}

fn extract_text_from_blocks(blocks: &[Value]) -> String {
  let mut parts = Vec::new();
  for b in blocks {
    let btype = b.get("block_type").and_then(|v| v.as_i64()).unwrap_or(0);
    let content = b.get("content").unwrap_or(&Value::Null);
    if let Some(txt) = content
      .get("text_block")
      .and_then(|t| t.get("text"))
      .and_then(|v| v.as_str())
    {
      if !txt.is_empty() {
        parts.push(txt.to_string());
        continue;
      }
    }
    if let Some(code) = content
      .get("code_block")
      .and_then(|c| c.get("code"))
      .and_then(|v| v.as_str())
    {
      if !code.is_empty() {
        let lang = content
          .get("code_block")
          .and_then(|c| c.get("language"))
          .and_then(|v| v.as_str())
          .unwrap_or("");
        parts.push(format!("\n```{lang}\n{code}\n```\n"));
        continue;
      }
    }
    if btype == 10000 {
      if let Some(txt) = b.get("text").and_then(|v| v.as_str()) {
        if !txt.is_empty() {
          parts.push(txt.to_string());
          continue;
        }
      }
    }
    if let Some(s) = content.as_str() {
      let trimmed = s.trim();
      if trimmed.starts_with('{') {
        if let Ok(inner) = serde_json::from_str::<Value>(trimmed) {
          if let Some(code) = inner.get("code").and_then(|v| v.as_str()).filter(|c| !c.is_empty()) {
            let lang = inner
              .get("language")
              .and_then(|v| v.as_str())
              .unwrap_or("");
            parts.push(format!("\n```{lang}\n{code}\n```\n"));
          } else if let Some(t) = inner.get("text").and_then(|v| v.as_str()) {
            if !t.is_empty() {
              parts.push(t.to_string());
            }
          }
        }
      } else if !s.is_empty() {
        parts.push(s.to_string());
      }
    }
  }
  parts.concat()
}

fn extract_text_from_message_obj(msg: &Value) -> String {
  if let Some(blocks) = msg.get("content_block").and_then(|v| v.as_array()) {
    let txt = extract_text_from_blocks(blocks);
    if !txt.trim().is_empty() {
      return txt;
    }
  }
  if let Some(content_val) = msg.get("content") {
    if let Some(s) = content_val.as_str() {
      let trimmed = s.trim();
      if trimmed.starts_with('{') {
        if let Ok(inner) = serde_json::from_str::<Value>(trimmed) {
          if let Some(code) = inner.get("code").and_then(|v| v.as_str()).filter(|c| !c.is_empty()) {
            let lang = inner
              .get("language")
              .and_then(|v| v.as_str())
              .unwrap_or("");
            return format!("\n```{lang}\n{code}\n```\n");
          }
          if let Some(t) = inner.get("text").and_then(|v| v.as_str()) {
            if !t.is_empty() {
              return t.to_string();
            }
          }
        }
      } else if !trimmed.is_empty() {
        return trimmed.to_string();
      }
    } else if let Some(t) = content_val.get("text").and_then(|v| v.as_str()) {
      if !t.is_empty() {
        return t.to_string();
      }
    }
  }
  String::new()
}

#[derive(Debug, Default, Clone)]
struct XiaodouAccBlock {
  is_code: bool,
  language: String,
  content: String,
}

fn push_unique_xiaodou_media(
  out: &mut Vec<GroupMediaAttachment>,
  url: &str,
  kind: &str,
  mime_type: Option<String>,
  name: Option<String>,
) {
  let clean_url = url.trim();
  let low = clean_url.to_ascii_lowercase();
  let safe_data = low.starts_with("data:image/")
    || low.starts_with("data:video/")
    || low.starts_with("data:audio/")
    || low.starts_with("data:application/pdf");
  if !(low.starts_with("https://") || low.starts_with("http://") || safe_data) {
    return;
  }
  if let Some(existing) = out.iter_mut().find(|m| m.url == clean_url) {
    if existing.name.is_none() && name.is_some() {
      existing.name = name;
    }
    if existing.mime_type.is_none() && mime_type.is_some() {
      existing.mime_type = mime_type;
    }
    if existing.kind == "file" && kind != "file" {
      existing.kind = kind.to_string();
    }
    return;
  }
  if out.len() >= 16 {
    return;
  }
  out.push(GroupMediaAttachment {
    kind: kind.to_string(),
    url: clean_url.to_string(),
    mime_type,
    name,
    local_path: None,
    text_preview: None,
    size_bytes: None,
    sync_blob_sha256: None,
  });
}

fn first_nonempty_str<'a>(map: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
  for k in keys {
    if let Some(s) = map.get(*k).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
      return Some(s);
    }
  }
  None
}

pub(crate) fn collect_xiaodou_media_from_value(
  val: &Value,
  out: &mut Vec<GroupMediaAttachment>,
  depth: u8,
) {
  if depth > 10 || out.len() >= 16 {
    return;
  }
  match val {
    Value::String(s) => {
      let t = s.trim();
      if (t.starts_with('{') || t.starts_with('[')) && t.len() <= 200_000 {
        if let Ok(parsed) = serde_json::from_str::<Value>(t) {
          collect_xiaodou_media_from_value(&parsed, out, depth + 1);
        }
      }
    }
    Value::Array(arr) => {
      for item in arr {
        collect_xiaodou_media_from_value(item, out, depth + 1);
      }
    }
    Value::Object(map) => {
      let label = first_nonempty_str(map, &["file_name", "filename", "title", "name"])
        .map(ToString::to_string);
      let mime = first_nonempty_str(map, &["mime_type", "mimeType", "content_type"])
        .map(ToString::to_string);

      // Video URLs (highest priority over fallback poster images if same object, though both can be extracted carefully)
      for vkey in ["main_url", "video_url", "play_url", "backup_url", "videoUrl", "playUrl", "download_url", "downloadUrl"] {
        if let Some(u) = map.get(vkey).and_then(|v| v.as_str()) {
          push_unique_xiaodou_media(out, u, "video", mime.clone(), label.clone());
        }
      }

      // Image URLs (prefer original/raw over preview/thumb when inside same block)
      let raw_img_url = first_nonempty_str(
        map,
        &[
          "origin_image_url",
          "origin_url",
          "raw_url",
          "image_url",
        ],
      );
      let mut picked_image_ori = false;
      if let Some(u) = raw_img_url {
        push_unique_xiaodou_media(out, u, "image", mime.clone(), label.clone());
        picked_image_ori = true;
      } else {
        for subkey in ["image_ori", "image_raw", "image_preview"] {
          if let Some(sub_url) = map
            .get(subkey)
            .and_then(|v| v.get("url"))
            .and_then(|v| v.as_str())
          {
            push_unique_xiaodou_media(out, sub_url, "image", mime.clone(), label.clone());
            picked_image_ori = subkey != "image_preview";
            break;
          }
        }
      }

      // url_list arrays (Douyin-style image/video objects)
      if let Some(list) = map.get("url_list").and_then(|v| v.as_array()) {
        if let Some(u) = list.iter().find_map(|v| v.as_str()) {
          let kind = classify_media_kind(u, mime.as_deref(), label.as_deref());
          push_unique_xiaodou_media(out, u, kind, mime.clone(), label.clone());
        }
      }

      // Generic file / document URLs
      for fkey in ["file_url", "fileUrl", "publicUrl", "signed_url"] {
        if let Some(u) = map.get(fkey).and_then(|v| v.as_str()) {
          let kind = classify_media_kind(u, mime.as_deref(), label.as_deref());
          push_unique_xiaodou_media(out, u, kind, mime.clone(), label.clone());
        }
      }

      // Contextual `url` on explicit media/attachment containers (ignoring user/bot avatars and web citations)
      if let Some(u) = map.get("url").and_then(|v| v.as_str()) {
        let lower_u = u.trim().to_ascii_lowercase();
        let explicit_file_name = first_nonempty_str(map, &["file_name", "filename"]);
        let has_file_meta = explicit_file_name.is_some()
          || mime.is_some()
          || map.contains_key("file_size")
          || map.contains_key("size");
        let kind = classify_media_kind(u, mime.as_deref(), label.as_deref());
        if (has_file_meta || kind != "file")
          && !lower_u.contains("avatar")
          && !lower_u.contains("headimg")
        {
          push_unique_xiaodou_media(out, u, kind, mime.clone(), label.clone());
        }
      }

      for (k, v) in map {
        let kl = k.to_ascii_lowercase();
        if kl.contains("avatar")
          || kl.contains("icon")
          || kl.contains("logo")
          || (picked_image_ori
            && matches!(
              kl.as_str(),
              "image_preview" | "image_thumb" | "thumb_url" | "preview_url"
            ))
        {
          continue;
        }
        collect_xiaodou_media_from_value(v, out, depth + 1);
      }
    }
    _ => {}
  }
}

#[derive(Debug, Default)]
pub struct XiaodouSseAccumulator {
  pub question_id: Option<String>,
  pub conversation_id: Option<String>,
  block_order: Vec<String>,
  blocks: HashMap<String, XiaodouAccBlock>,
  full_text: String,
  pub media: Vec<GroupMediaAttachment>,
  pub finished: bool,
  pub error_code: Option<i64>,
  pub error_msg: Option<String>,
}

impl XiaodouSseAccumulator {
  pub fn new() -> Self {
    Self::default()
  }

  fn upsert_block_text(&mut self, block_id: &str, text: &str, overwrite: bool) {
    if text.is_empty() {
      return;
    }
    let key = if block_id.trim().is_empty() {
      "__default__".to_string()
    } else {
      block_id.trim().to_string()
    };
    if !self.block_order.contains(&key) {
      self.block_order.push(key.clone());
    }
    let entry = self.blocks.entry(key).or_default();
    if overwrite || entry.content.is_empty() {
      entry.content = text.to_string();
    } else if text.starts_with(entry.content.as_str()) && text.len() >= entry.content.len() {
      entry.content = text.to_string();
    } else {
      entry.content.push_str(text);
    }
  }

  fn upsert_code_block(&mut self, block_id: &str, lang: &str, code: &str, overwrite: bool) {
    if code.is_empty() && lang.trim().is_empty() {
      return;
    }
    let key = if block_id.trim().is_empty() {
      "__default__".to_string()
    } else {
      block_id.trim().to_string()
    };
    if !self.block_order.contains(&key) {
      self.block_order.push(key.clone());
    }
    let entry = self.blocks.entry(key).or_default();
    entry.is_code = true;
    if !lang.trim().is_empty() {
      entry.language = lang.trim().to_string();
    }
    if code.is_empty() {
      return;
    }
    if overwrite || entry.content.is_empty() {
      entry.content = code.to_string();
    } else if code.starts_with(entry.content.as_str()) && code.len() >= entry.content.len() {
      entry.content = code.to_string();
    } else {
      entry.content.push_str(code);
    }
  }

  pub fn combined_text(&self) -> String {
    if !self.full_text.trim().is_empty() {
      return self.full_text.trim().to_string();
    }
    let mut joined = String::new();
    for id in &self.block_order {
      let Some(block) = self.blocks.get(id) else {
        continue;
      };
      if block.content.is_empty() {
        continue;
      }
      if block.is_code {
        joined.push_str(&format!("\n```{}\n{}\n```\n", block.language, block.content));
      } else {
        joined.push_str(&block.content);
      }
    }
    joined.trim().to_string()
  }

  pub fn push_event(&mut self, event_name: &str, raw_data: &str) -> bool {
    let trimmed_ev = event_name.trim();
    if trimmed_ev == "SSE_HEARTBEAT"
      || trimmed_ev == "SSE_LOADING_STATE"
      || trimmed_ev == "STREAM_TIMEOUT_CONTROL"
    {
      return false;
    }
    if trimmed_ev == "SSE_REPLY_END" {
      self.finished = true;
      return false;
    }

    let trimmed_data = raw_data.trim();
    if trimmed_data.is_empty() {
      return false;
    }
    let Ok(val) = serde_json::from_str::<Value>(trimmed_data) else {
      if trimmed_ev == "STREAM_ERROR" || trimmed_ev == "gateway-error" {
        self.error_msg = Some(trimmed_data.to_string());
        self.finished = true;
      }
      return false;
    };

    if trimmed_ev == "SSE_ACK" {
      if let Some(qid) = val
        .get("query_list")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|q| q.get("question_id"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        self.question_id = Some(qid.to_string());
      }
      if let Some(cid) = val
        .get("ack_client_meta")
        .and_then(|m| m.get("conversation_id"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        self.conversation_id = Some(cid.to_string());
      }
      return false;
    }

    if trimmed_ev == "STREAM_ERROR" || trimmed_ev == "gateway-error" {
      self.error_code = val
        .get("error_code")
        .or_else(|| val.get("code"))
        .and_then(|v| v.as_i64());
      let msg = val
        .get("error_msg")
        .or_else(|| val.get("message"))
        .or_else(|| val.get("error_message"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("小豆流式回复失败")
        .to_string();
      self.error_msg = Some(msg);
      self.finished = true;
      return false;
    }

    let user_type = val
      .get("message")
      .and_then(|m| m.get("user_type"))
      .or_else(|| val.get("user_type"))
      .and_then(|v| v.as_i64());
    if user_type == Some(1) {
      return false;
    }

    let before = self.combined_text();

    if trimmed_ev == "FULL_MSG_NOTIFY" {
      let msg_obj = val.get("message").unwrap_or(&val);
      if msg_obj.get("user_type").and_then(|v| v.as_i64()) == Some(2)
        || user_type.is_none()
      {
        collect_xiaodou_media_from_value(msg_obj, &mut self.media, 0);
        let txt = extract_text_from_message_obj(msg_obj);
        if !txt.trim().is_empty() {
          self.full_text = txt;
        }
      }
      return self.combined_text() != before;
    }

    collect_xiaodou_media_from_value(&val, &mut self.media, 0);

    if let Some(patches) = val.get("patch_op").and_then(|v| v.as_array()) {
      for p in patches {
        let _patch_type = p.get("patch_type").and_then(|v| v.as_i64()).unwrap_or(0);
        let overwrite = false;
        let pv = p.get("patch_value").unwrap_or(&Value::Null);
        let top_block_id = p
          .get("patch_object")
          .and_then(|v| v.as_str())
          .unwrap_or("");

        if let Some(blocks) = pv.get("content_block").and_then(|v| v.as_array()) {
          for (idx, b) in blocks.iter().enumerate() {
            let bid = b
              .get("block_id")
              .and_then(|v| v.as_str())
              .filter(|s| !s.is_empty())
              .map(ToString::to_string)
              .unwrap_or_else(|| format!("block_{idx}"));
            let b_content = b.get("content").unwrap_or(&Value::Null);
            if let Some(cb) = b_content.get("code_block").or_else(|| b.get("code_block")) {
              let lang = cb.get("language").and_then(|v| v.as_str()).unwrap_or("");
              let code = cb.get("code").and_then(|v| v.as_str()).unwrap_or("");
              self.upsert_code_block(&bid, lang, code, overwrite);
            } else if let Some(s) = b_content.as_str().map(str::trim).filter(|s| s.starts_with('{')) {
              if let Ok(j) = serde_json::from_str::<Value>(s) {
                if let Some(code) = j.get("code").and_then(|v| v.as_str()) {
                  let lang = j.get("language").and_then(|v| v.as_str()).unwrap_or("");
                  self.upsert_code_block(&bid, lang, code, overwrite);
                  continue;
                }
              }
              let txt = extract_text_from_blocks(std::slice::from_ref(b));
              if !txt.is_empty() {
                self.upsert_block_text(&bid, &txt, overwrite);
              }
            } else {
              let txt = extract_text_from_blocks(std::slice::from_ref(b));
              if !txt.is_empty() {
                self.upsert_block_text(&bid, &txt, overwrite);
              }
            }
          }
        }
        if let Some(txt) = pv
          .get("text_block")
          .and_then(|t| t.get("text"))
          .and_then(|v| v.as_str())
        {
          self.upsert_block_text(top_block_id, txt, overwrite);
        }
        if let Some(cb) = pv.get("code_block") {
          let lang = cb.get("language").and_then(|v| v.as_str()).unwrap_or("");
          let code = cb.get("code").and_then(|v| v.as_str()).unwrap_or("");
          self.upsert_code_block(top_block_id, lang, code, overwrite);
        }
        if let Some(content_val) = pv.get("content") {
          if let Some(s) = content_val.as_str() {
            if s.trim_start().starts_with('{') {
              if let Ok(j) = serde_json::from_str::<Value>(s) {
                if let Some(code) = j.get("code").and_then(|v| v.as_str()) {
                  let lang = j.get("language").and_then(|v| v.as_str()).unwrap_or("");
                  self.upsert_code_block(top_block_id, lang, code, overwrite);
                } else if let Some(t) = j.get("text").and_then(|v| v.as_str()).filter(|t| !t.is_empty()) {
                  self.upsert_block_text(top_block_id, t, overwrite);
                }
              }
            } else if !s.is_empty() {
              self.upsert_block_text(top_block_id, s, overwrite);
            }
          } else if let Some(cb) = content_val.get("code_block") {
            let lang = cb.get("language").and_then(|v| v.as_str()).unwrap_or("");
            let code = cb.get("code").and_then(|v| v.as_str()).unwrap_or("");
            self.upsert_code_block(top_block_id, lang, code, overwrite);
          } else if let Some(t) = content_val
            .get("text_block")
            .and_then(|tb| tb.get("text"))
            .and_then(|v| v.as_str())
          {
            self.upsert_block_text(top_block_id, t, overwrite);
          } else if let Some(t) = content_val.get("content").and_then(|v| v.as_str()) {
            self.upsert_block_text(top_block_id, t, overwrite);
          }
        }
      }
    }

    if let Some(msg_obj) = val.get("message") {
      if msg_obj.get("user_type").and_then(|v| v.as_i64()) != Some(1) {
        let txt = extract_text_from_message_obj(msg_obj);
        if !txt.trim().is_empty() {
          self.upsert_block_text("message", &txt, true);
        }
      }
    }

    if let Some(blocks) = val.get("content_block").and_then(|v| v.as_array()) {
      let txt = extract_text_from_blocks(blocks);
      if !txt.is_empty() {
        self.upsert_block_text("root_blocks", &txt, true);
      }
    }

    self.combined_text() != before
  }
}

fn find_assistant_reply_in_recent(
  messages: &[Value],
  question_id: Option<&str>,
  started_sec: i64,
) -> Option<(String, Vec<GroupMediaAttachment>)> {
  for msg in messages {
    if msg.get("user_type").and_then(|v| v.as_i64()) != Some(2) {
      continue;
    }
    let reply_id = msg.get("reply_id").and_then(|v| v.as_str()).unwrap_or("");
    let create_time = msg.get("create_time").and_then(|v| v.as_i64()).unwrap_or(0);
    let matches_qid = question_id.is_some_and(|q| !q.is_empty() && reply_id == q);
    let matches_time = create_time >= started_sec.saturating_sub(2);
    if matches_qid || matches_time {
      let txt = extract_text_from_message_obj(msg);
      let mut recent_media = Vec::new();
      collect_xiaodou_media_from_value(msg, &mut recent_media, 0);
      if !txt.trim().is_empty() || !recent_media.is_empty() {
        return Some((txt.trim().to_string(), recent_media));
      }
    }
  }
  None
}

pub async fn send_and_stream_reply(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  prompt: &str,
  clear_context: bool,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
  checkpoint: Option<crate::protocol_client::SubmissionCheckpoint<'_, bool>>,
) -> ProtocolOutcome<ProtocolReply> {
  if extract_xiaodou_session(cookie_header).is_none() {
    return ProtocolOutcome::NeedsAuth(missing_xiaodou_session_message(cookie_header));
  }
  let client = match build_protocol_http_client(proxy_url, 120) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };

  let conv = match pull_recent_conv(&client, cookie_header, 10).await {
    ProtocolOutcome::Ok(c) => c,
    ProtocolOutcome::NeedsAuth(msg) => return ProtocolOutcome::NeedsAuth(msg),
    ProtocolOutcome::FallbackWebView(err) => return ProtocolOutcome::FallbackWebView(err),
    ProtocolOutcome::NeedsApproval { .. } => {
      return ProtocolOutcome::FallbackWebView("意外的审批状态".to_string());
    }
  };

  let now_ms = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_millis() as i64)
    .unwrap_or(0);
  let started_sec = now_ms / 1000;
  let local_msg_id = Uuid::new_v4().to_string().to_uppercase();
  let block_id = Uuid::new_v4().to_string();

  let mut client_meta = serde_json::Map::new();
  client_meta.insert(
    "local_conversation_id".to_string(),
    json!(XIAODOU_LOCAL_CONV_ID),
  );
  client_meta.insert("bot_id".to_string(), json!(conv.bot_id));
  if !conv.conversation_id.is_empty() {
    client_meta.insert("conversation_id".to_string(), json!(conv.conversation_id));
  }
  if !conv.section_id.is_empty() {
    client_meta.insert("last_section_id".to_string(), json!(conv.section_id));
    client_meta.insert("section_id".to_string(), json!(conv.section_id));
  }

  let body = json!({
    "client_meta": Value::Object(client_meta),
    "messages": [{
      "local_message_id": local_msg_id,
      "content_block": [{
        "block_type": 10000,
        "content": { "text_block": { "text": prompt } },
        "block_id": block_id,
        "parent_id": "",
        "meta_info": [],
        "append_fields": []
      }],
      "message_status": 0
    }],
    "option": {
      "send_message_scene": "keyboard",
      "create_time_ms": now_ms,
      "is_audio": false,
      "answer_with_suggest": false,
      "agent_mode": 1,
      "tts_switch": false,
      "need_deep_think": 0,
      "click_clear_context": clear_context,
      "from_suggest": false,
      "is_regen": false,
      "is_replace": false,
      "disable_sse_cache": false,
      "resend_for_regen": false,
      "scene_type": 0,
      "unique_key": local_msg_id,
      "need_create_conversation": conv.conversation_id.is_empty(),
      "conversation_init_option": {}
    },
    "ext": {
      "client_report_scene": "gui"
    }
  });

  let chat_url = xiaodou_web_chat_url(cookie_header);
  if let Some(checkpoint) = checkpoint {
    if let Err(error) = checkpoint(true).await {
      return ProtocolOutcome::FallbackWebView(error);
    }
  }
  let mut resp = match client
    .post(chat_url)
    .headers(web_chat_headers(cookie_header))
    .json(&body)
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("发送小豆消息失败: {e}")),
  };

  let status = resp.status().as_u16();
  if matches!(status, 400 | 401 | 403 | 404 | 422 | 429) {
    if let Some(checkpoint) = checkpoint {
      if let Err(error) = checkpoint(false).await {
        return ProtocolOutcome::FallbackWebView(error);
      }
    }
  }
  if status == 401 || status == 403 {
    return ProtocolOutcome::NeedsAuth(format!("小豆登录已过期 (HTTP {status})"));
  }
  if status >= 400 {
    let err_body = resp.text().await.unwrap_or_default();
    if err_body.contains("710012001") {
      return ProtocolOutcome::NeedsAuth("小豆登录态已失效 (710012001)".to_string());
    }
    return ProtocolOutcome::FallbackWebView(format!(
      "小豆对话请求异常 (HTTP {status}): {}",
      err_body.chars().take(180).collect::<String>()
    ));
  }

  let mut acc = XiaodouSseAccumulator::new();
  let mut line_buf = Vec::<u8>::new();
  let mut cur_event = String::new();
  let mut cur_data_lines = Vec::<String>::new();

  let flush_frame = |ev: &mut String,
                     data_lines: &mut Vec<String>,
                     acc: &mut XiaodouSseAccumulator,
                     tx: &Option<tokio::sync::mpsc::UnboundedSender<String>>| {
    if data_lines.is_empty() && ev.is_empty() {
      return;
    }
    let data = data_lines.join("\n");
    let changed = acc.push_event(ev, &data);
    if changed {
      if let Some(sender) = tx {
        let cur = acc.combined_text();
        if !cur.is_empty() {
          let _ = sender.send(cur);
        }
      }
    }
    ev.clear();
    data_lines.clear();
  };

  loop {
    match resp.chunk().await {
      Ok(Some(bytes)) => {
        for &b in bytes.iter() {
          if b == b'\n' {
            if line_buf.last() == Some(&b'\r') {
              line_buf.pop();
            }
            let line = String::from_utf8_lossy(&line_buf).to_string();
            line_buf.clear();
            if line.is_empty() {
              flush_frame(&mut cur_event, &mut cur_data_lines, &mut acc, &progress_tx);
            } else if let Some(rest) = line.strip_prefix("event:") {
              cur_event = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("data:") {
              cur_data_lines.push(rest.trim_start().to_string());
            }
          } else if line_buf.len() < 4 * 1024 * 1024 {
            line_buf.push(b);
          } else {
            line_buf.clear();
          }
        }
        if acc.finished {
          break;
        }
      }
      Ok(None) => break,
      Err(e) => {
        if acc.combined_text().is_empty() {
          return ProtocolOutcome::FallbackWebView(format!("读取小豆流式响应失败: {e}"));
        }
        break;
      }
    }
  }
  if !line_buf.is_empty() {
    let line = String::from_utf8_lossy(&line_buf).to_string();
    if let Some(rest) = line.strip_prefix("data:") {
      cur_data_lines.push(rest.trim_start().to_string());
    }
  }
  flush_frame(&mut cur_event, &mut cur_data_lines, &mut acc, &progress_tx);

  if let Some(code) = acc.error_code {
    if code == 710012001 || code == 710012002 {
      return ProtocolOutcome::NeedsAuth(format!("小豆登录态已失效 ({code})"));
    }
  }
  if let Some(ref err_msg) = acc.error_msg {
    if acc.combined_text().is_empty() {
      if err_msg.to_ascii_lowercase().contains("ineligible") {
        return ProtocolOutcome::FallbackWebView(format!(
          "豆包拒绝了该请求（{err_msg}）：网页登录态与接口不匹配或账号受限，请在 Chrome 豆包网页确认能正常对话后重新导入 Cookie"
        ));
      }
      return ProtocolOutcome::FallbackWebView(err_msg.clone());
    }
  }

  let mut final_text = acc.combined_text();
  let mut collected_media = acc.media;
  if final_text.is_empty() {
    for _ in 0..3 {
      tokio::time::sleep(Duration::from_secs(1)).await;
      if let ProtocolOutcome::Ok(snap) = pull_recent_conv(&client, cookie_header, 6).await {
        if let Some((found_txt, found_media)) =
          find_assistant_reply_in_recent(&snap.messages, acc.question_id.as_deref(), started_sec)
        {
          if !found_txt.is_empty() {
            final_text = found_txt;
          }
          for item in found_media {
            if !collected_media.iter().any(|m| m.url == item.url) {
              collected_media.push(item);
            }
          }
          break;
        }
      }
    }
  }

  for item in extract_markdown_media(&final_text) {
    if !collected_media.iter().any(|m| m.url == item.url) {
      collected_media.push(item);
    }
  }

  if final_text.is_empty() && collected_media.is_empty() {
    return ProtocolOutcome::FallbackWebView("小豆未返回有效文本内容".to_string());
  }

  let final_conv_id = acc
    .conversation_id
    .filter(|s| !s.is_empty())
    .unwrap_or(conv.conversation_id);
  let thread_url = if final_conv_id.is_empty() {
    None
  } else {
    Some(format!("{XIAODOU_WEB_ORIGIN}/chat/{final_conv_id}"))
  };

  ProtocolOutcome::Ok(ProtocolReply {
    text: final_text,
    media: collected_media,
    thread_url,
  })
}

#[derive(Debug, Clone)]
pub struct XiaodouQrSession {
  pub token: String,
  pub qr_data_url: String,
  pub expire_time: i64,
}

#[derive(Debug, Clone)]
pub enum XiaodouQrPollOutcome {
  New,
  Scanned,
  Confirmed { cookies: Vec<ImportedCookieSpec> },
  Expired,
  Refused,
  Error(String),
}

fn normalize_qr_data_url(raw: &str) -> String {
  let trimmed = raw.trim();
  if trimmed.starts_with("data:image/") {
    trimmed.to_string()
  } else {
    format!("data:image/png;base64,{trimmed}")
  }
}

fn build_qr_http_client(proxy_url: Option<&url::Url>) -> Result<reqwest::Client, String> {
  let mut builder = new_reqwest_client_builder()
    .connect_timeout(Duration::from_secs(10))
    .timeout(Duration::from_secs(15))
    .redirect(reqwest::redirect::Policy::none());
  if let Some(upstream) = proxy_url {
    let effective = crate::proxy_bridge::resolve_local_http_proxy(upstream)?;
    let proxy = reqwest::Proxy::all(effective.as_str())
      .map_err(|e| format!("构造扫码代理失败: {e}"))?;
    builder = builder.proxy(proxy);
  } else {
    // 豆包是国内站：未给账号配代理时强制直连，不吃系统代理
    // （用户开着节点工具时系统代理会把豆包请求绕到国外，触发 2156 风控）。
    builder = builder.no_proxy();
  }
  builder
    .build()
    .map_err(|e| format!("初始化扫码客户端失败: {e}"))
}

fn is_allowed_passport_host(host: &str) -> bool {
  let h = host.to_ascii_lowercase();
  h == "doubao.com"
    || h.ends_with(".doubao.com")
    || h == "bytedance.com"
    || h.ends_with(".bytedance.com")
    || h == "snssdk.com"
    || h.ends_with(".snssdk.com")
}

pub fn parse_set_cookie_header(raw: &str, default_domain: &str) -> Option<ImportedCookieSpec> {
  let mut parts = raw.split(';');
  let first = parts.next()?.trim();
  let (name_raw, val_raw) = first.split_once('=')?;
  let name = name_raw.trim().to_string();
  let value = val_raw.trim().to_string();
  if name.is_empty() {
    return None;
  }

  let mut domain = default_domain.trim().to_ascii_lowercase();
  let mut path = "/".to_string();
  let mut secure = false;
  let mut http_only = false;
  let mut same_site = None;
  let mut max_age_secs = None;
  let mut deleted = false;

  for attr in parts {
    let a = attr.trim();
    if a.is_empty() {
      continue;
    }
    if let Some((k, v)) = a.split_once('=') {
      let key = k.trim().to_ascii_lowercase();
      let val = v.trim();
      match key.as_str() {
        "domain" => {
          let clean = val.trim_start_matches('.').to_ascii_lowercase();
          if !clean.is_empty() {
            domain = if val.starts_with('.') {
              format!(".{clean}")
            } else {
              clean
            };
          }
        }
        "path" => {
          if !val.is_empty() {
            path = val.to_string();
          }
        }
        "max-age" => {
          if let Ok(n) = val.parse::<i64>() {
            if n <= 0 {
              deleted = true;
            } else {
              max_age_secs = Some(n);
            }
          }
        }
        "samesite" => {
          let low = val.to_ascii_lowercase();
          same_site = match low.as_str() {
            "lax" => Some("lax".to_string()),
            "strict" => Some("strict".to_string()),
            "none" => Some("none".to_string()),
            _ => None,
          };
        }
        _ => {}
      }
    } else {
      match a.to_ascii_lowercase().as_str() {
        "secure" => secure = true,
        "httponly" => http_only = true,
        _ => {}
      }
    }
  }

  let bare_domain = domain.trim_start_matches('.');
  if deleted || (value.is_empty() && max_age_secs.is_none()) || !is_allowed_passport_host(bare_domain) {
    return None;
  }

  Some(ImportedCookieSpec {
    name,
    value,
    domain,
    path,
    secure,
    http_only,
    same_site,
    max_age_secs,
  })
}

fn collect_set_cookies(headers: &HeaderMap, default_host: &str, out: &mut BTreeMap<(String, String), ImportedCookieSpec>) {
  for val in headers.get_all(SET_COOKIE) {
    if let Ok(raw) = val.to_str() {
      if let Some(spec) = parse_set_cookie_header(raw, default_host) {
        let key = (spec.name.clone(), spec.domain.clone());
        out.insert(key, spec);
      }
    }
  }
}

fn cookie_map_to_header(map: &BTreeMap<(String, String), ImportedCookieSpec>) -> String {
  let mut by_name = BTreeMap::<String, String>::new();
  for spec in map.values() {
    by_name.insert(spec.name.clone(), spec.value.clone());
  }
  by_name
    .into_iter()
    .map(|(k, v)| format!("{k}={v}"))
    .collect::<Vec<_>>()
    .join("; ")
}

fn map_qr_status(status_val: &Value) -> &'static str {
  if let Some(s) = status_val.as_str() {
    match s.trim().to_ascii_lowercase().as_str() {
      "new" | "1" => "new",
      "scanned" | "2" => "scanned",
      "confirmed" | "3" => "confirmed",
      "refused" | "cancel" | "4" => "refused",
      "expired" | "5" => "expired",
      _ => "unknown",
    }
  } else if let Some(n) = status_val.as_i64() {
    match n {
      1 => "new",
      2 => "scanned",
      3 => "confirmed",
      4 => "refused",
      5 => "expired",
      _ => "unknown",
    }
  } else {
    "unknown"
  }
}

pub async fn create_qr_login(proxy_url: Option<&url::Url>) -> Result<XiaodouQrSession, String> {
  let client = build_qr_http_client(proxy_url)?;
  let endpoints = [
    (
      format!("{XIAODOU_API_ORIGIN}/passport/mobile/get_qrcode/?aid={XIAODOU_AID}&service=https%3A%2F%2Fwww.doubao.com&next=https%3A%2F%2Fwww.doubao.com"),
      XIAODOU_UA,
    ),
    (
      format!("{XIAODOU_WEB_ORIGIN}/passport/web/get_qrcode/?aid=497858&service=https%3A%2F%2Fwww.doubao.com&next=https%3A%2F%2Fwww.doubao.com&account_sdk_source=web"),
      CHROME_UA,
    ),
  ];

  let mut last_err = String::new();
  for (url, ua) in endpoints {
    let resp = match client
      .get(&url)
      .header(USER_AGENT, ua)
      .header(ACCEPT, "application/json")
      .header("Referer", "https://www.doubao.com/")
      .send()
      .await
    {
      Ok(r) => r,
      Err(e) => {
        last_err = format!("请求小豆二维码失败: {e}");
        continue;
      }
    };
    let Ok(val) = resp.json::<Value>().await else {
      last_err = "解析小豆二维码响应失败".to_string();
      continue;
    };
    let data = val.get("data").unwrap_or(&Value::Null);
    let err_code = data.get("error_code").and_then(|v| v.as_i64()).unwrap_or(-1);
    let token = data
      .get("token")
      .and_then(|v| v.as_str())
      .map(str::trim)
      .unwrap_or("")
      .to_string();
    let qrcode = data
      .get("qrcode")
      .and_then(|v| v.as_str())
      .map(str::trim)
      .unwrap_or("");
    let expire_time = data.get("expire_time").and_then(|v| v.as_i64()).unwrap_or(0);
    if err_code == 0 && !token.is_empty() && !qrcode.is_empty() {
      return Ok(XiaodouQrSession {
        token,
        qr_data_url: normalize_qr_data_url(qrcode),
        expire_time,
      });
    }
    let desc = data
      .get("description")
      .and_then(|v| v.as_str())
      .unwrap_or("获取二维码失败");
    last_err = format!("{desc} ({err_code})");
  }
  Err(if last_err.is_empty() {
    "获取小豆登录二维码失败".to_string()
  } else {
    last_err
  })
}

async fn follow_passport_redirects(
  client: &reqwest::Client,
  initial_url: Option<&str>,
  cookie_map: &mut BTreeMap<(String, String), ImportedCookieSpec>,
) {
  let mut next_url_opt = initial_url
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string);
  for _ in 0..6 {
    let Some(ref raw_next) = next_url_opt else {
      break;
    };
    let Ok(parsed_next) = url::Url::parse(raw_next) else {
      break;
    };
    if parsed_next.scheme() != "https" {
      break;
    }
    let host = parsed_next.host_str().unwrap_or("");
    if !is_allowed_passport_host(host) {
      break;
    }
    let cookie_hdr = cookie_map_to_header(cookie_map);
    let mut req = client
      .get(parsed_next.clone())
      .header(USER_AGENT, CHROME_UA)
      .header("Referer", "https://www.doubao.com/");
    if !cookie_hdr.is_empty() {
      req = req.header(COOKIE, cookie_hdr);
    }
    let Ok(hop_resp) = req.send().await else {
      break;
    };
    collect_set_cookies(hop_resp.headers(), host, cookie_map);
    if hop_resp.status().is_redirection() {
      next_url_opt = hop_resp
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|loc| parsed_next.join(loc).ok())
        .map(|u| u.to_string());
    } else {
      break;
    }
  }
}

pub async fn poll_qr_login(proxy_url: Option<&url::Url>, token: &str) -> XiaodouQrPollOutcome {
  let clean_tok = token.trim();
  if clean_tok.is_empty() {
    return XiaodouQrPollOutcome::Expired;
  }
  let client = match build_qr_http_client(proxy_url) {
    Ok(c) => c,
    Err(e) => return XiaodouQrPollOutcome::Error(e),
  };

  let encoded_tok: String = url::form_urlencoded::byte_serialize(clean_tok.as_bytes()).collect();
  let check_url = format!(
    "{XIAODOU_WEB_ORIGIN}/passport/web/check_qrconnect/?aid=497858&token={encoded_tok}&service=https%3A%2F%2Fwww.doubao.com&next=https%3A%2F%2Fwww.doubao.com&account_sdk_source=web"
  );
  let resp = match client
    .get(&check_url)
    .header(USER_AGENT, CHROME_UA)
    .header(ACCEPT, "application/json")
    .header("Referer", "https://www.doubao.com/")
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return XiaodouQrPollOutcome::Error(format!("轮询扫码状态失败: {e}")),
  };

  let mut cookie_map = BTreeMap::<(String, String), ImportedCookieSpec>::new();
  collect_set_cookies(resp.headers(), ".doubao.com", &mut cookie_map);

  let val: Value = match resp.json().await {
    Ok(v) => v,
    Err(e) => return XiaodouQrPollOutcome::Error(format!("解析扫码状态失败: {e}")),
  };
  let data = val.get("data").unwrap_or(&Value::Null);
  let err_code = data.get("error_code").and_then(|v| v.as_i64()).unwrap_or(0);
  if err_code != 0 {
    let desc = data
      .get("description")
      .and_then(|v| v.as_str())
      .unwrap_or("扫码验证失败");
    return XiaodouQrPollOutcome::Error(format!("{desc} ({err_code})"));
  }

  let status = map_qr_status(data.get("status").unwrap_or(&Value::Null));
  match status {
    "new" => XiaodouQrPollOutcome::New,
    "scanned" => XiaodouQrPollOutcome::Scanned,
    "expired" => XiaodouQrPollOutcome::Expired,
    "refused" => XiaodouQrPollOutcome::Refused,
    "confirmed" => {
      let redir = data.get("redirect_url").and_then(|v| v.as_str());
      follow_passport_redirects(&client, redir, &mut cookie_map).await;
      let cookies: Vec<ImportedCookieSpec> = cookie_map.into_values().collect();
      XiaodouQrPollOutcome::Confirmed { cookies }
    }
    _ => XiaodouQrPollOutcome::New,
  }
}

#[derive(Debug, Clone)]
pub struct XiaodouSmsSendResult {
  pub retry_after_secs: u64,
  pub session_cookies: Vec<ImportedCookieSpec>,
}

#[derive(Debug, Clone)]
pub struct XiaodouSmsLoginResult {
  pub cookies: Vec<ImportedCookieSpec>,
}

pub fn xor_mix_encode(raw: &str) -> String {
  let mut out = String::with_capacity(raw.len() * 2);
  for &b in raw.as_bytes() {
    out.push_str(&format!("{:02x}", b ^ 0x05));
  }
  out
}

fn base_passport_web_query() -> BTreeMap<&'static str, String> {
  BTreeMap::from([
    ("account_app_language", "zh-CN".to_string()),
    ("account_sdk_source", "web".to_string()),
    ("aid", "497858".to_string()),
    ("is_from_ttaccountsdk", "1".to_string()),
    ("language", "zh".to_string()),
    ("passport_jssdk_type", "lite".to_string()),
    ("passport_jssdk_version", "5.1.4".to_string()),
  ])
}

fn compute_passport_sign_qs(
  query_params: &BTreeMap<&str, String>,
  body_params: &BTreeMap<&str, String>,
) -> (String, String) {
  let q_keys: Vec<&str> = query_params.keys().copied().take(10).collect();
  let n = q_keys
    .iter()
    .filter_map(|k| query_params.get(k).map(|v| format!("{k}={v}")))
    .collect::<Vec<_>>()
    .join("&");
  let o = body_params
    .iter()
    .map(|(k, v)| format!("{k}={v}"))
    .collect::<Vec<_>>()
    .join("&");
  let raw = format!("{n}&{o}&app_key={XIAODOU_PASSPORT_APP_KEY}");
  let digest = Sha256::digest(raw.as_bytes());
  let mut sign = String::with_capacity(64);
  for byte in digest {
    sign.push_str(&format!("{byte:02x}"));
  }
  let qs = xor_mix_encode(&q_keys.join(","));
  (sign, qs)
}

fn encode_form_map(params: &BTreeMap<&str, String>) -> String {
  let mut ser = url::form_urlencoded::Serializer::new(String::new());
  for (k, v) in params {
    ser.append_pair(k, v);
  }
  ser.finish()
}

fn extract_passport_csrf_token(
  cookie_map: &BTreeMap<(String, String), ImportedCookieSpec>,
) -> Option<String> {
  for key_name in ["passport_csrf_token", "passport_csrf_token_default"] {
    if let Some(val) = cookie_map
      .values()
      .find(|c| c.name.eq_ignore_ascii_case(key_name) && !c.value.trim().is_empty())
      .map(|c| c.value.trim().to_string())
    {
      return Some(val);
    }
  }
  None
}

async fn bootstrap_passport_csrf(
  client: &reqwest::Client,
  cookie_map: &mut BTreeMap<(String, String), ImportedCookieSpec>,
) -> Option<String> {
  if let Some(tok) = extract_passport_csrf_token(cookie_map) {
    return Some(tok);
  }
  let csrf_url =
    format!("{XIAODOU_ACCOUNTS_ORIGIN}/passport/safe/csrf_token/?aid=497858&account_sdk_source=web");
  if let Ok(resp) = client
    .get(&csrf_url)
    .header(USER_AGENT, CHROME_UA)
    .header(ACCEPT, "application/json, text/javascript")
    .header("Referer", format!("{XIAODOU_ACCOUNTS_ORIGIN}/"))
    .send()
    .await
  {
    collect_set_cookies(resp.headers(), ".doubao.com", cookie_map);
    if let Ok(val) = resp.json::<Value>().await {
      if let Some(tok) = val
        .get("data")
        .and_then(|d| d.get("passport_csrf_token"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        return Some(tok.to_string());
      }
    }
  }
  if let Some(tok) = extract_passport_csrf_token(cookie_map) {
    return Some(tok);
  }
  let bootstrap_url =
    format!("{XIAODOU_ACCOUNTS_ORIGIN}/passport/web/get_qrcode/?aid=497858&account_sdk_source=web");
  if let Ok(resp) = client
    .get(&bootstrap_url)
    .header(USER_AGENT, CHROME_UA)
    .header(ACCEPT, "application/json, text/javascript")
    .header("Referer", format!("{XIAODOU_ACCOUNTS_ORIGIN}/"))
    .send()
    .await
  {
    collect_set_cookies(resp.headers(), ".doubao.com", cookie_map);
  }
  extract_passport_csrf_token(cookie_map)
}

pub fn normalize_sms_mobile(raw: &str) -> Result<String, String> {
  let cleaned: String = raw
    .trim()
    .chars()
    .filter(|c| !matches!(c, ' ' | '-' | '(' | ')' | '\t'))
    .collect();
  if let Some(rest) = cleaned.strip_prefix('+') {
    if !(6..=18).contains(&rest.len()) || !rest.bytes().all(|b| b.is_ascii_digit()) {
      return Err("请输入有效的手机号（11 位大陆手机号或带 +区号）".to_string());
    }
    if let Some(cn) = rest.strip_prefix("86") {
      if cn.len() == 11 {
        return Ok(format!("+86 {cn}"));
      }
    }
    return Ok(format!("+{rest}"));
  }
  if cleaned.len() == 11 && cleaned.starts_with('1') && cleaned.bytes().all(|b| b.is_ascii_digit()) {
    return Ok(format!("+86 {cleaned}"));
  }
  Err("请输入有效的手机号（11 位大陆手机号或带 +区号）".to_string())
}

fn format_passport_sms_error(data: &Value, raw_text: &str, fallback: &str) -> String {
  let err_code = data.get("error_code").and_then(|v| v.as_i64()).unwrap_or(-1);
  let captcha = data
    .get("captcha")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .unwrap_or("");
  if matches!(err_code, 1104 | 1105 | 1402 | 4037 | 4038)
    || !captcha.is_empty()
    || raw_text.contains("verify_decision")
  {
    return "触发了豆包安全校验（风控/图形滑块验证），请切换到「扫码登录」或「Cookie 导入」完成登录"
      .to_string();
  }
  if err_code == 2156 {
    return "豆包短信登录触发零信任安全环境校验 (2156)，请使用「手机号 + 验证码登录」官方安全窗口完成登录"
      .to_string();
  }
  if err_code == 2191 {
    return "当前账号需通过「扫码登录」完成安全验证，请切换到扫码或 Cookie 导入".to_string();
  }
  if err_code == 1454 {
    return "该手机号关联了多个豆包/子账号，暂不支持直接短信选号，请使用「扫码登录」或「Cookie 导入」"
      .to_string();
  }
  let desc = data
    .get("description")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or(fallback);
  if err_code >= 0 {
    format!("{desc} ({err_code})")
  } else {
    desc.to_string()
  }
}

pub async fn send_sms_code(
  proxy_url: Option<&url::Url>,
  raw_mobile: &str,
) -> Result<XiaodouSmsSendResult, String> {
  let mobile = normalize_sms_mobile(raw_mobile)?;
  let client = build_qr_http_client(proxy_url)?;
  let mut cookie_map = BTreeMap::<(String, String), ImportedCookieSpec>::new();
  let csrf_token = bootstrap_passport_csrf(&client, &mut cookie_map).await;

  let mut body_params = BTreeMap::new();
  body_params.insert("fixed_mix_mode", "1".to_string());
  body_params.insert("is6Digits", "1".to_string());
  body_params.insert("mix_mode", "1".to_string());
  body_params.insert("mobile", xor_mix_encode(&mobile));
  body_params.insert("type", xor_mix_encode("24"));

  let mut query_params = base_passport_web_query();
  let (sign, qs) = compute_passport_sign_qs(&query_params, &body_params);
  query_params.insert("qs", qs);
  query_params.insert("sign", sign);

  let url = format!(
    "{XIAODOU_ACCOUNTS_ORIGIN}/passport/web/send_code/?{}",
    encode_form_map(&query_params)
  );
  let body = encode_form_map(&body_params);

  let mut req = client
    .post(&url)
    .header(USER_AGENT, CHROME_UA)
    .header(ACCEPT, "application/json, text/javascript")
    .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
    .header("Origin", XIAODOU_ACCOUNTS_ORIGIN)
    .header("Referer", format!("{XIAODOU_ACCOUNTS_ORIGIN}/"));
  let pre_hdr = cookie_map_to_header(&cookie_map);
  if !pre_hdr.is_empty() {
    req = req.header(COOKIE, pre_hdr);
  }
  if let Some(ref csrf) = csrf_token {
    req = req.header("x-tt-passport-csrf-token", csrf);
  }

  let resp = req
    .body(body)
    .send()
    .await
    .map_err(|e| format!("发送验证码请求失败: {e}"))?;

  collect_set_cookies(resp.headers(), ".doubao.com", &mut cookie_map);

  let raw_text = resp
    .text()
    .await
    .map_err(|e| format!("读取验证码响应失败: {e}"))?;
  let val: Value =
    serde_json::from_str(&raw_text).map_err(|e| format!("解析验证码响应失败: {e}"))?;
  let data = val.get("data").unwrap_or(&Value::Null);
  let msg = val.get("message").and_then(|v| v.as_str()).unwrap_or("");
  let err_code = data.get("error_code").and_then(|v| v.as_i64()).unwrap_or(-1);
  if msg.eq_ignore_ascii_case("success") || err_code == 0 {
    let retry_after_secs = data
      .get("retry_time")
      .and_then(|v| v.as_u64())
      .unwrap_or(60)
      .clamp(30, 180);
    return Ok(XiaodouSmsSendResult {
      retry_after_secs,
      session_cookies: cookie_map.into_values().collect(),
    });
  }
  Err(format_passport_sms_error(data, &raw_text, "发送验证码失败"))
}

pub async fn verify_sms_login(
  proxy_url: Option<&url::Url>,
  raw_mobile: &str,
  raw_code: &str,
  pre_cookies: &[ImportedCookieSpec],
) -> Result<XiaodouSmsLoginResult, String> {
  let mobile = normalize_sms_mobile(raw_mobile)?;
  let code: String = raw_code.trim().chars().filter(|c| !c.is_whitespace()).collect();
  if !(4..=8).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_digit()) {
    return Err("请输入 4-8 位短信验证码".to_string());
  }

  let client = build_qr_http_client(proxy_url)?;
  let mut cookie_map = BTreeMap::<(String, String), ImportedCookieSpec>::new();
  for spec in pre_cookies {
    cookie_map.insert((spec.name.clone(), spec.domain.clone()), spec.clone());
  }
  let csrf_token = bootstrap_passport_csrf(&client, &mut cookie_map).await;

  let mut body_params = BTreeMap::new();
  body_params.insert("code", xor_mix_encode(&code));
  body_params.insert("fixed_mix_mode", "1".to_string());
  body_params.insert("login_only", "false".to_string());
  body_params.insert("mix_mode", "1".to_string());
  body_params.insert("mobile", xor_mix_encode(&mobile));

  let mut query_params = base_passport_web_query();
  let (sign, qs) = compute_passport_sign_qs(&query_params, &body_params);
  query_params.insert("qs", qs);
  query_params.insert("sign", sign);

  let url = format!(
    "{XIAODOU_ACCOUNTS_ORIGIN}/passport/web/sms_login/?{}",
    encode_form_map(&query_params)
  );
  let body = encode_form_map(&body_params);

  let mut req = client
    .post(&url)
    .header(USER_AGENT, CHROME_UA)
    .header(ACCEPT, "application/json, text/javascript")
    .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
    .header("Origin", XIAODOU_ACCOUNTS_ORIGIN)
    .header("Referer", format!("{XIAODOU_ACCOUNTS_ORIGIN}/"));
  let pre_hdr = cookie_map_to_header(&cookie_map);
  if !pre_hdr.is_empty() {
    req = req.header(COOKIE, pre_hdr);
  }
  if let Some(ref csrf) = csrf_token {
    req = req.header("x-tt-passport-csrf-token", csrf);
  }

  let resp = req
    .body(body)
    .send()
    .await
    .map_err(|e| format!("验证码登录请求失败: {e}"))?;

  collect_set_cookies(resp.headers(), ".doubao.com", &mut cookie_map);

  let raw_text = resp
    .text()
    .await
    .map_err(|e| format!("读取短信登录响应失败: {e}"))?;
  let val: Value =
    serde_json::from_str(&raw_text).map_err(|e| format!("解析短信登录响应失败: {e}"))?;
  let data = val.get("data").unwrap_or(&Value::Null);
  let msg = val.get("message").and_then(|v| v.as_str()).unwrap_or("");
  let err_code = data.get("error_code").and_then(|v| v.as_i64()).unwrap_or(-1);

  if !(msg.eq_ignore_ascii_case("success") || err_code == 0) {
    return Err(format_passport_sms_error(data, &raw_text, "短信验证码登录失败"));
  }

  let redir = data.get("redirect_url").and_then(|v| v.as_str());
  follow_passport_redirects(&client, redir, &mut cookie_map).await;

  let hdr = cookie_map_to_header(&cookie_map);
  if extract_xiaodou_session(&hdr).is_none() {
    return Err("短信验证通过，但未获取到小豆会话 Cookie，请尝试扫码或 Cookie 导入".to_string());
  }

  Ok(XiaodouSmsLoginResult {
    cookies: cookie_map.into_values().collect(),
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn web_chat_url_uses_web_aid_and_cookie_ids() {
    let url = xiaodou_web_chat_url("sessionid=x; s_v_web_id=verify_abc; device_id=123");
    assert!(url.starts_with("https://www.doubao.com/chat/completion?aid=497858"));
    assert!(url.contains("samantha_web=1"));
    assert!(url.contains("msToken="));
    assert!(url.contains("device_id=123"));
    assert!(url.contains("web_id=verify_abc"));
    assert!(!url.contains("android"));
    let mut media = Vec::new();
    collect_xiaodou_media_from_value(
      &serde_json::json!({"video": {"url_list": ["https://cdn.example.com/v.mp4"]}}),
      &mut media,
      0,
    );
    assert_eq!(media.len(), 1);
    assert_eq!(media[0].kind, "video");
  }

  #[test]
  fn extract_session_picks_valid_cookie() {
    assert_eq!(
      extract_xiaodou_session("ttwid=abc; sessionid=sess_123; sid_tt=sid_456"),
      Some("sess_123".to_string())
    );
    assert_eq!(
      extract_xiaodou_session("ttwid=abc; sid_tt=sid_456"),
      Some("sid_456".to_string())
    );
    assert_eq!(extract_xiaodou_session("ttwid=abc; foo=bar"), None);
    // 导出缺 sessionid 时的同源会话标记也要认
    assert_eq!(
      extract_xiaodou_session("hook_slardar_session_id=x; sid_guard=tok123|1790000000|2592000|abc"),
      Some("tok123".to_string())
    );
    assert_eq!(
      extract_xiaodou_session("multi_sids=54349476678044:tokA%7C4078508724201433:tokB"),
      Some("tokA".to_string())
    );
    assert_eq!(
      extract_xiaodou_session("sid_ucp_v1=ucp_tok; ttwid=abc"),
      Some("ucp_tok".to_string())
    );
    assert_eq!(extract_xiaodou_session("sessionid=null; sid_tt="), None);
    // d_ticket/d_session_id 只作登录标记认，值不冒充 sessionid
    assert_eq!(
      extract_xiaodou_session("ttwid=abc; d_ticket=ticket_1"),
      Some("ticket_1".to_string())
    );
    assert_eq!(
      extract_xiaodou_session("d_session_id=dsess_1; ttwid=abc"),
      Some("dsess_1".to_string())
    );
    assert_eq!(extract_xiaodou_canonical_session("d_ticket=ticket_1"), None);
    assert_eq!(
      extract_xiaodou_session("d_ticket=ticket_1; sessionid=sess_9"),
      Some("sess_9".to_string())
    );
    assert!(missing_xiaodou_session_message("ttwid=abc; hook_slardar_session_id=x")
      .contains("hook_slardar_session_id"));
  }

  #[test]
  fn parse_quota_summary_handles_blance_and_incentive() {
    let sample = json!({
      "code": 0,
      "data": {
        "current_subscription": {
          "sku_key": "doubao_personal_exp_xiaodou",
          "display": { "short_name": "免费体验" }
        },
        "quota_remaining_amount": "12,000",
        "quota_blance_usage": [
          { "category": 1, "title": "套餐", "total_amount": "7,200", "used_amount": "1,800", "used_percent": 25 },
          { "category": 2, "title": "赠送", "total_amount": "4,800", "used_amount": "0", "used_percent": 0 }
        ],
        "window_limit_section": {
          "usage_exhausted": false,
          "window_limit_groups": [{
            "window_limits": [{ "end_time": 1798732800000_i64 }]
          }]
        },
        "incentive_quota_section": { "usage_exhausted": false }
      }
    });
    let (qt, qp, detail) = parse_quota_summary(&sample);
    assert_eq!(qt.as_deref(), Some("剩余 12,000"));
    assert_eq!(qp, Some(15));
    let d = detail.unwrap();
    assert_eq!(d.plan_label, "免费体验");
    assert_eq!(d.plan_value, "已用 1,800 / 7,200");
    assert_eq!(d.plan_used_percent, Some(25));
    assert_eq!(d.extra_label.as_deref(), Some("赠送额度"));
    assert_eq!(d.extra_value.as_deref(), Some("已用 0 / 4,800"));
    assert!(d.plan_subtext.as_deref().unwrap_or("").starts_with("有效期至 "));
  }

  #[test]
  fn parse_quota_summary_marks_exhausted() {
    let sample = json!({
      "code": 0,
      "data": {
        "quota_remaining_amount": "0",
        "window_limit_section": { "usage_exhausted": true }
      }
    });
    let (qt, qp, _) = parse_quota_summary(&sample);
    assert_eq!(qt.as_deref(), Some("已限额"));
    assert_eq!(qp, Some(100));
  }

  #[test]
  fn sse_accumulator_ignores_user_echo_and_merges_assistant_chunks() {
    let mut acc = XiaodouSseAccumulator::new();
    let ack = json!({
      "query_list": [{ "question_id": "q123" }],
      "ack_client_meta": { "conversation_id": "c999" }
    });
    assert!(!acc.push_event("SSE_ACK", &ack.to_string()));
    assert_eq!(acc.question_id.as_deref(), Some("q123"));
    assert_eq!(acc.conversation_id.as_deref(), Some("c999"));

    let user_echo = json!({
      "message": {
        "user_type": 1,
        "content": "{\"text\":\"你好\"}"
      }
    });
    assert!(!acc.push_event("FULL_MSG_NOTIFY", &user_echo.to_string()));
    assert_eq!(acc.combined_text(), "");

    let chunk1 = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "b1",
        "patch_value": {
          "content_block": [{
            "block_id": "b1",
            "block_type": 10000,
            "content": { "text_block": { "text": "收" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("STREAM_CHUNK", &chunk1.to_string()));
    assert_eq!(acc.combined_text(), "收");

    let chunk2 = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "b1",
        "patch_value": {
          "content_block": [{
            "block_id": "b1",
            "block_type": 10000,
            "content": { "text_block": { "text": "到" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("CHUNK_DELTA", &chunk2.to_string()));
    assert_eq!(acc.combined_text(), "收到");

    let full_reply = json!({
      "message": {
        "user_type": 2,
        "content_block": [{
          "block_id": "b1",
          "block_type": 10000,
          "content": { "text_block": { "text": "收到！" } }
        }]
      }
    });
    assert!(acc.push_event("FULL_MSG_NOTIFY", &full_reply.to_string()));
    assert_eq!(acc.combined_text(), "收到！");

    assert!(!acc.push_event("SSE_REPLY_END", "{}"));
    assert!(acc.finished);
  }

  #[test]
  fn sse_accumulator_preserves_first_chunk_on_patch_type_2() {
    let mut acc = XiaodouSseAccumulator::new();
    let chunk1 = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "b1",
        "patch_value": {
          "content_block": [{
            "block_id": "b1",
            "block_type": 10000,
            "content": { "text_block": { "text": "我" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("CHUNK_DELTA", &chunk1.to_string()));
    assert_eq!(acc.combined_text(), "我");

    let chunk2 = json!({
      "patch_op": [{
        "patch_type": 2,
        "patch_object": "b1",
        "patch_value": {
          "content_block": [{
            "block_id": "b1",
            "block_type": 10000,
            "content": { "text_block": { "text": "是豆包，" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("CHUNK_DELTA", &chunk2.to_string()));
    assert_eq!(acc.combined_text(), "我是豆包，");

    let chunk3 = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "b1",
        "patch_value": {
          "content_block": [{
            "block_id": "b1",
            "block_type": 10000,
            "content": { "text_block": { "text": "你好" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("CHUNK_DELTA", &chunk3.to_string()));
    assert_eq!(acc.combined_text(), "我是豆包，你好");

    let snapshot_chunk = json!({
      "patch_op": [{
        "patch_type": 2,
        "patch_object": "b1",
        "patch_value": {
          "content_block": [{
            "block_id": "b1",
            "block_type": 10000,
            "content": { "text_block": { "text": "我是豆包，你好！" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("CHUNK_DELTA", &snapshot_chunk.to_string()));
    assert_eq!(acc.combined_text(), "我是豆包，你好！");
  }

  #[test]
  fn sse_accumulator_captures_auth_error() {
    let mut acc = XiaodouSseAccumulator::new();
    let err = json!({ "error_code": 710012001, "error_msg": "login invalid" });
    acc.push_event("STREAM_ERROR", &err.to_string());
    assert!(acc.finished);
    assert_eq!(acc.error_code, Some(710012001));
    assert_eq!(acc.error_msg.as_deref(), Some("login invalid"));
  }

  #[test]
  fn sse_accumulator_merges_streamed_code_block_chunks() {
    let mut acc = XiaodouSseAccumulator::new();
    let text_chunk = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "t1",
        "patch_value": {
          "content_block": [{
            "block_id": "t1",
            "block_type": 10000,
            "content": { "text_block": { "text": "点击添加 IP：" } }
          }]
        }
      }]
    });
    let code_chunk_1 = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "c1",
        "patch_value": {
          "content_block": [{
            "block_id": "c1",
            "block_type": 10001,
            "content": { "code_block": { "language": "json", "code": "{\"type\":\"click\"," } }
          }]
        }
      }]
    });
    let code_chunk_2 = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "c1",
        "patch_value": {
          "content_block": [{
            "block_id": "c1",
            "block_type": 10001,
            "content": { "code_block": { "language": "json", "code": "\"elementId\":\"e11\"}" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("CHUNK_DELTA", &text_chunk.to_string()));
    assert!(acc.push_event("CHUNK_DELTA", &code_chunk_1.to_string()));
    assert!(acc.push_event("CHUNK_DELTA", &code_chunk_2.to_string()));
    let combined = acc.combined_text();
    assert_eq!(
      combined,
      "点击添加 IP：\n```json\n{\"type\":\"click\",\"elementId\":\"e11\"}\n```"
    );
    #[cfg(desktop)]
    {
      let parsed = crate::browser_bridge::parse_browser_action(&combined);
      assert!(parsed.is_some());
    }
  }

  #[test]
  fn parse_set_cookie_and_qr_status_mapping() {
    let parsed = parse_set_cookie_header(
      "sessionid=s123; Domain=.doubao.com; Path=/; Max-Age=2592000; HttpOnly; Secure; SameSite=None",
      "www.doubao.com",
    )
    .unwrap();
    assert_eq!(parsed.name, "sessionid");
    assert_eq!(parsed.value, "s123");
    assert_eq!(parsed.domain, ".doubao.com");
    assert!(parsed.http_only);
    assert!(parsed.secure);
    assert_eq!(parsed.max_age_secs, Some(2592000));
    assert_eq!(parsed.same_site.as_deref(), Some("none"));

    assert!(parse_set_cookie_header("sessionid=; Max-Age=0; Domain=.doubao.com", "doubao.com").is_none());
    assert!(parse_set_cookie_header("foo=bar; Domain=.evil.com", "doubao.com").is_none());

    assert_eq!(normalize_qr_data_url("iVBORw0KGgo="), "data:image/png;base64,iVBORw0KGgo=");
    assert_eq!(
      normalize_qr_data_url("data:image/png;base64,ABC"),
      "data:image/png;base64,ABC"
    );
    assert_eq!(map_qr_status(&json!("new")), "new");
    assert_eq!(map_qr_status(&json!("scanned")), "scanned");
    assert_eq!(map_qr_status(&json!("confirmed")), "confirmed");
    assert_eq!(map_qr_status(&json!(5)), "expired");
    assert_eq!(map_qr_status(&json!("refused")), "refused");
  }

  #[test]
  fn xor_mix_and_mobile_normalization() {
    assert_eq!(xor_mix_encode("138"), "34363d");
    assert_eq!(xor_mix_encode("24"), "3731");
    assert_eq!(
      normalize_sms_mobile("138-0013-8000").as_deref(),
      Ok("+86 13800138000")
    );
    assert_eq!(
      normalize_sms_mobile("+86 13800138000").as_deref(),
      Ok("+86 13800138000")
    );
    assert_eq!(
      normalize_sms_mobile("+852 9123 4567").as_deref(),
      Ok("+85291234567")
    );
    assert!(normalize_sms_mobile("12345").is_err());

    let risk = json!({ "error_code": 1104, "captcha": "slide" });
    assert!(format_passport_sms_error(&risk, "", "err").contains("扫码登录"));
    assert!(format_passport_sms_error(&json!({ "error_code": 4038 }), "", "err").contains("扫码登录"));
    assert!(format_passport_sms_error(&json!({ "error_code": 2156 }), "", "err").contains("2156"));
    assert!(format_passport_sms_error(&json!({ "error_code": 2191 }), "", "err").contains("扫码登录"));
    assert!(format_passport_sms_error(&json!({ "error_code": 1454 }), "", "err").contains("多个"));

    let q = base_passport_web_query();
    let mut b = BTreeMap::new();
    b.insert("fixed_mix_mode", "1".to_string());
    b.insert("is6Digits", "1".to_string());
    b.insert("mix_mode", "1".to_string());
    b.insert("mobile", xor_mix_encode("+86 10000000000"));
    b.insert("type", xor_mix_encode("24"));
    let (sign, qs) = compute_passport_sign_qs(&q, &b);
    assert_eq!(sign.len(), 64);
    assert!(sign.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    let expected_keys = q.keys().copied().collect::<Vec<_>>().join(",");
    assert_eq!(qs, xor_mix_encode(&expected_keys));
  }

  #[test]
  fn xiaodou_extracts_image_video_and_document_blocks() {
    let mut acc = XiaodouSseAccumulator::new();
    let payload = json!({
      "message": {
        "user_type": 2,
        "content_block": [
          {
            "block_id": "b1",
            "content": {
              "image_block": {
                "image_ori": { "url": "https://cdn.doubao.com/gen/img-01.png" }
              }
            }
          },
          {
            "block_id": "b2",
            "content": {
              "video_block": {
                "play_info": { "main_url": "https://cdn.doubao.com/gen/vid-01.mp4" }
              }
            }
          },
          {
            "block_id": "b3",
            "content": {
              "file_block": {
                "file_name": "notes.txt",
                "download_url": "https://cdn.doubao.com/files/notes.txt"
              }
            }
          }
        ]
      }
    });
    acc.push_event("FULL_MSG_NOTIFY", &payload.to_string());
    assert_eq!(acc.media.len(), 3);
    assert_eq!(acc.media[0].kind, "image");
    assert_eq!(acc.media[0].url, "https://cdn.doubao.com/gen/img-01.png");
    assert_eq!(acc.media[1].kind, "video");
    assert_eq!(acc.media[1].url, "https://cdn.doubao.com/gen/vid-01.mp4");
    assert_eq!(acc.media[2].kind, "document");
    assert_eq!(acc.media[2].name.as_deref(), Some("notes.txt"));
  }
}
