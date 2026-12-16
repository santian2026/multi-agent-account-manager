use crate::protocol_client::{
  build_protocol_http_client, extract_markdown_media, fetch_media_as_data_url,
  DirectUploadAttachment, ProtocolOutcome,
  ProtocolReply, SubmissionCheckpoint,
};
use crate::storage::{DirectApprovalOption, DirectApprovalRequest, GroupMediaAttachment, QuotaDetail};
use base64::Engine as _;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const HARK_API_BASE: &str = "https://app.hark.com/api";

#[derive(Debug, Clone)]
pub struct HarkAccountStatus {
  pub email: Option<String>,
  pub name: Option<String>,
  pub quota_text: Option<String>,
  pub quota_percent: Option<u8>,
  pub quota_detail: Option<QuotaDetail>,
}

#[derive(Debug, Clone, Default)]
struct HarkMsgState {
  id: String,
  role: String,
  content: String,
  is_streaming: bool,
  job_status: String,
  error: Option<String>,
  artifacts: Vec<Value>,
  attachments: Vec<Value>,
  pending_approval: Option<DirectApprovalRequest>,
}

fn hark_headers(cookie_header: &str) -> reqwest::header::HeaderMap {
  let mut h = reqwest::header::HeaderMap::new();
  if let Ok(v) = reqwest::header::HeaderValue::from_str(cookie_header) {
    h.insert(reqwest::header::COOKIE, v);
  }
  h.insert(
    reqwest::header::ORIGIN,
    reqwest::header::HeaderValue::from_static("https://app.hark.com"),
  );
  h.insert(
    reqwest::header::REFERER,
    reqwest::header::HeaderValue::from_static("https://app.hark.com/"),
  );
  h.insert(
    reqwest::header::ACCEPT,
    reqwest::header::HeaderValue::from_static("application/json"),
  );
  h
}

pub async fn check_session(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
) -> ProtocolOutcome<bool> {
  if cookie_header.trim().is_empty() {
    return ProtocolOutcome::NeedsAuth("缺少 Hark 登录 Cookie".to_string());
  }
  let Ok(client) = build_protocol_http_client(proxy_url, 15) else {
    return ProtocolOutcome::FallbackWebView("初始化协议客户端失败".to_string());
  };
  let resp = match client
    .get(format!("{HARK_API_BASE}/auth/get-session"))
    .headers(hark_headers(cookie_header))
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("Hark 会话检查请求失败: {e}")),
  };
  if resp.status().as_u16() == 401 {
    return ProtocolOutcome::NeedsAuth("Hark 登录已过期".to_string());
  }
  if matches!(resp.status().as_u16(), 403 | 429) || resp.status().is_server_error() {
    return ProtocolOutcome::FallbackWebView(format!("Hark 会话检查被限流/风控 (HTTP {})，未判定登出", resp.status().as_u16()));
  }
  let Ok(text) = resp.text().await else {
    return ProtocolOutcome::FallbackWebView("读取 Hark 会话响应失败".to_string());
  };
  let trimmed = text.trim();
  if trimmed == "null" || trimmed.is_empty() {
    return ProtocolOutcome::NeedsAuth("Hark 未登录".to_string());
  }
  if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
    let has_user = v.get("user").is_some_and(|u| u.is_object());
    let has_session = v.get("session").is_some_and(|u| u.is_object());
    if has_user || has_session {
      return ProtocolOutcome::Ok(true);
    }
  }
  ProtocolOutcome::NeedsAuth("Hark 会话无效".to_string())
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
  let y = y - if m <= 2 { 1 } else { 0 };
  let era = if y >= 0 { y } else { y - 399 } / 400;
  let yoe = y - era * 400;
  let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
  let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
  era * 146097 + doe - 719468
}

fn parse_iso8601_utc_secs(raw: &str) -> Option<i64> {
  let s = raw.trim();
  if s.len() < 16 {
    return None;
  }
  let y: i64 = s.get(0..4)?.parse().ok()?;
  let m: i64 = s.get(5..7)?.parse().ok()?;
  let d: i64 = s.get(8..10)?.parse().ok()?;
  let hh: i64 = s.get(11..13)?.parse().ok()?;
  let mm: i64 = s.get(14..16)?.parse().ok()?;
  let ss: i64 = s
    .get(17..19)
    .and_then(|v| if v.bytes().all(|b| b.is_ascii_digit()) { v.parse().ok() } else { None })
    .unwrap_or(0);
  if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 59 {
    return None;
  }
  let mut secs = days_from_civil(y, m, d) * 86400 + hh * 3600 + mm * 60 + ss;
  let tz_part = s.get(19..).unwrap_or("");
  if let Some(sign_pos) = tz_part.find(['+', '-']) {
    let tz = &tz_part[sign_pos..];
    let sign: i64 = if tz.starts_with('+') { 1 } else { -1 };
    let digits: String = tz[1..].chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 4 {
      let th: i64 = digits[0..2].parse().ok()?;
      let tm: i64 = digits[2..4].parse().ok()?;
      secs -= sign * (th * 3600 + tm * 60);
    }
  }
  Some(secs)
}

fn format_hark_reset_iso(iso: Option<&str>) -> Option<String> {
  let raw = iso.map(str::trim).filter(|s| !s.is_empty())?;
  let target_secs = parse_iso8601_utc_secs(raw)?;
  let now_secs = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_secs() as i64)
    .unwrap_or(0);
  let diff = target_secs - now_secs;
  if diff <= 60 {
    return Some("即将重置".to_string());
  }
  let mins = (diff + 59) / 60;
  if mins < 60 {
    return Some(format!("约 {mins} 分钟后重置"));
  }
  let hours = mins / 60;
  if hours < 24 {
    let rem_m = mins % 60;
    return if rem_m == 0 {
      Some(format!("约 {hours} 小时后重置"))
    } else {
      Some(format!("约 {hours}小时{rem_m}分 后重置"))
    };
  }
  let days = (hours + 11) / 24;
  Some(format!("约 {days} 天后重置"))
}

fn json_f64(v: &Value, keys: &[&str]) -> Option<f64> {
  for k in keys {
    if let Some(n) = v.get(*k).and_then(|x| x.as_f64()) {
      return Some(n);
    }
  }
  None
}

