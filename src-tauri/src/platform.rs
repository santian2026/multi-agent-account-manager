#[cfg(desktop)]
use std::path::Path;
#[cfg(desktop)]
use uuid::Uuid;

pub fn current_platform_name() -> &'static str {
  #[cfg(target_os = "macos")]
  {
    "macos"
  }
  #[cfg(windows)]
  {
    "windows"
  }
  #[cfg(target_os = "android")]
  {
    "android"
  }
  #[cfg(target_os = "ios")]
  {
    "ios"
  }
  #[cfg(all(
    not(target_os = "macos"),
    not(windows),
    not(target_os = "android"),
    not(target_os = "ios")
  ))]
  {
    "linux"
  }
}

#[cfg(desktop)]
pub fn open_external_browser(url: &str) -> Result<(), String> {
  let clean = url.trim();
  if clean.is_empty() {
    return Err("目标链接为空".to_string());
  }
  #[cfg(target_os = "macos")]
  {
    let out = std::process::Command::new("/usr/bin/open")
      .arg("-u")
      .arg(clean)
      .output();
    match out {
      Ok(o) if o.status.success() => return Ok(()),
      Ok(o) => {
        let out2 = std::process::Command::new("/usr/bin/open")
          .arg(clean)
          .output();
        if matches!(out2, Ok(ref o2) if o2.status.success()) {
          return Ok(());
        }
        let escaped = clean.replace('\\', "\\\\").replace('"', "\\\"");
        let out3 = std::process::Command::new("/usr/bin/osascript")
          .arg("-e")
          .arg(format!("open location \"{escaped}\""))
          .output();
        if matches!(out3, Ok(ref o3) if o3.status.success()) {
          return Ok(());
        }
        let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
        return Err(if err.is_empty() {
          format!("打开系统浏览器失败 (exit {})", o.status)
        } else {
          format!("打开系统浏览器失败: {err}")
        });
      }
      Err(_) => {}
    }
  }
  open::that_detached(clean).map_err(|e| format!("打开系统浏览器失败: {e}"))
}

pub const SUPPORTS_ACCOUNT_PROXY: bool = true;

pub fn parse_account_timezone(raw: &str) -> Result<Option<String>, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Ok(None);
  }
  let invalid = || {
    "时区格式无效，请使用 IANA 时区名称（例如 America/New_York、Asia/Tokyo）".to_string()
  };
  if trimmed.len() > 64
    || !trimmed
      .bytes()
      .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-' | b'/'))
  {
    return Err(invalid());
  }
  if trimmed.eq_ignore_ascii_case("UTC") || trimmed.eq_ignore_ascii_case("GMT") {
    return Ok(Some(trimmed.to_ascii_uppercase()));
  }
  if !trimmed.contains('/')
    || trimmed.starts_with('/')
    || trimmed.ends_with('/')
    || trimmed.contains("//")
    || trimmed.contains("..")
  {
    return Err(invalid());
  }
  Ok(Some(trimmed.to_string()))
}

#[cfg_attr(all(not(desktop), not(mobile)), allow(dead_code))]
pub fn build_timezone_override_init_js(timezone: &str) -> String {
  let tz_json = serde_json::to_string(timezone).unwrap_or_else(|_| "\"UTC\"".to_string());
  format!(
    r#"(() => {{
  const TZ = {tz_json};
  if (!TZ || window.__maamTimezoneOverride === TZ) return;
  const NativeDate = window.Date;
  const NativeIntl = window.Intl;
  if (!NativeDate || !NativeIntl || !NativeIntl.DateTimeFormat) return;
  const NativeDTF = NativeIntl.DateTimeFormat;
  try {{
    new NativeDTF('en-US', {{ timeZone: TZ }});
  }} catch (_) {{
    return;
  }}
  window.__maamTimezoneOverride = TZ;

  const nativeResolvedOptions = NativeDTF.prototype.resolvedOptions;
  const nativeFormat = NativeDTF.prototype.format;
  const nativeFormatToParts = NativeDTF.prototype.formatToParts;
  const nativeValueOf = NativeDate.prototype.valueOf;
  const nativeGetUTCFullYear = NativeDate.prototype.getUTCFullYear;
  const nativeGetUTCMonth = NativeDate.prototype.getUTCMonth;
  const nativeGetUTCDate = NativeDate.prototype.getUTCDate;
  const nativeGetUTCDay = NativeDate.prototype.getUTCDay;
  const nativeGetUTCHours = NativeDate.prototype.getUTCHours;
  const nativeGetUTCMinutes = NativeDate.prototype.getUTCMinutes;
  const nativeGetUTCSeconds = NativeDate.prototype.getUTCSeconds;
  const nativeGetUTCMilliseconds = NativeDate.prototype.getUTCMilliseconds;
  const nativeSetTime = NativeDate.prototype.setTime;
  const nativeToLocaleString = NativeDate.prototype.toLocaleString;
  const nativeToLocaleDateString = NativeDate.prototype.toLocaleDateString;
  const nativeToLocaleTimeString = NativeDate.prototype.toLocaleTimeString;

  const partsFmt = new NativeDTF('en-US', {{
    timeZone: TZ,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hourCycle: 'h23'
  }});

  let longNameFmt = null;
  try {{
    longNameFmt = new NativeDTF('en-US', {{ timeZone: TZ, timeZoneName: 'long' }});
  }} catch (_) {{}}

  const getOffsetMinutes = (ms) => {{
    if (!Number.isFinite(ms)) return 0;
    const parts = nativeFormatToParts.call(partsFmt, new NativeDate(ms));
    let y = 1970, mo = 1, d = 1, h = 0, mi = 0, s = 0;
    for (let i = 0; i < parts.length; i++) {{
      const p = parts[i];
      if (p.type === 'year') y = Number(p.value);
      else if (p.type === 'month') mo = Number(p.value);
      else if (p.type === 'day') d = Number(p.value);
      else if (p.type === 'hour') h = Number(p.value) % 24;
      else if (p.type === 'minute') mi = Number(p.value);
      else if (p.type === 'second') s = Number(p.value);
    }}
    const wallUtc = NativeDate.UTC(y, mo - 1, d, h, mi, s);
    const realSec = Math.floor(ms / 1000) * 1000;
    return Math.round((realSec - wallUtc) / 60000);
  }};

  const shiftedUtcDate = (dateObj) => {{
    const ms = nativeValueOf.call(dateObj);
    if (!Number.isFinite(ms)) return null;
    const offsetMin = getOffsetMinutes(ms);
    return new NativeDate(ms - offsetMin * 60000);
  }};

  const injectTzOpt = (options) => {{
    if (!options || typeof options !== 'object') return {{ timeZone: TZ }};
    if (options.timeZone === undefined) return Object.assign({{}}, options, {{ timeZone: TZ }});
    return options;
  }};

  const WrappedDTF = function DateTimeFormat(locales, options) {{
    const nextOpts = injectTzOpt(options);
    if (new.target) {{
      return new NativeDTF(locales, nextOpts);
    }}
    return NativeDTF(locales, nextOpts);
  }};
  WrappedDTF.prototype = NativeDTF.prototype;
  WrappedDTF.supportedLocalesOf = NativeDTF.supportedLocalesOf.bind(NativeDTF);
  try {{
    Object.defineProperty(NativeIntl, 'DateTimeFormat', {{
      configurable: true,
      writable: true,
      value: WrappedDTF
    }});
  }} catch (_) {{}}

  const pad2 = (n) => (n < 10 ? '0' + n : String(n));
  const pad4 = (n) => {{
    const sign = n < 0 ? '-' : '';
    const abs = String(Math.abs(n)).padStart(4, '0');
    return sign + abs;
  }};
  const WEEKDAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
  const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

  const formatGmtSuffix = (ms) => {{
    const offsetMin = getOffsetMinutes(ms);
    const west = offsetMin;
    const total = Math.abs(west);
    const hh = pad2(Math.floor(total / 60));
    const mm = pad2(total % 60);
    const sign = west <= 0 ? '+' : '-';
    let tzLabel = TZ;
    if (longNameFmt) {{
      try {{
        const ps = nativeFormatToParts.call(longNameFmt, new NativeDate(ms));
        const tn = ps.find((x) => x.type === 'timeZoneName');
        if (tn && tn.value) tzLabel = tn.value;
      }} catch (_) {{}}
    }}
    return 'GMT' + sign + hh + mm + ' (' + tzLabel + ')';
  }};

  const dp = NativeDate.prototype;
  dp.getTimezoneOffset = function () {{
    const ms = nativeValueOf.call(this);
    if (!Number.isFinite(ms)) return NaN;
    return getOffsetMinutes(ms);
  }};
  dp.getFullYear = function () {{ const s = shiftedUtcDate(this); return s ? nativeGetUTCFullYear.call(s) : NaN; }};
  dp.getMonth = function () {{ const s = shiftedUtcDate(this); return s ? nativeGetUTCMonth.call(s) : NaN; }};
  dp.getDate = function () {{ const s = shiftedUtcDate(this); return s ? nativeGetUTCDate.call(s) : NaN; }};
  dp.getDay = function () {{ const s = shiftedUtcDate(this); return s ? nativeGetUTCDay.call(s) : NaN; }};
  dp.getHours = function () {{ const s = shiftedUtcDate(this); return s ? nativeGetUTCHours.call(s) : NaN; }};
  dp.getMinutes = function () {{ const s = shiftedUtcDate(this); return s ? nativeGetUTCMinutes.call(s) : NaN; }};
  dp.getSeconds = function () {{ const s = shiftedUtcDate(this); return s ? nativeGetUTCSeconds.call(s) : NaN; }};
  dp.getMilliseconds = function () {{ const s = shiftedUtcDate(this); return s ? nativeGetUTCMilliseconds.call(s) : NaN; }};

  const applyWallUpdate = (targetDate, y, m, d, h, mi, sec, msPart) => {{
    const guess = NativeDate.UTC(y, m, d, h, mi, sec, msPart);
    if (!Number.isFinite(guess)) return nativeSetTime.call(targetDate, NaN);
    const off1 = getOffsetMinutes(guess);
    const utc1 = guess + off1 * 60000;
    const off2 = getOffsetMinutes(utc1);
    return nativeSetTime.call(targetDate, guess + off2 * 60000);
  }};
  dp.setFullYear = function (y, m, d) {{
    const s = shiftedUtcDate(this);
    if (!s) return NaN;
    return applyWallUpdate(
      this,
      y,
      m === undefined ? nativeGetUTCMonth.call(s) : m,
      d === undefined ? nativeGetUTCDate.call(s) : d,
      nativeGetUTCHours.call(s),
      nativeGetUTCMinutes.call(s),
      nativeGetUTCSeconds.call(s),
      nativeGetUTCMilliseconds.call(s)
    );
  }};
  dp.setMonth = function (m, d) {{
    const s = shiftedUtcDate(this);
    if (!s) return NaN;
    return applyWallUpdate(
      this,
      nativeGetUTCFullYear.call(s),
      m,
      d === undefined ? nativeGetUTCDate.call(s) : d,
      nativeGetUTCHours.call(s),
      nativeGetUTCMinutes.call(s),
      nativeGetUTCSeconds.call(s),
      nativeGetUTCMilliseconds.call(s)
    );
  }};
  dp.setDate = function (d) {{
    const s = shiftedUtcDate(this);
    if (!s) return NaN;
    return applyWallUpdate(
      this,
      nativeGetUTCFullYear.call(s),
      nativeGetUTCMonth.call(s),
      d,
      nativeGetUTCHours.call(s),
      nativeGetUTCMinutes.call(s),
      nativeGetUTCSeconds.call(s),
      nativeGetUTCMilliseconds.call(s)
    );
  }};
  dp.setHours = function (h, mi, sec, msPart) {{
    const s = shiftedUtcDate(this);
    if (!s) return NaN;
    return applyWallUpdate(
      this,
      nativeGetUTCFullYear.call(s),
      nativeGetUTCMonth.call(s),
      nativeGetUTCDate.call(s),
      h,
      mi === undefined ? nativeGetUTCMinutes.call(s) : mi,
      sec === undefined ? nativeGetUTCSeconds.call(s) : sec,
      msPart === undefined ? nativeGetUTCMilliseconds.call(s) : msPart
    );
  }};
  dp.setMinutes = function (mi, sec, msPart) {{
    const s = shiftedUtcDate(this);
    if (!s) return NaN;
    return applyWallUpdate(
      this,
      nativeGetUTCFullYear.call(s),
      nativeGetUTCMonth.call(s),
      nativeGetUTCDate.call(s),
      nativeGetUTCHours.call(s),
      mi,
      sec === undefined ? nativeGetUTCSeconds.call(s) : sec,
      msPart === undefined ? nativeGetUTCMilliseconds.call(s) : msPart
    );
  }};

  dp.toDateString = function () {{
    const s = shiftedUtcDate(this);
    if (!s) return 'Invalid Date';
    return WEEKDAYS[nativeGetUTCDay.call(s)] + ' ' + MONTHS[nativeGetUTCMonth.call(s)] + ' ' + pad2(nativeGetUTCDate.call(s)) + ' ' + pad4(nativeGetUTCFullYear.call(s));
  }};
  dp.toTimeString = function () {{
    const ms = nativeValueOf.call(this);
    const s = shiftedUtcDate(this);
    if (!s || !Number.isFinite(ms)) return 'Invalid Date';
    return pad2(nativeGetUTCHours.call(s)) + ':' + pad2(nativeGetUTCMinutes.call(s)) + ':' + pad2(nativeGetUTCSeconds.call(s)) + ' ' + formatGmtSuffix(ms);
  }};
  dp.toString = function () {{
    const s = shiftedUtcDate(this);
    if (!s) return 'Invalid Date';
    return dp.toDateString.call(this) + ' ' + dp.toTimeString.call(this);
  }};
  dp.toLocaleString = function (locales, options) {{
    return nativeToLocaleString.call(this, locales, injectTzOpt(options));
  }};
  dp.toLocaleDateString = function (locales, options) {{
    return nativeToLocaleDateString.call(this, locales, injectTzOpt(options));
  }};
  dp.toLocaleTimeString = function (locales, options) {{
    return nativeToLocaleTimeString.call(this, locales, injectTzOpt(options));
  }};

  const _origResolved = nativeResolvedOptions;
  if (typeof _origResolved === 'function') {{
    NativeDTF.prototype.resolvedOptions = function () {{
      return _origResolved.call(this);
    }};
  }}
  void nativeFormat;
}})();"#
  )
}

pub fn parse_account_proxy(raw: &str) -> Result<Option<url::Url>, String> {
  let raw = raw.trim();
  if raw.is_empty() {
    return Ok(None);
  }
  if !SUPPORTS_ACCOUNT_PROXY {
    return Err("当前平台不支持账号代理".to_string());
  }
  let invalid = || "请输入有效的代理地址（http://、https:// 或 socks5://，支持 user:pass@主机:端口）".to_string();
  if raw.bytes().any(|byte| byte.is_ascii_whitespace()) {
    return Err(invalid());
  }
  let scheme_alias_owned;
  let raw = if raw
    .get(..10)
    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("socket5://"))
  {
    scheme_alias_owned = format!("socks5://{}", &raw[10..]);
    scheme_alias_owned.as_str()
  } else if raw
    .get(..8)
    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("socks://"))
  {
    scheme_alias_owned = format!("socks5://{}", &raw[8..]);
    scheme_alias_owned.as_str()
  } else {
    raw
  };
  let normalized_owned;
  let raw = if !raw.contains("://") {
    if !raw.contains('@') && !raw.starts_with('[') {
      let parts: Vec<&str> = raw.split(':').collect();
      if parts.len() == 4
        && !parts[0].is_empty()
        && !parts[1].is_empty()
        && parts[1].bytes().all(|b| b.is_ascii_digit())
        && !parts[2].is_empty()
        && !parts[3].is_empty()
      {
        normalized_owned = format!("http://{}:{}@{}:{}", parts[2], parts[3], parts[0], parts[1]);
      } else {
        normalized_owned = format!("http://{raw}");
      }
    } else {
      normalized_owned = format!("http://{raw}");
    }
    normalized_owned.as_str()
  } else {
    raw
  };
  let scheme_len = if raw.get(..7).is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://")) {
    7
  } else if raw.get(..8).is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://")) {
    8
  } else if raw.get(..9).is_some_and(|prefix| prefix.eq_ignore_ascii_case("socks5://")) {
    9
  } else if raw.get(..10).is_some_and(|prefix| prefix.eq_ignore_ascii_case("socks5h://")) {
    10
  } else {
    return Err(invalid());
  };
  let rest = &raw[scheme_len..];
  let authority_with_auth = rest.strip_suffix('/').unwrap_or(rest);
  let authority = authority_with_auth
    .rsplit_once('@')
    .map(|(_, host_port)| host_port)
    .unwrap_or(authority_with_auth);
  let explicit_port = if let Some(after_bracket) = authority.strip_prefix('[') {
    after_bracket.split_once("]:").map(|(_, port)| port)
  } else {
    authority.split_once(':').map(|(_, port)| port)
  };
  let has_explicit_port = explicit_port
    .is_some_and(|port| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()));
  if !has_explicit_port {
    return Err(invalid());
  }
  let parsed = url::Url::parse(raw).map_err(|_| invalid())?;
  if !matches!(parsed.scheme(), "http" | "https" | "socks5" | "socks5h")
    || parsed.host().is_none()
    || !parsed.port_or_known_default().is_some_and(|port| port != 0)
    || !matches!(parsed.path(), "" | "/")
    || parsed.query().is_some()
    || parsed.fragment().is_some()
  {
    return Err(invalid());
  }
  if let Some(url::Host::Domain(host)) = parsed.host() {
    if !host
      .bytes()
      .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_'))
    {
      return Err(invalid());
    }
  }
  Ok(Some(parsed))
}

fn sanitize_proxy_session_part(raw: &str, fallback: &str) -> String {
  let clean: String = raw
    .trim()
    .chars()
    .map(|ch| {
      if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
        ch
      } else {
        '_'
      }
    })
    .collect();
  let trimmed = clean.trim_matches('_');
  if trimmed.is_empty() {
    fallback.to_string()
  } else {
    trimmed.to_string()
  }
}

pub fn proxy_url_has_rand_template(raw: &str) -> bool {
  let lower = unescape_template_braces(raw).to_ascii_lowercase();
  lower.contains("{rand}")
}

pub fn proxy_url_has_account_template(raw: &str) -> bool {
  let lower = unescape_template_braces(raw).to_ascii_lowercase();
  [
    "{session}",
    "{rand}",
    "{account}",
    "{provider}",
    "{uuid}",
    "{short_uuid}",
    "{alias}",
  ]
  .iter()
  .any(|pat| lower.contains(pat))
}

pub fn resolve_proxy_url_template_with_session(
  raw: &str,
  provider_id: &str,
  account_uuid: &str,
  account_alias: Option<&str>,
  session_nonce: Option<&str>,
  expand_rand: bool,
) -> String {
  let restored = unescape_template_braces(raw);
  if !restored.contains('{') {
    return restored;
  }
  let prov = sanitize_proxy_session_part(&provider_id.to_ascii_lowercase(), "agent");
  let uid = sanitize_proxy_session_part(account_uuid, "00000000");
  let short_uid: String = uid.chars().filter(|c| *c != '-').take(8).collect();
  let short_uid = if short_uid.is_empty() {
    uid.clone()
  } else {
    short_uid
  };
  let account_slug = format!("{prov}.{short_uid}");
  let alias_slug = account_alias
    .map(|a| sanitize_proxy_session_part(a, &short_uid))
    .unwrap_or_else(|| short_uid.clone());
  let session_slug: String = session_nonce
    .map(|s| {
      s.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(24)
        .collect::<String>()
        .to_ascii_lowercase()
    })
    .filter(|s| !s.is_empty())
    .unwrap_or_else(|| short_uid.clone());

  let mut out = restored
    .replace("{session}", &session_slug)
    .replace("{account}", &account_slug)
    .replace("{provider}", &prov)
    .replace("{uuid}", &uid)
    .replace("{short_uuid}", &short_uid)
    .replace("{alias}", &alias_slug);

  if expand_rand && (out.contains("{rand}") || out.contains("{RAND}")) {
    let rand_hex: String = uuid::Uuid::new_v4().simple().to_string().chars().take(8).collect();
    out = out.replace("{rand}", &rand_hex).replace("{RAND}", &rand_hex);
  }
  out
}

pub fn resolve_proxy_url_template(
  raw: &str,
  provider_id: &str,
  account_uuid: &str,
  account_alias: Option<&str>,
) -> String {
  resolve_proxy_url_template_with_session(
    raw,
    provider_id,
    account_uuid,
    account_alias,
    None,
    true,
  )
}

fn unescape_template_braces(s: &str) -> String {
  s.replace("%7B", "{")
    .replace("%7b", "{")
    .replace("%7D", "}")
    .replace("%7d", "}")
}

#[allow(dead_code)]
pub fn format_account_proxy(proxy: &url::Url) -> String {
  let scheme = match proxy.scheme() {
    "https" => "https",
    "socks5" | "socks5h" => "socks5",
    _ => "http",
  };
  let host = proxy.host_str().expect("validated proxy host");
  let port = proxy.port_or_known_default().expect("validated proxy port");
  if !proxy.username().is_empty() || proxy.password().is_some() {
    let user = unescape_template_braces(proxy.username());
    if let Some(pass) = proxy.password() {
      let pass = unescape_template_braces(pass);
      format!("{scheme}://{user}:{pass}@{host}:{port}")
    } else {
      format!("{scheme}://{user}@{host}:{port}")
    }
  } else {
    format!("{scheme}://{host}:{port}")
  }
}

#[cfg(windows)]
pub fn windows_proxy_browser_args(proxy: &url::Url) -> String {
  format!(
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
     --autoplay-policy=no-user-gesture-required --proxy-server={}",
    format_account_proxy(proxy)
  )
}

#[cfg(windows)]
pub fn with_windows_account_proxy(
  builder: tauri::webview::WebviewBuilder<tauri::Wry>,
  proxy: Option<&url::Url>,
  app_id: &str,
) -> Result<tauri::webview::WebviewBuilder<tauri::Wry>, String> {
  let Some(proxy) = proxy else {
    return Ok(builder);
  };
  check_windows_proxy_overrides(app_id)?;
  let effective = crate::proxy_bridge::resolve_local_http_proxy(proxy)?;
  Ok(if effective.port().is_some() {
    builder.proxy_url(effective)
  } else {
    builder.additional_browser_args(&windows_proxy_browser_args(&effective))
  })
}

#[cfg(windows)]
fn windows_browser_switch(arg: &str) -> Option<(&str, &str)> {
  let arg = arg.trim();
  let switch = arg.strip_prefix("--").or_else(|| arg.strip_prefix(['-', '/']))?;
  Some(switch.split_once('=').unwrap_or((switch, "")))
}

#[cfg(windows)]
fn check_windows_proxy_arguments(args: &str, source: &str) -> Result<(), String> {
  use windows::core::HSTRING;
  use windows::Win32::Foundation::{LocalFree, HLOCAL};
  use windows::Win32::UI::Shell::CommandLineToArgvW;

  if args.trim().is_empty() {
    return Ok(());
  }
  let command = HSTRING::from(format!("webview2 {args}"));
  let mut count = 0;
  let argv = unsafe { CommandLineToArgvW(&command, &mut count) };
  if argv.is_null() {
    return Err(format!("无法核对 Windows WebView2 启动参数（{source}），已阻止打开账号"));
  }
  let conflicts = unsafe { std::slice::from_raw_parts(argv, count as usize) }
    .iter()
    .skip(1)
    .any(|arg| {
      let arg = String::from_utf16_lossy(unsafe { arg.as_wide() });
      windows_browser_switch(&arg).is_some_and(|(name, _)| {
        let name = name.to_ascii_lowercase();
        name.starts_with("proxy-")
          || matches!(
            name.as_str(),
            "no-proxy-server" | "winhttp-proxy-resolver" | "edge-webview-switches"
          )
      })
    });
  unsafe { LocalFree(Some(HLOCAL(argv.cast()))) };
  if conflicts {
    return Err(format!(
      "Windows WebView2 启动参数（{source}）可能覆盖账号代理，已阻止打开账号"
    ));
  }
  Ok(())
}

