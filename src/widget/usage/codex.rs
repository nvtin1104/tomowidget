//! Codex: mỗi phiên một tệp JSONL, sự kiện `token_count` có cả token và hạn mức của tài khoản.

use super::source::{Entry, Limit, Log, Reader, Tail};
use jiff::Timestamp;
use memchr::memmem;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct Codex {
    home: PathBuf,
    tail: Tail,
    /// Lúc bắt đầu từng phiên.
    started: HashMap<PathBuf, Timestamp>,
    limits_at: Option<Timestamp>,
}

impl Codex {
    pub fn new(home: PathBuf) -> Self {
        Self { home, tail: Tail::default(), started: HashMap::new(), limits_at: None }
    }

    fn read(&mut self, path: &Path, line: &[u8], log: &mut Log) {
        let Ok(line) = serde_json::from_slice::<Line>(line) else { return log.reject() };
        let at = line.timestamp;
        if line.kind == "session_meta" {
            self.started.entry(path.to_owned()).or_insert(at);
            return;
        }
        if line.kind != "event_msg" || line.payload.kind.as_deref() != Some("token_count") {
            return;
        }
        // Phiên tách nhánh có thể chép sự kiện cũ của phiên gốc.
        if self.started.get(path).is_some_and(|start| at < *start) {
            return;
        }
        if let Some(limits) = line.payload.rate_limits
            && limits.limit_id.as_deref().is_none_or(|id| id == "codex")
            && self.limits_at.is_none_or(|old| at >= old)
        {
            let all = [limits.primary, limits.secondary].into_iter().flatten();
            log.limits = all
                .filter_map(|w| {
                    let (minutes, resets_at) = (w.window_minutes?, w.resets_at?);
                    Some(Limit { group: String::new(), minutes, used: w.used_percent, resets_at })
                })
                .collect();
            self.limits_at = Some(at);
        }
        let Some(info) = line.payload.info else { return };
        let u = info.last_token_usage;
        let cache_write = u.cache_write_input_tokens.unwrap_or(0);
        let entry = Entry {
            at: at.as_second(),
            input: u.input_tokens.saturating_sub(u.cached_input_tokens + cache_write),
            output: u.output_tokens,
            cache_read: u.cached_input_tokens,
            cache_write,
        };
        // Tổng chỉ tăng khi có lượt gọi mới, nên sự kiện báo lại số cũ có cùng khóa. Tên tệp giữ
        // nguyên khi phiên được chuyển vào kho lưu trữ.
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        log.add(format!("{name} {}", info.total_token_usage.total_tokens), entry);
    }
}

#[derive(Deserialize)]
struct Line {
    timestamp: Timestamp,
    #[serde(rename = "type")]
    kind: String,
    payload: Payload,
}

#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "type")]
    kind: Option<String>,
    info: Option<Info>,
    rate_limits: Option<Limits>,
}

#[derive(Deserialize)]
struct Info {
    total_token_usage: Total,
    last_token_usage: Usage,
}

#[derive(Deserialize)]
struct Total {
    total_tokens: u64,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: u64,
    cached_input_tokens: u64,
    cache_write_input_tokens: Option<u64>,
    output_tokens: u64,
}

#[derive(Deserialize)]
struct Limits {
    limit_id: Option<String>,
    primary: Option<Window>,
    secondary: Option<Window>,
}

#[derive(Deserialize)]
struct Window {
    used_percent: f32,
    window_minutes: Option<u64>,
    resets_at: Option<i64>,
}

impl Reader for Codex {
    fn scan(&mut self, log: &mut Log, since: i64) -> bool {
        let count = memmem::Finder::new(b"\"token_count\"");
        let meta = memmem::Finder::new(b"\"session_meta\"");
        let mut tail = std::mem::take(&mut self.tail);
        let mut found = false;
        for dir in ["archived_sessions", "sessions"] {
            let root = self.home.join(dir);
            found |= root.is_dir();
            tail.read(&root, since, &mut |path, line| {
                // Hai dấu hiệu đều nằm ở đầu dòng.
                let head = &line[..line.len().min(400)];
                if count.find(head).is_some() || meta.find(head).is_some() {
                    self.read(path, line, log);
                }
            });
        }
        self.tail = tail;
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::usage::source::{Status, scan, tests::Temp};

    fn event(time: &str, total: u64, used: f32) -> String {
        format!(
            r#"{{"timestamp":"2026-12-25T{time}Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"total_tokens":{total}}},"last_token_usage":{{"input_tokens":100,"cached_input_tokens":80,"output_tokens":5}}}},"rate_limits":{{"limit_id":"codex","primary":{{"used_percent":{used},"window_minutes":300,"resets_at":99}},"secondary":null}}}}}}"#
        ) + "\n"
    }

    #[test]
    fn repeats_and_copied_history_are_ignored() {
        let dir = Temp::new("codex");
        let now = "2026-12-25T12:00:00Z".parse::<Timestamp>().unwrap().as_second();
        let meta = r#"{"timestamp":"2026-12-25T09:00:00Z","type":"session_meta","payload":{}}"#;
        dir.append("sessions/2026/a.jsonl", &format!("{meta}\n"));
        for (time, total) in [("08:00:00", 50), ("10:00:00", 105), ("10:00:01", 105)] {
            dir.append("sessions/2026/a.jsonl", &event(time, total, 7.));
        }
        dir.append("sessions/2026/a.jsonl", &event("11:00:00", 210, 9.));
        // Tệp đọc sau nhưng số cũ hơn thì không đè hạn mức.
        dir.append("sessions/2026/b.jsonl", &event("07:00:00", 105, 1.));
        let (mut reader, mut log) = (Codex::new(dir.0.clone()), Log::default());
        let s = scan(&mut reader, &mut log, now);
        assert_eq!((s.status, s.entries.len()), (Status::Ready, 3));
        assert_eq!((s.entries[0].input, s.entries[0].cache_read), (20, 80));
        let limit = Limit { group: String::new(), minutes: 300, used: 9., resets_at: 99 };
        assert_eq!(s.limits, [limit]);
        // Chuyển vào kho lưu trữ không làm tính lại.
        std::fs::create_dir_all(dir.0.join("archived_sessions")).unwrap();
        let to = dir.0.join("archived_sessions/a.jsonl");
        std::fs::rename(dir.0.join("sessions/2026/a.jsonl"), to).unwrap();
        assert_eq!(scan(&mut reader, &mut log, now).entries.len(), 3);
    }

    #[test]
    fn missing_folder_is_reported() {
        let dir = Temp::new("codex-none");
        let s = scan(&mut Codex::new(dir.0.join("x")), &mut Log::default(), 0);
        assert_eq!(s.status, Status::Missing);
    }
}
