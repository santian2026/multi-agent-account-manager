//! User-visible error log: <app_data_dir>/error-log.txt
//! One line per entry: <unix_ms>\t<category>\t<message>
//! Best-effort everywhere: logging must never crash the app.
//! Messages are sanitized (single line, capped) and must never contain
//! tokens, cookies or prompts — callers pass already-safe error text.

use serde::Serialize;
use std::io::Write;
use std::path::Path;

const MAX_FILE_BYTES: u64 = 512 * 1024;
const KEEP_TAIL_BYTES: usize = 256 * 1024;
const MAX_MESSAGE_CHARS: usize = 1000;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ErrorLogEntry {
  pub at_ms: u64,
  pub category: String,
  pub message: String,
}

fn now_ms() -> u64 {
  std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .map(|d| d.as_millis() as u64)
    .unwrap_or(0)
}

fn sanitize(text: &str, max_chars: usize) -> String {
  text
    .chars()
    .map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
    .take(max_chars)
    .collect::<String>()
    .trim()
    .to_string()
}

pub fn append(dir: &Path, category: &str, message: &str) {
  let category = sanitize(category, 32);
  let message = sanitize(message, MAX_MESSAGE_CHARS);
  if message.is_empty() {
    return;
  }
  let category = if category.is_empty() { "其他".to_string() } else { category };
  let path = dir.join("error-log.txt");
  let _ = std::fs::create_dir_all(dir);
  // Rotate: keep the tail half when the file grows past the cap.
  if let Ok(meta) = std::fs::metadata(&path) {
    if meta.len() > MAX_FILE_BYTES {
      if let Ok(content) = std::fs::read(&path) {
        let start = content.len().saturating_sub(KEEP_TAIL_BYTES);
        let tail = &content[start..];
        let tail = match tail.iter().position(|b| *b == b'\n') {
          Some(pos) => &tail[pos + 1..],
          None => tail,
        };
        let _ = std::fs::write(&path, tail);
      }
    }
  }
  if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
    let _ = writeln!(f, "{}\t{}\t{}", now_ms(), category, message);
  }
}

pub fn read(dir: &Path, limit: usize) -> Vec<ErrorLogEntry> {
  let path = dir.join("error-log.txt");
  let Ok(content) = std::fs::read_to_string(&path) else {
    return Vec::new();
  };
  let mut entries: Vec<ErrorLogEntry> = content
    .lines()
    .filter_map(|line| {
      let mut parts = line.splitn(3, '\t');
      let at_ms: u64 = parts.next()?.trim().parse().ok()?;
      let category = parts.next()?.to_string();
      let message = parts.next()?.to_string();
      Some(ErrorLogEntry { at_ms, category, message })
    })
    .collect();
  entries.reverse(); // newest first
  entries.truncate(limit.max(1));
  entries
}

pub fn clear(dir: &Path) {
  let _ = std::fs::remove_file(dir.join("error-log.txt"));
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn append_read_clear_roundtrip() {
    let dir = std::env::temp_dir().join(format!("diehao-error-log-test-{}", now_ms()));
    append(&dir, "登录", "第一条\n带换行");
    append(&dir, "派活", "第二条");
    append(&dir, "登录", "   ");
    let entries = read(&dir, 10);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].message, "第二条");
    assert_eq!(entries[1].category, "登录");
    assert!(!entries[1].message.contains('\n'));
    clear(&dir);
    assert!(read(&dir, 10).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
  }
}