#[cfg(windows)]
fn check_windows_proxy_overrides(app_id: &str) -> Result<(), String> {
  use windows::core::HSTRING;
  use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
  use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
  };
  use windows::Win32::UI::Shell::GetCurrentProcessExplicitAppUserModelID;

  const ENV_ARGS: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";
  const POLICY_KEY: &str = r"SOFTWARE\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments";

  if let Some(args) = std::env::var_os(ENV_ARGS) {
    check_windows_proxy_arguments(&args.to_string_lossy(), ENV_ARGS)?;
  }
  for arg in std::env::args_os().skip(1) {
    if let Some((name, value)) = windows_browser_switch(&arg.to_string_lossy()) {
      if name.eq_ignore_ascii_case("edge-webview-switches") {
        check_windows_proxy_arguments(value, "--edge-webview-switches")?;
      }
    }
  }

  let exe = std::env::current_exe().map_err(|err| format!("无法核对 Windows 应用名称: {err}"))?;
  let exe_name = exe.file_name().ok_or_else(|| "无法核对 Windows 应用名称".to_string())?;
  let explicit_id = unsafe { GetCurrentProcessExplicitAppUserModelID() }
    .ok()
    .map(|id| HSTRING::from(webview2_com::take_pwstr(id)));
  let names = [HSTRING::from(app_id), HSTRING::from(exe_name), HSTRING::from("*")];
  let policy_key = HSTRING::from(POLICY_KEY);
  let mut buffer = vec![0u16; 32_768];
  for (root, hive) in [(HKEY_LOCAL_MACHINE, "HKLM"), (HKEY_CURRENT_USER, "HKCU")] {
    for name in explicit_id.iter().chain(names.iter()).filter(|name| !name.is_empty()) {
      let mut size = (buffer.len() * size_of::<u16>()) as u32;
      let result = unsafe {
        RegGetValueW(
          root,
          &policy_key,
          name,
          RRF_RT_REG_SZ,
          None,
          Some(buffer.as_mut_ptr().cast()),
          Some(&mut size),
        )
      };
      if matches!(result, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
        continue;
      }
      let source = format!("{hive}\\{POLICY_KEY}\\{name}");
      result
        .ok()
        .map_err(|err| format!("无法核对 Windows WebView2 启动参数（{source}）: {err}"))?;
      let args = String::from_utf16_lossy(&buffer[..size as usize / size_of::<u16>()]);
      check_windows_proxy_arguments(args.trim_end_matches('\0'), &source)?;
    }
  }
  Ok(())
}

#[cfg(windows)]
pub fn windows_webview_options_in_use(error: &tauri::Error) -> bool {
  use windows::Win32::Foundation::ERROR_INVALID_STATE;

  let tauri::Error::Runtime(tauri_runtime::Error::CreateWebview(inner)) = error else {
    return false;
  };
  matches!(
    inner.downcast_ref::<wry::Error>(),
    Some(wry::Error::WebView2Error(webview2_com::Error::WindowsError(inner)))
      if inner.code() == ERROR_INVALID_STATE.to_hresult()
  )
}

#[cfg(windows)]
#[derive(Default)]
struct WindowsAccountWebView {
  create_lock: tokio::sync::Mutex<()>,
  browser_exit: std::sync::Mutex<Option<(u32, tokio::sync::watch::Receiver<bool>)>>,
}

#[cfg(windows)]
pub async fn create_windows_account_webview(
  window: &tauri::Window,
  profile_dir: &Path,
  position: tauri::LogicalPosition<f64>,
  size: tauri::LogicalSize<f64>,
  mut build: impl FnMut() -> Result<tauri::webview::WebviewBuilder<tauri::Wry>, String>,
) -> Result<tauri::Webview, String> {
  use std::collections::HashMap;
  use std::path::PathBuf;
  use std::sync::{Arc, Mutex, OnceLock};

  static PROFILES: OnceLock<Mutex<HashMap<PathBuf, Arc<WindowsAccountWebView>>>> = OnceLock::new();
  let profile = {
    let mut profiles = PROFILES.get_or_init(Default::default).lock().unwrap();
    profiles.retain(|_, profile| Arc::strong_count(profile) > 1
      || profile.browser_exit.lock().unwrap().as_ref().is_some_and(|(_, receiver)| {
        !*receiver.borrow() && receiver.has_changed().is_ok()
      }));
    Arc::clone(profiles.entry(profile_dir.to_path_buf()).or_default())
  };
  let _guard = profile.create_lock.lock().await;
  let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(12);
  loop {
    match window.add_child(build()?, position, size) {
      Ok(webview) => {
        register_windows_browser_exit(&webview, Arc::clone(&profile)).await;
        return Ok(webview);
      }
      Err(error) if windows_webview_options_in_use(&error) => {
        if tokio::time::Instant::now() >= deadline {
          return Err("该账号的旧 WebView2 会话尚未退出，请稍后重新打开账号".to_string());
        }
        let exit = profile.browser_exit.lock().unwrap().as_ref()
          .filter(|(_, receiver)| !*receiver.borrow() && receiver.has_changed().is_ok())
          .map(|(_, receiver)| receiver.clone());
        if let Some(mut exit) = exit {
          let _ = tokio::time::timeout_at(
            deadline.min(tokio::time::Instant::now() + std::time::Duration::from_millis(500)),
            exit.changed(),
          ).await;
        } else {
          tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
      }
      Err(error) => return Err(format!("创建独立账号视图失败: {error}")),
    }
  }
}

#[cfg(windows)]
async fn register_windows_browser_exit(
  webview: &tauri::Webview,
  profile: std::sync::Arc<WindowsAccountWebView>,
) {
  use std::sync::atomic::{AtomicI64, Ordering};
  use std::sync::Arc;
  use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment5;
  use webview2_com::BrowserProcessExitedEventHandler;
  use windows::core::Interface;

  let (registered, ready) = tokio::sync::oneshot::channel();
  if webview.with_webview(move |view| unsafe {
    let register = || -> windows::core::Result<()> {
      let mut pid = 0;
      view.controller().CoreWebView2()?.BrowserProcessId(&mut pid)?;
      let mut tracked = profile.browser_exit.lock().unwrap();
      if tracked.as_ref().is_some_and(|(previous_pid, receiver)| {
        *previous_pid == pid && !*receiver.borrow() && receiver.has_changed().is_ok()
      }) {
        return Ok(());
      }
      let environment = view.environment().cast::<ICoreWebView2Environment5>()?;
      let (exited, receiver) = tokio::sync::watch::channel(false);
      let token = Arc::new(AtomicI64::new(0));
      let handler_token = Arc::clone(&token);
      let handler_environment = environment.clone();
      let handler = BrowserProcessExitedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()); };
        let mut exited_pid = 0;
        args.BrowserProcessId(&mut exited_pid)?;
        if exited_pid == pid {
          exited.send_replace(true);
          let _ = handler_environment.remove_BrowserProcessExited(handler_token.load(Ordering::Relaxed));
        }
        Ok(())
      }));
      let mut event_token = 0;
      environment.add_BrowserProcessExited(&handler, &mut event_token)?;
      token.store(event_token, Ordering::Relaxed);
      *tracked = Some((pid, receiver));
      Ok(())
    };
    let _ = registered.send(register());
  }).is_ok() {
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), ready).await;
  }
}

#[cfg(windows)]
pub async fn on_windows_navigation_completed(
  webview: &tauri::Webview,
  on_completed: impl Fn(Result<url::Url, ()>) + Send + 'static,
) -> Result<(), String> {
  use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2NavigationCompletedEventArgs2, COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED,
    COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN,
    COREWEBVIEW2_WEB_ERROR_STATUS_VALID_PROXY_AUTHENTICATION_REQUIRED,
  };
  use webview2_com::{take_pwstr, NavigationCompletedEventHandler};
  use windows::core::{Interface, BOOL, PWSTR};

  let (sender, receiver) = tokio::sync::oneshot::channel();
  webview
    .with_webview(move |platform_view| unsafe {
      let result = platform_view.controller().CoreWebView2().and_then(|core| {
        let handler = NavigationCompletedEventHandler::create(Box::new(move |view, args| {
          let (Some(view), Some(args)) = (view, args) else {
            return Ok(());
          };
          let mut success = BOOL::default();
          args.IsSuccess(&mut success)?;
          let mut status = Default::default();
          args.WebErrorStatus(&mut status)?;
          let mut http_status = 0;
          if !success.as_bool() {
            let _ = args
              .cast::<ICoreWebView2NavigationCompletedEventArgs2>()
              .and_then(|args| args.HttpStatusCode(&mut http_status));
          }
          if http_status == 407
            || status == COREWEBVIEW2_WEB_ERROR_STATUS_VALID_PROXY_AUTHENTICATION_REQUIRED
          {
            on_completed(Err(()));
          } else if success.as_bool() || http_status != 0 {
            let mut source = PWSTR::null();
            view.Source(&mut source)?;
            if let Ok(url) = url::Url::parse(&take_pwstr(source)) {
              if url.as_str() != "about:blank" {
                on_completed(Ok(url));
              }
            }
          } else if !matches!(
            status,
            COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN | COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED
          ) {
            on_completed(Err(()));
          }
          Ok(())
        }));
        core.add_NavigationCompleted(&handler, &mut 0)
      });
      let _ = sender.send(result);
    })
    .map_err(|err| format!("访问 Windows WebView2 失败: {err}"))?;
  receiver
    .await
    .map_err(|_| "注册 Windows WebView2 导航事件中断".to_string())?
    .map_err(|err| format!("注册 Windows WebView2 导航事件失败: {err}"))
}

#[cfg(target_os = "macos")]
unsafe fn apply_macos_proxy_to_wkwebview(
  view: &objc2_web_kit::WKWebView,
  proxy_url: Option<&url::Url>,
) -> Result<(), String> {
  use objc2_foundation::NSArray;

  let store = view.configuration().websiteDataStore();
  let configurations = proxy_url
    .map(create_http_connect_proxy)
    .transpose()?
    .map(|proxy| NSArray::arrayWithObject(&*proxy));
  let _: () = objc2::msg_send![&*store, setProxyConfigurations: configurations.as_deref()];
  Ok(())
}

#[cfg(target_os = "macos")]
pub async fn configure_desktop_proxy(
  webview: &tauri::Webview,
  proxy_url: Option<url::Url>,
) -> Result<(), String> {
  use objc2_web_kit::WKWebView;

  let resolved_proxy = proxy_url
    .as_ref()
    .map(crate::proxy_bridge::resolve_local_http_proxy)
    .transpose()?;
  let (sender, receiver) = tokio::sync::oneshot::channel();
  webview
    .with_webview(move |platform_view| unsafe {
      let view: &WKWebView = &*platform_view.inner().cast();
      let result = apply_macos_proxy_to_wkwebview(view, resolved_proxy.as_ref());
      let _ = sender.send(result);
    })
    .map_err(|err| format!("访问 macOS WebView 失败: {err}"))?;
  receiver
    .await
    .map_err(|_| "macOS 账号代理配置中断".to_string())?
}

#[cfg(target_os = "macos")]
fn should_fail_macos_navigation(domain: &str, code: isize) -> bool {
  !((domain == "NSURLErrorDomain" && code == -999)
    || (domain == "WebKitErrorDomain" && code == 102))
}

#[cfg(target_os = "macos")]
mod macos_nav_delegate {
  use super::should_fail_macos_navigation;
  use objc2::rc::{Retained, Weak};
  use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, Sel};
  use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
  use objc2_foundation::NSError;
  use objc2_web_kit::WKWebView;

  struct MaamNavigationDelegateIvars {
    inner: Option<Weak<AnyObject>>,
    on_fail: Box<dyn Fn()>,
  }

  define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = MaamNavigationDelegateIvars]
    struct MaamNavigationDelegateProxy;

    unsafe impl NSObjectProtocol for MaamNavigationDelegateProxy {}

    impl MaamNavigationDelegateProxy {
      #[unsafe(method(respondsToSelector:))]
      fn responds_to_selector(&self, sel: Sel) -> Bool {
        let base: Bool = unsafe { msg_send![super(self), respondsToSelector: sel] };
        if base.as_bool() {
          return Bool::YES;
        }
        if let Some(inner) = self.ivars().inner.as_ref().and_then(Weak::load) {
          let inner_responds: Bool = unsafe { msg_send![&*inner, respondsToSelector: sel] };
          return inner_responds;
        }
        Bool::NO
      }

      #[unsafe(method(forwardingTargetForSelector:))]
      fn forwarding_target_for_selector(&self, sel: Sel) -> *mut AnyObject {
        if let Some(inner) = self.ivars().inner.as_ref().and_then(Weak::load) {
          let inner_responds: Bool = unsafe { msg_send![&*inner, respondsToSelector: sel] };
          if inner_responds.as_bool() {
            return Retained::autorelease_return(inner);
          }
        }
        std::ptr::null_mut()
      }

      #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
      fn did_fail_provisional_navigation(
        &self,
        webview: *mut AnyObject,
        navigation: *mut AnyObject,
        error: *mut NSError,
      ) {
        if !error.is_null() {
          let err = unsafe { &*error };
          if should_fail_macos_navigation(&err.domain().to_string(), err.code()) {
            (self.ivars().on_fail)();
          }
        }
        if let Some(inner) = self.ivars().inner.as_ref().and_then(Weak::load) {
          let sel = objc2::sel!(webView:didFailProvisionalNavigation:withError:);
          let inner_responds: Bool = unsafe { msg_send![&*inner, respondsToSelector: sel] };
          if inner_responds.as_bool() {
            let _: () = unsafe {
              msg_send![&*inner, webView: webview, didFailProvisionalNavigation: navigation, withError: error]
            };
          }
        }
      }

      #[unsafe(method(webView:didFailNavigation:withError:))]
      fn did_fail_navigation(
        &self,
        webview: *mut AnyObject,
        navigation: *mut AnyObject,
        error: *mut NSError,
      ) {
        if !error.is_null() {
          let err = unsafe { &*error };
          if should_fail_macos_navigation(&err.domain().to_string(), err.code()) {
            (self.ivars().on_fail)();
          }
        }
        if let Some(inner) = self.ivars().inner.as_ref().and_then(Weak::load) {
          let sel = objc2::sel!(webView:didFailNavigation:withError:);
          let inner_responds: Bool = unsafe { msg_send![&*inner, respondsToSelector: sel] };
          if inner_responds.as_bool() {
            let _: () = unsafe {
              msg_send![&*inner, webView: webview, didFailNavigation: navigation, withError: error]
            };
          }
        }
      }

      #[unsafe(method(webView:didReceiveAuthenticationChallenge:completionHandler:))]
      fn did_receive_authentication_challenge(
        &self,
        _webview: *mut AnyObject,
        challenge: *mut AnyObject,
        completion_handler: &block2::Block<dyn Fn(isize, *mut AnyObject)>,
      ) {
        let is_proxy = if !challenge.is_null() {
          let space: Option<Retained<AnyObject>> =
            unsafe { msg_send![challenge, protectionSpace] };
          if let Some(space) = space {
            let proxy_flag: Bool = unsafe { msg_send![&*space, isProxy] };
            proxy_flag.as_bool()
          } else {
            false
          }
        } else {
          false
        };
        if is_proxy {
          completion_handler.call((2, std::ptr::null_mut()));
          (self.ivars().on_fail)();
        } else {
          completion_handler.call((1, std::ptr::null_mut()));
        }
      }
    }
  );

  static PROXY_DELEGATE_ASSOC_KEY: u8 = 0;

  pub(super) unsafe fn attach_macos_nav_failed_delegate(
    view: &WKWebView,
    on_failed: impl Fn() + Send + 'static,
  ) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or_else(|| "当前不在 macOS 主线程".to_string())?;
    let prev: Option<Retained<AnyObject>> = msg_send![view, navigationDelegate];
    let inner = prev.as_deref().map(Weak::new);
    let allocated = mtm.alloc::<MaamNavigationDelegateProxy>();
    let set = allocated.set_ivars(MaamNavigationDelegateIvars {
      inner,
      on_fail: Box::new(on_failed),
    });
    let proxy: Retained<MaamNavigationDelegateProxy> = msg_send![super(set), init];
    objc2::ffi::objc_setAssociatedObject(
      (view as *const WKWebView) as *mut AnyObject,
      (&raw const PROXY_DELEGATE_ASSOC_KEY).cast::<std::ffi::c_void>(),
      Retained::as_ptr(&proxy) as *mut AnyObject,
      objc2::ffi::OBJC_ASSOCIATION_RETAIN_NONATOMIC,
    );
    let _: () = msg_send![view, setNavigationDelegate: &*proxy];
    Ok(())
  }
}

#[cfg(target_os = "macos")]
pub fn raise_macos_webview_to_front(webview: &tauri::Webview) {
  let _ = webview.with_webview(|platform_wv| unsafe {
    let ns_view: &objc2_app_kit::NSView = &*platform_wv.inner().cast();
    if let Some(superview) = ns_view.superview() {
      superview.addSubview(ns_view);
    }
  });
}

#[cfg(target_os = "macos")]
pub fn apply_macos_webview_bottom_corners(webview: &tauri::Webview, radius: f64) {
  let _ = webview.with_webview(move |platform_wv| unsafe {
    use objc2::msg_send;
    use objc2::runtime::{AnyObject, Bool};
    let ns_view: *mut AnyObject = platform_wv.inner().cast();
    if ns_view.is_null() {
      return;
    }
    let _: () = msg_send![ns_view, setWantsLayer: Bool::YES];
    let layer: *mut AnyObject = msg_send![ns_view, layer];
    if layer.is_null() {
      return;
    }
    let flipped: Bool = msg_send![layer, isGeometryFlipped];
    let mask: usize = if flipped.as_bool() { 12usize } else { 3usize };
    let _: () = msg_send![layer, setCornerRadius: radius];
    let _: () = msg_send![layer, setMasksToBounds: Bool::YES];
    let _: () = msg_send![layer, setMaskedCorners: mask];
  });
}

#[cfg(target_os = "macos")]
mod macos_traffic_lights {
  use objc2::runtime::{AnyObject, Bool};
  use objc2::{class, msg_send};
  use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
  use std::cell::Cell;
  use std::collections::HashMap;
  use std::sync::{Mutex, OnceLock};

  struct WindowTrafficLightState {
    x: f64,
    center_y: f64,
    installed: bool,
    observers: Vec<usize>,
  }

  static STATES: OnceLock<Mutex<HashMap<usize, WindowTrafficLightState>>> = OnceLock::new();
  static RUNLOOP_OBSERVER_INSTALLED: OnceLock<()> = OnceLock::new();

  thread_local! {
    static IN_REPOSITION: Cell<bool> = const { Cell::new(false) };
  }

  type CFRunLoopRef = *mut std::ffi::c_void;
  type CFRunLoopObserverRef = *mut std::ffi::c_void;
  type CFRunLoopActivity = usize;
  type CFIndex = isize;
  type CFRunLoopMode = *const std::ffi::c_void;

  const K_CF_RUN_LOOP_BEFORE_WAITING: CFRunLoopActivity = 1 << 5;

  #[repr(C)]
  struct CFRunLoopObserverContext {
    version: CFIndex,
    info: *mut std::ffi::c_void,
    retain: Option<extern "C" fn(*const std::ffi::c_void) -> *const std::ffi::c_void>,
    release: Option<extern "C" fn(*const std::ffi::c_void)>,
    copy_description: Option<extern "C" fn(*const std::ffi::c_void) -> *const std::ffi::c_void>,
  }

  #[link(name = "CoreFoundation", kind = "framework")]
  extern "C" {
    static kCFRunLoopCommonModes: CFRunLoopMode;
    fn CFRunLoopGetMain() -> CFRunLoopRef;
    fn CFRunLoopObserverCreate(
      allocator: *const std::ffi::c_void,
      activities: CFRunLoopActivity,
      repeats: u8,
      order: CFIndex,
      callout: extern "C" fn(CFRunLoopObserverRef, CFRunLoopActivity, *mut std::ffi::c_void),
      context: *mut CFRunLoopObserverContext,
    ) -> CFRunLoopObserverRef;
    fn CFRunLoopAddObserver(rl: CFRunLoopRef, observer: CFRunLoopObserverRef, mode: CFRunLoopMode);
  }

  extern "C" fn before_waiting_callout(
    _observer: CFRunLoopObserverRef,
    _activity: CFRunLoopActivity,
    _info: *mut std::ffi::c_void,
  ) {
    let entries: Vec<(usize, f64, f64)> = match states().try_lock() {
      Ok(map) => {
        if map.is_empty() {
          return;
        }
        map.iter().map(|(&k, s)| (k, s.x, s.center_y)).collect()
      }
      Err(_) => return,
    };
    for (win_key, x, center_y) in entries {
      unsafe {
        apply_layout(win_key as *mut AnyObject, x, center_y);
      }
    }
  }

  unsafe fn ensure_runloop_observer() {
    RUNLOOP_OBSERVER_INSTALLED.get_or_init(|| {
      let mut ctx = CFRunLoopObserverContext {
        version: 0,
        info: std::ptr::null_mut(),
        retain: None,
        release: None,
        copy_description: None,
      };
      let obs = CFRunLoopObserverCreate(
        std::ptr::null(),
        K_CF_RUN_LOOP_BEFORE_WAITING,
        1,
        0,
        before_waiting_callout,
        &mut ctx,
      );
      if !obs.is_null() {
        CFRunLoopAddObserver(CFRunLoopGetMain(), obs, kCFRunLoopCommonModes);
      }
    });
  }