fn parse_hark_billing_summary(node: &Value) -> Option<(Option<String>, Option<u8>, QuotaDetail)> {
  let meters = node
    .get("meters")
    .and_then(|m| m.get("harkTokens").or(Some(m)))
    .or_else(|| node.get("harkTokens"))
    .or_else(|| {
      if node.get("dailyLimit").is_some() || node.get("poolLimit").is_some() {
        Some(node)
      } else {
        None
      }
    });

  if let Some(m) = meters {
    let daily_limit = m.get("dailyLimit").and_then(|v| v.as_f64()).filter(|v| *v > 0.0);
    let daily_used = m.get("dailyUsed").and_then(|v| v.as_f64());
    let pool_limit = m.get("poolLimit").and_then(|v| v.as_f64()).filter(|v| *v > 0.0);
    let pool_used = m.get("poolUsed").and_then(|v| v.as_f64());
    if daily_limit.and(daily_used).is_some() || pool_limit.and(pool_used).is_some() {
      let raw_plan = node
        .get("plan")
        .and_then(|p| p.get("name"))
        .or_else(|| node.get("planName"))
        .or_else(|| node.get("plan"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
      let short_plan = if raw_plan.len() >= 5 && raw_plan[..5].eq_ignore_ascii_case("hark ") {
        raw_plan[5..].trim()
      } else {
        raw_plan
      };
      let daily_pct = daily_limit.zip(daily_used).map(|(lim, used)| {
        ((used / lim) * 100.0).round().clamp(0.0, 100.0) as u8
      });
      let monthly_pct = pool_limit.zip(pool_used).map(|(lim, used)| {
        ((used / lim) * 100.0).round().clamp(0.0, 100.0) as u8
      });
      if let Some(dp) = daily_pct {
        let plan_label = if short_plan.is_empty() {
          "每日上限".to_string()
        } else {
          format!("{short_plan} · 每日")
        };
        let plan_value = format!("已使用 {dp}%");
        let rem = 100u8.saturating_sub(dp);
        let detail = QuotaDetail {
          plan_label,
          plan_value: plan_value.clone(),
          plan_subtext: format_hark_reset_iso(m.get("dailyResetsAt").and_then(|v| v.as_str())),
          plan_used_percent: Some(dp),
          extra_label: monthly_pct.map(|_| "每月上限".to_string()),
          extra_value: monthly_pct.map(|mp| format!("已使用 {mp}%")),
          extra_subtext: monthly_pct
            .and_then(|_| format_hark_reset_iso(m.get("poolResetsAt").and_then(|v| v.as_str()))),
          extra_used_percent: monthly_pct,
        };
        return Some((Some(plan_value), Some(rem), detail));
      }
      if let Some(mp) = monthly_pct {
        let plan_label = if short_plan.is_empty() {
          "每月上限".to_string()
        } else {
          format!("{short_plan} · 每月")
        };
        let plan_value = format!("已使用 {mp}%");
        let rem = 100u8.saturating_sub(mp);
        let detail = QuotaDetail {
          plan_label,
          plan_value: plan_value.clone(),
          plan_subtext: format_hark_reset_iso(m.get("poolResetsAt").and_then(|v| v.as_str())),
          plan_used_percent: Some(mp),
          extra_label: None,
          extra_value: None,
          extra_subtext: None,
          extra_used_percent: None,
        };
        return Some((Some(plan_value), Some(rem), detail));
      }
    }
  }

  let u = node
    .get("usage")
    .or_else(|| node.get("billing"))
    .or_else(|| node.get("credits"))
    .or_else(|| node.get("subscription"))
    .unwrap_or(node);
  let rem = json_f64(
    u,
    &[
      "remaining",
      "remaining_credits",
      "remainingCredits",
      "credits_remaining",
      "creditsRemaining",
      "balance",
      "creditBalance",
      "left",
    ],
  );
  let tot = json_f64(
    u,
    &["total", "limit", "total_credits", "totalCredits", "max", "allowance"],
  );
  let used = json_f64(u, &["used", "used_credits", "usedCredits", "consumed"]);
  if rem.is_some() || used.is_some() {
    let plan_name = u
      .get("plan_name")
      .or_else(|| u.get("planName"))
      .or_else(|| u.get("plan"))
      .or_else(|| node.get("plan_name"))
      .or_else(|| node.get("planName"))
      .or_else(|| node.get("plan"))
      .or_else(|| node.get("tier"))
      .or_else(|| u.get("name"))
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .unwrap_or("Hark 额度");
    let mut used_pct = None;
    let mut rem_pct = None;
    let mut plan_val = String::new();
    if let Some(t) = tot.filter(|t| *t > 0.0) {
      let actual_used = used.unwrap_or_else(|| (t - rem.unwrap_or(0.0)).max(0.0));
      let up = ((actual_used / t) * 100.0).round().clamp(0.0, 100.0) as u8;
      used_pct = Some(up);
      rem_pct = Some(100u8.saturating_sub(up));
      plan_val = format!("已使用 {up}%");
    } else if let Some(r) = rem {
      plan_val = format!("剩余 {}", r.round() as i64);
    }
    let detail = QuotaDetail {
      plan_label: plan_name.to_string(),
      plan_value: if plan_val.is_empty() {
        plan_name.to_string()
      } else {
        plan_val.clone()
      },
      plan_subtext: format_hark_reset_iso(
        u.get("resets_at")
          .or_else(|| u.get("resetsAt"))
          .and_then(|v| v.as_str()),
      ),
      plan_used_percent: used_pct,
      extra_label: None,
      extra_value: None,
      extra_subtext: None,
      extra_used_percent: None,
    };
    return Some((Some(detail.plan_value.clone()), rem_pct, detail));
  }
  None
}

pub async fn fetch_account_status(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
) -> ProtocolOutcome<HarkAccountStatus> {
  if cookie_header.trim().is_empty() {
    return ProtocolOutcome::NeedsAuth("缺少 Hark 登录 Cookie".to_string());
  }
  let Ok(client) = build_protocol_http_client(proxy_url, 15) else {
    return ProtocolOutcome::FallbackWebView("初始化协议客户端失败".to_string());
  };
  let sess_resp = match client
    .get(format!("{HARK_API_BASE}/auth/get-session"))
    .headers(hark_headers(cookie_header))
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("请求 Hark 会话失败: {e}")),
  };
  if sess_resp.status().as_u16() == 401 {
    return ProtocolOutcome::NeedsAuth("Hark 登录已过期".to_string());
  }
  if matches!(sess_resp.status().as_u16(), 403 | 429) || sess_resp.status().is_server_error() {
    return ProtocolOutcome::FallbackWebView(format!("Hark 会话检查被限流/风控 (HTTP {})，未判定登出", sess_resp.status().as_u16()));
  }
  let sess_text = sess_resp.text().await.unwrap_or_default();
  let trimmed = sess_text.trim();
  if trimmed == "null" || trimmed.is_empty() {
    return ProtocolOutcome::NeedsAuth("Hark 未登录".to_string());
  }
  let Ok(sess_val) = serde_json::from_str::<Value>(trimmed) else {
    return ProtocolOutcome::NeedsAuth("Hark 会话无效".to_string());
  };
  if !sess_val.get("user").is_some_and(|u| u.is_object())
    && !sess_val.get("session").is_some_and(|u| u.is_object())
  {
    return ProtocolOutcome::NeedsAuth("Hark 会话无效".to_string());
  }
  let mut email = sess_val
    .get("user")
    .and_then(|u| u.get("email"))
    .and_then(|v| v.as_str())
    .map(|s| s.trim().to_ascii_lowercase())
    .filter(|s| s.contains('@'));
  let mut name = sess_val
    .get("user")
    .and_then(|u| u.get("name"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string);

  let (mut quota_text, mut quota_percent, mut quota_detail) = (None, None, None);
  if let Ok(bill_resp) = client
    .get(format!("{HARK_API_BASE}/billing/summary"))
    .headers(hark_headers(cookie_header))
    .send()
    .await
  {
    let code = bill_resp.status().as_u16();
    if code == 401 {
      return ProtocolOutcome::NeedsAuth("Hark 登录已过期".to_string());
    }
    if bill_resp.status().is_success() {
      if let Ok(bill_val) = bill_resp.json::<Value>().await {
        if let Some((qt, qp, qd)) = parse_hark_billing_summary(&bill_val) {
          quota_text = qt;
          quota_percent = qp;
          quota_detail = Some(qd);
        }
      }
    }
  }

  if email.is_none() {
    if let Ok(prof_resp) = client
      .get(format!("{HARK_API_BASE}/profile"))
      .headers(hark_headers(cookie_header))
      .send()
      .await
    {
      if prof_resp.status().is_success() {
        if let Ok(prof_val) = prof_resp.json::<Value>().await {
          email = prof_val
            .get("email")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| s.contains('@'));
          if name.is_none() {
            name = prof_val
              .get("name")
              .and_then(|v| v.as_str())
              .map(str::trim)
              .filter(|s| !s.is_empty())
              .map(ToString::to_string);
          }
        }
      }
    }
  }

  ProtocolOutcome::Ok(HarkAccountStatus {
    email,
    name,
    quota_text,
    quota_percent,
    quota_detail,
  })
}

