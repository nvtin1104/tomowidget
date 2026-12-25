//! Claude Code: mỗi phiên một tệp JSONL trong `projects`, subagent nằm ở thư mục con.

use super::source::{Entry, Log, Reader, Tail};
use memchr::memmem;
use serde::Deserialize;
use std::path::PathBuf;

pub struct Claude {
    root: PathBuf,
    tail: Tail,
}

impl Claude {
    pub fn new(root: PathBuf) -> Self {
        Self { root, tail: Tail::default() }
    }
}

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<jiff::Timestamp>,
    #[serde(rename = "requestId")]
    request: Option<String>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
}

impl Reader for Claude {
    fn scan(&mut self, log: &mut Log, since: i64) -> bool {
        let usage = memmem::Finder::new(b"\"usage\"");
        let assistant = memmem::Finder::new(b"\"assistant\"");
        self.tail.read(&self.root, since, &mut |_, line| {
            // Phần lớn dung lượng là nội dung hội thoại, lọc thô trước cho nhanh.
            if usage.find(line).is_some() && assistant.find(line).is_some() {
                read(line, log);
            }
        });
        self.root.is_dir()
    }
}

fn read(line: &[u8], log: &mut Log) {
    let Ok(line) = serde_json::from_slice::<Line>(line) else { return log.reject() };
    if line.kind != "assistant" {
        return;
    }
    let Some(Message { id, usage: Some(u) }) = line.message else { return };
    let (Some(id), Some(at)) = (id, line.timestamp) else { return log.reject() };
    let entry = Entry {
        at: at.as_second(),
        input: u.input_tokens,
        output: u.output_tokens,
        cache_read: u.cache_read_input_tokens.unwrap_or(0),
        cache_write: u.cache_creation_input_tokens.unwrap_or(0),
    };
    log.add(format!("{id} {}", line.request.unwrap_or_default()), entry);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::usage::source::{Status, scan, tests::Temp};

    fn line(id: &str, output: u64) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"2026-12-25T10:00:00.5Z","requestId":"r","message":{{"id":"{id}","content":[{{"type":"text"}}],"usage":{{"input_tokens":2,"output_tokens":{output},"cache_read_input_tokens":90,"cache_creation_input_tokens":10}}}}}}"#
        ) + "\n"
    }

    #[test]
    fn one_reply_split_over_lines_and_files_counts_once() {
        let dir = Temp::new("claude");
        let now = "2026-12-25T12:00:00Z".parse::<jiff::Timestamp>().unwrap().as_second();
        let (mut reader, mut log) = (Claude::new(dir.0.clone()), Log::default());
        dir.append("p/a.jsonl", &(line("m1", 1) + &line("m1", 50)));
        dir.append("p/a.jsonl", "{\"type\":\"user\",\"message\":{\"content\":\"usage\"}}\n");
        // Phiên tách nhánh chép lại lịch sử sang tệp mới.
        dir.append("p/b.jsonl", &line("m1", 50));
        dir.append("p/a/subagents/c.jsonl", &line("m2", 7));
        let s = scan(&mut reader, &mut log, now);
        assert_eq!(s.status, Status::Ready);
        assert_eq!(s.entries.len(), 2);
        assert_eq!(s.entries.iter().map(|e| e.output).sum::<u64>(), 57);
        let entry = Entry { at: now - 7200, input: 2, output: 7, cache_read: 90, cache_write: 10 };
        assert_eq!(s.entries[0], entry);
        dir.append("p/a.jsonl", &line("m3", 3));
        assert_eq!(scan(&mut reader, &mut log, now).entries.len(), 3);
    }

    #[test]
    fn a_changed_format_is_reported() {
        let dir = Temp::new("claude-format");
        dir.append("a.jsonl", &line("m", 1).replace("output_tokens", "out"));
        let s = scan(&mut Claude::new(dir.0.clone()), &mut Log::default(), 0);
        assert_eq!(s.status, Status::Broken);
    }
}