  fn states() -> &'static Mutex<HashMap<usize, WindowTrafficLightState>> {
    STATES.get_or_init(|| Mutex::new(HashMap::new()))
  }

  fn rect_differs(a: NSRect, b: NSRect) -> bool {
    (a.origin.x - b.origin.x).abs() > 0.25
      || (a.origin.y - b.origin.y).abs() > 0.25
      || (a.size.width - b.size.width).abs() > 0.25
      || (a.size.height - b.size.height).abs() > 0.25
  }

  unsafe fn apply_layout(ns_window: *mut AnyObject, x: f64, center_y: f64) {
    if ns_window.is_null() {
      return;
    }
    let already_running = IN_REPOSITION.with(|flag| {
      if flag.get() {
        true
      } else {
        flag.set(true);
        false
      }
    });
    if already_running {
      return;
    }

    struct ResetGuard;
    impl Drop for ResetGuard {
      fn drop(&mut self) {
        IN_REPOSITION.with(|flag| flag.set(false));
      }
    }
    let _guard = ResetGuard;

    const NS_WINDOW_STYLE_MASK_FULL_SCREEN: usize = 1 << 14;
    let style_mask: usize = msg_send![ns_window, styleMask];
    if (style_mask & NS_WINDOW_STYLE_MASK_FULL_SCREEN) != 0 {
      return;
    }

    let close: *mut AnyObject = msg_send![ns_window, standardWindowButton: 0usize];
    let mini: *mut AnyObject = msg_send![ns_window, standardWindowButton: 1usize];
    let zoom: *mut AnyObject = msg_send![ns_window, standardWindowButton: 2usize];
    if close.is_null() || mini.is_null() || zoom.is_null() {
      return;
    }
    let titlebar_view: *mut AnyObject = msg_send![close, superview];
    if titlebar_view.is_null() {
      return;
    }
    let titlebar_container: *mut AnyObject = msg_send![titlebar_view, superview];
    let win_frame: NSRect = msg_send![ns_window, frame];
    let container_h = (center_y + 25.0).max(52.0);

    if !titlebar_container.is_null() {
      let theme_frame: *mut AnyObject = msg_send![titlebar_container, superview];
      let container_y = if !theme_frame.is_null() {
        let theme_flipped: Bool = msg_send![theme_frame, isFlipped];
        if theme_flipped.as_bool() {
          0.0
        } else {
          (win_frame.size.height - container_h).max(0.0)
        }
      } else {
        (win_frame.size.height - container_h).max(0.0)
      };
      let new_container = NSRect::new(
        NSPoint::new(0.0, container_y),
        NSSize::new(win_frame.size.width, container_h),
      );
      let cur_container: NSRect = msg_send![titlebar_container, frame];
      if rect_differs(cur_container, new_container) {
        let _: () = msg_send![titlebar_container, setFrame: new_container];
      }
    }

    let new_tb_frame = NSRect::new(
      NSPoint::new(0.0, 0.0),
      NSSize::new(win_frame.size.width, container_h),
    );
    let cur_tb_frame: NSRect = msg_send![titlebar_view, frame];
    if rect_differs(cur_tb_frame, new_tb_frame) {
      let _: () = msg_send![titlebar_view, setFrame: new_tb_frame];
    }

    let tb_frame: NSRect = msg_send![titlebar_view, frame];
    let tb_h = if tb_frame.size.height > 0.0 {
      tb_frame.size.height
    } else {
      container_h
    };
    let flipped: Bool = msg_send![titlebar_view, isFlipped];
    let space = 20.0_f64;

    for (idx, btn) in [close, mini, zoom].into_iter().enumerate() {
      let btn_frame: NSRect = msg_send![btn, frame];
      let btn_h = if btn_frame.size.height > 0.0 {
        btn_frame.size.height
      } else {
        12.0
      };
      let target_x = x + (idx as f64) * space;
      let target_y = if flipped.as_bool() {
        (center_y - btn_h * 0.5).max(0.0)
      } else {
        (tb_h - center_y - btn_h * 0.5).max(0.0)
      };
      if (btn_frame.origin.x - target_x).abs() > 0.25 || (btn_frame.origin.y - target_y).abs() > 0.25
      {
        let _: () = msg_send![btn, setFrameOrigin: NSPoint::new(target_x, target_y)];
      }
    }
  }

  unsafe fn register_observer(
    center: *mut AnyObject,
    name: &str,
    target: *mut AnyObject,
    win_key: usize,
  ) -> Option<usize> {
    if target.is_null() {
      return None;
    }
    let ns_name = NSString::from_str(name);
    let block = block2::RcBlock::new(move |_note: *mut AnyObject| {
      let coords = states()
        .lock()
        .ok()
        .and_then(|map| map.get(&win_key).map(|s| (s.x, s.center_y)));
      if let Some((tx, ty)) = coords {
        apply_layout(win_key as *mut AnyObject, tx, ty);
      }
    });
    let token: *mut AnyObject = msg_send![
      center,
      addObserverForName: &*ns_name,
      object: target,
      queue: std::ptr::null_mut::<AnyObject>(),
      usingBlock: &*block
    ];
    if token.is_null() {
      None
    } else {
      let _: *mut AnyObject = msg_send![token, retain];
      Some(token as usize)
    }
  }

  pub unsafe fn position_and_observe(ns_window: *mut AnyObject, x: f64, center_y: f64) {
    if ns_window.is_null() {
      return;
    }
    let win_key = ns_window as usize;
    let should_install = if let Ok(mut map) = states().lock() {
      let entry = map.entry(win_key).or_insert_with(|| WindowTrafficLightState {
        x,
        center_y,
        installed: false,
        observers: Vec::new(),
      });
      entry.x = x;
      entry.center_y = center_y;
      if !entry.installed {
        entry.installed = true;
        true
      } else {
        false
      }
    } else {
      false
    };

    if should_install {
      ensure_runloop_observer();
      let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
      if !center.is_null() {
        let mut tokens = Vec::new();
        let close: *mut AnyObject = msg_send![ns_window, standardWindowButton: 0usize];
        let mini: *mut AnyObject = msg_send![ns_window, standardWindowButton: 1usize];
        let zoom: *mut AnyObject = msg_send![ns_window, standardWindowButton: 2usize];
        let titlebar_view: *mut AnyObject = if !close.is_null() {
          msg_send![close, superview]
        } else {
          std::ptr::null_mut()
        };
        let titlebar_container: *mut AnyObject = if !titlebar_view.is_null() {
          msg_send![titlebar_view, superview]
        } else {
          std::ptr::null_mut()
        };

        for view in [close, mini, zoom, titlebar_view, titlebar_container] {
          if !view.is_null() {
            let _: () = msg_send![view, setPostsFrameChangedNotifications: Bool::YES];
            if let Some(tok) =
              register_observer(center, "NSViewFrameDidChangeNotification", view, win_key)
            {
              tokens.push(tok);
            }
          }
        }

        for notif in [
          "NSWindowDidResizeNotification",
          "NSWindowDidEndLiveResizeNotification",
          "NSWindowDidBecomeKeyNotification",
          "NSWindowDidResignKeyNotification",
          "NSWindowDidExitFullScreenNotification",
          "NSWindowDidDeminiaturizeNotification",
          "NSWindowDidChangeScreenNotification",
        ] {
          if let Some(tok) = register_observer(center, notif, ns_window, win_key) {
            tokens.push(tok);
          }
        }

        let close_name = NSString::from_str("NSWindowWillCloseNotification");
        let close_block = block2::RcBlock::new(move |_note: *mut AnyObject| {
          let removed = states().lock().ok().and_then(|mut map| map.remove(&win_key));
          if let Some(state) = removed {
            let nc: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
            for tok in state.observers {
              let obj = tok as *mut AnyObject;
              if !nc.is_null() {
                let _: () = msg_send![nc, removeObserver: obj];
              }
              let _: () = msg_send![obj, release];
            }
          }
        });
        let close_tok: *mut AnyObject = msg_send![
          center,
          addObserverForName: &*close_name,
          object: ns_window,
          queue: std::ptr::null_mut::<AnyObject>(),
          usingBlock: &*close_block
        ];
        if !close_tok.is_null() {
          let _: *mut AnyObject = msg_send![close_tok, retain];
          tokens.push(close_tok as usize);
        }

        if let Ok(mut map) = states().lock() {
          if let Some(entry) = map.get_mut(&win_key) {
            entry.observers = tokens;
          }
        }
      }
    }

    apply_layout(ns_window, x, center_y);
  }
}

#[cfg(target_os = "macos")]
pub fn position_macos_traffic_lights(window: &tauri::Window, x: f64, center_y: f64) {
  let win_clone = window.clone();
  let _ = window.run_on_main_thread(move || unsafe {
    let Ok(raw_win) = win_clone.ns_window() else {
      return;
    };
    macos_traffic_lights::position_and_observe(raw_win.cast(), x, center_y);
  });
}

#[cfg(windows)]
pub fn raise_windows_webview_to_front(webview: &tauri::Webview) {
  let _ = webview.with_webview(|platform_wv| unsafe {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
      SetWindowPos, HWND_TOP, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
      SWP_NOSIZE,
    };

    let mut hwnd = HWND::default();
    if platform_wv.controller().ParentWindow(&mut hwnd).is_ok() && !hwnd.is_invalid() {
      let _ = SetWindowPos(
        hwnd,
        Some(HWND_TOP),
        0,
        0,
        0,
        0,
        SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOOWNERZORDER | SWP_NOSIZE,
      );
    }
  });
}

#[cfg(desktop)]
pub fn raise_desktop_webview_to_front(webview: &tauri::Webview) {
  #[cfg(target_os = "macos")]
  raise_macos_webview_to_front(webview);
  #[cfg(windows)]
  raise_windows_webview_to_front(webview);
  #[cfg(not(any(target_os = "macos", windows)))]
  let _ = webview;
}

#[cfg(target_os = "macos")]
pub async fn is_macos_webview_loading(webview: &tauri::Webview) -> bool {
  let (tx, rx) = tokio::sync::oneshot::channel();
  if webview
    .with_webview(move |platform_wv| unsafe {
      let wk: &objc2_web_kit::WKWebView = &*platform_wv.inner().cast();
      let _ = tx.send(wk.isLoading());
    })
    .is_err()
  {
    return false;
  }
  match tokio::time::timeout(std::time::Duration::from_millis(300), rx).await {
    Ok(Ok(loading)) => loading,
    _ => false,
  }
}

#[cfg(target_os = "macos")]
pub async fn on_macos_navigation_failed(
  webview: &tauri::Webview,
  on_failed: impl Fn() + Send + 'static,
) -> Result<(), String> {
  use objc2_web_kit::WKWebView;

  let (sender, receiver) = tokio::sync::oneshot::channel();
  webview
    .with_webview(move |platform_view| unsafe {
      let view: &WKWebView = &*platform_view.inner().cast();
      let result = macos_nav_delegate::attach_macos_nav_failed_delegate(view, on_failed);
      let _ = sender.send(result);
    })
    .map_err(|err| format!("访问 macOS WebView 失败: {err}"))?;
  receiver
    .await
    .map_err(|_| "注册 macOS WebView 导航失败回调中断".to_string())?
}

#[cfg(target_os = "macos")]
fn create_http_connect_proxy(
  url: &url::Url,
) -> Result<objc2::rc::Retained<objc2_foundation::NSObject>, String> {
  use objc2::rc::Retained;
  use objc2_foundation::NSObject;
  use std::ffi::{c_char, CString};

  #[link(name = "Network", kind = "framework")]
  unsafe extern "C" {
    fn nw_endpoint_create_host(host: *const c_char, port: *const c_char) -> *mut NSObject;
    fn nw_proxy_config_create_http_connect(
      endpoint: *const NSObject,
      tls_options: *const NSObject,
    ) -> *mut NSObject;
    fn nw_proxy_config_set_failover_allowed(proxy: *const NSObject, allowed: bool);
  }

  let host = url.host_str().ok_or_else(|| "缺少代理主机".to_string())?;
  let port = url
    .port_or_known_default()
    .ok_or_else(|| "缺少代理端口".to_string())?;
  let host = CString::new(host.trim_matches(['[', ']'])).map_err(|_| "代理主机无效".to_string())?;
  let port = CString::new(port.to_string()).map_err(|_| "代理端口无效".to_string())?;
  unsafe {
    let endpoint = Retained::from_raw(nw_endpoint_create_host(host.as_ptr(), port.as_ptr()))
      .ok_or_else(|| "无法创建代理端点".to_string())?;
    let proxy = Retained::from_raw(nw_proxy_config_create_http_connect(&*endpoint, std::ptr::null()))
      .ok_or_else(|| "无法创建 HTTP CONNECT 代理配置".to_string())?;
    nw_proxy_config_set_failover_allowed(&*proxy, false);
    Ok(proxy)
  }
}

#[cfg(desktop)]
pub fn verify_desktop_profile_binding(
  webview: &tauri::Webview,
  expected_uuid: Uuid,
  expected_dir: &Path,
) -> impl std::future::Future<Output = Result<(), String>> + Send {
  #[cfg(target_os = "macos")]
  {
    let _ = expected_dir;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let res = webview
      .with_webview(move |platform_wv| unsafe {
        let wk: &objc2_web_kit::WKWebView = &*platform_wv.inner().cast();
        let store = wk.configuration().websiteDataStore();
        let check = match store.identifier() {
          Some(ns_uuid) => {
            let actual = ns_uuid.UUIDString().to_string();
            let expected = expected_uuid.hyphenated().to_string();
            if actual.eq_ignore_ascii_case(&expected) {
              Ok(())
            } else {
              Err(format!(
                "WKWebsiteDataStore 标识不匹配（期望 {expected}，实际 {actual}）"
              ))
            }
          }
          None => Err("WKWebsiteDataStore 未绑定独立 UUID（落入默认资料），已阻止加载".to_string()),
        };
        let _ = tx.send(check);
      });

    async move {
      res.map_err(|e| format!("访问 macOS WebView 失败: {e}"))?;
      rx
        .await
        .map_err(|_| "核对 macOS WKWebsiteDataStore 超时或中断".to_string())?
    }
  }

  #[cfg(windows)]
  {
    let _ = expected_uuid;
    let expected_owned = expected_dir.to_path_buf();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let res = webview
      .with_webview(move |platform_wv| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
          ICoreWebView2Controller4, ICoreWebView2Environment7, ICoreWebView2_2,
        };
        use windows::core::Interface;

        let check = (|| -> Result<(), String> {
          let controller = platform_wv.controller();
          if let Ok(controller4) = controller.cast::<ICoreWebView2Controller4>() {
            let _ = controller4.SetAllowExternalDrop(true);
          }
          let core = controller
            .CoreWebView2()
            .map_err(|e| format!("获取 CoreWebView2 失败: {e}"))?;
          let core2: ICoreWebView2_2 = core
            .cast()
            .map_err(|e| format!("转换 ICoreWebView2_2 失败: {e}"))?;
          let env = core2
            .Environment()
            .map_err(|e| format!("获取 WebView2 Environment 失败: {e}"))?;
          let env7: ICoreWebView2Environment7 = env
            .cast()
            .map_err(|e| format!("转换 ICoreWebView2Environment7 失败: {e}"))?;
          let mut raw_folder = windows::core::PWSTR::null();
          env7
            .UserDataFolder(&mut raw_folder)
            .map_err(|e| format!("读取 WebView2 UserDataFolder 失败: {e}"))?;
          let actual_str = raw_folder
            .to_string()
            .map_err(|e| format!("解析 UserDataFolder 失败: {e}"))?;
          windows::Win32::System::Com::CoTaskMemFree(Some(raw_folder.0 as *const _));

          let actual_norm = normalize_win_path(Path::new(&actual_str));
          let expected_norm = normalize_win_path(&expected_owned);
          if actual_norm == expected_norm {
            Ok(())
          } else {
            Err(format!(
              "Windows WebView2 实际数据目录被系统配置覆盖（实际: {actual_str}），已阻止打开以防串号"
            ))
          }
        })();
        let _ = tx.send(check);
      });

    async move {
      res.map_err(|e| format!("访问 Windows WebView2 失败: {e}"))?;
      rx
        .await
        .map_err(|_| "核对 Windows WebView2 数据目录中断".to_string())?
    }
  }

  #[cfg(all(not(target_os = "macos"), not(windows)))]
  {
    let _ = (webview, expected_uuid, expected_dir);
    async move { Ok(()) }
  }
}

#[cfg(windows)]
pub async fn configure_windows_timezone(
  webview: &tauri::Webview,
  timezone: Option<&str>,
) -> Result<(), String> {
  let Some(tz) = timezone.map(str::trim).filter(|s| !s.is_empty()) else {
    return Ok(());
  };
  let params_json = serde_json::json!({ "timezoneId": tz }).to_string();
  let (tx, rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
  let tx_slot = std::sync::Arc::new(std::sync::Mutex::new(Some(tx)));

  webview
    .with_webview(move |platform_wv| unsafe {
      use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
      use windows::core::{HSTRING, PCWSTR};

      let core = match platform_wv.controller().CoreWebView2() {
        Ok(core) => core,
        Err(e) => {
          if let Some(sender) = tx_slot.lock().unwrap().take() {
            let _ = sender.send(Err(format!("获取 CoreWebView2 失败: {e}")));
          }
          return;
        }
      };

      let method_w = HSTRING::from("Emulation.setTimezoneOverride");
      let params_w = HSTRING::from(params_json);
      let tx_cb = std::sync::Arc::clone(&tx_slot);
      let handler =
        CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |err_code, _res_json| {
          let outcome = if err_code.is_ok() {
            Ok(())
          } else {
            Err(format!("设置 WebView2 时区失败: {err_code:?}"))
          };
          if let Some(sender) = tx_cb.lock().unwrap().take() {
            let _ = sender.send(outcome);
          }
          Ok(())
        }));

      let method_ptr = PCWSTR(method_w.as_ptr());
      let params_ptr = PCWSTR(params_w.as_ptr());
      if let Err(e) = core.CallDevToolsProtocolMethod(method_ptr, params_ptr, &handler) {
        if let Some(sender) = tx_slot.lock().unwrap().take() {
          let _ = sender.send(Err(format!("调用 WebView2 时区接口失败: {e}")));
        }
      }
    })
    .map_err(|e| format!("访问 Windows WebView2 失败: {e}"))?;

  match tokio::time::timeout(std::time::Duration::from_secs(3), rx).await {
    Ok(Ok(res)) => res,
    Ok(Err(_)) => Err("Windows WebView2 时区设置回调中断".to_string()),
    Err(_) => Err("Windows WebView2 时区设置超时".to_string()),
  }
}

#[cfg(windows)]
fn normalize_win_path(path: &Path) -> String {
  let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
  resolved
    .to_string_lossy()
    .trim_start_matches(r"\\?\")
    .trim_end_matches(['\\', '/'])
    .to_ascii_lowercase()
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CookieMeta {
  pub name: String,
  pub http_only: bool,
  pub session_only: bool,
  pub expires_at_ms: Option<u64>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CookieExpirySummary {
  pub expires_at_ms: Option<u64>,
  pub session_only: bool,
}

#[allow(dead_code)]
pub fn unix_secs_f64_to_ms(secs: f64) -> Option<u64> {
  if !secs.is_finite() || secs <= 0.0 {
    return None;
  }
  let ms = secs * 1000.0;
  if ms >= (u64::MAX as f64) {
    Some(u64::MAX)
  } else {
    Some(ms as u64)
  }
}

#[allow(dead_code)]
pub fn unix_secs_i64_to_ms(secs: i64) -> Option<u64> {
  if secs <= 0 {
    return None;
  }
  Some((secs as u64).saturating_mul(1000))
}

#[allow(dead_code)]
fn is_noise_cookie_name(name: &str) -> bool {
  let lower = name.trim().to_ascii_lowercase();
  if lower.is_empty() {
    return true;
  }
  const EXACT: &[&str] = &[
    "_ga",
    "_gid",
    "_gat",
    "_fbp",
    "_fbc",
    "_ttclid",
    "_uetsid",
    "_uetvid",
    "_clck",
    "_clsk",
    "__cf_bm",
    "cf_clearance",
    "__cfduid",
    "_cfuvid",
    "__cflb",
    "ak_bmsc",
    "bm_sz",
    "bm_sv",
    "_abck",
    "aws-waf-token",
    "hubspotutk",
    "_rdt_uuid",
    "_pin_unauth",
    "muc_ads",
    "locale",
    "lang",
    "theme",
    "color_scheme",
    "tz",
    "timezone",
    "dpr",
    "wd",
    "viewport",
    "datr",
    "sb",
    "fr",
    "oai-did",
    "device_id",
    "did",
    "client_id",
    "guest_id",
    "anon_id",
  ];
  if EXACT.contains(&lower.as_str()) {
    return true;
  }
  const PREFIXES: &[&str] = &[
    "_ga_",
    "_gid_",
    "_gat_",
    "_gcl_",
    "_hj",
    "_pk_",
    "_ym_",
    "_dd_s",
    "ajs_",
    "amplitude_",
    "mp_",
    "ph_",
    "intercom-",
    "__hs",
    "__cf",
    "cf_",
    "incap_ses_",
    "visid_incap_",
  ];
  if PREFIXES.iter().any(|prefix| lower.starts_with(prefix)) {
    return true;
  }
  const SUBSTRINGS: &[&str] = &[
    "csrf",
    "xsrf",
    "analytics",
    "telemetry",
    "sentry",
    "datadog",
    "intercom",
  ];
  SUBSTRINGS.iter().any(|part| lower.contains(part))
}

#[allow(dead_code)]
fn is_auth_cookie_name(name: &str) -> bool {
  let lower = name.trim().to_ascii_lowercase();
  const KEYWORDS: &[&str] = &[
    "session",
    "sess",
    "token",
    "auth",
    "jwt",
    "refresh",
    "oauth",
    "oidc",
    "sso",
    "login",
    "credential",
    "bearer",
  ];
  if KEYWORDS.iter().any(|kw| lower.contains(kw)) {
    return true;
  }
  matches!(lower.as_str(), "sid" | "c_user" | "xs")
    || lower.ends_with(".sid")
    || lower.ends_with("_sid")
    || lower.ends_with("-sid")
    || lower.starts_with("__secure-")
    || lower.starts_with("__host-")
}

#[allow(dead_code)]
pub fn summarize_cookie_expiry(cookies: &[CookieMeta], now_ms: u64) -> CookieExpirySummary {
  let valid: Vec<(bool, bool, Option<u64>)> = cookies
    .iter()
    .filter_map(|cookie| {
      let expires_at_ms = if cookie.session_only {
        None
      } else {
        cookie.expires_at_ms
      };
      if expires_at_ms.is_some_and(|exp| exp <= now_ms) {
        return None;
      }
      if is_noise_cookie_name(&cookie.name) {
        return None;
      }
      Some((cookie.http_only, is_auth_cookie_name(&cookie.name), expires_at_ms))
    })
    .collect();

  if valid.is_empty() {
    return CookieExpirySummary::default();
  }

  let pick_tier = |predicate: &dyn Fn(bool, bool) -> bool| -> Option<CookieExpirySummary> {
    let mut matched = false;
    let mut max_exp: Option<u64> = None;
    for &(http_only, auth, expires_at_ms) in &valid {
      if predicate(http_only, auth) {
        matched = true;
        if let Some(exp) = expires_at_ms {
          max_exp = Some(max_exp.map_or(exp, |prev| prev.max(exp)));
        }
      }
    }
    if !matched {
      return None;
    }
    Some(CookieExpirySummary {
      expires_at_ms: max_exp,
      session_only: max_exp.is_none(),
    })
  };

  pick_tier(&|http_only, auth| http_only && auth)
    .or_else(|| pick_tier(&|_, auth| auth))
    .or_else(|| pick_tier(&|http_only, _| http_only))
    .or_else(|| pick_tier(&|_, _| true))
    .unwrap_or_default()
}

#[cfg(target_os = "macos")]
pub async fn read_macos_cookies_for_url(
  app: &tauri::AppHandle,
  uuid: Uuid,
  url: url::Url,
) -> Result<(String, CookieExpirySummary), String> {
  use objc2::{AnyThread, MainThreadMarker};
  use objc2_foundation::{NSArray, NSHTTPCookie, NSString, NSUUID};
  use objc2_web_kit::WKWebsiteDataStore;
  use std::cell::RefCell;
  use std::ptr::NonNull;

  let host = url.host_str().ok_or_else(|| "服务域名无效".to_string())?.to_owned();
  let path = url.path().to_owned();
  let (sender, receiver) = tokio::sync::oneshot::channel();
  app
    .run_on_main_thread(move || {
      let identifier = NSString::from_str(&uuid.to_string());
      let Some(identifier) = NSUUID::initWithUUIDString(NSUUID::alloc(), &identifier) else {
        let _ = sender.send(Err("账号资料标识无效".to_string()));
        return;
      };
      let Some(main_thread) = MainThreadMarker::new() else {
        let _ = sender.send(Err("读取账号 Cookie 失败".to_string()));
        return;
      };
      let store = unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&identifier, main_thread) };
      let sender = RefCell::new(Some(sender));
      let callback = block2::RcBlock::new(move |cookies: NonNull<NSArray<NSHTTPCookie>>| {
        let now_ms = crate::storage::now_ms();
        let mut pairs = Vec::new();
        let mut metas = Vec::new();
        for cookie in unsafe { cookies.as_ref() }.to_vec() {
          let domain = cookie.domain().to_string().to_ascii_lowercase();
          let domain_matches = match domain.strip_prefix('.') {
            Some(domain) => host == domain
              || host.strip_suffix(domain).is_some_and(|prefix| prefix.ends_with('.')),
            None => host == domain,
          };
          let cookie_path = cookie.path().to_string();
          let path_matches = path == cookie_path
            || path.strip_prefix(&cookie_path).is_some_and(|suffix| {
              cookie_path.ends_with('/') || suffix.starts_with('/')
            });
          let expires_at_ms = cookie
            .expiresDate()
            .and_then(|date| unix_secs_f64_to_ms(date.timeIntervalSince1970()));
          let expired = expires_at_ms.is_some_and(|exp| exp <= now_ms)
            || cookie.expiresDate().is_some_and(|date| date.timeIntervalSinceNow() <= 0.0);
          if domain_matches && path_matches && !expired {
            let name = cookie.name().to_string();
            let value = cookie.value().to_string();
            metas.push(CookieMeta {
              name: name.clone(),
              http_only: cookie.isHTTPOnly(),
              session_only: cookie.isSessionOnly(),
              expires_at_ms,
            });
            pairs.push((cookie_path.len(), format!("{name}={value}")));
          }
        }
        pairs.sort_by_key(|(path_len, _)| std::cmp::Reverse(*path_len));
        let header = pairs.into_iter().map(|(_, pair)| pair).collect::<Vec<_>>().join("; ");
        let summary = summarize_cookie_expiry(&metas, now_ms);
        if let Some(sender) = sender.borrow_mut().take() {
          let _ = sender.send(Ok((header, summary)));
        }
      });
  unsafe { store.httpCookieStore().getAllCookies(&callback) };
    })
    .map_err(|_| "读取账号 Cookie 失败".to_string())?;
  receiver.await.map_err(|_| "读取账号 Cookie 中断".to_string())?
}

#[cfg(target_os = "macos")]
pub async fn write_macos_cookies_to_store(
  app: &tauri::AppHandle,
  uuid: Uuid,
  specs: &[ImportedCookieSpec],
) -> Result<(), String> {
  use objc2::runtime::AnyObject;
  use objc2::{AnyThread, MainThreadMarker};
  use objc2_foundation::{
    ns_string, NSArray, NSDate, NSHTTPCookie, NSHTTPCookieDomain, NSHTTPCookieExpires,
    NSHTTPCookieName, NSHTTPCookiePath, NSHTTPCookiePropertyKey, NSHTTPCookieSameSiteLax,
    NSHTTPCookieSameSitePolicy, NSHTTPCookieSameSiteStrict, NSHTTPCookieSecure,
    NSHTTPCookieValue, NSMutableDictionary, NSString, NSUUID,
  };
  use objc2_web_kit::WKWebsiteDataStore;
  use std::cell::RefCell;
  use std::ptr::NonNull;

  if specs.is_empty() {
    return Ok(());
  }
  let specs_owned = specs.to_vec();
  let (sender, receiver) = tokio::sync::oneshot::channel();
  app
    .run_on_main_thread(move || {
      let identifier = NSString::from_str(&uuid.to_string());
      let Some(identifier) = NSUUID::initWithUUIDString(NSUUID::alloc(), &identifier) else {
        let _ = sender.send(Err("账号资料标识无效".to_string()));
        return;
      };
      let Some(main_thread) = MainThreadMarker::new() else {
        let _ = sender.send(Err("写入账号 Cookie 失败".to_string()));
        return;
      };
      let store = unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&identifier, main_thread) };
      let cookie_store = unsafe { store.httpCookieStore() };

      let mut ns_cookies = Vec::with_capacity(specs_owned.len());
      let mut replace_conflicts = Vec::new();
      for spec in &specs_owned {
        let name = NSString::from_str(&spec.name);
        let value = NSString::from_str(&spec.value);
        let path = NSString::from_str(&spec.path);
        let domain = NSString::from_str(&spec.domain);
        let domain_lower = spec.domain.to_ascii_lowercase();
        let opposite_domain = match domain_lower.strip_prefix('.') {
          Some(bare) => bare.to_string(),
          None => format!(".{domain_lower}"),
        };
        if !specs_owned.iter().any(|candidate| {
          candidate.name == spec.name
            && candidate.domain.eq_ignore_ascii_case(&opposite_domain)
            && candidate.path == spec.path
        }) {
          replace_conflicts.push((spec.name.clone(), opposite_domain, spec.path.clone()));
        }

        let props: objc2::rc::Retained<NSMutableDictionary<NSHTTPCookiePropertyKey, AnyObject>> =
          unsafe {
            NSMutableDictionary::from_slices(
              &[
                NSHTTPCookieName,
                NSHTTPCookieValue,
                NSHTTPCookiePath,
                NSHTTPCookieDomain,
              ],
              &[&*name, &*value, &*path, &*domain],
            )
          };
        let ttl = spec
          .max_age_secs
          .unwrap_or(SESSION_COOKIE_FALLBACK_MAX_AGE_SECS)
          .clamp(60, 365 * 86_400);
        let expires_date = NSDate::dateWithTimeIntervalSinceNow(ttl as f64);
        unsafe {
          props.insert(NSHTTPCookieExpires, &*expires_date);
          if spec.secure {
            props.insert(NSHTTPCookieSecure, ns_string!("TRUE"));
          }
          if spec.http_only {
            props.insert(ns_string!("HttpOnly"), ns_string!("TRUE"));
          }
          if let Some(ss) = spec.same_site.as_deref() {
            match ss {
              "lax" => props.insert(NSHTTPCookieSameSitePolicy, NSHTTPCookieSameSiteLax),
              "strict" => props.insert(NSHTTPCookieSameSitePolicy, NSHTTPCookieSameSiteStrict),
              "none" => props.insert(NSHTTPCookieSameSitePolicy, ns_string!("none")),
              _ => {}
            }
          }
        }
        let Some(ck) = (unsafe { NSHTTPCookie::cookieWithProperties(&props) }) else {
          eprintln!("[cookie-import] macOS cookieWithProperties skipped: {} ({})", spec.name, spec.domain);
          continue;
        };
        ns_cookies.push(ck);
      }

      if ns_cookies.len() != specs_owned.len() {
        let _ = sender.send(Err("未能构造有效的 macOS Cookie，请检查粘贴格式".to_string()));
        return;
      }

      let ns_array = NSArray::from_retained_slice(&ns_cookies);
      let sender_cell = RefCell::new(Some(sender));
      let cookie_store_for_set = cookie_store.clone();
      let set_all_cb = block2::RcBlock::new(move |existing: NonNull<NSArray<NSHTTPCookie>>| {
        for old in unsafe { existing.as_ref() }.to_vec() {
          let old_name = old.name().to_string();
          let old_dom = old.domain().to_string().to_ascii_lowercase();
          let old_path = old.path().to_string();
          if replace_conflicts
            .iter()
            .any(|(name, domain, path)| name == &old_name && domain == &old_dom && path == &old_path)
          {
            unsafe { cookie_store_for_set.deleteCookie_completionHandler(&old, None) };
          }
        }
        let sender_done = RefCell::new(sender_cell.borrow_mut().take());
        let done_cb = block2::RcBlock::new(move || {
          if let Some(tx) = sender_done.borrow_mut().take() {
            let _ = tx.send(Ok(()));
          }
        });
        unsafe { cookie_store_for_set.setCookies_completionHandler(&ns_array, Some(&done_cb)) };
      });
      unsafe { cookie_store.getAllCookies(&set_all_cb) };
    })
    .map_err(|_| "写入账号 Cookie 失败".to_string())?;
  receiver.await.map_err(|_| "写入账号 Cookie 中断".to_string())?
}