fn extract_hark_pending_approval_inner(
  val: &Value,
  cid: &str,
  ignored_request_ids: &HashSet<String>,
  parent_dispatch_id: Option<&str>,
  depth: u8,
) -> Option<DirectApprovalRequest> {
  if depth > 8 {
    return None;
  }
  match val {
    Value::Object(map) => {
      let own_dispatch = map
        .get("dispatchId")
        .or_else(|| map.get("dispatch_id"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(parent_dispatch_id);

      let obj_status = map
        .get("status")
        .and_then(|v| v.as_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
      let terminal = matches!(
        obj_status.as_str(),
        "completed" | "cancelled" | "failed" | "resolved" | "approved" | "denied"
      );

      if !terminal
        && map
          .get("userInputResolution")
          .is_none_or(|v| v.is_null())
      {
        if let Some(req_obj) = map.get("userInputRequest").and_then(|v| v.as_object()) {
          let request_id = req_obj
            .get("requestId")
            .or_else(|| req_obj.get("id"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
          if !request_id.is_empty() && !ignored_request_ids.contains(&request_id) {
            let dispatch_id = own_dispatch
              .or_else(|| {
                req_obj
                  .get("dispatchId")
                  .and_then(|v| v.as_str())
                  .map(str::trim)
                  .filter(|s| !s.is_empty())
              })
              .map(ToString::to_string);
            let display_hint = req_obj
              .get("displayHint")
              .and_then(|v| v.as_str())
              .map(str::trim)
              .filter(|s| !s.is_empty())
              .map(ToString::to_string);
            let summary = req_obj
              .get("prompt")
              .or_else(|| req_obj.get("title"))
              .or_else(|| req_obj.get("description"))
              .and_then(|v| v.as_str())
              .map(str::trim)
              .filter(|s| !s.is_empty())
              .unwrap_or("Hark 请求授权确认")
              .to_string();

            let mut options = Vec::new();
            if let Some(choices) = req_obj.get("choices").and_then(|v| v.as_array()) {
              for ch in choices {
                if let Some(s) = ch.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                  options.push(DirectApprovalOption {
                    label: s.to_string(),
                    decision: s.to_string(),
                    destructive: false,
                  });
                }
              }
            } else if let Some(cand_arr) = req_obj
              .get("cardFill")
              .and_then(|c| c.get("candidates"))
              .and_then(|v| v.as_array())
            {
              if let Some(first_id) = cand_arr
                .first()
                .and_then(|c| c.get("secretId"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
              {
                options.push(DirectApprovalOption {
                  label: "允许填充".to_string(),
                  decision: serde_json::json!({ "approved": true, "secretId": first_id }).to_string(),
                  destructive: false,
                });
                options.push(DirectApprovalOption {
                  label: "拒绝".to_string(),
                  decision: serde_json::json!({ "approved": false }).to_string(),
                  destructive: true,
                });
              }
            }
            if options.is_empty() {
              options.push(DirectApprovalOption {
                label: "允许".to_string(),
                decision: "approve".to_string(),
                destructive: false,
              });
              options.push(DirectApprovalOption {
                label: "拒绝".to_string(),
                decision: "deny".to_string(),
                destructive: true,
              });
            }

            return Some(DirectApprovalRequest {
              provider: "hark".to_string(),
              approval_id: request_id,
              conversation_id: if cid.is_empty() { None } else { Some(cid.to_string()) },
              dispatch_id,
              display_hint,
              message_revision: None,
              allow_always_scope: None,
              input_mode: None,
              input_placeholder: None,
              summary,
              options,
            });
          }
        }
      }

      for v in map.values() {
        if let Some(found) =
          extract_hark_pending_approval_inner(v, cid, ignored_request_ids, own_dispatch, depth + 1)
        {
          return Some(found);
        }
      }
      None
    }
    Value::Array(arr) => {
      for item in arr {
        if let Some(found) = extract_hark_pending_approval_inner(
          item,
          cid,
          ignored_request_ids,
          parent_dispatch_id,
          depth + 1,
        ) {
          return Some(found);
        }
      }
      None
    }
    _ => None,
  }
}

fn extract_hark_pending_approval(
  val: &Value,
  cid: &str,
  ignored_request_ids: &HashSet<String>,
) -> Option<DirectApprovalRequest> {
  extract_hark_pending_approval_inner(val, cid, ignored_request_ids, None, 0)
}

fn upsert_hark_approval_state(
  messages: &mut HashMap<String, HarkMsgState>,
  req: DirectApprovalRequest,
) {
  let id = format!("hark-approval-{}", req.approval_id);
  messages.insert(
    id.clone(),
    HarkMsgState {
      id,
      role: "assistant".to_string(),
      content: String::new(),
      is_streaming: false,
      job_status: "requires_approval".to_string(),
      error: None,
      artifacts: Vec::new(),
      attachments: Vec::new(),
      pending_approval: Some(req),
    },
  );
}

#[cfg(test)]
fn apply_hark_frame_val(parsed: &Value, messages: &mut HashMap<String, HarkMsgState>) {
  let empty = HashSet::new();
  apply_hark_frame_val_with_ctx(parsed, "", &empty, messages);
}

fn apply_hark_frame_val_with_ctx(
  parsed: &Value,
  cid: &str,
  ignored_request_ids: &HashSet<String>,
  messages: &mut HashMap<String, HarkMsgState>,
) {
  let kind = parsed.get("type").and_then(|v| v.as_str()).unwrap_or("");
  if kind == "snapshot" {
    let data = parsed.get("data").unwrap_or(parsed);
    if let Some(arr) = data.get("messages").and_then(|v| v.as_array()) {
      for m in arr {
        upsert_hark_msg_with_ctx(None, m, cid, ignored_request_ids, messages);
      }
    } else if let Some(obj) = data.get("messages").and_then(|v| v.as_object()) {
      for (id, m) in obj {
        upsert_hark_msg_with_ctx(Some(id.as_str()), m, cid, ignored_request_ids, messages);
      }
    }
    for extra_key in ["windows", "asks"] {
      if let Some(extra) = data.get(extra_key) {
        if let Some(req) = extract_hark_pending_approval(extra, cid, ignored_request_ids) {
          upsert_hark_approval_state(messages, req);
        }
      }
    }
  } else if kind == "patches" {
    let patches = parsed
      .get("data")
      .and_then(|v| v.as_array())
      .or_else(|| parsed.get("patches").and_then(|v| v.as_array()));
    if let Some(arr) = patches {
      for p in arr {
        let op = p.get("op").and_then(|v| v.as_str()).unwrap_or("");
        match op {
          "entry_add" | "message_add" => {
            if let Some(req) = extract_hark_pending_approval(p, cid, ignored_request_ids) {
              upsert_hark_approval_state(messages, req);
            }
            let entry_kind = p.get("entry").and_then(|v| v.as_str()).unwrap_or("message");
            if entry_kind != "message" {
              let kind_low = entry_kind.to_ascii_lowercase();
              if (kind_low.contains("approval")
                || kind_low.contains("permission")
                || kind_low.contains("confirm")
                || kind_low.contains("consent")
                || kind_low.contains("authorize"))
                && !messages
                  .values()
                  .any(|m| m.pending_approval.is_some())
              {
                let id = p
                  .get("id")
                  .or_else(|| p.get("entryId"))
                  .and_then(|v| v.as_str())
                  .unwrap_or("hark-approval-prompt")
                  .to_string();
                messages.insert(
                  id.clone(),
                  HarkMsgState {
                    id,
                    role: "assistant".to_string(),
                    content: String::new(),
                    is_streaming: false,
                    job_status: "requires_approval".to_string(),
                    error: Some("Hark 当前操作需要授权或交互确认，请切回「网页端」处理".to_string()),
                    artifacts: Vec::new(),
                    attachments: Vec::new(),
                    pending_approval: None,
                  },
                );
              }
              continue;
            }
            let id = p.get("id").or_else(|| p.get("messageId")).and_then(|v| v.as_str());
            if let Some(m) = p.get("value").or_else(|| p.get("message")) {
              upsert_hark_msg_with_ctx(id, m, cid, ignored_request_ids, messages);
            }
          }
          "message_update" => {
            let id = p.get("id").or_else(|| p.get("messageId")).and_then(|v| v.as_str()).unwrap_or("");
            let fields = p.get("fields").unwrap_or(p);
            let extracted_approval = extract_hark_pending_approval(fields, cid, ignored_request_ids);
            if let Some(existing) = messages.get_mut(id) {
              if let Some(c) = fields
                .get("content")
                .or_else(|| fields.get("text"))
                .or_else(|| fields.get("message"))
                .and_then(|v| v.as_str())
              {
                existing.content = c.to_string();
              }
              if let Some(delta) = fields.get("delta").and_then(|v| v.as_str()) {
                existing.content.push_str(delta);
              }
              if let Some(s) = fields.get("isStreaming").and_then(|v| v.as_bool()) {
                existing.is_streaming = s;
              }
              if let Some(js) = fields.get("jobStatus").and_then(|v| v.as_str()) {
                existing.job_status = js.to_string();
              }
              if let Some(err) = fields.get("error").and_then(|v| v.as_str()) {
                existing.error = Some(err.to_string());
              }
              if let Some(arts) = fields.get("artifacts").and_then(|v| v.as_array()) {
                existing.artifacts = arts.clone();
              }
              if let Some(atts) = fields.get("attachments").and_then(|v| v.as_array()) {
                existing.attachments = atts.clone();
              }
              if let Some(req) = extracted_approval {
                existing.pending_approval = Some(req);
              }
            } else if let Some(req) = extracted_approval {
              upsert_hark_approval_state(messages, req);
            }
          }
          "panel_add" | "panel_update" | "tool_use_add" | "tool_use_update" => {
            if let Some(req) = extract_hark_pending_approval(p, cid, ignored_request_ids) {
              upsert_hark_approval_state(messages, req);
            } else {
              let resolved_status = p
                .get("fields")
                .and_then(|f| f.get("status"))
                .or_else(|| p.get("status"))
                .and_then(|v| v.as_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
              let has_res = p
                .get("fields")
                .and_then(|f| f.get("userInputResolution"))
                .or_else(|| p.get("userInputResolution"))
                .is_some_and(|v| !v.is_null());
              if has_res
                || matches!(
                  resolved_status.as_str(),
                  "resolved" | "approved" | "denied" | "cancelled" | "completed"
                )
              {
                let did = p
                  .get("dispatchId")
                  .or_else(|| p.get("fields").and_then(|f| f.get("dispatchId")))
                  .and_then(|v| v.as_str());
                let rid = p
                  .get("requestId")
                  .or_else(|| p.get("fields").and_then(|f| f.get("requestId")))
                  .and_then(|v| v.as_str());
                messages.retain(|_, m| {
                  let Some(ref pa) = m.pending_approval else {
                    return true;
                  };
                  let match_req = rid.is_some_and(|r| pa.approval_id == r);
                  let match_disp = did.is_some_and(|d| pa.dispatch_id.as_deref() == Some(d));
                  !(match_req || match_disp)
                });
              }
            }
          }
          _ => {}
        }
      }
    }
  }
}

#[cfg(test)]
fn apply_hark_frame(raw_frame: &str, messages: &mut HashMap<String, HarkMsgState>) {
  let Ok(parsed) = serde_json::from_str::<Value>(raw_frame) else {
    return;
  };
  apply_hark_frame_val(&parsed, messages);
}

fn apply_hark_frame_with_ctx(
  raw_frame: &str,
  cid: &str,
  ignored_request_ids: &HashSet<String>,
  messages: &mut HashMap<String, HarkMsgState>,
) {
  let Ok(parsed) = serde_json::from_str::<Value>(raw_frame) else {
    return;
  };
  apply_hark_frame_val_with_ctx(&parsed, cid, ignored_request_ids, messages);
}

fn upsert_hark_msg_with_ctx(
  fallback_id: Option<&str>,
  m: &Value,
  cid: &str,
  ignored_request_ids: &HashSet<String>,
  messages: &mut HashMap<String, HarkMsgState>,
) {
  let Some(id) = m.get("id").and_then(|v| v.as_str()).or(fallback_id) else {
    return;
  };
  let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("").to_string();
  let content = m
    .get("content")
    .or_else(|| m.get("text"))
    .or_else(|| m.get("message"))
    .and_then(|v| v.as_str())
    .unwrap_or("")
    .to_string();
  let is_streaming = m.get("isStreaming").and_then(|v| v.as_bool()).unwrap_or(false);
  let job_status = m.get("jobStatus").and_then(|v| v.as_str()).unwrap_or("").to_string();
  let error = m.get("error").and_then(|v| v.as_str()).map(ToString::to_string);
  let artifacts = m
    .get("artifacts")
    .and_then(|v| v.as_array())
    .cloned()
    .unwrap_or_default();
  let attachments = m
    .get("attachments")
    .and_then(|v| v.as_array())
    .cloned()
    .unwrap_or_default();
  let pending_approval = extract_hark_pending_approval(m, cid, ignored_request_ids);
  messages.insert(
    id.to_string(),
    HarkMsgState {
      id: id.to_string(),
      role,
      content,
      is_streaming,
      job_status,
      error,
      artifacts,
      attachments,
      pending_approval,
    },
  );
}

fn classify_media_kind(mime: Option<&str>, name_or_url: &str) -> &'static str {
  let lower = name_or_url.to_ascii_lowercase();
  if let Some(m) = mime {
    let ml = m.to_ascii_lowercase();
    if ml.starts_with("image/") {
      return "image";
    }
    if ml.starts_with("video/") {
      return "video";
    }
  }
  if lower.ends_with(".png")
    || lower.ends_with(".jpg")
    || lower.ends_with(".jpeg")
    || lower.ends_with(".webp")
    || lower.ends_with(".gif")
  {
    "image"
  } else if lower.ends_with(".mp4") || lower.ends_with(".webm") || lower.ends_with(".mov") {
    "video"
  } else {
    "file"
  }
}

fn hark_str_field<'a>(item: &'a Value, keys: &[&str]) -> Option<&'a str> {
  keys
    .iter()
    .find_map(|k| item.get(*k).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()))
}

async fn presign_hark_image_keys(
  client: &reqwest::Client,
  cookie_header: &str,
  keys: &[String],
) -> HashMap<String, String> {
  let mut unique_keys = Vec::new();
  let mut seen = HashSet::new();
  for k in keys {
    let trimmed = k.trim();
    if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
      unique_keys.push(trimmed.to_string());
    }
  }
  let mut out = HashMap::new();
  if unique_keys.is_empty() {
    return out;
  }
  match client
    .post(format!("{HARK_API_BASE}/images/presign"))
    .headers(hark_headers(cookie_header))
    .json(&serde_json::json!({ "keys": unique_keys }))
    .send()
    .await
  {
    Ok(resp) if resp.status().is_success() => {
      if let Ok(val) = resp.json::<Value>().await {
        if let Some(urls) = val.get("urls").and_then(|v| v.as_object()) {
          for (k, v) in urls {
            if let Some(u) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
              out.insert(k.clone(), u.to_string());
            }
          }
        }
        eprintln!("[hark-media] presigned {}/{} keys", out.len(), unique_keys.len());
      }
    }
    Ok(resp) => {
      eprintln!("[hark-media] POST /images/presign HTTP {}", resp.status().as_u16());
    }
    Err(err) => {
      eprintln!("[hark-media] POST /images/presign err: {}", err);
    }
  }
  out
}

async fn resolve_hark_media_items(
  client: &reqwest::Client,
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  items: &[Value],
) -> Vec<GroupMediaAttachment> {
  if items.is_empty() {
    return Vec::new();
  }
  let mut presign_keys = Vec::new();
  for item in items {
    let has_direct = hark_str_field(item, &["downloadUrl", "download_url", "publicUrl", "signedUrl", "fileUrl", "videoUrl", "url"]).is_some();
    if !has_direct {
      if let Some(k) = hark_str_field(item, &["s3Key", "s3_key"]) {
        presign_keys.push(k.to_string());
      }
    }
  }
  let presigned = presign_hark_image_keys(client, cookie_header, &presign_keys).await;

  let mut media = Vec::new();
  let mut seen_dedup = HashSet::new();
  for item in items {
    if media.len() >= 12 {
      break;
    }
    let s3_key = hark_str_field(item, &["s3Key", "s3_key"]);
    let raw_url = hark_str_field(item, &["downloadUrl", "download_url", "publicUrl", "signedUrl", "fileUrl", "videoUrl", "url"])
      .or_else(|| s3_key.and_then(|k| presigned.get(k).map(String::as_str)))
      .or_else(|| {
        hark_str_field(item, &["previewUrl", "preview_url"]).filter(|u| {
          u.starts_with("https://") || u.starts_with("http://") || u.starts_with("data:")
        })
      });
    let Some(raw_url) = raw_url else {
      continue;
    };
    let full_url = if raw_url.starts_with("https://")
      || raw_url.starts_with("http://")
      || raw_url.starts_with("data:")
    {
      raw_url.to_string()
    } else if raw_url.starts_with('/') {
      format!("https://app.hark.com{raw_url}")
    } else {
      format!("https://app.hark.com/{raw_url}")
    };
    let dedup_id = s3_key
      .map(|k| format!("s3:{k}"))
      .unwrap_or_else(|| format!("url:{full_url}"));
    if !seen_dedup.insert(dedup_id) {
      continue;
    }

    let mut mime = hark_str_field(item, &["mediaType", "mimeType", "contentType", "mime_type"])
      .map(ToString::to_string);
    let name = hark_str_field(item, &["name", "filename", "fileName", "file_name", "path"])
      .map(ToString::to_string)
      .or_else(|| {
        s3_key
          .and_then(|k| k.rsplit('/').next())
          .filter(|s| !s.is_empty())
          .map(ToString::to_string)
      });
    let mut kind = classify_media_kind(
      mime.as_deref(),
      name.as_deref().or(s3_key).unwrap_or(&full_url),
    );
    if kind == "file" && s3_key.is_some() {
      let has_non_image_mime = mime
        .as_deref()
        .is_some_and(|m| !m.to_ascii_lowercase().starts_with("image/"));
      let hint_low = name
        .as_deref()
        .or(s3_key)
        .unwrap_or("")
        .to_ascii_lowercase();
      let has_known_non_image_ext = [
        ".pdf", ".txt", ".md", ".csv", ".json", ".zip", ".doc", ".docx", ".xls", ".xlsx",
        ".mp3", ".wav", ".ogg",
      ]
      .iter()
      .any(|ext| hint_low.ends_with(ext));
      if !has_non_image_mime && !has_known_non_image_ext {
        kind = "image";
      }
    }

    let resolved_url = if kind == "image" && !full_url.starts_with("data:") {
      fetch_media_as_data_url(
        proxy_url,
        &crate::providers::ProviderId::hark(),
        cookie_header,
        &full_url,
        mime.as_deref().unwrap_or("image/png"),
        12 * 1024 * 1024,
      )
      .await
      .unwrap_or(full_url)
    } else {
      full_url
    };
    if mime.is_none() {
      if let Some(rest) = resolved_url.strip_prefix("data:") {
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
      url: resolved_url,
      mime_type: mime,
      name,
      local_path: None,
      text_preview: None,
      size_bytes: None,
      sync_blob_sha256: None,
    });
  }
  media
}

pub fn parse_hark_cid_from_thread_url(raw: &str) -> Option<String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return None;
  }
  if let Ok(u) = url::Url::parse(trimmed) {
    if let Some(cid) = u
      .query_pairs()
      .find(|(k, _)| k == "cid" || k == "conversationId")
      .map(|(_, v)| v.trim().to_string())
      .filter(|s| !s.is_empty())
    {
      return Some(cid);
    }
    if let Some(mut segs) = u.path_segments() {
      while let Some(seg) = segs.next() {
        if matches!(seg, "chat" | "c" | "conversations") {
          if let Some(id) = segs.next().map(str::trim).filter(|s| !s.is_empty()) {
            if id != "main" && id != "new" {
              return Some(id.to_string());
            }
          }
        }
      }
    }
    return None;
  }
  if !trimmed.contains('/') && !trimmed.contains(' ') {
    return Some(trimmed.to_string());
  }
  None
}

