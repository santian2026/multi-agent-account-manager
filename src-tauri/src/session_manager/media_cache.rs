use super::*;

impl SessionManager {
  pub(super) fn safe_media_cache_ext(mime: Option<&str>, name: Option<&str>, url: &str) -> &'static str {
    for raw in [name.unwrap_or(""), url.split(['?', '#']).next().unwrap_or("")] {
      if let Some((_, ext)) = raw.trim().rsplit_once('.') {
        let e = ext.to_ascii_lowercase();
        let matched = match e.as_str() {
          "png" => Some("png"),
          "jpg" | "jpeg" => Some("jpg"),
          "webp" => Some("webp"),
          "gif" => Some("gif"),
          "svg" => Some("svg"),
          "bmp" => Some("bmp"),
          "avif" => Some("avif"),
          "heic" => Some("heic"),
          "heif" => Some("heif"),
          "ico" => Some("ico"),
          "mp4" | "m4v" => Some("mp4"),
          "webm" => Some("webm"),
          "mov" => Some("mov"),
          "mkv" => Some("mkv"),
          "avi" => Some("avi"),
          "mp3" => Some("mp3"),
          "wav" => Some("wav"),
          "ogg" => Some("ogg"),
          "m4a" => Some("m4a"),
          "flac" => Some("flac"),
          "aac" => Some("aac"),
          "opus" => Some("opus"),
          "txt" => Some("txt"),
          "md" | "markdown" => Some("md"),
          "pdf" => Some("pdf"),
          "doc" => Some("doc"),
          "docx" => Some("docx"),
          "xls" => Some("xls"),
          "xlsx" => Some("xlsx"),
          "ppt" => Some("ppt"),
          "pptx" => Some("pptx"),
          "csv" => Some("csv"),
          "tsv" => Some("tsv"),
          "json" => Some("json"),
          "xml" => Some("xml"),
          "yaml" | "yml" => Some("yaml"),
          "log" => Some("log"),
          "html" | "htm" => Some("html"),
          "css" => Some("css"),
          "sql" => Some("sql"),
          "sh" => Some("sh"),
          "toml" => Some("toml"),
          "ini" => Some("ini"),
          "py" => Some("py"),
          "rs" => Some("rs"),
          "ts" => Some("ts"),
          "tsx" => Some("tsx"),
          "js" => Some("js"),
          "jsx" => Some("jsx"),
          "zip" => Some("zip"),
          "7z" => Some("7z"),
          "tar" => Some("tar"),
          "gz" | "tgz" => Some("gz"),
          "rar" => Some("rar"),
          "dmg" => Some("dmg"),
          "exe" => Some("exe"),
          "apk" => Some("apk"),
          "ipa" => Some("ipa"),
          _ => None,
        };
        if let Some(m) = matched {
          return m;
        }
      }
    }
    if let Some(m) = mime.map(|s| s.to_ascii_lowercase()) {
      if m.contains("png") {
        return "png";
      }
      if m.contains("jpeg") || m.contains("jpg") {
        return "jpg";
      }
      if m.contains("webp") {
        return "webp";
      }
      if m.contains("gif") {
        return "gif";
      }
      if m.contains("svg") {
        return "svg";
      }
      if m.contains("mp4") {
        return "mp4";
      }
      if m.contains("webm") {
        return "webm";
      }
      if m.contains("quicktime") {
        return "mov";
      }
      if m.contains("mpeg") && m.starts_with("audio/") {
        return "mp3";
      }
      if m.contains("wav") {
        return "wav";
      }
      if m.contains("pdf") {
        return "pdf";
      }
      if m.contains("json") {
        return "json";
      }
      if m.contains("markdown") {
        return "md";
      }
      if m.contains("csv") {
        return "csv";
      }
      if m.contains("html") {
        return "html";
      }
      if m.starts_with("text/") {
        return "txt";
      }
    }
    "bin"
  }

  pub(super) fn mime_from_cache_filename(filename: &str) -> &'static str {
    let ext = filename
      .rsplit_once('.')
      .map(|(_, e)| e.to_ascii_lowercase())
      .unwrap_or_default();
    match ext.as_str() {
      "png" => "image/png",
      "jpg" | "jpeg" => "image/jpeg",
      "webp" => "image/webp",
      "gif" => "image/gif",
      "svg" => "image/svg+xml",
      "bmp" => "image/bmp",
      "avif" => "image/avif",
      "heic" => "image/heic",
      "heif" => "image/heif",
      "ico" => "image/x-icon",
      "mp4" | "m4v" => "video/mp4",
      "webm" => "video/webm",
      "mov" => "video/quicktime",
      "mkv" => "video/x-matroska",
      "avi" => "video/x-msvideo",
      "mp3" => "audio/mpeg",
      "wav" => "audio/wav",
      "ogg" | "opus" => "audio/ogg",
      "m4a" => "audio/mp4",
      "flac" => "audio/flac",
      "aac" => "audio/aac",
      "pdf" => "application/pdf",
      "txt" | "log" | "py" | "rs" | "ts" | "tsx" | "js" | "jsx" | "css" | "sql" | "sh" | "toml" | "ini" | "tsv" => {
        "text/plain; charset=utf-8"
      }
      "md" | "markdown" => "text/markdown; charset=utf-8",
      "csv" => "text/csv; charset=utf-8",
      "json" => "application/json; charset=utf-8",
      "xml" => "application/xml; charset=utf-8",
      "html" | "htm" => "text/html; charset=utf-8",
      "yaml" | "yml" => "text/yaml; charset=utf-8",
      "zip" => "application/zip",
      _ => "application/octet-stream",
    }
  }

  #[cfg(desktop)]
  pub(super) fn resolve_markdown_local_path(raw_target: &str) -> Option<std::path::PathBuf> {
    let trimmed = raw_target
      .trim()
      .trim_matches(['<', '>'])
      .split_whitespace()
      .next()
      .unwrap_or("")
      .trim();
    if trimmed.is_empty() {
      return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
      || lower.starts_with("https://")
      || lower.starts_with("mailto:")
      || lower.starts_with("data:")
      || lower.starts_with("javascript:")
      || lower.starts_with('#')
    {
      return None;
    }
    if lower.starts_with("file://") {
      if let Ok(parsed) = url::Url::parse(trimmed) {
        if let Ok(p) = parsed.to_file_path() {
          return Some(p);
        }
      }
      let stripped = trimmed.trim_start_matches("file://");
      return Some(std::path::PathBuf::from(stripped));
    }
    if trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with("~\\") {
      let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from)?;
      let rest = trimmed.trim_start_matches('~').trim_start_matches(['/', '\\']);
      return Some(if rest.is_empty() { home } else { home.join(rest) });
    }
    let bytes = trimmed.as_bytes();
    let is_win_abs = bytes.len() >= 3
      && bytes[0].is_ascii_alphabetic()
      && bytes[1] == b':'
      && (bytes[2] == b'\\' || bytes[2] == b'/');
    if trimmed.starts_with('/') || is_win_abs {
      return Some(std::path::PathBuf::from(trimmed));
    }
    None
  }

  #[cfg(desktop)]
  pub(super) fn extract_and_cache_local_markdown_media(
    app_data_dir: &std::path::Path,
    text: &str,
  ) -> (String, Vec<GroupMediaAttachment>) {
    use base64::Engine as _;

    const MAX_LOCAL_FILES: usize = 12;
    const MAX_LOCAL_FILE_BYTES: u64 = 50 * 1024 * 1024;
    let cache_dir = app_data_dir.join("media_cache");
    let mut cache_dir_ready = false;
    let mut seen_paths = HashSet::<std::path::PathBuf>::new();
    let mut out_media = Vec::<GroupMediaAttachment>::new();
    let mut cleaned = String::with_capacity(text.len());
    let mut cursor = 0usize;

    while cursor < text.len() {
      let rest = &text[cursor..];
      let Some(open_rel) = rest.find('[') else {
        cleaned.push_str(rest);
        break;
      };
      let bracket_start = cursor + open_rel;
      let is_image = bracket_start > 0 && text.as_bytes()[bracket_start - 1] == b'!';
      let prefix_start = if is_image { bracket_start - 1 } else { bracket_start };
      cleaned.push_str(&text[cursor..prefix_start]);

      let after_open = &text[bracket_start + 1..];
      let Some(close_bracket_rel) = after_open.find("](") else {
        cleaned.push_str(&text[prefix_start..bracket_start + 1]);
        cursor = bracket_start + 1;
        continue;
      };
      let label = &after_open[..close_bracket_rel];
      if label.contains('\n') || label.contains('[') {
        cleaned.push_str(&text[prefix_start..bracket_start + 1]);
        cursor = bracket_start + 1;
        continue;
      }
      let target_start = bracket_start + 1 + close_bracket_rel + 2;
      let after_paren = &text[target_start..];
      let (raw_target, close_paren_end_rel) = if let Some(inner) = after_paren.strip_prefix('<') {
        if let Some(gt_rel) = inner.find(">)") {
          (&inner[..gt_rel], 1 + gt_rel + 1)
        } else {
          let Some(close_paren_rel) = after_paren.find(')') else {
            cleaned.push_str(&text[prefix_start..bracket_start + 1]);
            cursor = bracket_start + 1;
            continue;
          };
          (&after_paren[..close_paren_rel], close_paren_rel)
        }
      } else {
        let Some(close_paren_rel) = after_paren.find(')') else {
          cleaned.push_str(&text[prefix_start..bracket_start + 1]);
          cursor = bracket_start + 1;
          continue;
        };
        (&after_paren[..close_paren_rel], close_paren_rel)
      };
      if raw_target.contains('\n') {
        cleaned.push_str(&text[prefix_start..bracket_start + 1]);
        cursor = bracket_start + 1;
        continue;
      }
      let token_end = target_start + close_paren_end_rel + 1;
      let full_token = &text[prefix_start..token_end];

      if let Some(path) = Self::resolve_markdown_local_path(raw_target) {
        let meta_ok = std::fs::metadata(&path)
          .ok()
          .filter(|m| m.is_file() && m.len() <= MAX_LOCAL_FILE_BYTES);
        if meta_ok.is_some() {
          let canonical = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
          if seen_paths.contains(&canonical) {
            if !is_image {
              cleaned.push_str(label);
            }
            cursor = token_end;
            continue;
          }
          if out_media.len() < MAX_LOCAL_FILES {
            if let Ok(bytes) = std::fs::read(&canonical) {
              if (bytes.len() as u64) <= MAX_LOCAL_FILE_BYTES {
                if !cache_dir_ready {
                  let _ = std::fs::create_dir_all(&cache_dir);
                  cache_dir_ready = true;
                }
                let file_name = canonical
                  .file_name()
                  .map(|s| s.to_string_lossy().to_string())
                  .unwrap_or_else(|| "file.bin".to_string());
                let kind = crate::protocol_client::classify_media_kind("", None, Some(&file_name));
                let ext = Self::safe_media_cache_ext(None, Some(&file_name), "");
                let cache_name = format!("{}.{}", Uuid::new_v4().simple(), ext);
                if std::fs::write(cache_dir.join(&cache_name), &bytes).is_ok() {
                  seen_paths.insert(canonical);
                  let resolved_mime = Self::mime_from_cache_filename(&cache_name).to_string();
                  let text_preview =
                    Self::extract_utf8_text_preview(&bytes, Some(&resolved_mime), Some(&file_name), "");
                  let inline_url = if kind == "image" && bytes.len() <= 256 * 1024 {
                    format!(
                      "data:{};base64,{}",
                      resolved_mime,
                      base64::engine::general_purpose::STANDARD.encode(&bytes)
                    )
                  } else {
                    String::new()
                  };
                  out_media.push(GroupMediaAttachment {
                    kind: kind.to_string(),
                    url: inline_url,
                    mime_type: Some(resolved_mime),
                    name: Some(file_name.clone()),
                    local_path: Some(cache_name),
                    text_preview,
                    size_bytes: Some(bytes.len() as u64),
                    sync_blob_sha256: None,
                  });
                  if !is_image {
                    cleaned.push_str(if label.trim().is_empty() {
                      &file_name
                    } else {
                      label
                    });
                  }
                  cursor = token_end;
                  continue;
                }
              }
            }
          }
        }
      }

      cleaned.push_str(full_token);
      cursor = token_end;
    }

    if !out_media.is_empty() {
      Self::prune_media_cache_dir(&cache_dir);
    }
    let normalized = if out_media.is_empty() {
      text.to_string()
    } else {
      cleaned
        .lines()
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
    };
    (normalized, out_media)
  }

  pub(super) async fn process_reply_text_and_media(
    &self,
    raw_text: String,
    mut remote_media: Vec<GroupMediaAttachment>,
    provider_id: &ProviderId,
    proxy_url: Option<&reqwest::Url>,
    cookie_header: &str,
  ) -> (String, Vec<GroupMediaAttachment>) {
    let app_data_dir = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.clone()
    };
    #[cfg(desktop)]
    let (clean_text, mut all_media) =
      Self::extract_and_cache_local_markdown_media(&app_data_dir, &raw_text);
    #[cfg(not(desktop))]
    let (clean_text, mut all_media) = (raw_text, Vec::<GroupMediaAttachment>::new());

    for item in crate::protocol_client::extract_markdown_media(&clean_text) {
      if !remote_media.iter().any(|m| m.url == item.url) {
        remote_media.push(item);
      }
    }
    if !remote_media.is_empty() {
      let cached_remote = Self::cache_group_media_attachments(
        &app_data_dir,
        provider_id,
        proxy_url,
        cookie_header,
        remote_media,
      )
      .await;
      all_media.extend(cached_remote);
    }
    (clean_text, all_media)
  }

  pub(super) fn decode_data_url_bytes(raw_url: &str) -> Option<(String, Vec<u8>)> {
    use base64::Engine as _;
    let rest = raw_url.trim().strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    if !meta.to_ascii_lowercase().contains(";base64") {
      return None;
    }
    let mime = meta
      .split(';')
      .next()
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .unwrap_or("application/octet-stream")
      .to_string();
    if payload.len() > 70_000_000 {
      return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
      .decode(payload.trim())
      .ok()?;
    Some((mime, bytes))
  }

  pub(super) fn extract_utf8_text_preview(
    bytes: &[u8],
    mime: Option<&str>,
    name: Option<&str>,
    url: &str,
  ) -> Option<String> {
    if !crate::protocol_client::is_text_previewable(mime, name, url) {
      return None;
    }
    let slice = if bytes.len() > 32 * 1024 {
      &bytes[..32 * 1024]
    } else {
      bytes
    };
    let text = String::from_utf8_lossy(slice);
    let ctrl_count = text
      .chars()
      .take(512)
      .filter(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
      .count();
    if ctrl_count > 6 {
      return None;
    }
    let clipped: String = text.chars().take(16 * 1024).collect();
    if clipped.trim().is_empty() {
      None
    } else {
      Some(clipped)
    }
  }

  #[cfg(test)]
  pub(super) fn should_send_cookie_for_media_url(provider_id: &ProviderId, target_url: &str) -> bool {
    crate::protocol_client::is_provider_first_party_media_url(provider_id, target_url)
  }

  pub(super) fn prune_media_cache_dir(cache_dir: &Path) {
    let Ok(rd) = std::fs::read_dir(cache_dir) else {
      return;
    };
    let mut entries: Vec<(std::path::PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let mut total_bytes: u64 = 0;
    for ent in rd.flatten() {
      let path = ent.path();
      let Ok(meta) = ent.metadata() else {
        continue;
      };
      if !meta.is_file() {
        continue;
      }
      let len = meta.len();
      let modified = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
      total_bytes = total_bytes.saturating_add(len);
      entries.push((path, len, modified));
    }
    if entries.len() <= 400 && total_bytes <= 300 * 1024 * 1024 {
      return;
    }
    entries.sort_by_key(|(_, _, modified)| *modified);
    let recent_cutoff = std::time::SystemTime::now()
      .checked_sub(std::time::Duration::from_secs(10 * 60))
      .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
    let mut remaining_count = entries.len();
    for (path, len, modified) in entries {
      if remaining_count <= 300 && total_bytes <= 200 * 1024 * 1024 {
        break;
      }
      if modified > recent_cutoff {
        continue;
      }
      if std::fs::remove_file(&path).is_ok() {
        remaining_count = remaining_count.saturating_sub(1);
        total_bytes = total_bytes.saturating_sub(len);
      }
    }
  }

  pub(super) async fn cache_group_media_attachments(
    app_data_dir: &Path,
    provider_id: &ProviderId,
    proxy_url: Option<&Url>,
    cookie_header: &str,
    items: Vec<GroupMediaAttachment>,
  ) -> Vec<GroupMediaAttachment> {
    use base64::Engine as _;
    if items.is_empty() {
      return items;
    }
    let cache_dir = app_data_dir.join("media_cache");
    let _ = std::fs::create_dir_all(&cache_dir);
    let mut out = Vec::with_capacity(items.len().min(10));
    let mut wrote_file = false;

    for mut item in items.into_iter().take(10) {
      if item.local_path.as_ref().is_some_and(|p| !p.is_empty()) {
        out.push(item);
        continue;
      }
      let trimmed_url = item.url.trim().to_string();
      let mut fetched_mime = item.mime_type.clone();
      let mut bytes_opt: Option<Vec<u8>> = None;

      if let Some((mime, bytes)) = Self::decode_data_url_bytes(&trimmed_url) {
        fetched_mime = Some(mime);
        if bytes.len() <= 15 * 1024 * 1024 {
          bytes_opt = Some(bytes);
        }
      } else if let Some(mut response) = crate::protocol_client::fetch_media_response(
        proxy_url, provider_id, cookie_header, &trimmed_url,
      )
      .await
      {
        if let Some(content_type) = response
          .headers()
          .get(reqwest::header::CONTENT_TYPE)
          .and_then(|value| value.to_str().ok())
          .map(|value| value.split(';').next().unwrap_or(value).trim().to_string())
          .filter(|value| !value.is_empty())
        {
          fetched_mime = Some(content_type);
        }
        if item.name.is_none() {
          if let Some(disposition) = response
            .headers()
            .get(reqwest::header::CONTENT_DISPOSITION)
            .and_then(|value| value.to_str().ok())
          {
            if let Some(index) = disposition.to_ascii_lowercase().find("filename=") {
              let name = disposition[index + 9..]
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches(['"', '\''])
                .trim();
              if !name.is_empty() {
                item.name = Some(name.to_string());
              }
            }
          }
        }
        let max_bytes = if item.kind == "image" { 10 } else { 25 } * 1024 * 1024;
        bytes_opt = crate::protocol_client::read_media_bytes(&mut response, max_bytes).await;
      }

      if let Some(bytes) = bytes_opt {
        let refined_kind = crate::protocol_client::classify_media_kind(
          &trimmed_url,
          fetched_mime.as_deref(),
          item.name.as_deref(),
        );
        if item.kind == "file" || refined_kind != "file" {
          item.kind = refined_kind.to_string();
        }
        let ext = Self::safe_media_cache_ext(
          fetched_mime.as_deref(),
          item.name.as_deref(),
          &trimmed_url,
        );
        let cache_name = format!("{}.{}", Uuid::new_v4().simple(), ext);
        let cache_path = cache_dir.join(&cache_name);
        if std::fs::write(&cache_path, &bytes).is_ok() {
          wrote_file = true;
          item.local_path = Some(cache_name);
          item.size_bytes = Some(bytes.len() as u64);
          item.mime_type = fetched_mime.clone();
          if item.text_preview.is_none() {
            item.text_preview = Self::extract_utf8_text_preview(
              &bytes,
              fetched_mime.as_deref(),
              item.name.as_deref(),
              &trimmed_url,
            );
          }
          if item.kind == "image" && bytes.len() <= 256 * 1024 {
            let mime = fetched_mime
              .as_deref()
              .filter(|s| s.starts_with("image/"))
              .unwrap_or("image/png");
            item.url = format!(
              "data:{};base64,{}",
              mime,
              base64::engine::general_purpose::STANDARD.encode(&bytes)
            );
          } else if trimmed_url.starts_with("data:") && (item.kind != "image" || bytes.len() > 256 * 1024) {
            item.url.clear();
          }
        }
      }

      out.push(item);
    }
    if wrote_file {
      Self::prune_media_cache_dir(&cache_dir);
    }
    out
  }

  #[cfg(desktop)]
  pub(super) fn format_cached_attachment_paths(
    app_data_dir: &std::path::Path,
    media: &[GroupMediaAttachment],
    include_cached: bool,
  ) -> Option<String> {
    if media.is_empty() {
      return None;
    }
    let cache_dir = app_data_dir.join("media_cache");
    let lines: Vec<String> = media
      .iter()
      .filter_map(|m| {
        let disp_name = m.name.as_deref().unwrap_or("附件");
        let mime = m.mime_type.as_deref().unwrap_or("application/octet-stream");
        if let Some(abs_path) = m
          .text_preview
          .as_deref()
          .and_then(|s| s.strip_prefix("本地大文件路径："))
          .map(str::trim)
          .filter(|s| !s.is_empty())
        {
          return Some(format!(
            "- {} ({}, {}, 未经 Base64 上传，请使用本地工具读取) => {}",
            disp_name, m.kind, mime, abs_path
          ));
        }
        if !include_cached {
          return None;
        }
        let local_name = m.local_path.as_deref()?.trim();
        if local_name.is_empty() {
          return None;
        }
        let abs = cache_dir.join(local_name);
        Some(format!(
          "- {} ({}, {}) => {}",
          disp_name,
          m.kind,
          mime,
          abs.display()
        ))
      })
      .collect();
    if lines.is_empty() {
      None
    } else {
      Some(format!("[本地附件文件路径]\n{}", lines.join("\n")))
    }
  }

  pub(super) fn cache_user_upload_attachments(
    app_data_dir: &std::path::Path,
    atts: &[crate::protocol_client::DirectUploadAttachment],
  ) -> Result<Vec<GroupMediaAttachment>, String> {
    use base64::Engine as _;
    let cache_dir = app_data_dir.join("media_cache");
    let _ = std::fs::create_dir_all(&cache_dir);
    let mut out = Vec::with_capacity(atts.len());
    for att in atts {
      let raw_mime = att.mime_type.trim();
      let mime_opt = if raw_mime.is_empty() {
        None
      } else {
        Some(raw_mime)
      };
      let kind = crate::protocol_client::classify_media_kind("", mime_opt, Some(&att.name));
      if att.data_base64.trim().is_empty() {
        if let Some(ref abs_path) = att.local_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
          let fallback_ext = Self::safe_media_cache_ext(mime_opt, Some(&att.name), &att.name);
          let resolved_mime = mime_opt
            .map(ToString::to_string)
            .unwrap_or_else(|| Self::mime_from_cache_filename(&format!("file.{fallback_ext}")).to_string());
          out.push(GroupMediaAttachment {
            kind: kind.to_string(),
            url: String::new(),
            mime_type: Some(resolved_mime),
            name: Some(att.name.clone()),
            local_path: None,
            text_preview: Some(format!("本地大文件路径：{abs_path}")),
            size_bytes: Some(att.size as u64),
            sync_blob_sha256: None,
          });
          continue;
        }
      }
      let bytes = base64::engine::general_purpose::STANDARD
        .decode(att.data_base64.trim())
        .map_err(|e| format!("解析上传附件「{}」失败: {e}", att.name))?;
      let ext = Self::safe_media_cache_ext(mime_opt, Some(&att.name), &att.name);
      let cache_name = format!("{}.{}", Uuid::new_v4().simple(), ext);
      let cache_path = cache_dir.join(&cache_name);
      std::fs::write(&cache_path, &bytes).map_err(|e| format!("缓存上传附件「{}」失败: {e}", att.name))?;
      let text_preview = Self::extract_utf8_text_preview(&bytes, mime_opt, Some(&att.name), &att.name);
      let resolved_mime = mime_opt
        .map(ToString::to_string)
        .unwrap_or_else(|| Self::mime_from_cache_filename(&cache_name).to_string());
      let inline_url = if kind == "image" && bytes.len() <= 256 * 1024 {
        format!(
          "data:{};base64,{}",
          resolved_mime,
          base64::engine::general_purpose::STANDARD.encode(&bytes)
        )
      } else {
        String::new()
      };
      out.push(GroupMediaAttachment {
        kind: kind.to_string(),
        url: inline_url,
        mime_type: Some(resolved_mime),
        name: Some(att.name.clone()),
        local_path: Some(cache_name),
        text_preview,
        size_bytes: Some(bytes.len() as u64),
        sync_blob_sha256: None,
      });
    }
    if out.iter().any(|m| m.local_path.is_some()) {
      Self::prune_media_cache_dir(&cache_dir);
    }
    Ok(out)
  }

  pub(super) async fn should_attach_user_uploads_for_msg(
    &self,
    group_id: &str,
    msg_id: &str,
    hop_depth: u8,
    has_handoff_attachment: bool,
  ) -> bool {
    if has_handoff_attachment {
      return false;
    }
    if hop_depth == 0 {
      return true;
    }
    if hop_depth == 1 {
      let locked = self.inner.lock().await;
      return locked
        .store
        .group_chats
        .iter()
        .find(|g| g.id == group_id)
        .and_then(|g| g.messages.iter().find(|m| m.id == msg_id))
        .and_then(|m| m.stage_label.as_deref())
        .is_some_and(|lbl| lbl.starts_with("指挥派单 · R1"));
    }
    false
  }

  pub(super) fn load_cached_attachments_from_media(
    app_data_dir: &std::path::Path,
    items: &[GroupMediaAttachment],
  ) -> Vec<(crate::protocol_client::DirectUploadAttachment, std::path::PathBuf)> {
    use base64::Engine as _;
    if items.is_empty() {
      return Vec::new();
    }
    let cache_dir = app_data_dir.join("media_cache");
    let mut out = Vec::new();
    for item in items {
      let Some(ref local_name) = item.local_path else {
        #[cfg(desktop)]
        if let Some(raw_abs) = item
          .text_preview
          .as_deref()
          .and_then(|s| s.strip_prefix("本地大文件路径："))
          .map(str::trim)
          .filter(|s| !s.is_empty())
        {
          let abs_path = std::path::PathBuf::from(raw_abs);
          if let Ok(meta) = std::fs::metadata(&abs_path) {
            if meta.is_file() {
              let name = item
                .name
                .clone()
                .or_else(|| abs_path.file_name().map(|s| s.to_string_lossy().to_string()))
                .unwrap_or_else(|| "file.bin".to_string());
              let mime_type = item
                .mime_type
                .clone()
                .unwrap_or_else(|| Self::mime_from_cache_filename(&name).to_string());
              out.push((
                crate::protocol_client::DirectUploadAttachment {
                  name,
                  mime_type,
                  size: meta.len() as usize,
                  data_base64: String::new(),
                  local_path: Some(raw_abs.to_string()),
                },
                abs_path,
              ));
            }
          }
        }
        continue;
      };
      if Self::validate_media_cache_filename(local_name).is_err() {
        continue;
      }
      let path = cache_dir.join(local_name);
      let Ok(bytes) = std::fs::read(&path) else {
        continue;
      };
      if bytes.len() > 50 * 1024 * 1024 {
        continue;
      }
      let name = item
        .name
        .clone()
        .unwrap_or_else(|| local_name.clone());
      let mime_type = item
        .mime_type
        .clone()
        .unwrap_or_else(|| Self::mime_from_cache_filename(local_name).to_string());
      out.push((
        crate::protocol_client::DirectUploadAttachment {
          name,
          mime_type,
          size: bytes.len(),
          data_base64: base64::engine::general_purpose::STANDARD.encode(&bytes),
          local_path: Some(path.to_string_lossy().to_string()),
        },
        path,
      ));
    }
    out
  }

  pub(super) async fn load_user_turn_attachments(
    &self,
    group_id: &str,
    user_msg_id: &str,
  ) -> Vec<(crate::protocol_client::DirectUploadAttachment, std::path::PathBuf)> {
    let (app_data_dir, items) = {
      let locked = self.inner.lock().await;
      let Some(grp) = locked.store.group_chats.iter().find(|g| g.id == group_id) else {
        return Vec::new();
      };
      let Some(um) = grp.messages.iter().find(|m| m.id == user_msg_id && m.role == "user") else {
        return Vec::new();
      };
      (locked.app_data_dir.clone(), um.media.clone())
    };
    Self::load_cached_attachments_from_media(&app_data_dir, &items)
  }

  pub(super) fn validate_media_cache_filename(raw: &str) -> Result<&str, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
      || trimmed.contains('/')
      || trimmed.contains('\\')
      || trimmed.contains("..")
      || trimmed.starts_with('.')
    {
      return Err("无效的缓存文件名".to_string());
    }
    Ok(trimmed)
  }

  pub(super) async fn ensure_media_cache_file_local(
    &self,
    app: &AppHandle,
    safe_name: &str,
  ) -> Result<PathBuf, String> {
    let (app_data_dir, blob_sha_opt, sh_cfg) = {
      let locked = self.inner.lock().await;
      let path = locked.app_data_dir.join("media_cache").join(safe_name);
      if path.exists() {
        return Ok(path);
      }
      let find_sha = |msgs: &[GroupChatMessage]| -> Option<String> {
        msgs.iter().find_map(|msg| {
          msg.media.iter().find_map(|m| {
            if m.local_path.as_deref().map(str::trim) == Some(safe_name) {
              m.sync_blob_sha256.clone()
            } else {
              None
            }
          })
        })
      };
      let sha = locked
        .store
        .group_chats
        .iter()
        .find_map(|g| find_sha(&g.messages))
        .or_else(|| {
          locked.store.cue_direct_chats.iter().find_map(|dc| {
            find_sha(&dc.messages)
              .or_else(|| dc.archived_topics.iter().find_map(|t| find_sha(&t.messages)))
          })
        })
        .or_else(|| locked.storage.find_sync_blob_sha256(safe_name));
      (
        locked.app_data_dir.clone(),
        sha,
        locked.store.settings.webdav.clone(),
      )
    };

    let path = app_data_dir.join("media_cache").join(safe_name);
    let Some(sha256) = blob_sha_opt else {
      return Err("缓存媒体文件不存在".to_string());
    };
    if sh_cfg.provider != CloudSyncProvider::SelfHosted
      || sh_cfg.url.trim().is_empty()
      || sh_cfg.auth_token.trim().is_empty()
      || sh_cfg.sync_passphrase.trim().chars().count() < 4
    {
      return Err("缓存媒体文件不存在".to_string());
    }

    let bytes = crate::self_hosted_sync::download_encrypted_blob(
      app,
      &sh_cfg.url,
      &sh_cfg.auth_token,
      &sh_cfg.sync_passphrase,
      &sha256,
    )
    .await?;
    let cache_dir = app_data_dir.join("media_cache");
    std::fs::create_dir_all(&cache_dir).map_err(|e| format!("创建媒体缓存目录失败: {e}"))?;
    let tmp_path = cache_dir.join(format!("{safe_name}.dl-{}", Uuid::new_v4().simple()));
    std::fs::write(&tmp_path, &bytes).map_err(|e| format!("写入下载媒体失败: {e}"))?;
    if std::fs::rename(&tmp_path, &path).is_err() {
      let _ = std::fs::copy(&tmp_path, &path);
      let _ = std::fs::remove_file(&tmp_path);
    }
    Self::prune_media_cache_dir(&cache_dir);
    Ok(path)
  }

  pub async fn load_cached_media(
    &self,
    app: &AppHandle,
    cache_file: String,
  ) -> Result<CachedMediaPayload, String> {
    use base64::Engine as _;
    let safe_name = Self::validate_media_cache_filename(&cache_file)?.to_string();
    let path = self.ensure_media_cache_file_local(app, &safe_name).await?;
    let meta = std::fs::metadata(&path).map_err(|_| "缓存媒体文件不存在".to_string())?;
    if meta.len() > 26 * 1024 * 1024 {
      return Err("缓存文件体积过大，请使用保存功能到本地查看".to_string());
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("读取缓存媒体失败: {e}"))?;
    let mime_type = Self::mime_from_cache_filename(&safe_name).to_string();
    let text_content = Self::extract_utf8_text_preview(
      &bytes,
      Some(mime_type.as_str()),
      Some(safe_name.as_str()),
      &safe_name,
    );
    Ok(CachedMediaPayload {
      filename: safe_name,
      mime_type,
      size_bytes: bytes.len() as u64,
      data_base64: base64::engine::general_purpose::STANDARD.encode(&bytes),
      text_content,
    })
  }

  pub async fn save_cached_media_to_downloads(
    &self,
    app: &AppHandle,
    cache_file: String,
    suggested_name: Option<String>,
  ) -> Result<String, String> {
    let safe_cache = Self::validate_media_cache_filename(&cache_file)?;
    let src_path = self.ensure_media_cache_file_local(app, safe_cache).await?;
    let ext = safe_cache.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("bin");
    let desired_name = suggested_name
      .as_deref()
      .map(str::trim)
      .filter(|name| !name.is_empty())
      .unwrap_or(safe_cache);
    let mut filename = Self::sanitize_download_filename(desired_name);
    if !filename.contains('.') {
      filename.push('.');
      filename.push_str(ext);
    }

    #[cfg(mobile)]
    {
      let mime_type = Self::mime_from_cache_filename(safe_cache);
      Self::save_mobile_download(app, src_path, &filename, mime_type).await
    }

    #[cfg(desktop)]
    {
      let directory = self
        .configured_download_directory()
        .or_else(|| app.path().download_dir().ok().filter(|path| path.is_dir()))
        .or_else(|| app.path().desktop_dir().ok())
        .or_else(|| app.path().app_data_dir().ok())
        .ok_or_else(|| "无法获取下载目录".to_string())?;
      let dest = tauri::async_runtime::spawn_blocking(move || {
        Self::copy_download_file(&src_path, &directory, &filename)
      })
      .await
      .map_err(|err| err.to_string())?
      .map_err(|err| format!("保存文件失败: {err}"))?;
      let _ = platform::reveal_path_in_file_manager(&dest);
      Ok(dest.to_string_lossy().into_owned())
    }
  }

  #[cfg(mobile)]
  pub(super) async fn save_mobile_export(
    app: &AppHandle,
    filename: &str,
    content: &[u8],
    mime_type: &str,
  ) -> Result<String, String> {
    let directory = app
      .path()
      .app_cache_dir()
      .map_err(|err| err.to_string())?
      .join("download_staging");
    std::fs::create_dir_all(&directory).map_err(|err| format!("无法创建临时下载目录: {err}"))?;
    let source = directory.join(Uuid::new_v4().to_string());
    let result = match std::fs::write(&source, content) {
      Ok(()) => Self::save_mobile_download(app, source.clone(), filename, mime_type).await,
      Err(err) => Err(format!("保存文件失败: {err}")),
    };
    let _ = std::fs::remove_file(source);
    result
  }

  #[cfg(mobile)]
  pub(super) async fn save_mobile_download(
    app: &AppHandle,
    source: PathBuf,
    filename: &str,
    mime_type: &str,
  ) -> Result<String, String> {
    #[cfg(target_os = "android")]
    {
      platform::mobile::save_download(app, &source, filename, mime_type).await
    }
    #[cfg(target_os = "ios")]
    {
      let _ = mime_type;
      let directory = app
        .path()
        .document_dir()
        .map_err(|err| err.to_string())?
        .join("Downloads");
      let filename = filename.to_string();
      let destination = tauri::async_runtime::spawn_blocking(move || {
        Self::copy_download_file(&source, &directory, &filename)
      })
      .await
      .map_err(|err| err.to_string())?
      .map_err(|err| format!("保存文件失败: {err}"))?;
      let name = destination.file_name().unwrap_or_default().to_string_lossy();
      Ok(format!("叠号/Downloads/{name}"))
    }
  }

  #[cfg(any(desktop, target_os = "ios"))]
  pub(super) fn copy_download_file(source: &Path, directory: &Path, filename: &str) -> std::io::Result<PathBuf> {
    let mut input = std::fs::File::open(source)?;
    Self::write_download_file(directory, filename, |output| {
      std::io::copy(&mut input, output).map(|_| ())
    })
  }

  #[cfg(any(desktop, target_os = "ios"))]
  pub(super) fn write_download_file(
    directory: &Path,
    filename: &str,
    write_contents: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
  ) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(directory)?;
    let stem = Path::new(filename)
      .file_stem()
      .and_then(|stem| stem.to_str())
      .unwrap_or(filename);
    let suffix = Path::new(filename)
      .extension()
      .and_then(|ext| ext.to_str())
      .map_or(String::new(), |ext| format!(".{ext}"));
    let mut counter = 0;
    loop {
      let destination = if counter == 0 {
        directory.join(filename)
      } else {
        directory.join(format!("{stem} ({counter}){suffix}"))
      };
      match std::fs::OpenOptions::new().write(true).create_new(true).open(&destination) {
        Ok(mut output) => {
          if let Err(err) = write_contents(&mut output) {
            drop(output);
            let _ = std::fs::remove_file(&destination);
            return Err(err);
          }
          return Ok(destination);
        }
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => counter += 1,
        Err(err) => return Err(err),
      }
    }
  }

  pub(super) fn cancel_dot_watcher(&self, key: &str) {
    if let Ok(mut map) = self.dot_followup_watchers.lock() {
      if let Some((_, tx)) = map.remove(key) {
        let _ = tx.send(true);
      }
    }
  }

  pub(super) fn cancel_group_dot_watchers_for_group(&self, group_id: &str) {
    if let Ok(mut map) = self.dot_followup_watchers.lock() {
      let keys_to_remove: Vec<String> = map
        .iter()
        .filter_map(|(k, (scope, _))| if scope == group_id { Some(k.clone()) } else { None })
        .collect();
      for k in keys_to_remove {
        if let Some((_, tx)) = map.remove(&k) {
          let _ = tx.send(true);
        }
      }
    }
  }

  pub(super) fn cancel_dot_watchers_for_account(&self, uuid: &str) {
    if let Ok(mut map) = self.dot_followup_watchers.lock() {
      let suffix = format!(":{uuid}");
      let direct_key = format!("direct:{uuid}");
      let keys_to_remove: Vec<String> = map
        .iter()
        .filter_map(|(k, _)| {
          if k == &direct_key || k.ends_with(&suffix) {
            Some(k.clone())
          } else {
            None
          }
        })
        .collect();
      for k in keys_to_remove {
        if let Some((_, tx)) = map.remove(&k) {
          let _ = tx.send(true);
        }
      }
    }
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) fn spawn_direct_dot_followup_watcher(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    initial_msg_id: String,
    dot_profile_dir: PathBuf,
    proxy_url: Option<Url>,
    cookie_header: String,
    timezone: Option<String>,
    orig_content: String,
    meta: crate::protocol_dot::DotFollowupMeta,
  ) {
    let watcher_key = format!("direct:{}", key.uuid);
    let (cancel_tx, mut cancel_rx) = tokio::sync::watch::channel(false);
    if let Ok(mut map) = self.dot_followup_watchers.lock() {
      if let Some((_, old_tx)) = map.insert(watcher_key.clone(), (watcher_key.clone(), cancel_tx.clone())) {
        let _ = old_tx.send(true);
      }
    }

    let mgr = Arc::clone(self);
    let app_h = app.clone();
    tauri::async_runtime::spawn(async move {
      let hard_deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(600);
      let mut idle_deadline =
        (tokio::time::Instant::now() + std::time::Duration::from_secs(180)).min(hard_deadline);
      let initial_id_set: HashSet<String> = meta.initial_remote_ids.iter().cloned().collect();
      let single_initial = meta.initial_remote_ids.len() == 1;

      let mut seen_texts: HashMap<String, String> = HashMap::new();
      let mut desktop_handled_ids: HashSet<String> = HashSet::new();
      let mut note_handled_ids: HashSet<String> = HashSet::new();
      let mut deferred_action_msgs: Vec<(String, String)> = Vec::new();

      loop {
        if *cancel_rx.borrow() {
          break;
        }
        let now = tokio::time::Instant::now();
        if now >= hard_deadline || now >= idle_deadline {
          break;
        }
        let sleep_until = (now + std::time::Duration::from_millis(2500))
          .min(idle_deadline)
          .min(hard_deadline);
        tokio::select! {
          _ = tokio::time::sleep_until(sleep_until) => {}
          _ = cancel_rx.changed() => {
            if *cancel_rx.borrow() {
              break;
            }
          }
        }
        if *cancel_rx.borrow() {
          break;
        }

        let snap = match crate::protocol_dot::poll_room_dot_messages(
          &dot_profile_dir,
          proxy_url.as_ref(),
          &cookie_header,
          &meta,
          false,
        )
        .await
        {
          crate::protocol_client::ProtocolOutcome::Ok(s) => s,
          crate::protocol_client::ProtocolOutcome::NeedsAuth(_) => break,
          _ => continue,
        };

        if snap.in_progress {
          idle_deadline = (tokio::time::Instant::now() + std::time::Duration::from_secs(180)).min(hard_deadline);
        }

        let mut any_new_or_grown = false;
        let mut should_stop = false;
        let mut emitted_snap: Option<ManagerSnapshot> = None;
        let mut push_events: Vec<(String, crate::self_hosted_sync::SyncEventPayload)> = Vec::new();
        let mut notify_info: Option<(String, String)> = None;
        let mut updated_action_msgs: Vec<(String, String)> = Vec::new();

        let processed = {
          let mut out = Vec::with_capacity(snap.messages.len());
          for m in snap.messages {
            if seen_texts.get(&m.id).is_some_and(|prev| prev == &m.text) {
              continue;
            }
            let raw_text = m.text.clone();
            let (clean_text, _) = mgr
              .process_reply_text_and_media(
                m.text,
                Vec::new(),
                &key.provider_id,
                proxy_url.as_ref(),
                &cookie_header,
              )
              .await;
            seen_texts.insert(m.id.clone(), raw_text);
            if !clean_text.trim().is_empty() {
              out.push((m.id, clean_text, m.created_at_ms));
            }
          }
          out
        };

        if !processed.is_empty() {
          let mut locked = mgr.inner.lock().await;
          let app_data_dir = locked.app_data_dir.clone();
          let webdav_cfg = locked.store.settings.webdav.clone();
          let alias = Self::resolve_member_alias_locked(&locked, &key)
            .unwrap_or_else(|| "Dot".to_string());
          if let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
            c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
              && c.account_uuid == key.uuid
          }) {
            if !chat.messages.iter().any(|lm| lm.id == initial_msg_id) {
              should_stop = true;
            } else {
              let mut mutated = false;
              let mut sync_meta: Option<String> = chat.thread_url.clone();
              for (rid, clean_text, created_ms) in processed {
                let is_init = initial_id_set.contains(&rid);
                if is_init && !single_initial {
                  continue;
                }
                if let Some(existing) = chat
                  .messages
                  .iter_mut()
                  .find(|lm| lm.remote_id.as_deref() == Some(rid.as_str()))
                {
                  if clean_text.trim().chars().count() > existing.content.trim().chars().count() {
                    existing.content = clean_text.clone();
                    mutated = true;
                    any_new_or_grown = true;
                    updated_action_msgs.push((existing.id.clone(), clean_text.clone()));
                    push_events.push((
                      existing.id.clone(),
                      crate::self_hosted_sync::SyncEventPayload::DirectMessageUpsert {
                        provider_id: key.provider_id.clone(),
                        account_uuid: key.uuid.clone(),
                        thread_url: sync_meta.clone(),
                        message: Self::sanitize_sync_message_for_event(existing),
                      },
                    ));
                  }
                  continue;
                }
                if is_init {
                  continue;
                }
                let msg_id = format!("dot-{rid}");
                if chat.messages.iter().any(|lm| lm.id == msg_id) {
                  continue;
                }
                let created_at_ms = if created_ms > 0 { created_ms } else { now_ms() };
                let new_msg = GroupChatMessage {
                  id: msg_id.clone(),
                  role: "assistant".to_string(),
                  sender: Some(key.clone()),
                  sender_name: alias.clone(),
                  content: clean_text.clone(),
                  created_at_ms,
                  status: GroupReplyStatus::Done,
                  targets: Vec::new(),
                  error: None,
                  stage_label: None,
                  hop_depth: 0,
                  auto_routed_channel: None,
                  media: Vec::new(),
                  pending_approval: None,
                  remote_id: Some(rid),
                  note_actions: Vec::new(),
                  reply_to_id: None,
                  task: None,
                };
                updated_action_msgs.push((msg_id.clone(), clean_text.clone()));
                if notify_info.is_none() {
                  let preview = Self::format_notification_preview(
                    &clean_text,
                    false,
                    mgr.ui_english.load(Ordering::Relaxed),
                  );
                  notify_info = Some((format!("Dot · {alias}"), preview));
                }
                push_events.push((
                  msg_id,
                  crate::self_hosted_sync::SyncEventPayload::DirectMessageUpsert {
                    provider_id: key.provider_id.clone(),
                    account_uuid: key.uuid.clone(),
                    thread_url: sync_meta.take(),
                    message: Self::sanitize_sync_message_for_event(&new_msg),
                  },
                ));
                chat.messages.push(new_msg);
                mutated = true;
                any_new_or_grown = true;
              }
              if mutated {
                if locked.persist().is_ok() {
                  mgr.mark_store_dirty();
                  for (mid, payload) in push_events {
                    Self::spawn_self_hosted_event_push_with_media(
                      &app_h,
                      &webdav_cfg,
                      &mgr.self_hosted_rt,
                      Some(app_data_dir.clone()),
                      "direct_message_upsert",
                      format!("{}:{}:{}", key.provider_id.as_str(), key.uuid, mid),
                      payload,
                    );
                  }
                  emitted_snap = Some(Self::snapshot_from_locked(&locked));
                }
              }
            }
          } else {
            should_stop = true;
          }
        }

        if any_new_or_grown {
          idle_deadline = (tokio::time::Instant::now() + std::time::Duration::from_secs(180)).min(hard_deadline);
        }
        if let Some(snap_out) = emitted_snap {
          mgr.emit_snapshot(&app_h, &snap_out);
        }
        if let Some((title, body)) = notify_info {
          mgr
            .notify_ai_reply(
              &app_h,
              "direct",
              title,
              body,
              Some(key.provider_id.as_str().to_string()),
              Some(key.uuid.clone()),
              None,
            )
            .await;
        }
        for (mid, txt) in updated_action_msgs {
          if let Some(pos) = deferred_action_msgs.iter().position(|(id, _)| id == &mid) {
            deferred_action_msgs[pos].1 = txt;
          } else {
            deferred_action_msgs.push((mid, txt));
          }
        }
        if !deferred_action_msgs.is_empty() {
          let mut remaining = Vec::new();
          let batch = std::mem::take(&mut deferred_action_msgs);
          for (mid, txt) in batch {
            let fence_count = txt.matches("```").count();
            let has_closed_fence = fence_count >= 2 && fence_count % 2 == 0;
            if snap.in_progress && !has_closed_fence {
              remaining.push((mid, txt));
              continue;
            }
            let has_desktop_actions =
              !desktop_handled_ids.contains(&mid) && !crate::desktop_tools::parse_desktop_action_blocks(&txt).is_empty();
            if !note_handled_ids.contains(&mid)
              && !crate::note_agent::parse_note_actions(&txt).is_empty()
            {
              note_handled_ids.insert(mid.clone());
              mgr
                .handle_direct_reply_note_actions(
                  &app_h,
                  &key,
                  &proxy_url,
                  &timezone,
                  &None,
                  &orig_content,
                  &mid,
                  &txt,
                  !has_desktop_actions,
                )
                .await;
            }
            if has_desktop_actions {
              desktop_handled_ids.insert(mid.clone());
              mgr
                .handle_direct_reply_desktop_actions(
                  &app_h,
                  &key,
                  &proxy_url,
                  &timezone,
                  &orig_content,
                  &mid,
                  &txt,
                )
                .await;
              should_stop = true;
              break;
            }
          }
          if !should_stop {
            deferred_action_msgs = remaining;
          }
        }
        if should_stop {
          break;
        }
      }

      if let Ok(mut map) = mgr.dot_followup_watchers.lock() {
        if let Some((_, cur_tx)) = map.get(&watcher_key) {
          if cur_tx.same_channel(&cancel_tx) {
            map.remove(&watcher_key);
          }
        }
      }
    });
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) fn spawn_group_dot_followup_watcher(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: String,
    member_key: AccountKey,
    account_uuid: String,
    initial_msg_id: String,
    user_msg_id: String,
    raw_user_content: String,
    dot_profile_dir: PathBuf,
    proxy_url: Option<Url>,
    cookie_header: String,
    hop_depth: u8,
    meta: crate::protocol_dot::DotFollowupMeta,
  ) {
    let watcher_key = format!("group:{group_id}:{initial_msg_id}:{account_uuid}");
    let (cancel_tx, mut cancel_rx) = tokio::sync::watch::channel(false);
    if let Ok(mut map) = self.dot_followup_watchers.lock() {
      if let Some((_, old_tx)) = map.insert(watcher_key.clone(), (group_id.clone(), cancel_tx.clone())) {
        let _ = old_tx.send(true);
      }
    }

    let mgr = Arc::clone(self);
    let app_h = app.clone();
    tauri::async_runtime::spawn(async move {
      let hard_deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(600);
      let mut idle_deadline =
        (tokio::time::Instant::now() + std::time::Duration::from_secs(180)).min(hard_deadline);
      let initial_id_set: HashSet<String> = meta.initial_remote_ids.iter().cloned().collect();
      let single_initial = meta.initial_remote_ids.len() == 1;

      let mut seen_texts: HashMap<String, String> = HashMap::new();
      let mut desktop_handled_ids: HashSet<String> = HashSet::new();
      let mut deferred_action_msgs: Vec<(String, String)> = Vec::new();

      loop {
        if *cancel_rx.borrow() {
          break;
        }
        let now = tokio::time::Instant::now();
        if now >= hard_deadline || now >= idle_deadline {
          break;
        }
        let sleep_until = (now + std::time::Duration::from_millis(2500))
          .min(idle_deadline)
          .min(hard_deadline);
        tokio::select! {
          _ = tokio::time::sleep_until(sleep_until) => {}
          _ = cancel_rx.changed() => {
            if *cancel_rx.borrow() {
              break;
            }
          }
        }
        if *cancel_rx.borrow() {
          break;
        }

        let snap = match crate::protocol_dot::poll_room_dot_messages(
          &dot_profile_dir,
          proxy_url.as_ref(),
          &cookie_header,
          &meta,
          true,
        )
        .await
        {
          crate::protocol_client::ProtocolOutcome::Ok(s) => s,
          crate::protocol_client::ProtocolOutcome::NeedsAuth(_) => break,
          _ => continue,
        };
        if *cancel_rx.borrow() {
          break;
        }

        if snap.in_progress {
          idle_deadline = (tokio::time::Instant::now() + std::time::Duration::from_secs(180)).min(hard_deadline);
        }

        let mut any_new_or_grown = false;
        let mut should_stop = false;
        let mut emitted_snap: Option<ManagerSnapshot> = None;
        let mut push_events: Vec<(String, crate::self_hosted_sync::SyncEventPayload)> = Vec::new();
        let mut updated_action_msgs: Vec<(String, String)> = Vec::new();

        let processed = {
          let mut out = Vec::with_capacity(snap.messages.len());
          for m in snap.messages {
            if seen_texts.get(&m.id).is_some_and(|prev| prev == &m.text) {
              continue;
            }
            let raw_text = m.text.clone();
            let (clean_text, _) = mgr
              .process_reply_text_and_media(
                m.text,
                Vec::new(),
                &member_key.provider_id,
                proxy_url.as_ref(),
                &cookie_header,
              )
              .await;
            seen_texts.insert(m.id.clone(), raw_text);
            if !clean_text.trim().is_empty() {
              out.push((m.id, clean_text, m.created_at_ms));
            }
          }
          out
        };

        if !processed.is_empty() {
          let mut locked = mgr.inner.lock().await;
          let app_data_dir = locked.app_data_dir.clone();
          let webdav_cfg = locked.store.settings.webdav.clone();
          let alias = Self::resolve_member_alias_locked(&locked, &member_key)
            .unwrap_or_else(|| member_key.uuid.chars().take(6).collect());
          if let Some(g) = locked.store.group_chats.iter_mut().find(|g| g.id == group_id) {
            if !g.messages.iter().any(|gm| gm.id == initial_msg_id) {
              should_stop = true;
            } else {
              let mut mutated = false;
              for (rid, clean_text, created_ms) in processed {
                let is_init = initial_id_set.contains(&rid);
                if is_init && !single_initial {
                  continue;
                }
                if let Some(existing) = g
                  .messages
                  .iter_mut()
                  .find(|gm| gm.remote_id.as_deref() == Some(rid.as_str()) &&
                    (gm.id == initial_msg_id || gm.reply_to_id.as_deref() == Some(initial_msg_id.as_str())))
                {
                  if clean_text.trim().chars().count() > existing.content.trim().chars().count() {
                    existing.content = clean_text.clone();
                    mutated = true;
                    any_new_or_grown = true;
                    updated_action_msgs.push((existing.id.clone(), clean_text));
                    push_events.push((
                      existing.id.clone(),
                      crate::self_hosted_sync::SyncEventPayload::GroupMessageUpsert {
                        group_id: group_id.clone(),
                        message: Self::sanitize_sync_message_for_event(existing),
                      },
                    ));
                  }
                  continue;
                }
                if is_init {
                  continue;
                }
                let msg_id = format!("dot-grp-{initial_msg_id}-{rid}");
                if g.messages.iter().any(|gm| gm.id == msg_id) {
                  continue;
                }
                let created_at_ms = if created_ms > 0 { created_ms } else { now_ms() };
                let new_msg = GroupChatMessage {
                  id: msg_id.clone(),
                  role: "assistant".to_string(),
                  sender: Some(member_key.clone()),
                  sender_name: alias.clone(),
                  content: clean_text.clone(),
                  created_at_ms,
                  status: GroupReplyStatus::Done,
                  targets: Vec::new(),
                  error: None,
                  stage_label: None,
                  hop_depth,
                  auto_routed_channel: None,
                  media: Vec::new(),
                  pending_approval: None,
                  remote_id: Some(rid),
                  note_actions: Vec::new(),
                  reply_to_id: Some(initial_msg_id.clone()),
                  task: None,
                };
                updated_action_msgs.push((msg_id.clone(), clean_text));
                push_events.push((
                  msg_id,
                  crate::self_hosted_sync::SyncEventPayload::GroupMessageUpsert {
                    group_id: group_id.clone(),
                    message: Self::sanitize_sync_message_for_event(&new_msg),
                  },
                ));
                g.messages.push(new_msg);
                mutated = true;
                any_new_or_grown = true;
              }
              if mutated {
                if locked.persist().is_ok() {
                  mgr.mark_store_dirty();
                  for (mid, payload) in push_events {
                    Self::spawn_self_hosted_event_push_with_media(
                      &app_h,
                      &webdav_cfg,
                      &mgr.self_hosted_rt,
                      Some(app_data_dir.clone()),
                      "group_message_upsert",
                      format!("{group_id}:{mid}"),
                      payload,
                    );
                  }
                  emitted_snap = Some(Self::snapshot_from_locked(&locked));
                }
              }
            }
          } else {
            should_stop = true;
          }
        }

        if any_new_or_grown {
          idle_deadline = (tokio::time::Instant::now() + std::time::Duration::from_secs(180)).min(hard_deadline);
        }
        if let Some(snap_out) = emitted_snap {
          mgr.emit_snapshot(&app_h, &snap_out);
        }
        for (mid, txt) in updated_action_msgs {
          if let Some(pos) = deferred_action_msgs.iter().position(|(id, _)| id == &mid) {
            deferred_action_msgs[pos].1 = txt;
          } else {
            deferred_action_msgs.push((mid, txt));
          }
        }
        if !deferred_action_msgs.is_empty() {
          let mut remaining = Vec::new();
          let batch = std::mem::take(&mut deferred_action_msgs);
          for (mid, txt) in batch {
            let fence_count = txt.matches("```").count();
            let has_closed_fence = fence_count >= 2 && fence_count % 2 == 0;
            if snap.in_progress && !has_closed_fence {
              remaining.push((mid, txt));
              continue;
            }
            if !desktop_handled_ids.contains(&mid)
              && !crate::desktop_tools::parse_desktop_action_blocks(&txt).is_empty()
            {
              desktop_handled_ids.insert(mid.clone());
              if let Some((followup_prompt, followup_atts, aborted)) = mgr
                .process_desktop_actions_for_group(&app_h, &group_id, &member_key, &mid, &txt)
                .await
              {
                if aborted {
                  let combined = format!("{txt}\n\n---\n{followup_prompt}");
                  mgr
                    .update_group_message_state(
                      &app_h,
                      &group_id,
                      &mid,
                      GroupReplyStatus::Done,
                      Some(combined),
                      Some(None),
                      true,
                    )
                    .await;
                } else if let Some(followup_msg_id) = mgr
                  .append_group_desktop_followup_message(
                    &app_h,
                    &group_id,
                    &mid,
                    &member_key,
                    hop_depth,
                    "已执行桌面操作，等待继续…",
                  )
                  .await
                {
                  crate::desktop_tools::push_group_followup_attachments(
                    followup_msg_id.clone(),
                    followup_atts,
                  );
                  let mgr_next = Arc::clone(&mgr);
                  let app_next = app_h.clone();
                  let gid_next = group_id.clone();
                  let mkey_next = member_key.clone();
                  let umid_next = user_msg_id.clone();
                  let raw_next = raw_user_content.clone();
                  tauri::async_runtime::spawn(async move {
                    let _ = Box::pin(mgr_next.run_group_member_turn_inner(
                      &app_next,
                      &gid_next,
                      &mkey_next,
                      &followup_msg_id,
                      &umid_next,
                      &raw_next,
                      Some(followup_prompt.as_str()),
                      None,
                      None,
                      hop_depth,
                      false,
                    ))
                    .await;
                  });
                }
                should_stop = true;
                break;
              }
            }
          }
          if !should_stop {
            deferred_action_msgs = remaining;
          }
        }
        if should_stop {
          break;
        }
      }

      if let Ok(mut map) = mgr.dot_followup_watchers.lock() {
        if let Some((_, cur_tx)) = map.get(&watcher_key) {
          if cur_tx.same_channel(&cancel_tx) {
            map.remove(&watcher_key);
          }
        }
      }
    });
  }

  pub(super) fn cancel_group_cue_watcher_for_account(&self, cue_uuid: &str) {
    if let Ok(mut map) = self.group_cue_watchers.lock() {
      if let Some((_, tx)) = map.remove(cue_uuid) {
        let _ = tx.send(true);
      }
    }
  }

  pub(super) fn cancel_group_cue_watchers_for_group(&self, group_id: &str) {
    if let Ok(mut map) = self.group_cue_watchers.lock() {
      let keys_to_remove: Vec<String> = map
        .iter()
        .filter_map(|(uuid, (gid, _))| if gid == group_id { Some(uuid.clone()) } else { None })
        .collect();
      for uuid in keys_to_remove {
        if let Some((_, tx)) = map.remove(&uuid) {
          let _ = tx.send(true);
        }
      }
    }
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) fn spawn_group_cue_followup_watcher(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: String,
    member_key: AccountKey,
    cue_uuid: String,
    initial_msg_id: String,
    bound_thread_url: Option<String>,
    initial_last_event_id: Option<String>,
    initial_assistant_remote_id: Option<String>,
    turn_started_ms: u64,
    proxy_url: Option<Url>,
    cookie_header: String,
    timezone: Option<String>,
    hop_depth: u8,
  ) {
    let (cancel_tx, mut cancel_rx) = tokio::sync::watch::channel(false);
    if let Ok(mut map) = self.group_cue_watchers.lock() {
      if let Some((_, old_tx)) = map.insert(cue_uuid.clone(), (group_id.clone(), cancel_tx.clone())) {
        let _ = old_tx.send(true);
      }
    }

    let mgr = Arc::clone(self);
    let app_h = app.clone();
    tauri::async_runtime::spawn(async move {
      let hard_deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(600);
      let mut idle_deadline =
        (tokio::time::Instant::now() + std::time::Duration::from_secs(180)).min(hard_deadline);
      let mut current_last_id = initial_last_event_id;
      let mut current_thread_url = bound_thread_url;
      let mut reconnects = 0usize;
      let app_data_dir = {
        let locked = mgr.inner.lock().await;
        locked.app_data_dir.clone()
      };

      'outer: loop {
        if *cancel_rx.borrow() {
          break;
        }
        let now = tokio::time::Instant::now();
        if now >= hard_deadline || now >= idle_deadline {
          break;
        }

        let (ev_tx, mut ev_rx) = tokio::sync::mpsc::unbounded_channel();
        let (run_cancel_tx, run_cancel_rx) = tokio::sync::watch::channel(false);
        let p_px = proxy_url.clone();
        let p_ck = cookie_header.clone();
        let p_tz = timezone.clone();
        let p_th = current_thread_url.clone();
        let p_id = current_last_id.clone();
        let listener_handle = tauri::async_runtime::spawn(async move {
          crate::protocol_cue::run_cue_session_listener(
            p_px.as_ref(),
            &p_ck,
            p_tz.as_deref(),
            p_th.as_deref(),
            p_id.as_deref(),
            run_cancel_rx,
            ev_tx,
          )
          .await
        });

        let mut cancelled_or_expired = false;
        loop {
          let deadline = idle_deadline.min(hard_deadline);
          tokio::select! {
            maybe_batch = ev_rx.recv() => {
              let Some((t_url, latest_id, batch)) = maybe_batch else {
                break;
              };
              if !t_url.trim().is_empty() {
                current_thread_url = Some(t_url);
              }
              if latest_id.as_ref().is_some_and(|s| !s.trim().is_empty()) {
                current_last_id = latest_id;
              }
              idle_deadline = (tokio::time::Instant::now() + std::time::Duration::from_secs(180)).min(hard_deadline);

              for m in batch {
                if m.role != "assistant" {
                  continue;
                }
                if m.created_at_ms > 0 && m.created_at_ms + 3_000 < turn_started_ms {
                  continue;
                }
                let clean_text = m.content.trim().to_string();
                let combined_media = crate::protocol_cue::convert_attachments_to_media(
                  proxy_url.as_ref(),
                  &cookie_header,
                  &clean_text,
                  m.attachments,
                )
                .await;
                let cached_media = if combined_media.is_empty() {
                  Vec::new()
                } else {
                  Self::cache_group_media_attachments(
                    &app_data_dir,
                    &ProviderId::cue(),
                    proxy_url.as_ref(),
                    &cookie_header,
                    combined_media,
                  )
                  .await
                };
                if clean_text.is_empty() && cached_media.is_empty() {
                  continue;
                }

                let mut should_stop = false;
                let mut emitted_snap: Option<ManagerSnapshot> = None;
                {
                  let mut locked = mgr.inner.lock().await;
                  let alias = Self::resolve_member_alias_locked(&locked, &member_key)
                    .unwrap_or_else(|| member_key.uuid.chars().take(6).collect());
                  if let Some(g) = locked.store.group_chats.iter_mut().find(|g| g.id == group_id) {
                    if !g.messages.iter().any(|gm| gm.id == initial_msg_id) {
                      should_stop = true;
                    } else {
                      let mut mutated = false;
                      let existing_idx = g
                        .messages
                        .iter()
                        .position(|gm| gm.remote_id.as_deref() == Some(m.id.as_str()))
                        .or_else(|| {
                          if initial_assistant_remote_id.as_deref() == Some(m.id.as_str()) {
                            g.messages.iter().position(|gm| gm.id == initial_msg_id)
                          } else {
                            None
                          }
                        });
                      if let Some(idx) = existing_idx {
                        let existing = &mut g.messages[idx];
                        if existing.remote_id.is_none() {
                          existing.remote_id = Some(m.id.clone());
                          mutated = true;
                        }
                        if clean_text.len() > existing.content.trim().len() {
                          existing.content = clean_text.clone();
                          mutated = true;
                        }
                        for new_item in cached_media {
                          let dup = existing.media.iter().any(|em| {
                            em.local_path
                              .as_ref()
                              .zip(new_item.local_path.as_ref())
                              .is_some_and(|(a, b)| a == b)
                              || (!em.url.is_empty() && em.url == new_item.url)
                          });
                          if !dup {
                            existing.media.push(new_item);
                            mutated = true;
                          }
                        }
                      } else {
                        let created_at_ms = if m.created_at_ms > 0 { m.created_at_ms } else { now_ms() };
                        g.messages.push(GroupChatMessage {
                          id: format!("cue-grp-{}", m.id),
                          role: "assistant".to_string(),
                          sender: Some(member_key.clone()),
                          sender_name: alias,
                          content: clean_text,
                          created_at_ms,
                          status: GroupReplyStatus::Done,
                          targets: Vec::new(),
                          error: None,
                          stage_label: None,
                          hop_depth,
                          auto_routed_channel: None,
                          media: cached_media,
                          pending_approval: None,
                          remote_id: Some(m.id.clone()),
                          note_actions: Vec::new(),
                          reply_to_id: None,
                          task: None,
                        });
                        mutated = true;
                      }
                      if mutated {
                        locked.persist_or_notify(MessageWrites::All);
                        emitted_snap = Some(Self::snapshot_from_locked(&locked));
                      }
                    }
                  } else {
                    should_stop = true;
                  }
                }
                if let Some(snap) = emitted_snap {
                  mgr.emit_snapshot(&app_h, &snap);
                }
                if should_stop {
                  cancelled_or_expired = true;
                  let _ = run_cancel_tx.send(true);
                  break;
                }
              }
            }
            _ = cancel_rx.changed() => {
              if *cancel_rx.borrow() {
                cancelled_or_expired = true;
                let _ = run_cancel_tx.send(true);
                break;
              }
            }
            _ = tokio::time::sleep_until(deadline) => {
              cancelled_or_expired = true;
              let _ = run_cancel_tx.send(true);
              break;
            }
          }
        }

        let outcome = listener_handle.await;
        if cancelled_or_expired || *cancel_rx.borrow() {
          break 'outer;
        }
        let now2 = tokio::time::Instant::now();
        if now2 >= hard_deadline || now2 >= idle_deadline || reconnects >= 2 {
          break 'outer;
        }
        match outcome {
          Ok(crate::protocol_cue::CueListenerOutcome::Stopped)
          | Ok(crate::protocol_cue::CueListenerOutcome::NeedsAuth(_)) => break 'outer,
          Ok(crate::protocol_cue::CueListenerOutcome::Disconnected(_)) | Err(_) => {
            reconnects += 1;
            tokio::select! {
              _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
              _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                  break 'outer;
                }
              }
            }
          }
        }
      }

      if let Ok(mut map) = mgr.group_cue_watchers.lock() {
        if let Some((_, cur_tx)) = map.get(&cue_uuid) {
          if cur_tx.same_channel(&cancel_tx) {
            map.remove(&cue_uuid);
          }
        }
      }
    });
  }

  pub(super) async fn update_group_message_media(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    msg_id: &str,
    media: Vec<crate::storage::GroupMediaAttachment>,
  ) {
    if media.is_empty() {
      return;
    }
    let snap = {
      let mut locked = self.inner.lock().await;
      let Some(g) = locked.store.group_chats.iter_mut().find(|g| g.id == group_id) else {
        return;
      };
      let Some(m) = g.messages.iter_mut().find(|m| m.id == msg_id) else {
        return;
      };
      m.media = media;
      if let Err(error) = locked.persist_message(msg_id) {
        locked.notice = Some(error);
      }
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
  }
}