#[cfg(target_os = "macos")]
#[allow(dead_code)]
pub async fn read_macos_cookie_header(
  app: &tauri::AppHandle,
  uuid: Uuid,
  url: url::Url,
) -> Result<String, String> {
  read_macos_cookies_for_url(app, uuid, url)
    .await
    .map(|(header, _)| header)
}

#[cfg(target_os = "macos")]
pub async fn read_macos_cookie_specs_for_hosts(
  app: &tauri::AppHandle,
  uuid: Uuid,
  allowed_hosts: Vec<String>,
) -> Result<Vec<ImportedCookieSpec>, String> {
  use objc2::{AnyThread, MainThreadMarker};
  use objc2_foundation::{NSArray, NSHTTPCookie, NSString, NSUUID};
  use objc2_web_kit::WKWebsiteDataStore;
  use std::cell::RefCell;
  use std::ptr::NonNull;

  let (sender, receiver) = tokio::sync::oneshot::channel();
  app
    .run_on_main_thread(move || {
      let identifier = NSString::from_str(&uuid.to_string());
      let Some(identifier) = NSUUID::initWithUUIDString(NSUUID::alloc(), &identifier) else {
        let _ = sender.send(Err("账号资料标识无效".to_string()));
        return;
      };
      let Some(main_thread) = MainThreadMarker::new() else {
        let _ = sender.send(Err("读取账号 Cookie 失败".to_string()));
        return;
      };
      let store = unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&identifier, main_thread) };
      let sender = RefCell::new(Some(sender));
      let callback = block2::RcBlock::new(move |cookies: NonNull<NSArray<NSHTTPCookie>>| {
        let now_ms = crate::storage::now_ms();
        let mut out = Vec::new();
        for cookie in unsafe { cookies.as_ref() }.to_vec() {
          let raw_domain = cookie.domain().to_string();
          let domain_norm = raw_domain.trim().trim_start_matches('.').to_ascii_lowercase();
          if domain_norm.is_empty()
            || (!allowed_hosts.is_empty()
              && !allowed_hosts
                .iter()
                .any(|allowed| crate::providers::host_matches(&domain_norm, allowed)))
          {
            continue;
          }
          let expires_at_ms = cookie
            .expiresDate()
            .and_then(|date| unix_secs_f64_to_ms(date.timeIntervalSince1970()));
          let expired = expires_at_ms.is_some_and(|exp| exp <= now_ms)
            || cookie.expiresDate().is_some_and(|date| date.timeIntervalSinceNow() <= 0.0);
          if expired {
            continue;
          }
          let name = cookie.name().to_string();
          if name.is_empty() {
            continue;
          }
          let value = cookie.value().to_string();
          let path = cookie.path().to_string();
          let max_age_secs = expires_at_ms
            .map(|exp| ((exp.saturating_sub(now_ms)) / 1000).clamp(1, 365 * 86_400) as i64);
          let same_site = normalize_same_site(cookie.sameSitePolicy().as_ref().map(ToString::to_string).as_deref());
          out.push(ImportedCookieSpec {
            name,
            value,
            domain: if raw_domain.starts_with('.') {
              raw_domain.to_ascii_lowercase()
            } else {
              domain_norm
            },
            path: if path.is_empty() { "/".to_string() } else { path },
            secure: cookie.isSecure(),
            http_only: cookie.isHTTPOnly(),
            same_site,
            max_age_secs,
          });
        }
        if let Some(sender) = sender.borrow_mut().take() {
          let _ = sender.send(Ok(out));
        }
      });
  unsafe { store.httpCookieStore().getAllCookies(&callback) };
    })
    .map_err(|_| "读取账号 Cookie 失败".to_string())?;
  receiver.await.map_err(|_| "读取账号 Cookie 中断".to_string())?
}

#[cfg(any(target_os = "macos", windows))]
pub async fn write_cookie_clipboard(app: &tauri::AppHandle, header: String) -> Result<(), String> {
  #[cfg(target_os = "macos")]
  use arboard::SetExtApple;
  #[cfg(windows)]
  use arboard::SetExtWindows;

  if header.is_empty() {
    return Err("该账号暂无可复制的 Cookie，请先登录".to_string());
  }
  let (sender, receiver) = tokio::sync::oneshot::channel();
  app
    .run_on_main_thread(move || {
      let result = arboard::Clipboard::new().and_then(|mut clipboard| {
        let text = clipboard.set().exclude_from_history();
        #[cfg(windows)]
        let text = text.exclude_from_cloud().exclude_from_monitoring();
        text.text(header)
      });
      let _ = sender.send(result.map_err(|_| "无法写入系统剪贴板，请重试".to_string()));
    })
    .map_err(|_| "无法写入系统剪贴板，请重试".to_string())?;
  receiver.await.map_err(|_| "写入系统剪贴板中断".to_string())?
}

const SESSION_COOKIE_FALLBACK_MAX_AGE_SECS: i64 = 7 * 86_400;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedCookieSpec {
  pub name: String,
  pub value: String,
  pub domain: String,
  pub path: String,
  pub secure: bool,
  pub http_only: bool,
  pub same_site: Option<String>,
  pub max_age_secs: Option<i64>,
}

fn normalize_same_site(raw: Option<&str>) -> Option<String> {
  let s = raw?.trim().to_ascii_lowercase();
  match s.as_str() {
    "lax" => Some("lax".to_string()),
    "strict" => Some("strict".to_string()),
    "none" | "no_restriction" => Some("none".to_string()),
    _ => None,
  }
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
  let y = y - i64::from(m <= 2);
  let era = if y >= 0 { y } else { y - 399 } / 400;
  let yoe = y - era * 400;
  let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
  let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
  era * 146_097 + doe - 719_468
}

fn parse_iso8601_utc_secs(raw: &str) -> Option<i64> {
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
  Some(days_from_civil(y, m, d) * 86_400 + hh * 3600 + mm * 60 + ss)
}

fn parse_cookie_expiry_secs(val: &serde_json::Value) -> Option<i64> {
  if let Some(raw_exp) = val.as_f64().filter(|n| n.is_finite() && *n > 0.0) {
    return Some(if raw_exp > 1_000_000_000_000.0 {
      (raw_exp / 1000.0) as i64
    } else {
      raw_exp as i64
    });
  }
  if let Some(s) = val.as_str().map(str::trim).filter(|s| !s.is_empty()) {
    if let Ok(raw_exp) = s.parse::<f64>() {
      if raw_exp.is_finite() && raw_exp > 0.0 {
        return Some(if raw_exp > 1_000_000_000_000.0 {
          (raw_exp / 1000.0) as i64
        } else {
          raw_exp as i64
        });
      }
    }
    return parse_iso8601_utc_secs(s);
  }
  None
}

#[allow(clippy::too_many_arguments)]
fn push_validated_imported_cookie(
  out: &mut Vec<ImportedCookieSpec>,
  seen: &mut std::collections::HashMap<(String, String, String), usize>,
  default_host: &str,
  allowed_hosts: &[String],
  raw_name: &str,
  raw_value: &str,
  raw_domain: Option<&str>,
  domain_cookie: Option<bool>,
  raw_path: Option<&str>,
  mut secure: bool,
  mut http_only: bool,
  mut same_site: Option<String>,
  max_age_secs: Option<i64>,
) {
  let name = raw_name.trim();
  if name.is_empty()
    || !name
      .bytes()
      .all(|b| b.is_ascii_graphic() && !matches!(b, b';' | b'='))
  {
    return;
  }
  if raw_value.bytes().any(|b| matches!(b, b'\r' | b'\n' | 0 | b';')) {
    eprintln!("[cookie-import] dropped cookie illegal value chars");
    return;
  }
  let value = raw_value.to_string();

  let default_clean = default_host.trim().to_ascii_lowercase();
  let mut domain = raw_domain
    .map(|d| d.trim().to_ascii_lowercase())
    .filter(|d| !d.is_empty())
    .unwrap_or_else(|| default_clean.clone());
  let check_host = domain.trim_start_matches('.');
  let parent_of_default = default_clean
    .split_once('.')
    .is_some_and(|(_, parent)| parent.contains('.') && check_host == parent);
  if check_host.is_empty()
    || (!crate::providers::host_matches(check_host, &default_clean)
      && !parent_of_default
      && !allowed_hosts.iter().any(|allowed| {
        allowed == "*" || crate::providers::host_matches(check_host, allowed)
      }))
  {
    eprintln!("[cookie-import] dropped cookie domain mismatch name_present={}", !name.is_empty());
    return;
  }

  let raw_p = raw_path.map(|p| p.trim()).unwrap_or("/");
  let mut path = if raw_p.is_empty() {
    "/".to_string()
  } else if raw_p.starts_with('/') {
    raw_p.to_string()
  } else {
    format!("/{raw_p}")
  };

  if same_site.as_deref() == Some("none") {
    secure = true;
  }

  if name.starts_with("__Host-") {
    domain = check_host.to_string();
    path = "/".to_string();
    secure = true;
  } else {
    let includes_subdomains = domain_cookie.unwrap_or_else(|| {
      domain.starts_with('.')
        || (raw_domain.is_some()
          && !check_host.eq_ignore_ascii_case(&default_clean)
          && crate::providers::host_matches(&default_clean, check_host))
    });
    domain = if includes_subdomains {
      format!(".{check_host}")
    } else {
      check_host.to_string()
    };
    if name.starts_with("__Secure-") {
      secure = true;
      // 真实 __Secure- 会话 Cookie 均为 HttpOnly；Netscape 导出常丢 #HttpOnly_ 前缀，补回防页面脚本覆盖。
      http_only = true;
      if same_site.is_none() {
        same_site = Some("lax".to_string());
      }
    }
  }

  let spec = ImportedCookieSpec {
    name: name.to_string(),
    value,
    domain: domain.clone(),
    path: path.clone(),
    secure,
    http_only,
    same_site,
    max_age_secs,
  };
  let key = (name.to_string(), domain, path);
  if let Some(&idx) = seen.get(&key) {
    out[idx] = spec;
  } else {
    let idx = out.len();
    seen.insert(key, idx);
    out.push(spec);
  }
}

pub fn format_exported_cookies_json(specs: &[ImportedCookieSpec], now_secs: i64) -> String {
  let items: Vec<serde_json::Value> = specs
    .iter()
    .map(|spec| {
      let mut obj = serde_json::Map::new();
      obj.insert("name".to_string(), serde_json::Value::from(spec.name.clone()));
      obj.insert("value".to_string(), serde_json::Value::from(spec.value.clone()));
      obj.insert("domain".to_string(), serde_json::Value::from(spec.domain.clone()));
      obj.insert(
        "hostOnly".to_string(),
        serde_json::Value::from(!spec.domain.starts_with('.')),
      );
      obj.insert("path".to_string(), serde_json::Value::from(spec.path.clone()));
      obj.insert("secure".to_string(), serde_json::Value::from(spec.secure));
      obj.insert("httpOnly".to_string(), serde_json::Value::from(spec.http_only));
      if let Some(ref ss) = spec.same_site {
        let mapped = if ss == "none" { "no_restriction" } else { ss.as_str() };
        obj.insert("sameSite".to_string(), serde_json::Value::from(mapped));
      }
      if let Some(max_age) = spec.max_age_secs {
        obj.insert("expirationDate".to_string(), serde_json::Value::from(now_secs + max_age));
      }
      serde_json::Value::Object(obj)
    })
    .collect();
  serde_json::to_string_pretty(&items).unwrap_or_else(|_| "[]".to_string())
}

pub fn parse_imported_cookies(
  raw: &str,
  default_host: &str,
  allowed_hosts: &[String],
  now_secs: i64,
) -> Result<Vec<ImportedCookieSpec>, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Err("请先粘贴要导入的 Cookie 内容".to_string());
  }

  let mut out = Vec::new();
  let mut seen = std::collections::HashMap::new();

  if trimmed.starts_with('[') || trimmed.starts_with('{') {
    let val: serde_json::Value = serde_json::from_str(trimmed)
      .map_err(|_| "JSON 格式 Cookie 无法解析，请检查是否复制完整".to_string())?;
    let arr = if let Some(list) = val.as_array() {
      list.as_slice()
    } else if let Some(list) = val.get("cookies").and_then(|v| v.as_array()) {
      list.as_slice()
    } else {
      return Err("JSON Cookie 必须是数组或包含 cookies 数组的对象".to_string());
    };
    for item in arr {
      let Some(obj) = item.as_object() else {
        continue;
      };
      let get_ci = |keys: &[&str]| {
        keys.iter().find_map(|k| obj.get(*k)).or_else(|| {
          obj.iter().find_map(|(k, v)| {
            keys.iter()
              .any(|want| k.eq_ignore_ascii_case(want))
              .then_some(v)
          })
        })
      };
      let Some(name) = get_ci(&["name"]).and_then(|v| v.as_str()) else {
        continue;
      };
      let value_owned;
      let Some(value) = (match get_ci(&["value"]) {
        Some(v) => match v.as_str() {
          Some(text) => Some(text),
          None => {
            value_owned = v.as_i64().map(|n| n.to_string());
            value_owned.as_deref()
          }
        },
        None => None,
      }) else {
        continue;
      };
      let exp_val = obj
        .get("expirationDate")
        .or_else(|| obj.get("expires"))
        .or_else(|| obj.get("expiry"));
      let max_age_secs = if let Some(exp_secs) = exp_val
        .and_then(parse_cookie_expiry_secs)
        .filter(|expiry| *expiry > 0)
      {
        if exp_secs <= now_secs {
          continue;
        }
        Some((exp_secs - now_secs).clamp(60, 365 * 86_400))
      } else {
        None
      };
      let domain = get_ci(&["domain", "host"]).and_then(|v| v.as_str());
      let domain_cookie = obj
        .get("hostOnly")
        .or_else(|| obj.get("host_only"))
        .and_then(|v| v.as_bool())
        .map(|host_only| !host_only);
      let path = get_ci(&["path"]).and_then(|v| v.as_str());
      let secure = obj.get("secure").and_then(|v| v.as_bool()).unwrap_or(true);
      let http_only = obj
        .get("httpOnly")
        .or_else(|| obj.get("http_only"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
      let same_site = normalize_same_site(
        obj
          .get("sameSite")
          .or_else(|| obj.get("same_site"))
          .and_then(|v| v.as_str()),
      );
      push_validated_imported_cookie(
        &mut out,
        &mut seen,
        default_host,
        allowed_hosts,
        name,
        value,
        domain,
        domain_cookie,
        path,
        secure,
        http_only,
        same_site,
        max_age_secs,
      );
    }
  } else {
    let has_netscape_tabs = raw.lines().any(|line| {
      let l = line.trim_start_matches([' ', '\t', '\u{feff}']);
      if l.is_empty() {
        return false;
      }
      let effective = l.strip_prefix("#HttpOnly_").unwrap_or(l);
      if effective.starts_with('#') {
        return false;
      }
      effective.matches('\t').count() >= 6
    });

    if has_netscape_tabs {
      for line in raw.lines() {
        let l = line.trim_start_matches([' ', '\t', '\u{feff}']);
        if l.is_empty() {
          continue;
        }
        let (http_only, effective) = if let Some(rest) = l.strip_prefix("#HttpOnly_") {
          (true, rest)
        } else {
          if l.starts_with('#') {
            continue;
          }
          (false, l)
        };
        let parts: Vec<&str> = effective.splitn(7, '\t').collect();
        if parts.len() != 7 {
          continue;
        }
        let domain = parts[0].trim();
        let domain_cookie = parts[1].trim().eq_ignore_ascii_case("true");
        let path = parts[2].trim();
        let secure = parts[3].trim().eq_ignore_ascii_case("true") || parts[3].trim() == "1";
        let expiry = parts[4].trim().parse::<f64>().map(|v| v as i64).unwrap_or(0);
        if expiry > 0 && expiry <= now_secs {
          continue;
        }
        let max_age_secs = if expiry > now_secs {
          Some((expiry - now_secs).clamp(60, 365 * 86_400))
        } else {
          None
        };
        let name = parts[5].trim();
        let value = parts[6].trim_end_matches(['\r', '\n']);
        push_validated_imported_cookie(
          &mut out,
          &mut seen,
          default_host,
          allowed_hosts,
          name,
          value,
          Some(domain),
          Some(domain_cookie),
          Some(path),
          secure,
          http_only,
          None,
          max_age_secs,
        );
      }
    } else {
      // 裸 sessionid 值（豆包）：用户只复制了 sessionid 的值也能导入，
      // 补齐 sessionid/sid_tt/sessionid_ss 三件套（同值，服务端验活兜底）。
      let bare = trimmed.trim_matches('"').trim();
      if default_host.contains("doubao")
        && !bare.contains('=')
        && !bare.contains(char::is_whitespace)
        && (16..=128).contains(&bare.len())
        && bare.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
      {
        for name in ["sessionid", "sid_tt", "sessionid_ss"] {
          push_validated_imported_cookie(
            &mut out,
            &mut seen,
            default_host,
            allowed_hosts,
            name,
            bare,
            Some(".doubao.com"),
            Some(true),
            Some("/"),
            true,
            true,
            None,
            Some(30 * 86_400),
          );
        }
        return Ok(out);
      }
      // cURL 粘贴：抽 -H 'cookie: ...' 段再按 header 解析
      let header_source: String = {
        let lower = trimmed.to_ascii_lowercase();
        if let Some(pos) = lower.find("cookie:") {
          let rest = &trimmed[pos + "cookie:".len()..];
          rest
            .trim_start()
            .trim_start_matches(['\'', '"'])
            .split(['\'', '"', '\n'])
            .next()
            .unwrap_or("")
            .to_string()
        } else {
          trimmed.to_string()
        }
      };
      for segment in header_source.split([';', '\r', '\n']) {
        let mut s = segment.trim();
        if s.is_empty() {
          continue;
        }
        if s.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("cookie:")) {
          s = s[7..].trim();
        }
        let Some((raw_name, raw_val)) = s.split_once('=') else {
          continue;
        };
        let name_low = raw_name.trim().to_ascii_lowercase();
        if matches!(
          name_low.as_str(),
          "path"
            | "domain"
            | "expires"
            | "max-age"
            | "samesite"
            | "priority"
            | "partitioned"
            | "version"
            | "comment"
        ) {
          continue;
        }
        push_validated_imported_cookie(
          &mut out,
          &mut seen,
          default_host,
          allowed_hosts,
          raw_name,
          raw_val.trim(),
          None,
          Some(false),
          Some("/"),
          true,
          false,
          Some("lax".to_string()),
          Some(30 * 86_400),
        );
      }
    }
  }

  if out.is_empty() {
    return Err("未解析到适用于当前服务的有效 Cookie，请检查粘贴格式或域名".to_string());
  }
  Ok(out)
}