async fn fetch_main_hark_conversation(
  client: &reqwest::Client,
  cookie_header: &str,
  tz: &str,
) -> ProtocolOutcome<String> {
  let main_resp = match client
    .get(format!("{HARK_API_BASE}/conversations/main"))
    .query(&[("timezone", tz)])
    .headers(hark_headers(cookie_header))
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("Hark 获取主会话失败: {e}")),
  };
  if main_resp.status().as_u16() == 401 || main_resp.status().as_u16() == 403 {
    return ProtocolOutcome::NeedsAuth("Hark 登录已过期".to_string());
  }
  if !main_resp.status().is_success() {
    return ProtocolOutcome::FallbackWebView(format!(
      "Hark 主会话返回 HTTP {}",
      main_resp.status().as_u16()
    ));
  }
  let Ok(main_json) = main_resp.json::<Value>().await else {
    return ProtocolOutcome::FallbackWebView("Hark 主会话 JSON 解析失败".to_string());
  };
  let Some(cid) = main_json
    .get("conversationId")
    .or_else(|| main_json.get("id"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
  else {
    return ProtocolOutcome::FallbackWebView("Hark 主会话缺少 conversationId".to_string());
  };
  ProtocolOutcome::Ok(cid.to_string())
}

async fn upload_hark_attachments(
  client: &reqwest::Client,
  cookie_header: &str,
  cid: &str,
  attachments: &[DirectUploadAttachment],
) -> Result<Vec<Value>, String> {
  let mut out = Vec::with_capacity(attachments.len());
  for att in attachments {
    let raw_bytes = base64::engine::general_purpose::STANDARD
      .decode(att.data_base64.trim())
      .map_err(|e| format!("解码附件「{}」失败: {e}", att.name))?;
    let byte_len = raw_bytes.len() as u64;
    let mime = if att.mime_type.trim().is_empty() {
      "application/octet-stream"
    } else {
      att.mime_type.trim()
    };
    let presign_resp = client
      .post(format!("{HARK_API_BASE}/files/upload/{cid}/presign"))
      .headers(hark_headers(cookie_header))
      .json(&serde_json::json!({
        "filename": att.name,
        "content_type": mime,
        "size": byte_len,
      }))
      .send()
      .await
      .map_err(|e| format!("Hark 申请上传签名失败: {e}"))?;
    let p_status = presign_resp.status().as_u16();
    if p_status == 401 || p_status == 403 {
      return Err("NEEDS_AUTH:Hark 登录已过期".to_string());
    }
    if !presign_resp.status().is_success() {
      return Err(format!("Hark 上传签名返回 HTTP {p_status}"));
    }
    let pj = presign_resp
      .json::<Value>()
      .await
      .map_err(|e| format!("Hark 上传签名 JSON 无效: {e}"))?;
    let upload_url = pj
      .get("upload_url")
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .ok_or_else(|| "Hark 预签名缺少 upload_url".to_string())?;
    let attachment_id = pj
      .get("attachment_id")
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .ok_or_else(|| "Hark 预签名缺少 attachment_id".to_string())?;
    let s3_key = pj
      .get("s3_key")
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .ok_or_else(|| "Hark 预签名缺少 s3_key".to_string())?;
    let path = pj
      .get("path")
      .and_then(|v| v.as_str())
      .unwrap_or("");
    let put_ct = pj
      .get("content_type")
      .and_then(|v| v.as_str())
      .filter(|s| !s.trim().is_empty())
      .unwrap_or(mime);

    let put_resp = client
      .put(upload_url)
      .header(reqwest::header::CONTENT_TYPE, put_ct)
      .body(raw_bytes)
      .send()
      .await
      .map_err(|e| format!("Hark S3 文件直传失败: {e}"))?;
    if !put_resp.status().is_success() {
      return Err(format!("Hark S3 上传返回 HTTP {}", put_resp.status().as_u16()));
    }

    let fin_resp = client
      .post(format!("{HARK_API_BASE}/files/{cid}/{attachment_id}/finalize"))
      .headers(hark_headers(cookie_header))
      .json(&serde_json::json!({
        "s3_key": s3_key,
        "path": path,
      }))
      .send()
      .await
      .map_err(|e| format!("Hark 上传确认失败: {e}"))?;
    if !fin_resp.status().is_success() {
      return Err(format!("Hark 上传确认返回 HTTP {}", fin_resp.status().as_u16()));
    }
    let fj = fin_resp.json::<Value>().await.unwrap_or(Value::Null);
    out.push(serde_json::json!({
      "attachment_id": fj.get("attachment_id").and_then(|v| v.as_str()).unwrap_or(attachment_id),
      "name": fj.get("name").and_then(|v| v.as_str()).unwrap_or(att.name.as_str()),
      "media_type": fj.get("media_type").and_then(|v| v.as_str()).unwrap_or(put_ct),
      "size": fj.get("size").and_then(|v| v.as_u64()).unwrap_or(byte_len),
      "path": fj.get("path").and_then(|v| v.as_str()).unwrap_or(path),
      "s3_key": fj.get("s3_key").and_then(|v| v.as_str()).unwrap_or(s3_key),
      "kind": "file",
    }));
  }
  Ok(out)
}

async fn poll_hark_reply(
  client: &reqwest::Client,
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  cid: &str,
  manager_id: &str,
  before_ids: &HashSet<String>,
  mut messages: HashMap<String, HarkMsgState>,
  ignored_request_ids: &HashSet<String>,
  pre_texts: Option<HashMap<String, String>>,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
) -> ProtocolOutcome<ProtocolReply> {
  let mut last_emitted = String::new();
  let mut saw_change = pre_texts.is_none();
  let started_at = Instant::now();
  let hard_deadline = started_at + Duration::from_secs(240);
  let mut idle_deadline = started_at + Duration::from_secs(90);

  while Instant::now() < idle_deadline && Instant::now() < hard_deadline {
    let query: Vec<(&str, String)> = vec![
      ("conversationId", cid.to_string()),
      ("manager", manager_id.to_string()),
      ("v", "2".to_string()),
      ("mode", "in_tab".to_string()),
      ("dial", "initial".to_string()),
      ("first", "1".to_string()),
    ];

    if let Ok(poll_resp) = client
      .get(format!("{HARK_API_BASE}/sync/poll"))
      .query(&query)
      .headers(hark_headers(cookie_header))
      .send()
      .await
    {
      if poll_resp.status().is_success() {
        if let Ok(poll_json) = poll_resp.json::<Value>().await {
          if let Some(frames) = poll_json.get("frames").and_then(|v| v.as_array()) {
            for fr in frames {
              if let Some(raw_str) = fr.as_str() {
                apply_hark_frame_with_ctx(raw_str, cid, ignored_request_ids, &mut messages);
              } else if fr.is_object() {
                apply_hark_frame_val_with_ctx(fr, cid, ignored_request_ids, &mut messages);
              }
            }
          }
        }
      }
    }

    let allow_unchanged = started_at.elapsed() >= Duration::from_secs(15);
    let guard = pre_texts
      .as_ref()
      .map(|pt| (pt, &mut saw_change, allow_unchanged));
    if let Some(outcome) = evaluate_hark_poll_state_inner(
      &messages,
      before_ids,
      &mut last_emitted,
      &progress_tx,
      &mut idle_deadline,
      hard_deadline,
      guard,
    ) {
      match outcome {
        HarkPollDecision::NeedsApproval(partial_text, approval) => {
          return ProtocolOutcome::NeedsApproval {
            partial_text,
            thread_url: Some(format!("https://app.hark.com/chat/{cid}")),
            approval,
          };
        }
        HarkPollDecision::Error(msg) => return ProtocolOutcome::FallbackWebView(msg),
        HarkPollDecision::Complete(text, media_items) => {
          let mut media = resolve_hark_media_items(client, proxy_url, cookie_header, &media_items).await;
          // Text-carried media (markdown/bare URLs) was dropped before.
          for item in extract_markdown_media(&text) {
            if !media.iter().any(|m| m.url == item.url) {
              media.push(item);
            }
          }
          return ProtocolOutcome::Ok(ProtocolReply {
            text,
            media,
            thread_url: Some(format!("https://app.hark.com/chat/{cid}")),
          });
        }
      }
    }

    let sleep_ms = if !last_emitted.is_empty() { 300 } else { 450 };
    tokio::time::sleep(Duration::from_millis(sleep_ms)).await;
  }

  ProtocolOutcome::FallbackWebView("Hark 协议拉取回复超时，切换 WebView 兜底".to_string())
}

pub async fn send_and_poll_reply(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  timezone: Option<&str>,
  prompt: &str,
  attachments: &[DirectUploadAttachment],
  bound_thread_url: Option<&str>,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
  checkpoint: Option<SubmissionCheckpoint<'_, bool>>,
) -> ProtocolOutcome<ProtocolReply> {
  if cookie_header.trim().is_empty() {
    return ProtocolOutcome::NeedsAuth("缺少 Hark 登录 Cookie".to_string());
  }
  let client = match build_protocol_http_client(proxy_url, 60) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };
  let tz = timezone.filter(|s| !s.trim().is_empty()).unwrap_or("Asia/Shanghai");

  let bound_cid = bound_thread_url.and_then(parse_hark_cid_from_thread_url);
  let mut cid = if let Some(ref c) = bound_cid {
    c.clone()
  } else {
    match fetch_main_hark_conversation(&client, cookie_header, tz).await {
      ProtocolOutcome::Ok(c) => c,
      ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
      ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
      ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
    }
  };

  let mut messages: HashMap<String, HarkMsgState> = HashMap::new();
  let mut before_ids: HashSet<String> = HashSet::new();
  let ignored_ids = HashSet::new();
  let manager_id = Uuid::new_v4().hyphenated().to_string();

  if let Ok(pre_resp) = client
    .get(format!("{HARK_API_BASE}/sync/poll"))
    .query(&[
      ("conversationId", cid.as_str()),
      ("manager", manager_id.as_str()),
      ("v", "2"),
      ("mode", "in_tab"),
      ("dial", "initial"),
      ("first", "1"),
    ])
    .headers(hark_headers(cookie_header))
    .send()
    .await
  {
    if pre_resp.status().is_success() {
      if let Ok(pre_json) = pre_resp.json::<Value>().await {
        if let Some(frames) = pre_json.get("frames").and_then(|v| v.as_array()) {
          for fr in frames {
            if let Some(raw_str) = fr.as_str() {
              apply_hark_frame_with_ctx(raw_str, &cid, &ignored_ids, &mut messages);
            } else if fr.is_object() {
              apply_hark_frame_val_with_ctx(fr, &cid, &ignored_ids, &mut messages);
            }
          }
        }
        for id in messages.keys() {
          before_ids.insert(id.clone());
        }
      }
    }
  }

  let mut used_bound = bound_cid.is_some();
  let mut response_message_id = Uuid::new_v4().hyphenated().to_string();
  let mut send_ok = false;
  let mut last_send_err = String::new();

  for attempt in 0..2 {
    if attempt > 0 {
      if !used_bound {
        break;
      }
      cid = match fetch_main_hark_conversation(&client, cookie_header, tz).await {
        ProtocolOutcome::Ok(c) => c,
        ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
        ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
        ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
      };
      used_bound = false;
      response_message_id = Uuid::new_v4().hyphenated().to_string();
    }

    let uploaded_atts = if attachments.is_empty() {
      Vec::new()
    } else {
      match upload_hark_attachments(&client, cookie_header, &cid, attachments).await {
        Ok(list) => list,
        Err(e) => {
          if let Some(rest) = e.strip_prefix("NEEDS_AUTH:") {
            return ProtocolOutcome::NeedsAuth(rest.to_string());
          }
          return ProtocolOutcome::FallbackWebView(e);
        }
      }
    };

    let idempotency_key = Uuid::new_v4().hyphenated().to_string();
    let mut send_body = serde_json::json!({
      "timezone": tz,
      "conversationId": cid,
      "message": prompt,
      "idempotencyKey": idempotency_key,
      "responseMessageId": response_message_id,
    });
    if !uploaded_atts.is_empty() {
      send_body["attachments"] = Value::Array(uploaded_atts);
    }

    if let Some(checkpoint) = checkpoint {
      if let Err(error) = checkpoint(true).await {
        return ProtocolOutcome::FallbackWebView(error);
      }
    }
    let send_resp = match client
      .post(format!("{HARK_API_BASE}/messages/send"))
      .query(&[("cid", cid.as_str())])
      .headers(hark_headers(cookie_header))
      .json(&send_body)
      .send()
      .await
    {
      Ok(r) => r,
      Err(e) => return ProtocolOutcome::FallbackWebView(format!("Hark 发送请求失败: {e}")),
    };
    let status = send_resp.status().as_u16();
    if matches!(status, 400 | 401 | 403 | 404 | 422 | 429) {
      if let Some(checkpoint) = checkpoint {
        if let Err(error) = checkpoint(false).await {
          return ProtocolOutcome::FallbackWebView(error);
        }
      }
    }
    if status == 401 || status == 403 {
      return ProtocolOutcome::NeedsAuth("Hark 登录已过期".to_string());
    }
    if send_resp.status().is_success() {
      send_ok = true;
      break;
    }
    let body_snip: String = send_resp
      .text()
      .await
      .unwrap_or_default()
      .chars()
      .take(180)
      .collect();
    last_send_err = if body_snip.is_empty() {
      format!("Hark 发送返回 HTTP {status}")
    } else {
      format!("Hark 发送返回 HTTP {status}: {body_snip}")
    };
    if !(used_bound && matches!(status, 400 | 404 | 422)) {
      break;
    }
  }

  if !send_ok {
    return ProtocolOutcome::FallbackWebView(last_send_err);
  }

  poll_hark_reply(
    &client,
    proxy_url,
    cookie_header,
    &cid,
    &manager_id,
    &before_ids,
    messages,
    &ignored_ids,
    None,
    progress_tx,
  )
  .await
}