fn is_valid_identity_email_str(s: &str) -> bool {
  let Some((local, domain)) = s.split_once('@') else {
    return false;
  };
  if local.is_empty() || domain.len() < 4 || !domain.contains('.') {
    return false;
  }
  if !local
    .bytes()
    .all(|b| b.is_ascii_alphanumeric() || b"._%+-".contains(&b))
  {
    return false;
  }
  let mut parts = domain.split('.');
  let Some(last) = parts.clone().last() else {
    return false;
  };
  if last.len() < 2 || !last.bytes().all(|b| b.is_ascii_alphabetic()) {
    return false;
  }
  parts.all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

fn is_bad_identity_email(email: &str) -> bool {
  let lower = email.to_ascii_lowercase();
  let prefix_bad = [
    "support@",
    "privacy@",
    "help@",
    "legal@",
    "press@",
    "noreply@",
    "no-reply@",
    "info@",
    "security@",
    "contact@",
    "abuse@",
    "feedback@",
    "sales@",
    "terms@",
    "hello@",
    "team@",
    "admin@",
    "postmaster@",
    "notifications@",
  ];
  if prefix_bad.iter().any(|p| lower.starts_with(p)) {
    return true;
  }
  lower.ends_with("@example.com")
    || lower.ends_with("@sentry.io")
    || lower.ends_with("@wixpress.com")
}

fn is_provider_identity_email(email: &str) -> bool {
  let lower = email.to_ascii_lowercase();
  lower.ends_with("@muse.ai")
    || lower.ends_with("@mail.muse.ai")
    || lower.ends_with("@hark.com")
    || lower.ends_with("@cue.im")
    || lower.ends_with("@manus.im")
    || lower.ends_with("@doubao.com")
    || lower.ends_with("@meta.com")
    || lower.ends_with("@facebook.com")
}

fn push_email_candidates_from_text(text: &str, out: &mut Vec<String>) {
  let bytes = text.as_bytes();
  for (idx, &b) in bytes.iter().enumerate() {
    if b != b'@' {
      continue;
    }
    let mut start = idx;
    while start > 0 {
      let c = bytes[start - 1];
      if c.is_ascii_alphanumeric() || b"._%+-".contains(&c) {
        start -= 1;
      } else {
        break;
      }
    }
    let mut end = idx + 1;
    while end < bytes.len() {
      let c = bytes[end];
      if c.is_ascii_alphanumeric() || b".-".contains(&c) {
        end += 1;
      } else {
        break;
      }
    }
    let candidate = text[start..end].trim_matches('.').to_ascii_lowercase();
    if is_valid_identity_email_str(&candidate) && !is_bad_identity_email(&candidate) {
      out.push(candidate);
    }
  }
}

fn percent_decode_lossy(input: &str) -> String {
  let bytes = input.as_bytes();
  let mut out = Vec::with_capacity(bytes.len());
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] == b'%' && i + 2 < bytes.len() {
      let h1 = (bytes[i + 1] as char).to_digit(16);
      let h2 = (bytes[i + 2] as char).to_digit(16);
      if let (Some(a), Some(b)) = (h1, h2) {
        out.push(((a << 4) | b) as u8);
        i += 3;
        continue;
      }
    }
    out.push(bytes[i]);
    i += 1;
  }
  String::from_utf8_lossy(&out).into_owned()
}

fn decode_base64_url_loose(input: &str) -> Option<Vec<u8>> {
  let clean = input.trim().trim_end_matches('=');
  if clean.len() < 4 {
    return None;
  }
  let mut out = Vec::with_capacity((clean.len() * 3) / 4);
  let mut buf: u32 = 0;
  let mut bits: u8 = 0;
  for b in clean.bytes() {
    let val = match b {
      b'A'..=b'Z' => b - b'A',
      b'a'..=b'z' => b - b'a' + 26,
      b'0'..=b'9' => b - b'0' + 52,
      b'-' | b'+' => 62,
      b'_' | b'/' => 63,
      _ => return None,
    };
    buf = (buf << 6) | (val as u32);
    bits += 6;
    if bits >= 8 {
      bits -= 8;
      out.push(((buf >> bits) & 0xff) as u8);
    }
  }
  Some(out)
}

fn extract_emails_from_json_value(val: &serde_json::Value, depth: u8, out: &mut Vec<String>) {
  if depth > 6 {
    return;
  }
  const EMAIL_KEYS: &[&str] = &[
    "email",
    "user_email",
    "userEmail",
    "contact_email",
    "contactEmail",
    "primary_email",
    "primaryEmail",
    "email_address",
    "emailAddress",
    "billing_email",
    "billingEmail",
    "customer_email",
    "customerEmail",
    "login_email",
    "loginEmail",
    "account_email",
    "accountEmail",
    "verified_email",
    "verifiedEmail",
    "display_label",
    "displayLabel",
    "contact_point",
    "contactPoint",
    "sub",
    "preferred_username",
    "upn",
  ];
  match val {
    serde_json::Value::Object(map) => {
      for k in EMAIL_KEYS {
        if let Some(s) = map.get(*k).and_then(|v| v.as_str()) {
          push_email_candidates_from_text(s, out);
        }
      }
      for v in map.values() {
        if v.is_object() || v.is_array() {
          extract_emails_from_json_value(v, depth + 1, out);
        }
      }
    }
    serde_json::Value::Array(arr) => {
      for item in arr.iter().take(20) {
        extract_emails_from_json_value(item, depth + 1, out);
      }
    }
    _ => {}
  }
}

pub fn extract_identity_hint_from_cookies(specs: &[ImportedCookieSpec]) -> Option<String> {
  let mut candidates = Vec::new();
  for spec in specs {
    let decoded = percent_decode_lossy(&spec.value);
    push_email_candidates_from_text(&spec.value, &mut candidates);
    if decoded != spec.value {
      push_email_candidates_from_text(&decoded, &mut candidates);
    }

    let mut b64_segments: Vec<&str> = Vec::new();
    let trimmed = decoded.trim();
    if trimmed.matches('.').count() >= 2 {
      for seg in trimmed.split('.').skip(1).take(2) {
        b64_segments.push(seg);
      }
    } else if !trimmed.contains('.') {
      b64_segments.push(trimmed);
    }

    for seg in b64_segments {
      if let Some(bytes) = decode_base64_url_loose(seg) {
        if let Ok(text) = std::str::from_utf8(&bytes) {
          if let Ok(json) = serde_json::from_str::<serde_json::Value>(text) {
            extract_emails_from_json_value(&json, 0, &mut candidates);
          } else if text.contains('@') {
            push_email_candidates_from_text(text, &mut candidates);
          }
        }
      }
    }
  }

  candidates
    .iter()
    .find(|e| !is_provider_identity_email(e))
    .cloned()
    .or_else(|| candidates.into_iter().next())
}

#[cfg(all(desktop, any(test, not(any(windows, target_os = "macos")))))]
pub fn imported_cookie_to_tauri(
  spec: &ImportedCookieSpec,
) -> Result<tauri::webview::Cookie<'static>, String> {
  let max_age = spec
    .max_age_secs
    .unwrap_or(SESSION_COOKIE_FALLBACK_MAX_AGE_SECS)
    .clamp(60, 365 * 86_400);
  let mut template = format!("k=v; Domain={}; Path={}; Max-Age={max_age}", spec.domain, spec.path);
  if spec.secure {
    template.push_str("; Secure");
  }
  if spec.http_only {
    template.push_str("; HttpOnly");
  }
  if let Some(ss) = spec.same_site.as_deref() {
    match ss {
      "lax" => template.push_str("; SameSite=Lax"),
      "strict" => template.push_str("; SameSite=Strict"),
      "none" => template.push_str("; SameSite=None"),
      _ => {}
    }
  }
  let mut cookie =
    tauri::webview::Cookie::parse(template).map_err(|_| "Cookie 属性无效".to_string())?;
  cookie.set_name(spec.name.clone());
  cookie.set_value(spec.value.clone());
  Ok(cookie)
}

/// 该 Cookie 按 RFC 6265 作用域规则是否会随请求发往 entry_url。
/// 导入校验只能对这类 Cookie 用 GetCookies(entry_url) 回读：path=/chat、
/// host-only doubao.com 等 Cookie 本就不发往 https://www.doubao.com/，
/// 要求全部出现在入口回读里会把正常导入误报为 domain 不匹配（豆包实测）。
#[cfg(any(windows, test))]
fn cookie_spec_sent_to_url(spec: &ImportedCookieSpec, entry_url: &str) -> bool {
  let Ok(url) = url::Url::parse(entry_url) else {
    return false;
  };
  let Some(host) = url.host_str().map(|h| h.to_ascii_lowercase()) else {
    return false;
  };
  if spec.secure && url.scheme() != "https" {
    return false;
  }
  let domain = spec.domain.to_ascii_lowercase();
  let domain_host = domain.trim_start_matches('.');
  let domain_ok = if domain.starts_with('.') {
    host == domain_host || host.ends_with(&format!(".{domain_host}"))
  } else {
    host == domain_host
  };
  if !domain_ok {
    return false;
  }
  let cookie_path = if spec.path.is_empty() { "/" } else { spec.path.as_str() };
  let request_path = if url.path().is_empty() { "/" } else { url.path() };
  request_path == cookie_path
    || (request_path.starts_with(cookie_path)
      && (cookie_path.ends_with('/')
        || request_path.as_bytes().get(cookie_path.len()) == Some(&b'/')))
}

/// 回读缺失清单：name+value 相同且规范化 domain 相等/互为父子域即算写入，
/// 不比对 Secure/HttpOnly/SameSite（浏览器会规范化）；本应发往入口的
/// Cookie 还须在入口回读里出现同 name+value。
#[cfg(any(windows, test))]
fn cookie_verify_missing(
  specs: &[ImportedCookieSpec],
  written_all: &[ImportedCookieSpec],
  written_entry: &[ImportedCookieSpec],
  entry_url: &str,
) -> Vec<String> {
  let norm = |domain: &str| domain.trim().trim_start_matches('.').to_ascii_lowercase();
  let domain_related = |a: &str, b: &str| {
    a == b || a.ends_with(&format!(".{b}")) || b.ends_with(&format!(".{a}"))
  };
  let mut missing = Vec::new();
  for spec in specs {
    let spec_domain = norm(&spec.domain);
    let written_ok = written_all.iter().any(|cookie| {
      cookie.name == spec.name
        && cookie.value == spec.value
        && domain_related(&norm(&cookie.domain), &spec_domain)
    });
    let entry_ok = !cookie_spec_sent_to_url(spec, entry_url)
      || written_entry
        .iter()
        .any(|cookie| cookie.name == spec.name && cookie.value == spec.value);
    if !written_ok || !entry_ok {
      let path = if spec.path.is_empty() { "/" } else { spec.path.as_str() };
      missing.push(format!("{}@{} path={}", spec.name, spec.domain, path));
    }
  }
  missing
}

/// 删除同名旧 Cookie 并写入新 Cookie，返回被删旧 Cookie 的完整备份。
/// 备份供写入/校验失败时恢复原登录态：先删后写若中途失败，
/// 没有备份会把本地原有登录直接冲掉。
#[cfg(windows)]
async fn windows_cookie_delete_and_apply(
  webview: &tauri::Webview,
  delete_names: std::collections::HashSet<String>,
  specs: &[ImportedCookieSpec],
) -> (Vec<ImportedCookieSpec>, Result<(), String>) {
  use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_2, COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX,
    COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE, COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT,
  };
  use webview2_com::{take_pwstr, GetCookiesCompletedHandler};
  use windows::core::{Interface, BOOL, HSTRING, PCWSTR, PWSTR};

  let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
  let pending_specs = specs.to_vec();
  let dispatch = webview.with_webview(move |view| unsafe {
    let result = (|| {
      let core = view.controller().CoreWebView2()?.cast::<ICoreWebView2_2>()?;
      let manager = core.CookieManager()?;
      let mgr_cb = manager.clone();
      let completed = sender.clone();
      manager.GetCookies(
        PCWSTR::null(),
        &GetCookiesCompletedHandler::create(Box::new(move |status, existing_list| {
          let mut backup: Vec<ImportedCookieSpec> = Vec::new();
          let step = (|| {
            status?;
            if let Some(list) = existing_list {
              let mut count = 0;
              list.Count(&mut count)?;
              let now = crate::storage::now_ms();
              for index in 0..count {
                let old = list.GetValueAtIndex(index)?;
                let mut raw = PWSTR::null();
                old.Name(&mut raw)?;
                let name = take_pwstr(raw);
                if !delete_names.contains(&name) {
                  continue;
                }
                // 先完整备份再删除，失败时可原样恢复。
                old.Value(&mut raw)?;
                let value = take_pwstr(raw);
                old.Domain(&mut raw)?;
                let domain = take_pwstr(raw).to_ascii_lowercase();
                old.Path(&mut raw)?;
                let path = take_pwstr(raw);
                let mut expires = 0.0;
                let mut session = BOOL::default();
                old.Expires(&mut expires)?;
                old.IsSession(&mut session)?;
                let max_age_secs = if session.as_bool() {
                  None
                } else {
                  match unix_secs_f64_to_ms(expires).filter(|expiry| *expiry > now) {
                    Some(expiry) => Some(((expiry - now) / 1000).clamp(1, 365 * 86_400) as i64),
                    // 已过期的旧 Cookie 不备份，删除即可。
                    None => {
                      let _ = mgr_cb.DeleteCookie(&old);
                      continue;
                    }
                  }
                };
                let mut secure = BOOL::default();
                let mut http_only = BOOL::default();
                let mut same_site = COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX;
                old.IsSecure(&mut secure)?;
                old.IsHttpOnly(&mut http_only)?;
                old.SameSite(&mut same_site)?;
                backup.push(ImportedCookieSpec {
                  name,
                  value,
                  domain,
                  path: if path.is_empty() { "/".to_string() } else { path },
                  secure: secure.as_bool(),
                  http_only: http_only.as_bool(),
                  same_site: match same_site {
                    COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX => Some("lax".to_string()),
                    COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT => Some("strict".to_string()),
                    COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE => Some("none".to_string()),
                    _ => None,
                  },
                  max_age_secs,
                });
                let _ = mgr_cb.DeleteCookie(&old);
              }
            }
            // 写入新 Cookie：先全部 CreateCookie，再逐个 AddOrUpdate，
            // 创建阶段失败时一个新 Cookie 都没写入，恢复更干净。
            let now_secs = (crate::storage::now_ms() / 1000) as i64;
            let mut cookies = Vec::with_capacity(pending_specs.len());
            for spec in &pending_specs {
              let cookie = mgr_cb.CreateCookie(
                &HSTRING::from(&spec.name),
                &HSTRING::from(&spec.value),
                &HSTRING::from(&spec.domain),
                &HSTRING::from(&spec.path),
              )?;
              let max_age = spec
                .max_age_secs
                .unwrap_or(SESSION_COOKIE_FALLBACK_MAX_AGE_SECS)
                .clamp(60, 365 * 86_400);
              cookie.SetExpires((now_secs + max_age) as f64)?;
              cookie.SetIsSecure(spec.secure)?;
              cookie.SetIsHttpOnly(spec.http_only)?;
              let same_site = match spec.same_site.as_deref() {
                Some("lax") => Some(COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX),
                Some("strict") => Some(COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT),
                Some("none") => Some(COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE),
                _ => None,
              };
              if let Some(same_site) = same_site {
                cookie.SetSameSite(same_site)?;
              }
              cookies.push(cookie);
            }
            for cookie in cookies {
              mgr_cb.AddOrUpdateCookie(&cookie)?;
            }
            Ok::<(), windows::core::Error>(())
          })();
          let _ = completed.send((
            backup,
            step.map_err(|error| format!("写入 Cookie 失败: {error}")),
          ));
          Ok(())
        })),
      )
    })();
    if let Err(error) = result {
      let _ = sender.send((Vec::new(), Err(format!("写入 Cookie 失败: {error}"))));
    }
  });
  if let Err(error) = dispatch {
    return (Vec::new(), Err(format!("访问 Windows WebView2 失败: {error}")));
  }
  match tokio::time::timeout(std::time::Duration::from_secs(6), receiver.recv()).await {
    Ok(Some(pair)) => pair,
    Ok(None) => (Vec::new(), Err("写入账号 Cookie 中断".to_string())),
    Err(_) => (Vec::new(), Err("写入账号 Cookie 超时".to_string())),
  }
}

/// 写入失败后恢复备份的原 Cookie；返回恢复是否成功。
#[cfg(windows)]
async fn windows_cookie_restore_backup(
  webview: &tauri::Webview,
  replace_names: &std::collections::HashSet<String>,
  backup: &[ImportedCookieSpec],
) -> bool {
  if backup.is_empty() {
    return true;
  }
  let (_, restore_res) =
    windows_cookie_delete_and_apply(webview, replace_names.clone(), backup).await;
  match restore_res {
    Ok(()) => true,
    Err(error) => {
      // 只记数量与错误，不记 Cookie 值。
      eprintln!(
        "[cookie-import] restore backup failed count={} error={error}",
        backup.len()
      );
      false
    }
  }
}

#[cfg(windows)]
pub async fn write_windows_cookie_specs(
  webview: &tauri::Webview,
  specs: &[ImportedCookieSpec],
  entry_url: &str,
) -> Result<(), String> {
  use std::collections::HashSet;

  // 导入前清掉全部同名旧 Cookie（任意 domain 变体/path）：旧值残留会与新值同名重复发送，服务端可能读到旧值。
  // 删除前先完整备份；写入或校验失败时恢复原 Cookie，不冲掉本地原有登录态。
  let replace_names: HashSet<String> = specs.iter().map(|spec| spec.name.clone()).collect();
  let (backup, apply_res) =
    windows_cookie_delete_and_apply(webview, replace_names.clone(), specs).await;
  if let Err(error) = apply_res {
    let restored = windows_cookie_restore_backup(webview, &replace_names, &backup).await;
    return Err(if restored && !backup.is_empty() {
      format!("{error}，已恢复原登录 Cookie")
    } else if !restored {
      format!("{error}，原登录 Cookie 恢复失败")
    } else {
      error
    });
  }

  // 回读校验（宽容匹配）：WebView2/Chromium 会规范化 domain 前导点、
  // SameSite/Secure/HttpOnly 属性，逐字比对会把正常写入误报为
  // domain 作用域不匹配（豆包 0.8.3 实测整单失败、登录态没生效）。
  // 只按 name+value+规范化 domain 验写入；入口发送只验 name+value 出现。
  // 回读可能滞后于异步提交，重试几次。
  let mut missing: Vec<String> = Vec::new();
  for attempt in 0..4 {
    if attempt > 0 {
      tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    }
    let reads = async {
      let written_all = read_windows_cookie_specs_for_uri(webview, Vec::new(), None).await?;
      let written_entry =
        read_windows_cookie_specs_for_uri(webview, Vec::new(), Some(entry_url)).await?;
      Ok::<_, String>((written_all, written_entry))
    }
    .await;
    let (written_all, written_entry) = match reads {
      Ok(pair) => pair,
      Err(error) => {
        let restored = windows_cookie_restore_backup(webview, &replace_names, &backup).await;
        return Err(if restored && !backup.is_empty() {
          format!("{error}，已恢复原登录 Cookie")
        } else if !restored {
          format!("{error}，原登录 Cookie 恢复失败")
        } else {
          error
        });
      }
    };
    missing = cookie_verify_missing(specs, &written_all, &written_entry, entry_url);
    if missing.is_empty() {
      break;
    }
  }
  if !missing.is_empty() {
    // 只记名称/域/路径，不记值。
    eprintln!("[cookie-import] verify missing count={} cookies={missing:?}", missing.len());
    if !backup.is_empty() {
      // 本地原本有登录 Cookie 且新写入不完整：恢复原登录态并报错，
      // 不留半新半旧的混合状态把账号冲掉。
      let restored = windows_cookie_restore_backup(webview, &replace_names, &backup).await;
      return Err(if restored {
        format!(
          "Cookie 写入不完整（{} 个未写入），已恢复原登录 Cookie，请重新导出导入",
          missing.len()
        )
      } else {
        format!(
          "Cookie 写入不完整（{} 个未写入），原登录 Cookie 恢复失败，请重新导出导入",
          missing.len()
        )
      });
    }
    if missing.len() >= specs.len() {
      return Err("Cookie 未写入账号资料，请重新导出导入".to_string());
    }
    // 无原登录态的新账号：个别非关键 Cookie 被浏览器拒绝不整单失败，
    // 服务端验登录态兜底。
  }
  Ok(())
}

#[cfg(windows)]
pub async fn read_windows_cookie_specs(
  webview: &tauri::Webview,
  allowed_hosts: Vec<String>,
) -> Result<Vec<ImportedCookieSpec>, String> {
  read_windows_cookie_specs_for_uri(webview, allowed_hosts, None).await
}