pub async fn resolve_approval_and_resume(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  conversation_id: &str,
  dispatch_id: &str,
  request_id: &str,
  decision_value: &str,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
) -> ProtocolOutcome<ProtocolReply> {
  if cookie_header.trim().is_empty() {
    return ProtocolOutcome::NeedsAuth("缺少 Hark 登录 Cookie".to_string());
  }
  let cid = conversation_id.trim();
  if cid.is_empty() {
    return ProtocolOutcome::FallbackWebView("Hark 审批缺少会话 ID，请切回网页端处理".to_string());
  }
  let client = match build_protocol_http_client(proxy_url, 35) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };

  let mut ignored_ids = HashSet::new();
  if !request_id.trim().is_empty() {
    ignored_ids.insert(request_id.trim().to_string());
  }
  let mut messages: HashMap<String, HarkMsgState> = HashMap::new();
  let mut before_ids: HashSet<String> = HashSet::new();
  let mut pre_texts: HashMap<String, String> = HashMap::new();
  let mut latest_assistant_id: Option<String> = None;
  let manager_id = Uuid::new_v4().hyphenated().to_string();

  if let Ok(pre_resp) = client
    .get(format!("{HARK_API_BASE}/sync/poll"))
    .query(&[
      ("conversationId", cid),
      ("manager", manager_id.as_str()),
      ("v", "2"),
      ("mode", "in_tab"),
      ("dial", "initial"),
      ("first", "1"),
    ])
    .headers(hark_headers(cookie_header))
    .send()
    .await
  {
    if pre_resp.status().is_success() {
      if let Ok(pre_json) = pre_resp.json::<Value>().await {
        if let Some(frames) = pre_json.get("frames").and_then(|v| v.as_array()) {
          for fr in frames {
            if let Some(raw_str) = fr.as_str() {
              apply_hark_frame_with_ctx(raw_str, cid, &ignored_ids, &mut messages);
            } else if fr.is_object() {
              apply_hark_frame_val_with_ctx(fr, cid, &ignored_ids, &mut messages);
            }
            if let Ok(val) = fr
              .as_str()
              .map(serde_json::from_str::<Value>)
              .transpose()
            {
              let v = val.as_ref().unwrap_or(fr);
              let kind = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
              if kind == "snapshot" {
                let data = v.get("data").unwrap_or(v);
                if let Some(arr) = data.get("messages").and_then(|m| m.as_array()) {
                  for item in arr.iter().rev() {
                    if item.get("role").and_then(|r| r.as_str()) == Some("assistant") {
                      if let Some(id) = item.get("id").and_then(|x| x.as_str()) {
                        latest_assistant_id = Some(id.to_string());
                        break;
                      }
                    }
                  }
                }
              } else if kind == "patches" {
                if let Some(arr) = v
                  .get("data")
                  .and_then(|x| x.as_array())
                  .or_else(|| v.get("patches").and_then(|x| x.as_array()))
                {
                  for p in arr {
                    let msg_val = p.get("value").or_else(|| p.get("message"));
                    if let Some(mv) = msg_val {
                      if mv.get("role").and_then(|r| r.as_str()) == Some("assistant") {
                        if let Some(id) = p
                          .get("id")
                          .or_else(|| p.get("messageId"))
                          .or_else(|| mv.get("id"))
                          .and_then(|x| x.as_str())
                        {
                          latest_assistant_id = Some(id.to_string());
                        }
                      }
                    }
                  }
                }
              }
            }
          }
        }
        for (id, m) in &messages {
          if m.role.eq_ignore_ascii_case("assistant") {
            pre_texts.insert(id.clone(), m.content.clone());
          }
          let low = m.job_status.to_ascii_lowercase();
          let is_active = m.is_streaming
            || m.pending_approval.is_some()
            || matches!(
              low.as_str(),
              "running"
                | "pending"
                | "queued"
                | "generating"
                | "searching"
                | "processing"
                | "waiting_approval"
                | "requires_action"
                | "pending_approval"
                | "awaiting_confirmation"
                | "waiting_confirmation"
                | "approval_required"
                | "needs_approval"
                | "requires_approval"
            );
          let is_latest = latest_assistant_id.as_deref() == Some(id.as_str());
          if !is_active && !is_latest {
            before_ids.insert(id.clone());
          }
        }
      }
    }
  }

  let body = serde_json::json!({
    "conversationId": cid,
    "dispatchId": dispatch_id,
    "requestId": request_id,
    "type": "user_input",
    "value": decision_value,
  });
  let resp = match client
    .post(format!("{HARK_API_BASE}/messages/tool-response"))
    .headers(hark_headers(cookie_header))
    .json(&body)
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("Hark 提交审批失败: {e}")),
  };
  let status = resp.status().as_u16();
  if status == 401 || status == 403 {
    return ProtocolOutcome::NeedsAuth("Hark 登录已过期".to_string());
  }
  if !resp.status().is_success() {
    let snip: String = resp.text().await.unwrap_or_default().chars().take(160).collect();
    return ProtocolOutcome::FallbackWebView(if snip.is_empty() {
      format!("Hark 审批提交返回 HTTP {status}")
    } else {
      format!("Hark 审批提交返回 HTTP {status}: {snip}")
    });
  }

  for m in messages.values_mut() {
    let low = m.job_status.to_ascii_lowercase();
    if matches!(
      low.as_str(),
      "waiting_approval"
        | "requires_action"
        | "pending_approval"
        | "awaiting_confirmation"
        | "waiting_confirmation"
        | "approval_required"
        | "needs_approval"
        | "requires_approval"
    ) {
      m.job_status.clear();
      m.error = None;
    }
  }

  poll_hark_reply(
    &client,
    proxy_url,
    cookie_header,
    cid,
    &manager_id,
    &before_ids,
    messages,
    &ignored_ids,
    Some(pre_texts),
    progress_tx,
  )
  .await
}

enum HarkPollDecision {
  NeedsApproval(String, DirectApprovalRequest),
  Error(String),
  Complete(String, Vec<Value>),
}

#[cfg(test)]
fn evaluate_hark_poll_state(
  messages: &HashMap<String, HarkMsgState>,
  before_ids: &HashSet<String>,
  last_emitted: &mut String,
  progress_tx: &Option<tokio::sync::mpsc::UnboundedSender<String>>,
  idle_deadline: &mut Instant,
  hard_deadline: Instant,
) -> Option<HarkPollDecision> {
  evaluate_hark_poll_state_inner(
    messages,
    before_ids,
    last_emitted,
    progress_tx,
    idle_deadline,
    hard_deadline,
    None,
  )
}

fn evaluate_hark_poll_state_inner(
  messages: &HashMap<String, HarkMsgState>,
  before_ids: &HashSet<String>,
  last_emitted: &mut String,
  progress_tx: &Option<tokio::sync::mpsc::UnboundedSender<String>>,
  idle_deadline: &mut Instant,
  hard_deadline: Instant,
  resume_guard: Option<(&HashMap<String, String>, &mut bool, bool)>,
) -> Option<HarkPollDecision> {
  let raw_candidates: Vec<&HarkMsgState> = messages
    .values()
    .filter(|m| m.role.eq_ignore_ascii_case("assistant") && !before_ids.contains(&m.id))
    .collect();

  if raw_candidates.is_empty() {
    return None;
  }

  let new_assistant: Vec<&HarkMsgState> = if let Some((pre_texts, _, _)) = resume_guard.as_ref() {
    let brand_new: Vec<&HarkMsgState> = raw_candidates
      .iter()
      .copied()
      .filter(|m| !pre_texts.contains_key(&m.id))
      .collect();
    if !brand_new.is_empty() {
      brand_new
    } else {
      raw_candidates
    }
  } else {
    raw_candidates
  };

  let best_payload = new_assistant
    .iter()
    .filter(|m| !m.content.trim().is_empty() || !m.artifacts.is_empty() || !m.attachments.is_empty())
    .max_by_key(|m| (m.content.len(), m.artifacts.len() + m.attachments.len()));

  let any_active = new_assistant.iter().any(|m| {
    let low = m.job_status.to_ascii_lowercase();
    m.is_streaming
      || matches!(
        low.as_str(),
        "running" | "pending" | "queued" | "generating" | "searching" | "processing"
      )
  });

  let defer_old_status = if let Some((pre_texts, saw_change, allow_unchanged)) = resume_guard {
    if any_active
      || new_assistant
        .iter()
        .any(|m| pre_texts.get(&m.id).is_none_or(|old| old != &m.content))
    {
      *saw_change = true;
    }
    (!*saw_change && !allow_unchanged, Some(pre_texts))
  } else {
    (false, None)
  };

  for m in &new_assistant {
    if let Some(ref req) = m.pending_approval {
      let partial = best_payload
        .map(|b| b.content.clone())
        .unwrap_or_default();
      return Some(HarkPollDecision::NeedsApproval(partial, req.clone()));
    }
    let low = m.job_status.to_ascii_lowercase();
    if matches!(
      low.as_str(),
      "waiting_approval"
        | "requires_action"
        | "pending_approval"
        | "awaiting_confirmation"
        | "waiting_confirmation"
        | "approval_required"
        | "needs_approval"
        | "requires_approval"
    ) {
      if defer_old_status.0 && defer_old_status.1.is_some_and(|pt| pt.contains_key(&m.id)) {
        continue;
      }
      return Some(HarkPollDecision::Error(
        m.error
          .clone()
          .unwrap_or_else(|| "Hark 当前操作需要授权或交互确认，请切回「网页端」处理".to_string()),
      ));
    }
    if matches!(low.as_str(), "failed" | "error" | "cancelled") || m.error.is_some() {
      return Some(HarkPollDecision::Error(
        m.error.clone().unwrap_or_else(|| format!("Hark 任务状态异常: {}", m.job_status)),
      ));
    }
  }

  if !any_active && defer_old_status.0 {
    return None;
  }

  if let Some(best) = best_payload {
    if !best.content.trim().is_empty() && best.content != *last_emitted {
      *last_emitted = best.content.clone();
      if let Some(ref tx) = progress_tx {
        let _ = tx.send(best.content.clone());
      }
      *idle_deadline = (Instant::now() + Duration::from_secs(75)).min(hard_deadline);
    } else if any_active {
      *idle_deadline = (Instant::now() + Duration::from_secs(60)).min(hard_deadline);
    }

    if !any_active {
      let mut all_media_items = Vec::new();
      for m in &new_assistant {
        all_media_items.extend(m.artifacts.iter().cloned());
        all_media_items.extend(m.attachments.iter().cloned());
      }
      return Some(HarkPollDecision::Complete(best.content.clone(), all_media_items));
    }
  } else if any_active {
    *idle_deadline = (Instant::now() + Duration::from_secs(60)).min(hard_deadline);
  }

  None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarkPkceStart {
  pub verifier: String,
  pub nonce: String,
}

#[derive(Debug, Clone)]
pub struct HarkSocialOAuthStart {
  pub browser_url: String,
  pub region: Option<String>,
  pub pkce: HarkPkceStart,
}

pub fn generate_hark_pkce() -> HarkPkceStart {
  use base64::Engine as _;
  use rand::RngCore as _;
  use sha2::Digest as _;

  let mut bytes = [0u8; 32];
  rand::thread_rng().fill_bytes(&mut bytes);
  let verifier = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
  let digest = sha2::Sha256::digest(verifier.as_bytes());
  let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest);
  HarkPkceStart {
    verifier,
    nonce: format!("pkce.{challenge}"),
  }
}