#[cfg(windows)]
pub async fn read_windows_cookie_specs_for_uri(
  webview: &tauri::Webview,
  allowed_hosts: Vec<String>,
  uri: Option<&str>,
) -> Result<Vec<ImportedCookieSpec>, String> {
  use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_2, COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX,
    COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE, COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT,
  };
  use webview2_com::{take_pwstr, GetCookiesCompletedHandler};
  use windows::core::{Interface, BOOL, HSTRING, PCWSTR, PWSTR};

  let uri_owned: Option<String> = uri.map(ToString::to_string);
  let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
  webview
    .with_webview(move |view| unsafe {
      let result = (|| {
        let manager = view.controller().CoreWebView2()?.cast::<ICoreWebView2_2>()?.CookieManager()?;
        let completed = sender.clone();
        let uri_hstring = uri_owned.as_ref().map(|u| HSTRING::from(u.as_str()));
        manager.GetCookies(
          uri_hstring.as_ref().map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr())),
          &GetCookiesCompletedHandler::create(Box::new(move |status, cookies| {
            let result = (|| {
              status?;
              let mut specs = Vec::new();
              let Some(cookies) = cookies else { return Ok(specs) };
              let mut count = 0;
              cookies.Count(&mut count)?;
              let now = crate::storage::now_ms();
              for index in 0..count {
                let cookie = cookies.GetValueAtIndex(index)?;
                let mut raw_domain = PWSTR::null();
                cookie.Domain(&mut raw_domain)?;
                let domain = take_pwstr(raw_domain).to_ascii_lowercase();
                let host = domain.trim_start_matches('.');
                if host.is_empty()
                  || (!allowed_hosts.is_empty()
                    && !allowed_hosts.iter().any(|allowed| crate::providers::host_matches(host, allowed)))
                {
                  continue;
                }
                let mut expires = 0.0;
                let mut session = BOOL::default();
                cookie.Expires(&mut expires)?;
                cookie.IsSession(&mut session)?;
                let max_age_secs = if session.as_bool() {
                  None
                } else {
                  let Some(expiry) = unix_secs_f64_to_ms(expires).filter(|expiry| *expiry > now) else {
                    continue;
                  };
                  Some(((expiry - now) / 1000).clamp(1, 365 * 86_400) as i64)
                };
                let mut raw = PWSTR::null();
                cookie.Name(&mut raw)?;
                let name = take_pwstr(raw);
                cookie.Value(&mut raw)?;
                let value = take_pwstr(raw);
                cookie.Path(&mut raw)?;
                let path = take_pwstr(raw);
                let mut secure = BOOL::default();
                let mut http_only = BOOL::default();
                let mut same_site = COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX;
                cookie.IsSecure(&mut secure)?;
                cookie.IsHttpOnly(&mut http_only)?;
                cookie.SameSite(&mut same_site)?;
                specs.push(ImportedCookieSpec {
                  name,
                  value,
                  domain,
                  path,
                  secure: secure.as_bool(),
                  http_only: http_only.as_bool(),
                  same_site: match same_site {
                    COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX => Some("lax".to_string()),
                    COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT => Some("strict".to_string()),
                    COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE => Some("none".to_string()),
                    _ => None,
                  },
                  max_age_secs,
                });
              }
              Ok::<_, windows::core::Error>(specs)
            })();
            let _ = completed.send(result.map_err(|error| format!("读取账号 Cookie 失败: {error}")));
            Ok(())
          })),
        )
      })();
      if let Err(error) = result {
        let _ = sender.send(Err(format!("读取账号 Cookie 失败: {error}")));
      }
    })
    .map_err(|error| format!("访问 Windows WebView2 失败: {error}"))?;
  tokio::time::timeout(std::time::Duration::from_secs(6), receiver.recv())
    .await
    .map_err(|_| "读取账号 Cookie 超时".to_string())?
    .ok_or_else(|| "读取账号 Cookie 中断".to_string())?
}

#[cfg_attr(not(mobile), allow(dead_code))]
pub fn imported_cookie_to_set_cookie_header(spec: &ImportedCookieSpec) -> String {
  let max_age = spec
    .max_age_secs
    .unwrap_or(SESSION_COOKIE_FALLBACK_MAX_AGE_SECS)
    .clamp(60, 365 * 86_400);
  let mut header = format!("{}={}", spec.name, spec.value);
  if !spec.name.starts_with("__Host-") && spec.domain.starts_with('.') {
    header.push_str(&format!("; Domain={}", spec.domain));
  }
  header.push_str(&format!("; Path={}; Max-Age={max_age}", spec.path));
  if spec.secure {
    header.push_str("; Secure");
  }
  if spec.http_only {
    header.push_str("; HttpOnly");
  }
  if let Some(ss) = spec.same_site.as_deref() {
    match ss {
      "lax" => header.push_str("; SameSite=Lax"),
      "strict" => header.push_str("; SameSite=Strict"),
      "none" => header.push_str("; SameSite=None"),
      _ => {}
    }
  }
  header
}

#[cfg(desktop)]
pub async fn delete_desktop_profile(
  app: &tauri::AppHandle,
  app_data_dir: &Path,
  uuid_str: &str,
) -> Result<(), String> {
  let parsed = Uuid::parse_str(uuid_str).map_err(|e| format!("非法 UUID: {e}"))?;

  #[cfg(target_os = "macos")]
  {
    let _ = app_data_dir;
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
    let uuid_formatted = parsed.hyphenated().to_string();
    let tx_cell = std::sync::Arc::new(std::sync::Mutex::new(Some(tx)));

    app
      .run_on_main_thread(move || {
        use objc2::AnyThread;
        use objc2_foundation::{NSError, NSString, NSUUID};
        use objc2_web_kit::WKWebsiteDataStore;

        let ns_str = NSString::from_str(&uuid_formatted);
        let Some(ns_uuid) = NSUUID::initWithUUIDString(NSUUID::alloc(), &ns_str) else {
          if let Some(sender) = tx_cell.lock().unwrap().take() {
            let _ = sender.send(Err("构造 NSUUID 失败".to_string()));
          }
          return;
        };

        let Some(mtm) = objc2::MainThreadMarker::new() else {
          if let Some(sender) = tx_cell.lock().unwrap().take() {
            let _ = sender.send(Err("当前不在 macOS 主线程".to_string()));
          }
          return;
        };

        let tx_inner = tx_cell.clone();
        let block = block2::RcBlock::new(move |err: *mut NSError| {
          let outcome = if err.is_null() {
            Ok(())
          } else {
            let msg = unsafe { (&*err).localizedDescription().to_string() };
            if msg.to_ascii_lowercase().contains("not exist")
              || msg.to_ascii_lowercase().contains("not found")
            {
              Ok(())
            } else {
              Err(format!("移除 WKWebsiteDataStore 失败: {msg}"))
            }
          };
          if let Some(sender) = tx_inner.lock().unwrap().take() {
            let _ = sender.send(outcome);
          }
        });

        unsafe {
          WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(&ns_uuid, &block, mtm);
        }
      })
      .map_err(|e| format!("调度主线程清理 WKWebsiteDataStore 失败: {e}"))?;

    rx
      .await
      .map_err(|_| "等待 WKWebsiteDataStore 清理完成中断".to_string())?
  }

  #[cfg(not(target_os = "macos"))]
  {
    let _ = (app, parsed);
    let profile_dir = app_data_dir.join("profiles").join(uuid_str);
    if profile_dir.exists() {
      std::fs::remove_dir_all(&profile_dir)
        .map_err(|e| format!("清理资料目录被占用或失败: {e}"))?;
    }
    Ok(())
  }
}

#[cfg(desktop)]
static CUE_CALLBACK_SERVER_ONCE: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();

#[cfg(any(desktop, target_os = "android"))]
static HARK_CALLBACK_SERVER_ONCE: tokio::sync::OnceCell<u16> = tokio::sync::OnceCell::const_new();

#[cfg(desktop)]
fn cue_callback_port_file(app_data_dir: &Path) -> std::path::PathBuf {
  app_data_dir.join("cue-callback-port")
}

#[cfg(desktop)]
fn cue_callback_pid_file(app_data_dir: &Path) -> std::path::PathBuf {
  app_data_dir.join("cue-callback-pid")
}

#[cfg(desktop)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn cue_callback_app_file(app_data_dir: &Path) -> std::path::PathBuf {
  app_data_dir.join("cue-callback-app")
}

#[cfg(target_os = "macos")]
fn find_macos_app_bundle_for_current_exe() -> Option<std::path::PathBuf> {
  let exe = std::env::current_exe().ok()?;
  for ancestor in exe.ancestors() {
    if ancestor
      .extension()
      .and_then(|e| e.to_str())
      .is_some_and(|e| e.eq_ignore_ascii_case("app"))
    {
      return Some(ancestor.to_path_buf());
    }
  }
  None
}

#[cfg(desktop)]
pub fn focus_main_window(app: &tauri::AppHandle) {
  use tauri::Manager;
  #[cfg(target_os = "macos")]
  {
    let app_handle = app.clone();
    std::thread::spawn(move || {
      let activate_once = |app_ref: &tauri::AppHandle| {
        if let Some(bundle) = find_macos_app_bundle_for_current_exe() {
          let _ = std::process::Command::new("/usr/bin/open")
            .arg("-a")
            .arg(&bundle)
            .output();
        }
        let pid = std::process::id();
        let script = format!(
          "tell application \"System Events\" to set frontmost of first application process whose unix id is {pid} to true"
        );
        let _ = std::process::Command::new("/usr/bin/osascript")
          .args(["-e", &script])
          .output();
        let app_ui = app_ref.clone();
        let _ = app_ref.run_on_main_thread(move || {
          unsafe {
            use objc2::msg_send;
            use objc2::runtime::{AnyClass, AnyObject, Bool};
            if let Some(cls) = AnyClass::get(c"NSRunningApplication") {
              let current: *mut AnyObject = msg_send![cls, currentApplication];
              if !current.is_null() {
                let _: Bool = msg_send![current, activateWithOptions: 3usize];
              }
            }
            if let Some(ns_app_cls) = AnyClass::get(c"NSApplication") {
              let shared: *mut AnyObject = msg_send![ns_app_cls, sharedApplication];
              if !shared.is_null() {
                let _: () = msg_send![shared, activateIgnoringOtherApps: Bool::YES];
              }
            }
          }
          if let Some(win) = app_ui.get_window("main") {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
          }
        });
      };
      activate_once(&app_handle);
      std::thread::sleep(std::time::Duration::from_millis(220));
      activate_once(&app_handle);
    });
  }
  #[cfg(not(target_os = "macos"))]
  {
    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
      if let Some(win) = app_handle.get_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
      }
    });
  }
}

#[cfg(target_os = "macos")]
fn ensure_cue_callback_scheme_registered(app_data_dir: &Path) -> Result<(), String> {
  const RELAY_MARKER: &str = "v4";
  let lsreg = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
  let _ = std::fs::create_dir_all(app_data_dir);

  for legacy_name in ["DiehaoRelay.app", "CueLoginRelay.app"] {
    let legacy = app_data_dir.join(legacy_name);
    if legacy.exists() {
      let _ = std::process::Command::new(lsreg)
        .args(["-u"])
        .arg(&legacy)
        .output();
      let _ = std::fs::remove_dir_all(&legacy);
    }
  }

  let relay_dir = app_data_dir.join("cue-relay");
  let _ = std::fs::create_dir_all(&relay_dir);
  let relay_app = relay_dir.join("叠号.app");
  let plist_path = relay_app.join("Contents/Info.plist");
  let marker_path = relay_app.join("Contents/Resources/relay-version");
  if relay_app.exists()
    && plist_path.exists()
    && std::fs::read_to_string(&marker_path).ok().as_deref() == Some(RELAY_MARKER)
  {
    return Ok(());
  }

  let _ = std::fs::remove_dir_all(&relay_app);
  let script = concat!(
    "on open location this_URL\n",
    "  set dataDir to POSIX path of (path to me) & \"../../\"\n",
    "  set portFile to dataDir & \"cue-callback-port\"\n",
    "  set pidFile to dataDir & \"cue-callback-pid\"\n",
    "  set appFile to dataDir & \"cue-callback-app\"\n",
    "  do shell script \"PORT=$(/bin/cat \" & quoted form of portFile & \" 2>/dev/null); ",
    "if [ -n \\\"$PORT\\\" ]; then /usr/bin/curl --noproxy '*' -sS --max-time 3 -G --data-urlencode \" & ",
    "quoted form of (\"url=\" & this_URL) & ",
    "\" \\\"http://127.0.0.1:$PORT/cue-callback\\\" >/dev/null 2>&1; fi; ",
    "APP_PATH=$(/bin/cat \" & quoted form of appFile & \" 2>/dev/null); ",
    "if [ -n \\\"$APP_PATH\\\" ] && [ -d \\\"$APP_PATH\\\" ]; then /usr/bin/open -a \\\"$APP_PATH\\\" >/dev/null 2>&1; ",
    "else TPID=$(/bin/cat \" & quoted form of pidFile & \" 2>/dev/null); ",
    "if [ -n \\\"$TPID\\\" ]; then /usr/bin/osascript -e \\\"tell application \\\\\\\"System Events\\\\\\\" to set frontmost of first application process whose unix id is $TPID to true\\\" >/dev/null 2>&1; fi; fi\"\n",
    "end open location\n",
  );

  let out = std::process::Command::new("/usr/bin/osacompile")
    .arg("-o")
    .arg(&relay_app)
    .arg("-e")
    .arg(script)
    .output()
    .map_err(|e| format!("初始化 Cue 回调组件失败: {e}"))?;
  if !out.status.success() {
    let err = String::from_utf8_lossy(&out.stderr);
    return Err(format!("编译 Cue 回调组件失败: {}", err.trim()));
  }

  let url_types_json =
    r#"[{"CFBundleURLName":"Cue Auth Callback","CFBundleURLSchemes":["cuedev"]}]"#;
  let plutil_args: [&[&str]; 5] = [
    &["-replace", "CFBundleIdentifier", "-string", "com.ldjx.accountmanager.cue-relay"],
    &["-replace", "CFBundleName", "-string", "叠号"],
    &["-replace", "CFBundleDisplayName", "-string", "叠号"],
    &["-replace", "LSUIElement", "-bool", "true"],
    &["-replace", "CFBundleURLTypes", "-json", url_types_json],
  ];
  for args in plutil_args {
    let res = std::process::Command::new("/usr/bin/plutil")
      .args(args)
      .arg(&plist_path)
      .output()
      .map_err(|e| format!("配置 Cue 回调 Info.plist 失败: {e}"))?;
    if !res.status.success() {
      let err = String::from_utf8_lossy(&res.stderr);
      return Err(format!("更新 Cue 回调 Info.plist 失败: {}", err.trim()));
    }
  }

  let sign = std::process::Command::new("/usr/bin/codesign")
    .args(["--force", "--deep", "--sign", "-"])
    .arg(&relay_app)
    .output()
    .map_err(|e| format!("签名 Cue 回调组件失败: {e}"))?;
  if !sign.status.success() {
    let err = String::from_utf8_lossy(&sign.stderr);
    return Err(format!("签名 Cue 回调组件失败: {}", err.trim()));
  }

  let reg = std::process::Command::new(lsreg)
    .args(["-R", "-f"])
    .arg(&relay_app)
    .output()
    .map_err(|e| format!("注册 Cue 回调协议失败: {e}"))?;
  if !reg.status.success() {
    let err = String::from_utf8_lossy(&reg.stderr);
    return Err(format!("注册 cuedev:// 协议失败: {}", err.trim()));
  }

  let _ = std::fs::create_dir_all(relay_app.join("Contents/Resources"));
  let _ = std::fs::write(&marker_path, RELAY_MARKER);
  Ok(())
}

#[cfg(windows)]
fn ensure_cue_callback_scheme_registered(_app_data_dir: &Path) -> Result<(), String> {
  use std::os::windows::process::CommandExt;

  const CREATE_NO_WINDOW: u32 = 0x0800_0000;
  let exe = std::env::current_exe().map_err(|e| format!("获取当前程序路径失败: {e}"))?;
  let cmd_val = format!("\"{}\" --cue-callback \"%1\"", exe.display());

  let cmds: [&[&str]; 3] = [
    &["add", r"HKCU\Software\Classes\cuedev", "/ve", "/d", "URL:Cue Auth Callback", "/f"],
    &["add", r"HKCU\Software\Classes\cuedev", "/v", "URL Protocol", "/t", "REG_SZ", "/d", "", "/f"],
    &["add", r"HKCU\Software\Classes\cuedev\shell\open\command", "/ve", "/d", &cmd_val, "/f"],
  ];
  for args in cmds {
    let out = std::process::Command::new("reg.exe")
      .creation_flags(CREATE_NO_WINDOW)
      .args(args)
      .output()
      .map_err(|e| format!("注册 Windows 协议处理器失败: {e}"))?;
    if !out.status.success() {
      let err = String::from_utf8_lossy(&out.stderr);
      return Err(format!("写入 cuedev:// 注册表失败: {}", err.trim()));
    }
  }
  Ok(())
}

#[cfg(all(desktop, not(any(target_os = "macos", windows))))]
fn ensure_cue_callback_scheme_registered(_app_data_dir: &Path) -> Result<(), String> {
  Err("当前桌面环境暂不支持自动回调，请点击「仅打开系统浏览器」后粘贴凭据".to_string())
}

#[cfg(desktop)]
fn parse_cue_callback_request_url(req_head: &str) -> Option<String> {
  let first_line = req_head.lines().next()?.trim();
  let mut parts = first_line.split_whitespace();
  let method = parts.next()?;
  let target = parts.next()?;
  if !method.eq_ignore_ascii_case("GET") {
    return None;
  }
  let parsed = url::Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
  if parsed.path() != "/cue-callback" {
    return None;
  }
  parsed
    .query_pairs()
    .find(|(k, _)| k == "url")
    .map(|(_, v)| v.into_owned())
}

#[cfg(desktop)]
pub async fn ensure_cue_callback_listener<F, Fut>(
  app_data_dir: &Path,
  on_callback: F,
) -> Result<(), String>
where
  F: Fn(String) -> Fut + Send + Sync + 'static,
  Fut: std::future::Future<Output = ()> + Send + 'static,
{
  use tokio::io::{AsyncReadExt, AsyncWriteExt};

  let data_dir = app_data_dir.to_path_buf();
  let callback_handler = std::sync::Arc::new(on_callback);
  CUE_CALLBACK_SERVER_ONCE
    .get_or_try_init(|| async move {
      ensure_cue_callback_scheme_registered(&data_dir)?;
      let _ = std::fs::create_dir_all(&data_dir);
      let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("启动 Cue 本地回调服务失败: {e}"))?;
      let port = listener
        .local_addr()
        .map_err(|e| format!("读取本地回调端口失败: {e}"))?
        .port();
      let port_file = cue_callback_port_file(&data_dir);
      std::fs::write(&port_file, port.to_string())
        .map_err(|e| format!("写入回调端口失败: {e}"))?;
      let _ = std::fs::write(cue_callback_pid_file(&data_dir), std::process::id().to_string());
      #[cfg(target_os = "macos")]
      {
        let app_file = cue_callback_app_file(&data_dir);
        if let Some(bundle) = find_macos_app_bundle_for_current_exe() {
          let _ = std::fs::write(&app_file, bundle.to_string_lossy().as_bytes());
        } else {
          let _ = std::fs::remove_file(&app_file);
        }
      }

      tauri::async_runtime::spawn(async move {
        loop {
          let Ok((mut socket, _)) = listener.accept().await else {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            continue;
          };
          let handler = callback_handler.clone();
          tauri::async_runtime::spawn(async move {
            let mut buf = [0u8; 16384];
            let n = socket.read(&mut buf).await.unwrap_or(0);
            if n == 0 {
              return;
            }
            let req_head = String::from_utf8_lossy(&buf[..n]);
            let Some(callback_url) = parse_cue_callback_request_url(&req_head) else {
              let _ = socket
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
              return;
            };
            if crate::protocol_cue::extract_cue_callback_token(&callback_url, None).is_err() {
              let _ = socket
                .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
              return;
            }
            let _ = socket
              .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
              .await;
            handler(callback_url).await;
          });
        }
      });
      Ok(())
    })
    .await
    .map(|_| ())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HarkOAuthCallbackPayload {
  pub nonce: Option<String>,
  pub code: Option<String>,
  pub region: Option<String>,
  pub cookie: Option<String>,
  pub error: Option<String>,
}

pub fn parse_hark_callback_request(raw_http: &str) -> Option<(bool, HarkOAuthCallbackPayload)> {
  let (head, body) = raw_http
    .split_once("\r\n\r\n")
    .or_else(|| raw_http.split_once("\n\n"))
    .unwrap_or((raw_http, ""));
  let first_line = head.lines().next()?.trim();
  let mut parts = first_line.split_whitespace();
  let method = parts.next()?;
  let target = parts.next()?;
  if method.eq_ignore_ascii_case("OPTIONS") {
    return Some((true, HarkOAuthCallbackPayload::default()));
  }
  if !method.eq_ignore_ascii_case("GET") && !method.eq_ignore_ascii_case("POST") {
    return None;
  }

  let mut payload = HarkOAuthCallbackPayload::default();
  if let Ok(parsed) = url::Url::parse(&format!("http://127.0.0.1{target}")) {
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
  }

  let trimmed_body = body.trim();
  if method.eq_ignore_ascii_case("POST") && !trimmed_body.is_empty() {
    if trimmed_body.starts_with('{') {
      if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed_body) {
        if payload.nonce.is_none() {
          payload.nonce = val.get("nonce").and_then(|v| v.as_str()).map(ToString::to_string);
        }
        if payload.code.is_none() {
          payload.code = val.get("code").and_then(|v| v.as_str()).map(ToString::to_string);
        }
        if payload.region.is_none() {
          payload.region = val
            .get("region")
            .or_else(|| val.get("hark_region"))
            .and_then(|v| v.as_str())
            .map(ToString::to_string);
        }
        if payload.cookie.is_none() {
          payload.cookie = val.get("cookie").and_then(|v| v.as_str()).map(ToString::to_string);
        }
        if payload.error.is_none() {
          payload.error = val
            .get("error")
            .or_else(|| val.get("error_description"))
            .and_then(|v| v.as_str())
            .map(ToString::to_string);
        }
      }
    } else {
      for (k, v) in url::form_urlencoded::parse(trimmed_body.as_bytes()) {
        let val = v.trim();
        if val.is_empty() {
          continue;
        }
        match k.as_ref() {
          "nonce" if payload.nonce.is_none() => payload.nonce = Some(val.to_string()),
          "code" if payload.code.is_none() => payload.code = Some(val.to_string()),
          "region" | "hark_region" if payload.region.is_none() => {
            payload.region = Some(val.to_string())
          }
          "cookie" if payload.cookie.is_none() => payload.cookie = Some(val.to_string()),
          "error" | "error_description" if payload.error.is_none() => {
            payload.error = Some(val.to_string())
          }
          _ => {}
        }
      }
    }
  }

  if payload.code.is_none() && payload.cookie.is_none() && payload.error.is_none() {
    return None;
  }
  Some((false, payload))
}

#[cfg(any(desktop, target_os = "android"))]
pub async fn ensure_hark_callback_listener<F, Fut>(on_callback: F) -> Result<u16, String>
where
  F: Fn(HarkOAuthCallbackPayload) -> Fut + Send + Sync + 'static,
  Fut: std::future::Future<Output = ()> + Send + 'static,
{
  use tokio::io::{AsyncReadExt, AsyncWriteExt};

  let callback_handler = std::sync::Arc::new(on_callback);
  HARK_CALLBACK_SERVER_ONCE
    .get_or_try_init(|| async move {
      let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("启动 Hark 本地回调服务失败: {e}"))?;
      let port = listener
        .local_addr()
        .map_err(|e| format!("读取 Hark 本地回调端口失败: {e}"))?
        .port();
      tauri::async_runtime::spawn(async move {
        loop {
          let Ok((mut socket, _)) = listener.accept().await else {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            continue;
          };
          let handler = callback_handler.clone();
          tauri::async_runtime::spawn(async move {
            let mut buf = [0u8; 16384];
            let n = socket.read(&mut buf).await.unwrap_or(0);
            if n == 0 {
              return;
            }
            let req_text = String::from_utf8_lossy(&buf[..n]);
            let Some((is_preflight, payload)) = parse_hark_callback_request(&req_text) else {
              eprintln!("[hark-login] callback parse failed bytes={}", n);
              let _ = socket
                .write_all(
                  b"HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Private-Network: true\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
              return;
            };
            if is_preflight {
              let _ = socket
                .write_all(
                  b"HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: *\r\nAccess-Control-Allow-Private-Network: true\r\nConnection: close\r\n\r\n",
                )
                .await;
              return;
            }
            #[cfg(target_os = "android")]
            let body_html = "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>叠号</title></head><body style=\"font-family:-apple-system,BlinkMacSystemFont,sans-serif;text-align:center;padding:64px 20px;color:#111\"><h3>已收到 Hark 授权回调</h3><p style=\"color:#666;margin-bottom:20px\">请回「叠号」确认登录结果…</p><a href=\"hark-desktop://oauth-done\" style=\"display:inline-block;padding:10px 22px;background:#07c160;color:#fff;border-radius:8px;text-decoration:none;font-weight:600\">点击返回「叠号」</a><script>try{window.location.replace('hark-desktop://oauth-done');}catch(e){}setTimeout(function(){window.close()},500);</script></body></html>";
            #[cfg(not(target_os = "android"))]
            let body_html = "<!doctype html><html><head><meta charset=\"utf-8\"><title>叠号</title></head><body style=\"font-family:-apple-system,BlinkMacSystemFont,sans-serif;text-align:center;padding:64px 20px;color:#111\"><h3>已收到 Hark 授权回调</h3><p style=\"color:#666\">请回「叠号」确认登录结果，您可以关闭此页面。</p><script>setTimeout(function(){window.close()},500)</script></body></html>";
            let resp = format!(
              "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Private-Network: true\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
              body_html.len(),
              body_html
            );
            let _ = socket.write_all(resp.as_bytes()).await;
            handler(payload).await;
          });
        }
      });
      Ok(port)
    })
    .await
    .copied()
}