pub fn build_hark_callback_url(nonce: &str, loopback_port: Option<u16>) -> Result<String, String> {
  let mut cb = url::Url::parse("hark-desktop://sign-in")
    .map_err(|e| format!("构造 Hark 回调地址失败: {e}"))?;
  {
    let mut qp = cb.query_pairs_mut();
    qp.append_pair("nonce", nonce);
    if let Some(port) = loopback_port {
      qp.append_pair("loopback_port", &port.to_string());
    }
  }
  Ok(cb.to_string())
}

pub fn build_hark_expo_proxy_url(auth_url: &str, region: Option<&str>) -> Result<String, String> {
  let mut proxy = url::Url::parse("https://app.hark.com/api/auth/expo-authorization-proxy")
    .map_err(|e| format!("构造 Hark 授权代理地址失败: {e}"))?;
  {
    let mut qp = proxy.query_pairs_mut();
    qp.append_pair("authorizationURL", auth_url);
    if let Some(r) = region.map(str::trim).filter(|s| !s.is_empty()) {
      qp.append_pair("hark_region", r);
    }
  }
  Ok(proxy.to_string())
}

#[cfg(mobile)]
pub fn parse_hark_callback_url(callback_url: &str) -> Option<crate::platform::HarkOAuthCallbackPayload> {
  let parsed = url::Url::parse(callback_url.trim()).ok()?;
  if !parsed.scheme().eq_ignore_ascii_case("hark-desktop") {
    return None;
  }
  let mut payload = crate::platform::HarkOAuthCallbackPayload::default();
  for (k, v) in parsed.query_pairs() {
    let val = v.trim();
    if val.is_empty() {
      continue;
    }
    match k.as_ref() {
      "nonce" => payload.nonce = Some(val.to_string()),
      "code" => payload.code = Some(val.to_string()),
      "region" | "hark_region" => payload.region = Some(val.to_string()),
      "cookie" => payload.cookie = Some(val.to_string()),
      "error" | "error_description" if payload.error.is_none() => {
        payload.error = Some(val.to_string())
      }
      _ => {}
    }
  }
  if payload.code.is_none() && payload.cookie.is_none() && payload.error.is_none() {
    return None;
  }
  Some(payload)
}

pub async fn start_hark_desktop_oauth(
  proxy_url: Option<&url::Url>,
  provider: &str,
  loopback_port: Option<u16>,
) -> Result<HarkSocialOAuthStart, String> {
  let pkce = generate_hark_pkce();
  let cb = build_hark_callback_url(&pkce.nonce, loopback_port)?;
  let client = build_protocol_http_client(proxy_url, 20)?;
  let provider_clean = match provider.trim().to_ascii_lowercase().as_str() {
    "apple" => "apple",
    _ => "google",
  };
  let body = serde_json::json!({
    "provider": provider_clean,
    "callbackURL": cb,
    "errorCallbackURL": cb,
    "disableRedirect": true,
  });

  let resp = client
    .post(format!("{HARK_API_BASE}/auth/sign-in/social"))
    .header(reqwest::header::ORIGIN, "https://app.hark.com")
    .header(reqwest::header::REFERER, "https://app.hark.com/login")
    .json(&body)
    .send()
    .await
    .map_err(|e| format!("请求 Hark OAuth 启动接口失败: {e}"))?;

  let header_region = resp
    .headers()
    .get("x-hark-region")
    .and_then(|v| v.to_str().ok())
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty());
  let retry_after_secs = resp
    .headers()
    .get(reqwest::header::RETRY_AFTER)
    .and_then(|v| v.to_str().ok())
    .and_then(|s| s.trim().parse::<u64>().ok());
  let status = resp.status();
  let text = resp
    .text()
    .await
    .map_err(|e| format!("读取 Hark OAuth 启动响应失败: {e}"))?;
  if !status.is_success() {
    if status.as_u16() == 429 {
      let wait_hint = match retry_after_secs {
        Some(s) if s >= 60 => format!("，约需等待 {} 分钟，或更换该账号代理节点后重试", (s + 59) / 60),
        Some(s) => format!("，约需等待 {s} 秒，或更换该账号代理节点后重试"),
        None => "，请稍后或更换该账号代理节点后重试".to_string(),
      };
      return Err(format!("Hark 接口触发临时限流（HTTP 429{wait_hint}）"));
    }
    let msg = serde_json::from_str::<Value>(&text)
      .ok()
      .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(ToString::to_string))
      .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
    return Err(format!("Hark OAuth 启动失败: {msg}"));
  }

  let parsed: Value =
    serde_json::from_str(&text).map_err(|_| "Hark OAuth 启动响应格式异常".to_string())?;
  let auth_url = parsed
    .get("url")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .ok_or_else(|| "Hark OAuth 响应缺少授权地址".to_string())?;
  let region = header_region.or_else(|| Some("us".to_string()));
  let browser_url = build_hark_expo_proxy_url(auth_url, region.as_deref())?;
  Ok(HarkSocialOAuthStart {
    browser_url,
    region,
    pkce,
  })
}

fn push_set_cookie_string(raw_line: &str, out: &mut Vec<Value>, now_secs: i64) {
  let trimmed = raw_line.trim();
  if trimmed.is_empty() {
    return;
  }
  let mut parts = trimmed.split(';');
  let Some(kv) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
    return;
  };
  let Some((name, value)) = kv.split_once('=') else {
    return;
  };
  let name = name.trim();
  if name.is_empty() {
    return;
  }

  let mut domain = "app.hark.com".to_string();
  let mut path = "/".to_string();
  let mut secure = name.starts_with("__Secure-") || name.starts_with("__Host-");
  let mut http_only = false;
  let mut same_site: Option<String> = None;
  let mut expiration_date: Option<i64> = None;

  for attr in parts {
    let attr = attr.trim();
    if attr.is_empty() {
      continue;
    }
    if attr.eq_ignore_ascii_case("secure") {
      secure = true;
      continue;
    }
    if attr.eq_ignore_ascii_case("httponly") {
      http_only = true;
      continue;
    }
    let Some((k, v)) = attr.split_once('=') else {
      continue;
    };
    let k = k.trim();
    let v = v.trim();
    if k.eq_ignore_ascii_case("domain") && !v.is_empty() {
      let clean = v.trim_start_matches('.');
      if !clean.is_empty() {
        domain = if name.starts_with("__Host-") {
          clean.to_string()
        } else {
          format!(".{clean}")
        };
      }
    } else if k.eq_ignore_ascii_case("path") && !v.is_empty() {
      path = v.to_string();
    } else if k.eq_ignore_ascii_case("samesite") && !v.is_empty() {
      same_site = Some(v.to_ascii_lowercase());
    } else if k.eq_ignore_ascii_case("max-age") {
      if let Ok(secs) = v.parse::<i64>() {
        if secs <= 0 {
          return;
        }
        expiration_date = Some(now_secs + secs);
      }
    }
  }

  let mut obj = serde_json::json!({
    "name": name,
    "value": value.trim(),
    "domain": domain,
    "path": path,
    "secure": secure,
    "httpOnly": http_only,
  });
  if let Some(ss) = same_site {
    obj["sameSite"] = Value::String(ss);
  }
  if let Some(exp) = expiration_date {
    obj["expirationDate"] = Value::Number(exp.into());
  }
  out.push(obj);
}

pub fn serialize_hark_redeemed_cookies(
  set_cookies: &[String],
  body_json: Option<&Value>,
  now_secs: i64,
) -> Result<String, String> {
  let mut items = Vec::new();
  for line in set_cookies {
    push_set_cookie_string(line, &mut items, now_secs);
  }
  if let Some(body) = body_json {
    if let Some(arr) = body.get("cookies").and_then(|v| v.as_array()) {
      for entry in arr {
        if let Some(s) = entry.as_str() {
          push_set_cookie_string(s, &mut items, now_secs);
        } else if entry.is_object() {
          items.push(entry.clone());
        }
      }
    } else if let Some(raw) = body
      .get("cookies")
      .or_else(|| body.get("cookie"))
      .and_then(|v| v.as_str())
    {
      for line in raw.lines() {
        push_set_cookie_string(line, &mut items, now_secs);
      }
    }
  }
  if items.is_empty() {
    return Err("Hark 授权兑换响应中未包含有效 Cookie".to_string());
  }
  serde_json::to_string(&items).map_err(|e| format!("序列化 Hark Cookie 失败: {e}"))
}

pub async fn redeem_hark_desktop_code(
  proxy_url: Option<&url::Url>,
  code: &str,
  verifier: &str,
  region: Option<&str>,
) -> Result<String, String> {
  let client = build_protocol_http_client(proxy_url, 20)?;
  let mut redeem_url = url::Url::parse(&format!("{HARK_API_BASE}/auth/desktop-sign-in/redeem"))
    .map_err(|e| format!("构造 Hark 兑换地址失败: {e}"))?;
  let clean_region = region.map(str::trim).filter(|s| !s.is_empty());
  if let Some(r) = clean_region {
    redeem_url.query_pairs_mut().append_pair("hark_region", r);
  }
  let mut req = client
    .post(redeem_url)
    .header(reqwest::header::ORIGIN, "https://app.hark.com")
    .header(reqwest::header::REFERER, "https://app.hark.com/login")
    .json(&serde_json::json!({
      "code": code,
      "verifier": verifier,
      "setCookies": true,
    }));
  if let Some(r) = clean_region {
    req = req.header("X-Hark-Region", r);
  }
  let resp = req
    .send()
    .await
    .map_err(|e| format!("请求 Hark 授权兑换接口失败: {e}"))?;

  let status = resp.status();
  let set_cookies: Vec<String> = resp
    .headers()
    .get_all(reqwest::header::SET_COOKIE)
    .iter()
    .filter_map(|v| v.to_str().ok().map(ToString::to_string))
    .collect();
  let text = resp
    .text()
    .await
    .map_err(|e| format!("读取 Hark 兑换响应失败: {e}"))?;
  let body_json = serde_json::from_str::<Value>(&text).ok();
  if !status.is_success() {
    let msg = body_json
      .as_ref()
      .and_then(|v| v.get("message").or_else(|| v.get("code")).and_then(|m| m.as_str()))
      .map(ToString::to_string)
      .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
    return Err(format!("Hark 授权兑换被拒绝: {msg}"));
  }

  let now_secs = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .map(|d| d.as_secs() as i64)
    .unwrap_or(0);
  serialize_hark_redeemed_cookies(&set_cookies, body_json.as_ref(), now_secs)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn apply_hark_snapshot_and_patch_extracts_text_and_artifacts() {
    let mut map = HashMap::new();
    let snap = serde_json::json!({
      "type": "snapshot",
      "messages": [{
        "id": "m1",
        "role": "assistant",
        "content": "生成中",
        "isStreaming": true,
        "jobStatus": "running"
      }]
    })
    .to_string();
    apply_hark_frame(&snap, &mut map);
    assert_eq!(map.get("m1").unwrap().content, "生成中");

    let patch = serde_json::json!({
      "type": "patches",
      "patches": [{
        "op": "message_update",
        "id": "m1",
        "content": "已完成图片生成",
        "isStreaming": false,
        "jobStatus": "completed",
        "artifacts": [{
          "name": "output.png",
          "path": "/tmp/output.png",
          "downloadUrl": "/api/files/download/output.png",
          "mimeType": "image/png"
        }]
      }]
    })
    .to_string();
    apply_hark_frame(&patch, &mut map);
    let m = map.get("m1").unwrap();
    assert!(!m.is_streaming);
    assert_eq!(m.content, "已完成图片生成");
    assert_eq!(m.artifacts.len(), 1);
    assert_eq!(
      parse_hark_cid_from_thread_url("https://app.hark.com/chat/abc-123"),
      Some("abc-123".to_string())
    );
    assert_eq!(
      parse_hark_cid_from_thread_url("https://app.hark.com/?cid=xyz-789"),
      Some("xyz-789".to_string())
    );
    assert_eq!(parse_hark_cid_from_thread_url("https://app.hark.com/"), None);

    let mut split_msgs = HashMap::new();
    split_msgs.insert(
      "job-msg".to_string(),
      HarkMsgState {
        id: "job-msg".to_string(),
        role: "assistant".to_string(),
        content: String::new(),
        is_streaming: false,
        job_status: "completed".to_string(),
        error: None,
        artifacts: Vec::new(),
        attachments: Vec::new(),
        pending_approval: None,
      },
    );
    split_msgs.insert(
      "text-msg".to_string(),
      HarkMsgState {
        id: "text-msg".to_string(),
        role: "assistant".to_string(),
        content: "OK".to_string(),
        is_streaming: false,
        job_status: String::new(),
        error: None,
        artifacts: Vec::new(),
        attachments: Vec::new(),
        pending_approval: None,
      },
    );
    let mut emitted = String::new();
    let hard = Instant::now() + Duration::from_secs(60);
    let mut idle = hard;
    let res = evaluate_hark_poll_state(
      &split_msgs,
      &std::collections::HashSet::new(),
      &mut emitted,
      &None,
      &mut idle,
      hard,
    );
    assert!(matches!(res, Some(HarkPollDecision::Complete(ref txt, _)) if txt == "OK"));
  }

  #[test]
  fn hark_approval_frame_triggers_error_state() {
    let mut msgs = HashMap::new();
    let patch = r#"{
      "type": "patches",
      "patches": [
        { "op": "entry_add", "entry": "tool_approval", "id": "ap1" }
      ]
    }"#;
    apply_hark_frame(patch, &mut msgs);
    let mut emitted = String::new();
    let hard = Instant::now() + Duration::from_secs(60);
    let mut idle = hard;
    let res = evaluate_hark_poll_state(
      &msgs,
      &std::collections::HashSet::new(),
      &mut emitted,
      &None,
      &mut idle,
      hard,
    );
    assert!(matches!(res, Some(HarkPollDecision::Error(ref msg)) if msg.contains("网页端")));
  }

  #[cfg(any(desktop, test))]
  #[test]
  fn hark_desktop_oauth_pkce_and_cookie_serialization() {
    use base64::Engine as _;
    use sha2::Digest as _;

    let pkce = generate_hark_pkce();
    assert!(pkce.nonce.starts_with("pkce."));
    let expected_hash = base64::engine::general_purpose::URL_SAFE_NO_PAD
      .encode(sha2::Sha256::digest(pkce.verifier.as_bytes()));
    assert_eq!(pkce.nonce, format!("pkce.{expected_hash}"));

    let cb = build_hark_callback_url(&pkce.nonce, Some(54321)).unwrap();
    let cb_parsed = url::Url::parse(&cb).unwrap();
    assert_eq!(cb_parsed.scheme(), "hark-desktop");
    assert_eq!(cb_parsed.host_str(), Some("sign-in"));
    let pairs: HashMap<_, _> = cb_parsed.query_pairs().into_owned().collect();
    assert_eq!(pairs.get("nonce"), Some(&pkce.nonce));
    assert_eq!(pairs.get("loopback_port").map(String::as_str), Some("54321"));

    let proxy = build_hark_expo_proxy_url("https://accounts.google.com/o/oauth2/v2/auth?a=1", Some("us")).unwrap();
    assert!(proxy.starts_with("https://app.hark.com/api/auth/expo-authorization-proxy?"));
    assert!(proxy.contains("hark_region=us"));

    let cookies_json = serialize_hark_redeemed_cookies(
      &[
        "__Secure-better-auth.session_token=tok123.sig; Max-Age=2592000; Domain=hark.com; Path=/; HttpOnly; Secure; SameSite=Lax".to_string(),
      ],
      None,
      1_700_000_000,
    )
    .unwrap();
    let parsed_vals: Vec<Value> = serde_json::from_str(&cookies_json).unwrap();
    assert_eq!(parsed_vals.len(), 1);
    assert_eq!(parsed_vals[0]["name"], "__Secure-better-auth.session_token");
    assert_eq!(parsed_vals[0]["value"], "tok123.sig");
    assert_eq!(parsed_vals[0]["domain"], ".hark.com");
    assert_eq!(parsed_vals[0]["httpOnly"], true);
    assert_eq!(parsed_vals[0]["secure"], true);
  }

  #[test]
  fn parse_hark_billing_summary_extracts_daily_and_monthly_meters() {
    let payload = serde_json::json!({
      "plan": { "name": "Hark Pro" },
      "meters": {
        "harkTokens": {
          "dailyLimit": 1000,
          "dailyUsed": 250,
          "dailyResetsAt": "2099-01-01T12:00:00Z",
          "poolLimit": 10000,
          "poolUsed": 800,
          "poolResetsAt": "2099-02-01T00:00:00Z"
        }
      }
    });
    let (qt, rem, detail) = parse_hark_billing_summary(&payload).expect("should parse meters");
    assert_eq!(qt.as_deref(), Some("已使用 25%"));
    assert_eq!(rem, Some(75));
    assert_eq!(detail.plan_label, "Pro · 每日");
    assert_eq!(detail.plan_used_percent, Some(25));
    assert_eq!(detail.extra_label.as_deref(), Some("每月上限"));
    assert_eq!(detail.extra_value.as_deref(), Some("已使用 8%"));
    assert_eq!(detail.extra_used_percent, Some(8));
  }

  #[test]
  fn hark_snapshot_and_patch_extracts_attachments_with_s3_key() {
    let mut map = HashMap::new();
    let snap = serde_json::json!({
      "type": "snapshot",
      "data": {
        "messages": [{
          "id": "a1",
          "role": "assistant",
          "content": "",
          "isStreaming": true,
          "jobStatus": "running"
        }]
      }
    })
    .to_string();
    apply_hark_frame(&snap, &mut map);

    let patch = serde_json::json!({
      "type": "patches",
      "data": [{
        "op": "message_update",
        "id": "a1",
        "fields": {
          "content": "画好了：热带雨林",
          "isStreaming": false,
          "jobStatus": "completed",
          "attachments": [{
            "s3Key": "gen/rainforest_01.png",
            "name": "rainforest.png",
            "mediaType": "image/png"
          }]
        }
      }]
    })
    .to_string();
    apply_hark_frame(&patch, &mut map);
    let m = map.get("a1").unwrap();
    assert_eq!(m.attachments.len(), 1);
    assert_eq!(m.attachments[0]["s3Key"], "gen/rainforest_01.png");

    let mut emitted = String::new();
    let hard = Instant::now() + Duration::from_secs(60);
    let mut idle = hard;
    let res = evaluate_hark_poll_state(
      &map,
      &HashSet::new(),
      &mut emitted,
      &None,
      &mut idle,
      hard,
    );
    match res {
      Some(HarkPollDecision::Complete(txt, items)) => {
        assert_eq!(txt, "画好了：热带雨林");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["s3Key"], "gen/rainforest_01.png");
      }
      _ => panic!("expected Complete with attachment"),
    }

    let mut att_only = HashMap::new();
    let add_att = serde_json::json!({
      "type": "patches",
      "data": [{
        "op": "entry_add",
        "entry": "message",
        "id": "a2",
        "value": {
          "id": "a2",
          "role": "assistant",
          "content": "",
          "isStreaming": false,
          "jobStatus": "completed",
          "attachments": [{ "s3Key": "gen/only.png", "mediaType": "image/png" }]
        }
      }]
    })
    .to_string();
    apply_hark_frame(&add_att, &mut att_only);
    let mut emitted2 = String::new();
    let res2 = evaluate_hark_poll_state(
      &att_only,
      &HashSet::new(),
      &mut emitted2,
      &None,
      &mut idle,
      hard,
    );
    match res2 {
      Some(HarkPollDecision::Complete(txt, items)) => {
        assert!(txt.is_empty());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["s3Key"], "gen/only.png");
      }
      _ => panic!("expected Complete for attachment-only message"),
    }
  }
}