#[cfg(target_os = "macos")]
#[allow(dead_code)]
pub async fn authenticate_macos_web_session(
  app: &tauri::AppHandle,
  auth_url: String,
  callback_scheme: String,
  ephemeral: bool,
) -> Result<String, String> {
  use objc2::rc::Retained;
  use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol};
  use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
  use objc2_foundation::{NSError, NSString};
  use tauri::Manager;

  #[link(name = "AuthenticationServices", kind = "framework")]
  unsafe extern "C" {}

  struct AuthAnchorIvars {
    window_ptr: usize,
  }

  define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = AuthAnchorIvars]
    struct MaamWebAuthAnchorProvider;

    unsafe impl NSObjectProtocol for MaamWebAuthAnchorProvider {}

    impl MaamWebAuthAnchorProvider {
      #[unsafe(method(presentationAnchorForWebAuthenticationSession:))]
      fn presentation_anchor(&self, _session: *mut AnyObject) -> *mut AnyObject {
        self.ivars().window_ptr as *mut AnyObject
      }
    }
  );

  let (tx, rx) = tokio::sync::oneshot::channel::<Result<String, String>>();
  let tx_cell = std::sync::Arc::new(std::sync::Mutex::new(Some(tx)));
  let app_for_main = app.clone();

  app
    .run_on_main_thread(move || {
      let Some(mtm) = MainThreadMarker::new() else {
        if let Some(s) = tx_cell.lock().unwrap().take() {
          let _ = s.send(Err("当前不在 macOS 主线程".to_string()));
        }
        return;
      };
      let Some(nsurl_cls) = AnyClass::get(c"NSURL") else {
        if let Some(s) = tx_cell.lock().unwrap().take() {
          let _ = s.send(Err("无法加载 NSURL".to_string()));
        }
        return;
      };
      let Some(auth_cls) = AnyClass::get(c"ASWebAuthenticationSession") else {
        if let Some(s) = tx_cell.lock().unwrap().take() {
          let _ = s.send(Err("系统不支持 ASWebAuthenticationSession".to_string()));
        }
        return;
      };
      let ns_url_str = NSString::from_str(&auth_url);
      let ns_url: Option<Retained<AnyObject>> =
        unsafe { msg_send![nsurl_cls, URLWithString: &*ns_url_str] };
      let Some(ns_url) = ns_url else {
        if let Some(s) = tx_cell.lock().unwrap().take() {
          let _ = s.send(Err("Cue 登录地址无效".to_string()));
        }
        return;
      };
      let ns_scheme = NSString::from_str(&callback_scheme);

      let win_ptr: usize = app_for_main
        .get_window("main")
        .and_then(|w| w.ns_window().ok())
        .map(|p| p as usize)
        .unwrap_or(0);
      if win_ptr == 0 {
        if let Some(s) = tx_cell.lock().unwrap().take() {
          let _ = s.send(Err("无法定位主窗口以展示系统授权弹窗".to_string()));
        }
        return;
      }

      let anchor = mtm.alloc::<MaamWebAuthAnchorProvider>();
      let anchor = anchor.set_ivars(AuthAnchorIvars { window_ptr: win_ptr });
      let anchor: Retained<MaamWebAuthAnchorProvider> = unsafe { msg_send![super(anchor), init] };

      let session_ptr_cell = std::sync::Arc::new(std::sync::Mutex::new((0usize, 0usize)));
      let session_ptr_cleanup = session_ptr_cell.clone();
      let app_cleanup = app_for_main.clone();
      let tx_inner = tx_cell.clone();

      let completion = block2::RcBlock::new(move |callback_url: *mut AnyObject, error: *mut NSError| {
        let outcome = if !callback_url.is_null() {
          let abs_str: Retained<NSString> = unsafe { msg_send![callback_url, absoluteString] };
          Ok(abs_str.to_string())
        } else if !error.is_null() {
          let code: isize = unsafe { (&*error).code() };
          if code == 1 {
            Err("已取消 Cue 系统浏览器登录".to_string())
          } else {
            let desc = unsafe { (&*error).localizedDescription().to_string() };
            Err(format!("系统浏览器登录失败: {desc}"))
          }
        } else {
          Err("未收到 Cue 登录回调".to_string())
        };

        if let Some(s) = tx_inner.lock().unwrap().take() {
          let _ = s.send(outcome);
        }

        let (raw_sess, raw_anchor) = {
          let mut guard = session_ptr_cleanup.lock().unwrap();
          let pair = *guard;
          *guard = (0, 0);
          pair
        };
        if raw_sess != 0 || raw_anchor != 0 {
          let _ = app_cleanup.run_on_main_thread(move || unsafe {
            if raw_sess != 0 {
              let _ = Retained::from_raw(raw_sess as *mut AnyObject);
            }
            if raw_anchor != 0 {
              let _ = Retained::from_raw(raw_anchor as *mut MaamWebAuthAnchorProvider);
            }
          });
        }
      });

      let alloc_sess: *mut AnyObject = unsafe { msg_send![auth_cls, alloc] };
      let raw_sess_init: *mut AnyObject = unsafe {
        msg_send![
          alloc_sess,
          initWithURL: &*ns_url,
          callbackURLScheme: &*ns_scheme,
          completionHandler: &*completion
        ]
      };
      let Some(session) = (unsafe { Retained::from_raw(raw_sess_init) }) else {
        if let Some(s) = tx_cell.lock().unwrap().take() {
          let _ = s.send(Err("初始化系统认证会话失败".to_string()));
        }
        return;
      };

      unsafe {
        let _: () = msg_send![&*session, setPresentationContextProvider: &*anchor];
        let _: () = msg_send![&*session, setPrefersEphemeralWebBrowserSession: if ephemeral { Bool::YES } else { Bool::NO }];
      }

      let raw_sess = Retained::into_raw(session.clone()) as usize;
      let raw_anchor = Retained::into_raw(anchor) as usize;
      *session_ptr_cell.lock().unwrap() = (raw_sess, raw_anchor);

      let started: Bool = unsafe { msg_send![&*session, start] };
      if !started.as_bool() {
        let (s_ptr, a_ptr) = {
          let mut g = session_ptr_cell.lock().unwrap();
          let pair = *g;
          *g = (0, 0);
          pair
        };
        unsafe {
          if s_ptr != 0 {
            let _ = Retained::from_raw(s_ptr as *mut AnyObject);
          }
          if a_ptr != 0 {
            let _ = Retained::from_raw(a_ptr as *mut MaamWebAuthAnchorProvider);
          }
        }
        if let Some(s) = tx_cell.lock().unwrap().take() {
          let _ = s.send(Err("无法拉起 macOS 系统登录窗".to_string()));
        }
      }
    })
    .map_err(|e| format!("调度系统浏览器登录失败: {e}"))?;

  rx.await.map_err(|_| "系统浏览器登录被中断".to_string())?
}

#[cfg(windows)]
pub fn lock_windows_manager_webview_zoom(webview: &tauri::Webview, initial_zoom: f64) {
  let clamped_zoom = initial_zoom.clamp(0.7, 1.5);
  let _ = webview.with_webview(move |pwv| unsafe {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings5;
    use windows::core::Interface;

    let controller = pwv.controller();
    let _ = controller.SetZoomFactor(clamped_zoom);
    if let Ok(core) = controller.CoreWebView2() {
      if let Ok(settings) = core.Settings() {
        let _ = settings.SetIsZoomControlEnabled(false);
        if let Ok(settings5) = settings.cast::<ICoreWebView2Settings5>() {
          let _ = settings5.SetIsPinchZoomEnabled(false);
        }
      }
    }
  });
}

#[cfg(desktop)]
pub fn reveal_path_in_file_manager(path: &Path) -> Result<(), String> {
  #[cfg(target_os = "macos")]
  {
    if path.exists() {
      std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开访达失败: {e}"))
    } else if let Some(parent) = path.parent().filter(|p| p.exists()) {
      open::that_detached(parent).map_err(|e| format!("打开文件夹失败: {e}"))
    } else {
      Err("文件已被移动或删除".to_string())
    }
  }
  #[cfg(windows)]
  {
    use std::os::windows::process::CommandExt;

    if path.exists() {
      let raw = path.to_string_lossy();
      let clean = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
      std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{clean}\""))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开资源管理器失败: {e}"))
    } else if let Some(parent) = path.parent().filter(|p| p.exists()) {
      open::that_detached(parent).map_err(|e| format!("打开文件夹失败: {e}"))
    } else {
      Err("文件已被移动或删除".to_string())
    }
  }
  #[cfg(all(not(target_os = "macos"), not(windows)))]
  {
    if let Some(target) = path.parent().filter(|p| p.exists()) {
      open::that_detached(target).map_err(|e| format!("打开文件夹失败: {e}"))
    } else if path.exists() {
      open::that_detached(path).map_err(|e| format!("打开文件失败: {e}"))
    } else {
      Err("文件已被移动或删除".to_string())
    }
  }
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyTestResult {
  pub ok: bool,
  pub latency_ms: u64,
  pub status_code: Option<u16>,
  pub target_host: String,
  pub used_proxy: bool,
  pub message: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub exit_ip: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub exit_location: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub route_label: Option<String>,
}

pub fn new_reqwest_client_builder() -> reqwest::ClientBuilder {
  #[cfg(target_os = "android")]
  {
    let mut root_store = rustls::RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let mut tls = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
      rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("valid default TLS versions")
    .with_root_certificates(root_store)
    .with_no_client_auth();
    tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    return reqwest::Client::builder().tls_backend_preconfigured(tls);
  }
  #[cfg(not(target_os = "android"))]
  {
    reqwest::Client::builder()
  }
}

fn classify_proxy_probe_status(code: u16) -> Result<(), String> {
  match code {
    407 => Err("代理鉴权失败 (HTTP 407)".to_string()),
    451 => Err("地区受限不可用 (HTTP 451)".to_string()),
    403 => Err("被目标站拦截或地区封锁 (HTTP 403)".to_string()),
    429 => Err("出口 IP 被限流 (HTTP 429)".to_string()),
    500..=599 => Err(format!("上游或目标站异常 (HTTP {code})")),
    _ => Ok(()),
  }
}

pub async fn test_account_proxy(target_url: &str, raw_proxy: &str) -> Result<ProxyTestResult, String> {
  let proxy_opt = parse_account_proxy(raw_proxy)?;
  let parsed_target = url::Url::parse(target_url.trim())
    .map_err(|_| "目标服务入口地址无效".to_string())?;
  let target_host = parsed_target
    .host_str()
    .filter(|h| !h.is_empty())
    .ok_or_else(|| "目标服务缺少主机名".to_string())?
    .to_string();
  let used_proxy = proxy_opt.is_some();

  let mut builder = new_reqwest_client_builder()
    .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15")
    .connect_timeout(std::time::Duration::from_secs(4))
    .timeout(std::time::Duration::from_secs(6))
    .pool_max_idle_per_host(1)
    .redirect(reqwest::redirect::Policy::none());

  if let Some(ref proxy_url) = proxy_opt {
    let effective = crate::proxy_bridge::resolve_local_http_proxy(proxy_url)?;
    let proxy = reqwest::Proxy::all(effective.as_str())
      .map_err(|e| format!("构造代理客户端失败: {e}"))?;
    builder = builder.proxy(proxy);
  }

  let client = builder
    .build()
    .map_err(|e| format!("初始化测速客户端失败: {e}"))?;

  let send_probe = |use_get: bool| {
    if use_get {
      client
        .get(parsed_target.clone())
        .header(reqwest::header::RANGE, "bytes=0-0")
        .send()
    } else {
      client.head(parsed_target.clone()).send()
    }
  };

  let mut use_get = false;
  let start = std::time::Instant::now();
  let mut res = send_probe(false).await;
  if let Ok(ref resp) = res {
    let st = resp.status();
    if st == reqwest::StatusCode::METHOD_NOT_ALLOWED || st == reqwest::StatusCode::NOT_IMPLEMENTED {
      use_get = true;
      let retry_start = std::time::Instant::now();
      let retry_res = send_probe(true).await;
      let cold_ms = retry_start.elapsed().as_millis() as u64;
      res = retry_res;
      return finish_two_phase_probe(
        res,
        cold_ms,
        use_get,
        &send_probe,
        target_host,
        used_proxy,
      )
      .await;
    }
  }
  let cold_ms = start.elapsed().as_millis() as u64;
  finish_two_phase_probe(
    res,
    cold_ms,
    use_get,
    &send_probe,
    target_host,
    used_proxy,
  )
  .await
}

async fn finish_two_phase_probe<F, Fut>(
  cold_res: Result<reqwest::Response, reqwest::Error>,
  cold_ms: u64,
  use_get: bool,
  send_probe: &F,
  target_host: String,
  used_proxy: bool,
) -> Result<ProxyTestResult, String>
where
  F: Fn(bool) -> Fut,
  Fut: std::future::Future<Output = Result<reqwest::Response, reqwest::Error>>,
{
  let prefix = if used_proxy { "代理连通" } else { "系统网络连通" };
  let err_prefix = if used_proxy { "代理不可用" } else { "连接失败" };

  let resp = match cold_res {
    Ok(r) => r,
    Err(err) => {
      let reason = if err.is_timeout() {
        "连接超时".to_string()
      } else if err.is_connect() {
        if used_proxy {
          "无法连接到代理或代理握手失败".to_string()
        } else {
          "无法连接到目标服务器".to_string()
        }
      } else {
        format!("请求失败: {err}")
      };
      return Ok(ProxyTestResult {
        ok: false,
        latency_ms: cold_ms,
        status_code: None,
        target_host,
        used_proxy,
        message: format!("{err_prefix}（{reason}，耗时 {cold_ms} ms）"),
        exit_ip: None,
        exit_location: None,
        route_label: None,
      });
    }
  };

  let code = resp.status().as_u16();
  let mut resp = resp;
  if !use_get {
    let _ = resp.bytes().await;
  } else {
    let mut drained = 0usize;
    while drained < 65_536 {
      match resp.chunk().await {
        Ok(Some(chunk)) => drained += chunk.len(),
        _ => break,
      }
    }
  }

  if let Err(reason) = classify_proxy_probe_status(code) {
    return Ok(ProxyTestResult {
      ok: false,
      latency_ms: cold_ms,
      status_code: Some(code),
      target_host,
      used_proxy,
      message: format!("{err_prefix} · {reason}（耗时 {cold_ms} ms）"),
      exit_ip: None,
      exit_location: None,
      route_label: None,
    });
  }

  let warm_start = std::time::Instant::now();
  let warm_res = send_probe(use_get).await;
  let warm_ms = warm_start.elapsed().as_millis() as u64;

  if let Ok(warm_resp) = warm_res {
    let warm_code = warm_resp.status().as_u16();
    if !use_get {
      let _ = warm_resp.bytes().await;
    } else {
      drop(warm_resp);
    }
    if classify_proxy_probe_status(warm_code).is_ok() {
      let latency_ms = warm_ms.max(1);
      return Ok(ProxyTestResult {
        ok: true,
        latency_ms,
        status_code: Some(warm_code),
        target_host: target_host.clone(),
        used_proxy,
        message: format!(
          "{prefix} · {target_host} · 延迟 {latency_ms}ms（首连 {cold_ms}ms · HTTP {warm_code}）"
        ),
        exit_ip: None,
        exit_location: None,
        route_label: None,
      });
    }
  }

  let latency_ms = cold_ms.max(1);
  Ok(ProxyTestResult {
    ok: true,
    latency_ms,
    status_code: Some(code),
    target_host: target_host.clone(),
    used_proxy,
    message: format!("{prefix} · {target_host} · 首连 {latency_ms}ms (HTTP {code})"),
    exit_ip: None,
    exit_location: None,
    route_label: None,
  })
}

const PROXY_LATENCY_PROBE_PRIMARY: &str = "https://www.gstatic.com/generate_204";
const PROXY_LATENCY_PROBE_FALLBACK: &str = "https://cp.cloudflare.com/generate_204";

async fn probe_generate_204(
  client: &reqwest::Client,
  url: &str,
  used_proxy: bool,
) -> (ProxyTestResult, bool) {
  let prefix = if used_proxy { "代理连通" } else { "系统网络连通" };
  let err_prefix = if used_proxy { "代理不可用" } else { "连接失败" };
  let target_host = url::Url::parse(url)
    .ok()
    .and_then(|u| u.host_str().map(str::to_string))
    .unwrap_or_else(|| "generate_204".to_string());

  let start = std::time::Instant::now();
  let cold_res = client.get(url).send().await;
  let cold_ms = start.elapsed().as_millis() as u64;

  let resp = match cold_res {
    Ok(r) => r,
    Err(err) => {
      let should_fallback = err.is_timeout() || (err.is_connect() && cold_ms >= 300);
      let reason = if err.is_timeout() {
        "连接超时".to_string()
      } else if err.is_connect() {
        if used_proxy {
          "无法连接到代理或代理握手失败".to_string()
        } else {
          "无法连接到测速服务器".to_string()
        }
      } else {
        format!("请求失败: {err}")
      };
      return (
        ProxyTestResult {
          ok: false,
          latency_ms: cold_ms,
          status_code: None,
          target_host,
          used_proxy,
          message: format!("{err_prefix}（{reason}，耗时 {cold_ms} ms）"),
          exit_ip: None,
          exit_location: None,
          route_label: None,
        },
        should_fallback,
      );
    }
  };

  let code = resp.status().as_u16();
  let _ = resp.bytes().await;
  if let Err(reason) = classify_proxy_probe_status(code) {
    let should_fallback = code != 407;
    return (
      ProxyTestResult {
        ok: false,
        latency_ms: cold_ms,
        status_code: Some(code),
        target_host,
        used_proxy,
        message: format!("{err_prefix} · {reason}（耗时 {cold_ms} ms）"),
        exit_ip: None,
        exit_location: None,
        route_label: None,
      },
      should_fallback,
    );
  }

  let warm_start = std::time::Instant::now();
  let warm_res = client.get(url).send().await;
  let warm_ms = warm_start.elapsed().as_millis() as u64;

  if let Ok(warm_resp) = warm_res {
    let warm_code = warm_resp.status().as_u16();
    let _ = warm_resp.bytes().await;
    if classify_proxy_probe_status(warm_code).is_ok() {
      let latency_ms = warm_ms.max(1);
      return (
        ProxyTestResult {
          ok: true,
          latency_ms,
          status_code: Some(warm_code),
          target_host,
          used_proxy,
          message: format!("{prefix} · 延迟 {latency_ms}ms（首连 {cold_ms}ms）"),
          exit_ip: None,
          exit_location: None,
          route_label: None,
        },
        false,
      );
    }
  }

  let latency_ms = cold_ms.max(1);
  (
    ProxyTestResult {
      ok: true,
      latency_ms,
      status_code: Some(code),
      target_host,
      used_proxy,
      message: format!("{prefix} · 首连 {latency_ms}ms (HTTP {code})"),
      exit_ip: None,
      exit_location: None,
      route_label: None,
    },
    false,
  )
}

pub async fn test_proxy_node_latency(raw_proxy: &str) -> Result<ProxyTestResult, String> {
  let proxy_opt = parse_account_proxy(raw_proxy)?;
  let used_proxy = proxy_opt.is_some();

  let mut builder = new_reqwest_client_builder()
    .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15")
    .connect_timeout(std::time::Duration::from_secs(3))
    .timeout(std::time::Duration::from_secs(5))
    .pool_max_idle_per_host(1)
    .redirect(reqwest::redirect::Policy::none());

  if let Some(ref proxy_url) = proxy_opt {
    let effective = crate::proxy_bridge::resolve_local_http_proxy(proxy_url)?;
    let proxy = reqwest::Proxy::all(effective.as_str())
      .map_err(|e| format!("构造代理客户端失败: {e}"))?;
    builder = builder.proxy(proxy);
  }

  let client = builder
    .build()
    .map_err(|e| format!("初始化测速客户端失败: {e}"))?;

  let (primary_res, should_fallback) =
    probe_generate_204(&client, PROXY_LATENCY_PROBE_PRIMARY, used_proxy).await;
  if primary_res.ok || !should_fallback {
    return Ok(primary_res);
  }

  let (fallback_res, _) =
    probe_generate_204(&client, PROXY_LATENCY_PROBE_FALLBACK, used_proxy).await;
  Ok(fallback_res)
}

pub async fn probe_proxy_exit_ip(raw_proxy: &str) -> Option<(String, Option<String>)> {
  let proxy_opt = parse_account_proxy(raw_proxy).ok()?;
  let mut builder = new_reqwest_client_builder()
    .user_agent("curl/8.7.1")
    .connect_timeout(std::time::Duration::from_secs(3))
    .timeout(std::time::Duration::from_millis(3500))
    .redirect(reqwest::redirect::Policy::none());
  if let Some(ref proxy_url) = proxy_opt {
    let effective = crate::proxy_bridge::resolve_local_http_proxy(proxy_url).ok()?;
    let proxy = reqwest::Proxy::all(effective.as_str()).ok()?;
    builder = builder.proxy(proxy);
  }
  let client = builder.build().ok()?;

  if let Ok(resp) = client.get("https://ipinfo.io/json").send().await {
    if resp.status().is_success() {
      if let Ok(val) = resp.json::<serde_json::Value>().await {
        if let Some(ip) = val.get("ip").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
          let country = val.get("country").and_then(|v| v.as_str()).map(str::trim).unwrap_or("");
          let city = val.get("city").and_then(|v| v.as_str()).map(str::trim).unwrap_or("");
          let loc = match (country.is_empty(), city.is_empty()) {
            (false, false) => Some(format!("{country} · {city}")),
            (false, true) => Some(country.to_string()),
            (true, false) => Some(city.to_string()),
            (true, true) => None,
          };
          return Some((ip.to_string(), loc));
        }
      }
    }
  }

  let mut fallback_builder = new_reqwest_client_builder()
    .user_agent("curl/8.7.1")
    .connect_timeout(std::time::Duration::from_secs(3))
    .timeout(std::time::Duration::from_secs(3))
    .redirect(reqwest::redirect::Policy::none());
  if let Some(ref proxy_url) = proxy_opt {
    let effective = crate::proxy_bridge::resolve_local_http_proxy(proxy_url).ok()?;
    let proxy = reqwest::Proxy::all(effective.as_str()).ok()?;
    fallback_builder = fallback_builder.proxy(proxy);
  }
  let fallback_client = fallback_builder.build().ok()?;
  if let Ok(resp) = fallback_client.get("https://api.ipify.org?format=json").send().await {
    if resp.status().is_success() {
      if let Ok(val) = resp.json::<serde_json::Value>().await {
        if let Some(ip) = val.get("ip").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
          return Some((ip.to_string(), None));
        }
      }
    }
  }
  None
}

#[cfg(windows)]
pub fn assign_child_to_kill_on_close_job(child: &std::process::Child) {
  use std::ffi::c_void;
  use std::os::windows::io::AsRawHandle;
  use std::sync::OnceLock;

  #[repr(C)]
  #[derive(Default)]
  struct JobObjectBasicLimitInformation {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: u32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
  }

  #[repr(C)]
  #[derive(Default)]
  struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
  }

  #[repr(C)]
  #[derive(Default)]
  struct JobObjectExtendedLimitInformation {
    basic_limit_information: JobObjectBasicLimitInformation,
    io_info: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
  }

  #[link(name = "kernel32")]
  extern "system" {
    fn CreateJobObjectW(job_attributes: *mut c_void, name: *const u16) -> *mut c_void;
    fn SetInformationJobObject(
      job: *mut c_void,
      info_class: u32,
      info: *mut c_void,
      info_len: u32,
    ) -> i32;
    fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
  }

  const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: u32 = 9;
  const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

  static KILL_JOB: OnceLock<usize> = OnceLock::new();
  let job_addr = *KILL_JOB.get_or_init(|| unsafe {
    let job = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
    if job.is_null() {
      return 0;
    }
    let mut info = JobObjectExtendedLimitInformation::default();
    info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let ok = SetInformationJobObject(
      job,
      JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
      (&mut info as *mut JobObjectExtendedLimitInformation).cast::<c_void>(),
      std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
    );
    if ok == 0 {
      return 0;
    }
    job as usize
  });
  if job_addr != 0 {
    unsafe {
      let _ = AssignProcessToJobObject(
        job_addr as *mut c_void,
        child.as_raw_handle() as *mut c_void,
      );
    }
  }
}

#[cfg(mobile)]
pub use tauri_plugin_account_session as mobile;

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parse_and_format_account_proxy_rules() {
    assert_eq!(parse_account_proxy("   "), Ok(None));

    if !SUPPORTS_ACCOUNT_PROXY {
      assert!(parse_account_proxy("http://127.0.0.1:7890").is_err());
      return;
    }

    let ipv4 = parse_account_proxy("  HTTP://127.0.0.1:7890/ ").unwrap().unwrap();
    assert_eq!(format_account_proxy(&ipv4), "http://127.0.0.1:7890");

    let ipv6 = parse_account_proxy("http://[::1]:10808").unwrap().unwrap();
    assert_eq!(format_account_proxy(&ipv6), "http://[::1]:10808");

    let domain = parse_account_proxy("http://proxy_1.example-host.local:80").unwrap().unwrap();
    assert_eq!(format_account_proxy(&domain), "http://proxy_1.example-host.local:80");

    let socks = parse_account_proxy("socks5://127.0.0.1:1080").unwrap().unwrap();
    assert_eq!(format_account_proxy(&socks), "socks5://127.0.0.1:1080");

    let socks_auth = parse_account_proxy("socks5h://alice:p%40ss@127.0.0.1:1080").unwrap().unwrap();
    assert_eq!(format_account_proxy(&socks_auth), "socks5://alice:p%40ss@127.0.0.1:1080");

    let http_auth = parse_account_proxy("http://user:pass@127.0.0.1:7890").unwrap().unwrap();
    assert_eq!(format_account_proxy(&http_auth), "http://user:pass@127.0.0.1:7890");
    let https_local = parse_account_proxy("HTTPS://127.0.0.1:7890/").unwrap().unwrap();
    assert_eq!(format_account_proxy(&https_local), "https://127.0.0.1:7890");
    let https_auth = parse_account_proxy("https://user:pass@proxy.example.com:8443").unwrap().unwrap();
    assert_eq!(format_account_proxy(&https_auth), "https://user:pass@proxy.example.com:8443");
    let bare_auth = parse_account_proxy("zezzxzdwzr:ipimrwmowemqy@202.68.187.94:8022")
      .unwrap()
      .unwrap();
    assert_eq!(
      format_account_proxy(&bare_auth),
      "http://zezzxzdwzr:ipimrwmowemqy@202.68.187.94:8022"
    );
    let bare_host_port = parse_account_proxy("202.68.187.94:8022").unwrap().unwrap();
    assert_eq!(format_account_proxy(&bare_host_port), "http://202.68.187.94:8022");
    let bare_ipv6 = parse_account_proxy("[::1]:7890").unwrap().unwrap();
    assert_eq!(format_account_proxy(&bare_ipv6), "http://[::1]:7890");
    let bare_colon4 = parse_account_proxy("202.68.187.94:8022:zezzxzdwzr:ipimrwmowemqy")
      .unwrap()
      .unwrap();
    assert_eq!(
      format_account_proxy(&bare_colon4),
      "http://zezzxzdwzr:ipimrwmowemqy@202.68.187.94:8022"
    );
    let socket5_typo = parse_account_proxy("socket5://zezzxzdwzr:ipimrwmowemqy@202.68.187.94:8022")
      .unwrap()
      .unwrap();
    assert_eq!(
      format_account_proxy(&socket5_typo),
      "socks5://zezzxzdwzr:ipimrwmowemqy@202.68.187.94:8022"
    );
    let socks_short = parse_account_proxy("socks://127.0.0.1:1080").unwrap().unwrap();
    assert_eq!(format_account_proxy(&socks_short), "socks5://127.0.0.1:1080");

    let resin_tpl = parse_account_proxy("http://{account}:tok@127.0.0.1:2260").unwrap().unwrap();
    let formatted_tpl = format_account_proxy(&resin_tpl);
    assert_eq!(formatted_tpl, "http://{account}:tok@127.0.0.1:2260");
    assert_eq!(
      resolve_proxy_url_template(&formatted_tpl, "muse", "550e8400-e29b-41d4-a716-446655440000", Some("主力号 A")),
      "http://muse.550e8400:tok@127.0.0.1:2260"
    );
    assert_eq!(
      resolve_proxy_url_template(
        "socks5://{provider}.{short_uuid}:tok@127.0.0.1:2260",
        "hark",
        "1234abcd-0000-0000-0000-000000000000",
        Some("test_01"),
      ),
      "socks5://hark.1234abcd:tok@127.0.0.1:2260"
    );
    assert!(proxy_url_has_account_template(
      "socks5://user-session-%7Bsession%7D:pass@us.novproxy.io:1000"
    ));
    assert!(proxy_url_has_rand_template(
      "socks5://user-session-%7Brand%7D:pass@us.novproxy.io:1000"
    ));
    assert_eq!(
      resolve_proxy_url_template_with_session(
        "socks5://qwkx-session-{session}:pass@us.novproxy.io:1000",
        "muse",
        "550e8400-e29b-41d4-a716-446655440000",
        None,
        None,
        false,
      ),
      "socks5://qwkx-session-550e8400:pass@us.novproxy.io:1000"
    );
    assert_eq!(
      resolve_proxy_url_template_with_session(
        "socks5://qwkx-session-{session}:pass@us.novproxy.io:1000",
        "muse",
        "550e8400-e29b-41d4-a716-446655440000",
        None,
        Some("AbCd-9988"),
        false,
      ),
      "socks5://qwkx-session-abcd9988:pass@us.novproxy.io:1000"
    );
    let rand_kept = resolve_proxy_url_template_with_session(
      "socks5://qwkx-session-{rand}:pass@us.novproxy.io:1000",
      "muse",
      "550e8400-e29b-41d4-a716-446655440000",
      None,
      None,
      false,
    );
    assert_eq!(rand_kept, "socks5://qwkx-session-{rand}:pass@us.novproxy.io:1000");
    let rand_expanded = resolve_proxy_url_template_with_session(
      "socks5://qwkx-session-{rand}:pass@us.novproxy.io:1000",
      "muse",
      "550e8400-e29b-41d4-a716-446655440000",
      None,
      None,
      true,
    );
    assert!(!rand_expanded.contains("{rand}"));

    for invalid in [
      "http://127.0.0.1",
      "http://127.0.0.1/",
      "http://127.0.0.1:",
      "http://[::1]",
      "http://[::1]/",
      "http://127.0.0.1:0",
      "ftp://127.0.0.1:7890",
      "http://127.0.0.1:7890/path",
      "http://127.0.0.1:7890?a=1",
      "http://127.0.0.1:7890#frag",
      "http://127.0.0.1: 7890",
      "http://proxy!bad.local:7890",
    ] {
      assert!(parse_account_proxy(invalid).is_err(), "expected error for {invalid}");
    }
  }

  #[cfg(target_os = "macos")]
  #[test]
  fn macos_http_connect_proxy_and_nav_error_filter() {
    for raw in [
      "http://127.0.0.1:7890",
      "http://[::1]:10808",
      "http://proxy.internal:80",
    ] {
      let url = parse_account_proxy(raw).unwrap().unwrap();
      assert!(create_http_connect_proxy(&url).is_ok(), "failed for {raw}");
    }

    assert!(!should_fail_macos_navigation("NSURLErrorDomain", -999));
    assert!(!should_fail_macos_navigation("WebKitErrorDomain", 102));
    assert!(should_fail_macos_navigation("NSURLErrorDomain", -1004));
    assert!(should_fail_macos_navigation("NSURLErrorDomain", -1012));
    assert!(should_fail_macos_navigation("NSPOSIXErrorDomain", 61));
    assert!(should_fail_macos_navigation("WebKitErrorDomain", 101));
  }

  #[cfg(windows)]
  #[test]
  fn windows_proxy_args_and_error_matching() {
    let url80 = parse_account_proxy("http://proxy.local:80").unwrap().unwrap();
    let args80 = windows_proxy_browser_args(&url80);
    assert!(args80.contains("--proxy-server=http://proxy.local:80"));
    assert!(args80.contains("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection"));
    assert!(args80.contains("--autoplay-policy=no-user-gesture-required"));

    let ipv6 = parse_account_proxy("http://[::1]:7890").unwrap().unwrap();
    assert!(windows_proxy_browser_args(&ipv6).contains("--proxy-server=http://[::1]:7890"));

    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_INVALID_STATE};
    let in_use_err = tauri::Error::Runtime(tauri_runtime::Error::CreateWebview(Box::new(
      wry::Error::WebView2Error(webview2_com::Error::from(ERROR_INVALID_STATE.to_hresult())),
    )));
    assert!(windows_webview_options_in_use(&in_use_err));

    let other_err = tauri::Error::Runtime(tauri_runtime::Error::CreateWebview(Box::new(
      wry::Error::WebView2Error(webview2_com::Error::from(ERROR_ACCESS_DENIED.to_hresult())),
    )));
    assert!(!windows_webview_options_in_use(&other_err));
  }

  #[test]
  fn summarize_cookie_expiry_prioritizes_auth_cookies_and_ignores_noise() {
    let now = 1_700_000_000_000;

    // 1. Filters expired and noise cookies; picks max among httpOnly+auth tier.
    let cookies = vec![
      CookieMeta {
        name: "_ga".to_string(),
        http_only: false,
        session_only: false,
        expires_at_ms: Some(now + 100_000_000),
      },
      CookieMeta {
        name: "cf_clearance".to_string(),
        http_only: true,
        session_only: false,
        expires_at_ms: Some(now + 90_000_000),
      },
      CookieMeta {
        name: "expired_session".to_string(),
        http_only: true,
        session_only: false,
        expires_at_ms: Some(now - 1_000),
      },
      CookieMeta {
        name: "access_token".to_string(),
        http_only: true,
        session_only: false,
        expires_at_ms: Some(now + 3_600_000),
      },
      CookieMeta {
        name: "refresh_token".to_string(),
        http_only: true,
        session_only: false,
        expires_at_ms: Some(now + 30 * 86_400_000),
      },
      CookieMeta {
        name: "ui_state".to_string(),
        http_only: false,
        session_only: false,
        expires_at_ms: Some(now + 365 * 86_400_000),
      },
    ];
    assert_eq!(
      summarize_cookie_expiry(&cookies, now),
      CookieExpirySummary {
        expires_at_ms: Some(now + 30 * 86_400_000),
        session_only: false,
      }
    );

    // 2. Falls back to auth without httpOnly before non-auth httpOnly.
    let auth_non_httponly = vec![
      CookieMeta {
        name: "opaque_pref".to_string(),
        http_only: true,
        session_only: false,
        expires_at_ms: Some(now + 10 * 86_400_000),
      },
      CookieMeta {
        name: "c_user".to_string(),
        http_only: false,
        session_only: false,
        expires_at_ms: Some(now + 90 * 86_400_000),
      },
    ];
    assert_eq!(
      summarize_cookie_expiry(&auth_non_httponly, now),
      CookieExpirySummary {
        expires_at_ms: Some(now + 90 * 86_400_000),
        session_only: false,
      }
    );

    // 3. Session-only auth cookies report session_only = true.
    let session_only = vec![
      CookieMeta {
        name: "__Host-next-auth.csrf-token".to_string(),
        http_only: true,
        session_only: false,
        expires_at_ms: Some(now + 86_400_000),
      },
      CookieMeta {
        name: "JSESSIONID".to_string(),
        http_only: true,
        session_only: true,
        expires_at_ms: None,
      },
    ];
    assert_eq!(
      summarize_cookie_expiry(&session_only, now),
      CookieExpirySummary {
        expires_at_ms: None,
        session_only: true,
      }
    );

    // 4. Noise-only returns empty summary.
    let noise_only = vec![CookieMeta {
      name: "__cf_bm".to_string(),
      http_only: true,
      session_only: false,
      expires_at_ms: Some(now + 1_800_000),
    }];
    assert_eq!(
      summarize_cookie_expiry(&noise_only, now),
      CookieExpirySummary::default()
    );
  }

  #[test]
  fn parse_imported_cookies_supports_json_header_netscape_and_filters_domains() {
    let allowed = vec!["muse.ai".to_string(), "meta.com".to_string()];
    let now = 1_700_000_000i64;

    assert!(parse_imported_cookies("   ", "muse.ai", &allowed, now).is_err());

    // 1. JSON array with __Host- normalization, expired skip, and unrelated domain skip
    let json_raw = r#"[
      {"name":"__Host-sess","value":"tok1","domain":".muse.ai","path":"/app","secure":false,"httpOnly":true,"sameSite":"lax","expirationDate":1700086400},
      {"name":"expired_ck","value":"dead","domain":"muse.ai","expirationDate":1699999999},
      {"name":"other_site","value":"bad","domain":"google.com","expirationDate":1700086400}
    ]"#;
    let parsed_json = parse_imported_cookies(json_raw, "muse.ai", &allowed, now).unwrap();
    assert_eq!(parsed_json.len(), 1);
    assert_eq!(parsed_json[0].name, "__Host-sess");
    assert_eq!(parsed_json[0].domain, "muse.ai");
    assert_eq!(parsed_json[0].path, "/");
    assert!(parsed_json[0].secure);
    assert!(parsed_json[0].http_only);
    assert_eq!(parsed_json[0].same_site.as_deref(), Some("lax"));
    assert_eq!(parsed_json[0].max_age_secs, Some(86_400));
    let header_line = imported_cookie_to_set_cookie_header(&parsed_json[0]);
    assert!(header_line.starts_with("__Host-sess=tok1; Path=/"));
    assert!(!header_line.contains("Domain="));

    // 2. HTTP Cookie header string
    let hdr = "Cookie: hatch_sess=abc==; pref=dark";
    let parsed_hdr = parse_imported_cookies(hdr, "muse.ai", &allowed, now).unwrap();
    assert_eq!(parsed_hdr.len(), 2);
    assert_eq!(parsed_hdr[0].name, "hatch_sess");
    assert_eq!(parsed_hdr[0].value, "abc==");
    assert_eq!(parsed_hdr[1].name, "pref");
    assert_eq!(parsed_hdr[1].value, "dark");

    // 3. Netscape cookies.txt (including #HttpOnly_ prefix)
    let netscape = format!(
      "# Netscape HTTP Cookie File\n#HttpOnly_.muse.ai\tTRUE\t/\tTRUE\t{}\thatch_sess\tval123\n.google.com\tTRUE\t/\tTRUE\t{}\tNID\tignored\n",
      now + 3600,
      now + 3600
    );
    let parsed_net = parse_imported_cookies(&netscape, "muse.ai", &allowed, now).unwrap();
    assert_eq!(parsed_net.len(), 1);
    assert_eq!(parsed_net[0].name, "hatch_sess");
    assert_eq!(parsed_net[0].value, "val123");
    assert!(parsed_net[0].http_only);

    // 4. All filtered out -> explicit error
    assert!(parse_imported_cookies(
      r#"[{"name":"SID","value":"x","domain":"google.com"}]"#,
      "muse.ai",
      &allowed,
      now
    )
    .is_err());

    #[cfg(desktop)]
    {
      let tauri_ck = imported_cookie_to_tauri(&parsed_json[0]).unwrap();
      assert_eq!(tauri_ck.name(), "__Host-sess");
      assert_eq!(tauri_ck.value(), "tok1");
    }
  }

  #[test]
  fn parse_imported_cookies_secure_prefix_forces_http_only_and_lax() {
    let allowed = vec!["app.hark.com".to_string(), "hark.com".to_string()];
    let now = 1_700_000_000i64;
    // Netscape 导出无 #HttpOnly_ 前缀、secure 列 FALSE：__Secure- 仍须补 Secure+HttpOnly+Lax，domain 保留 .hark.com
    let netscape = format!(
      ".hark.com\tTRUE\t/\tFALSE\t{}\t__Secure-hark.session_token\ttok\n",
      now + 3600
    );
    let parsed = parse_imported_cookies(&netscape, "app.hark.com", &allowed, now).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].domain, ".hark.com");
    assert!(parsed[0].secure);
    assert!(parsed[0].http_only);
    assert_eq!(parsed[0].same_site.as_deref(), Some("lax"));
  }

  #[test]
  fn parse_imported_cookies_doubao_netscape_and_bare_sessionid() {
    let allowed = vec!["doubao.com".to_string()];
    let now = 1_700_000_000i64;
    // 豆包真实导出形态：#HttpOnly_ sessionid 在 .doubao.com，hook 在 www /chat
    let netscape = format!(
      "# Netscape HTTP Cookie File\n#HttpOnly_.doubao.com\tTRUE\t/\tTRUE\t{}.0\tsessionid\tabc123\nwww.doubao.com\tFALSE\t/chat\tFALSE\t0\thook_slardar_session_id\txyz\n",
      now + 3600
    );
    let parsed = parse_imported_cookies(&netscape, "www.doubao.com", &allowed, now).unwrap();
    assert!(parsed.iter().any(|c| c.name == "sessionid" && c.value == "abc123" && c.http_only));
    assert!(parsed.iter().any(|c| c.name == "hook_slardar_session_id"));
    // 裸 sessionid 值
    let bare = parse_imported_cookies("0123456789abcdef0123456789abcdef", "www.doubao.com", &allowed, now).unwrap();
    assert_eq!(bare.len(), 3);
    assert!(bare.iter().all(|c| c.value == "0123456789abcdef0123456789abcdef"));
    // JSON 大写键名
    let json = r#"[{"Name":"sessionid","Value":"tok9","Domain":".doubao.com","Path":"/"}]"#;
    let parsed_json = parse_imported_cookies(json, "www.doubao.com", &allowed, now).unwrap();
    assert_eq!(parsed_json[0].name, "sessionid");
  }

  #[test]
  fn cookie_spec_sent_to_url_respects_domain_and_path_scope() {
    let mk = |domain: &str, path: &str| ImportedCookieSpec {
      name: "sessionid".to_string(),
      value: "v".to_string(),
      domain: domain.to_string(),
      path: path.to_string(),
      secure: true,
      http_only: true,
      same_site: None,
      max_age_secs: None,
    };
    let entry = "https://www.doubao.com/";
    // 豆包关键会话 Cookie：.doubao.com + / 必须发往入口
    assert!(cookie_spec_sent_to_url(&mk(".doubao.com", "/"), entry));
    assert!(cookie_spec_sent_to_url(&mk("www.doubao.com", "/"), entry));
    // 导出里真实存在的非入口作用域 Cookie：不发往入口根路径，不得误报
    assert!(!cookie_spec_sent_to_url(&mk("www.doubao.com", "/chat"), entry));
    assert!(!cookie_spec_sent_to_url(&mk("doubao.com", "/"), entry));
    assert!(!cookie_spec_sent_to_url(&mk(".bytedance.com", "/"), entry));
    // path 前缀规则
    assert!(cookie_spec_sent_to_url(&mk(".doubao.com", "/chat"), "https://www.doubao.com/chat/1"));
    assert!(!cookie_spec_sent_to_url(&mk(".doubao.com", "/chat"), "https://www.doubao.com/chatroom"));
  }

  #[test]
  fn cookie_verify_missing_tolerates_browser_normalization() {
    let mk = |name: &str, domain: &str, path: &str, secure: bool, http_only: bool| {
      ImportedCookieSpec {
        name: name.to_string(),
        value: "v".to_string(),
        domain: domain.to_string(),
        path: path.to_string(),
        secure,
        http_only,
        same_site: None,
        max_age_secs: None,
      }
    };
    let entry = "https://www.doubao.com/";
    let specs = vec![
      mk("sessionid", ".doubao.com", "/", true, true),
      mk("hook_slardar_session_id", "www.doubao.com", "/chat", false, false),
    ];
    // WebView2 回读：domain 去前导点、属性被规范化，仍应判写入成功
    let written = vec![
      mk("sessionid", "doubao.com", "/", true, false),
      mk("hook_slardar_session_id", ".www.doubao.com", "/chat", false, false),
    ];
    let entry_cookies = vec![mk("sessionid", "doubao.com", "/", true, false)];
    assert!(cookie_verify_missing(&specs, &written, &entry_cookies, entry).is_empty());
    // 真没写入才报缺失
    assert_eq!(cookie_verify_missing(&specs, &[], &[], entry).len(), 2);
  }

  #[test]
  fn extract_identity_hint_from_cookies_handles_urlencoded_jwt_and_filters_noise() {
    let mk = |name: &str, value: &str| ImportedCookieSpec {
      name: name.to_string(),
      value: value.to_string(),
      domain: "muse.ai".to_string(),
      path: "/".to_string(),
      secure: true,
      http_only: true,
      same_site: Some("lax".to_string()),
      max_age_secs: Some(3600),
    };

    assert_eq!(
      extract_identity_hint_from_cookies(&[
        mk("sys", "noreply%40muse.ai"),
        mk("login_hint", "User.Name%40Gmail.com"),
      ]),
      Some("user.name@gmail.com".to_string())
    );

    // Base64URL JWT payload {"email":"alice@example.org","sub":"123"} -> eyJlbWFpbCI6ImFsaWNlQGV4YW1wbGUub3JnIiwic3ViIjoiMTIzIn0
    let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJlbWFpbCI6ImFsaWNlQGV4YW1wbGUub3JnIiwic3ViIjoiMTIzIn0.sig";
    assert_eq!(
      extract_identity_hint_from_cookies(&[mk("id_token", jwt)]),
      Some("alice@example.org".to_string())
    );

    // System / placeholder emails only -> None
    assert_eq!(
      extract_identity_hint_from_cookies(&[
        mk("a", "support@muse.ai"),
        mk("b", "test@example.com"),
      ]),
      None
    );
  }

  #[cfg(desktop)]
  #[test]
  fn parse_hark_callback_request_supports_get_post_and_options() {
    let (pre, _) = parse_hark_callback_request("OPTIONS / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
    assert!(pre);

    let (pre2, p_get) = parse_hark_callback_request(
      "GET /callback?code=c_123&nonce=pkce.abc&region=us HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
    )
    .unwrap();
    assert!(!pre2);
    assert_eq!(p_get.code.as_deref(), Some("c_123"));
    assert_eq!(p_get.nonce.as_deref(), Some("pkce.abc"));
    assert_eq!(p_get.region.as_deref(), Some("us"));

    let (pre3, p_post) = parse_hark_callback_request(
      "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\n\r\n{\"code\":\"c_456\",\"nonce\":\"pkce.def\",\"hark_region\":\"eu\"}",
    )
    .unwrap();
    assert!(!pre3);
    assert_eq!(p_post.code.as_deref(), Some("c_456"));
    assert_eq!(p_post.nonce.as_deref(), Some("pkce.def"));
    assert_eq!(p_post.region.as_deref(), Some("eu"));
  }

  #[test]
  fn classify_proxy_probe_status_rejects_blocked_and_gateway_errors() {
    for ok_code in [200, 204, 206, 301, 302, 401, 404] {
      assert!(classify_proxy_probe_status(ok_code).is_ok(), "expected {ok_code} ok");
    }
    for bad_code in [403, 407, 429, 451, 500, 502, 503, 504] {
      assert!(classify_proxy_probe_status(bad_code).is_err(), "expected {bad_code} err");
    }
  }
}
