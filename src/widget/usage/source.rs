//! Đọc mức dùng token từ tệp mà các công cụ để lại trên máy. Chỉ đọc, và chỉ giữ số với thời gian.
//!
//! Một luồng riêng lo việc đọc cho cả app: nhật ký có thể nặng hàng trăm MB, còn luồng gọi
//! `Widget::tick` phải rảnh để báo thức kêu đúng giờ.

use super::{antigravity, claude, codex};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, Once, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Quá hạn này thì không còn khoảng thời gian nào cần tới. Dư ra để đủ 30 ngày theo giờ địa phương.
const KEEP: i64 = 32 * 86400;
const EVERY: Duration = Duration::from_secs(10);
/// Không widget nào hỏi tới trong chừng này thì thôi đọc.
const IDLE: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Claude,
    Codex,
    Antigravity,
}

impl Tool {
    pub const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::Antigravity];

    /// Mã lưu trong cấu hình.
    pub fn id(self) -> &'static str {
        ["claude", "codex", "antigravity"][self as usize]
    }

    pub fn name(self) -> &'static str {
        ["Claude Code", "Codex", "Antigravity"][self as usize]
    }

    pub fn from_id(id: &str) -> Self {
        Self::ALL.into_iter().find(|t| t.id() == id).unwrap_or(Self::Claude)
    }
}

/// Một lượt gọi mô hình. `at` là giây Unix; `input` không gồm phần cache.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub at: i64,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    /// Nhóm mô hình dùng chung hạn mức này; trống nếu là của cả công cụ.
    pub group: String,
    pub minutes: u64,
    /// Phần trăm đã dùng tại lần ghi cuối.
    pub used: f32,
    /// 0 nếu cửa sổ chưa bắt đầu nên chưa có giờ đặt lại.
    pub resets_at: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Loading,
    /// Không có thư mục dữ liệu của công cụ.
    Missing,
    /// Có dữ liệu nhưng định dạng khác với những gì đọc được.
    Broken,
    Ready,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub status: Status,
    pub entries: Vec<Entry>,
    pub limits: Vec<Limit>,
}

/// Các lượt đã đọc của một công cụ.
#[derive(Default)]
pub struct Log {
    /// Khóa là mã của lượt gọi, nên đọc lại hay gặp bản chép ở tệp khác cũng chỉ tính một lần.
    entries: HashMap<String, Entry>,
    pub limits: Vec<Limit>,
    /// Số bản ghi không hiểu được kể từ bản đọc được gần nhất.
    bad: usize,
}

impl Log {
    /// Một lượt có thể được ghi nhiều lần khi đang trả lời; bản có nhiều token ra nhất là đủ nhất.
    pub fn add(&mut self, key: String, new: Entry) {
        self.bad = 0;
        let old = self.entries.entry(key).or_insert(new);
        let at = old.at.min(new.at);
        if new.output >= old.output {
            *old = new;
        }
        old.at = at;
    }

    pub fn reject(&mut self) {
        self.bad += 1;
    }

    fn snapshot(&mut self, found: bool, now: i64) -> Snapshot {
        self.entries.retain(|_, e| e.at > now - KEEP);
        let status = if !found {
            Status::Missing
        } else if self.bad >= 3 || (self.bad > 0 && self.entries.is_empty()) {
            Status::Broken
        } else {
            Status::Ready
        };
        let mut entries: Vec<_> = self.entries.values().copied().collect();
        entries.sort_by_key(|e| (e.at, e.output, e.input));
        Snapshot { status, entries, limits: self.limits.clone() }
    }
}

/// Đọc tiếp phần mới của các tệp JSONL.
#[derive(Default)]
pub struct Tail {
    done: HashMap<PathBuf, u64>,
}

impl Tail {
    /// Gọi `line` cho từng dòng trọn vẹn chưa đọc. Tệp không sửa gì từ trước `since` thì bỏ qua.
    pub fn read(&mut self, root: &Path, since: i64, line: &mut dyn FnMut(&Path, &[u8])) {
        for path in files(root, "jsonl", 8) {
            // Không dùng metadata của thư mục: Windows cập nhật nó trễ khi tệp còn đang mở.
            let Ok(meta) = fs::metadata(&path) else { continue };
            let done = self.done.get(&path).copied().unwrap_or(0);
            if meta.len() == done || (done == 0 && modified(&meta) < since) {
                continue;
            }
            let from = if meta.len() < done { 0 } else { done };
            if let Ok(end) = read_lines(&path, from, line) {
                self.done.insert(path, end);
            }
        }
    }
}

fn read_lines(
    path: &Path,
    mut at: u64,
    line: &mut dyn FnMut(&Path, &[u8]),
) -> std::io::Result<u64> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(at))?;
    let mut reader = BufReader::with_capacity(1 << 18, file);
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let Ok(n) = reader.read_until(b'\n', &mut buffer) else { return Ok(at) };
        // Dòng cuối đang được ghi dở thì để lần sau.
        if buffer.last() != Some(&b'\n') {
            return Ok(at);
        }
        at += n as u64;
        line(path, &buffer);
    }
}

pub fn modified(meta: &fs::Metadata) -> i64 {
    meta.modified().map_or(0, seconds)
}

fn seconds(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub fn files(root: &Path, extension: &str, depth: usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let (path, Ok(kind)) = (entry.path(), entry.file_type()) else { continue };
        if kind.is_dir() && depth > 0 {
            out.extend(files(&path, extension, depth - 1));
        } else if kind.is_file() && path.extension().is_some_and(|e| e == extension) {
            out.push(path);
        }
    }
    out
}

/// Bộ đọc của một công cụ, giữ những gì đã đọc giữa các lượt.
pub trait Reader: Send {
    /// Đọc phần mới vào `log`. Trả về `false` nếu máy không có dữ liệu của công cụ.
    fn scan(&mut self, log: &mut Log, since: i64) -> bool;
}

fn reader(tool: Tool) -> Box<dyn Reader> {
    let home = directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf()).unwrap_or_default();
    let or_env =
        |key, dir: &str| std::env::var_os(key).map_or_else(|| home.join(dir), PathBuf::from);
    match tool {
        Tool::Claude => {
            Box::new(claude::Claude::new(or_env("CLAUDE_CONFIG_DIR", ".claude").join("projects")))
        }
        Tool::Codex => Box::new(codex::Codex::new(or_env("CODEX_HOME", ".codex"))),
        Tool::Antigravity => Box::new(antigravity::Antigravity::new(home.join(".gemini"))),
    }
}

#[derive(Default)]
struct Slot {
    snapshot: Arc<Snapshot>,
    version: u64,
    wanted: Option<Instant>,
}

static SLOTS: LazyLock<[Mutex<Slot>; 3]> = LazyLock::new(Default::default);

fn slot(tool: Tool) -> MutexGuard<'static, Slot> {
    SLOTS[tool as usize].lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn snapshot(tool: Tool) -> Arc<Snapshot> {
    slot(tool).snapshot.clone()
}

/// Báo là có widget đang theo dõi `tool`. Trả về dữ liệu hiện có và số phiên bản của nó.
pub fn watch(tool: Tool) -> (Arc<Snapshot>, u64) {
    static START: Once = Once::new();
    START.call_once(|| {
        // Kết quả test không được tùy vào dữ liệu có trên máy.
        if !cfg!(test) {
            std::thread::spawn(work);
        }
    });
    let mut slot = slot(tool);
    slot.wanted = Some(Instant::now());
    (slot.snapshot.clone(), slot.version)
}

fn work() {
    let mut state = Tool::ALL.map(|tool| (tool, reader(tool), Log::default(), None::<Instant>));
    loop {
        for (tool, reader, log, last) in &mut state {
            let wanted = slot(*tool).wanted.is_some_and(|at| at.elapsed() < IDLE);
            if !wanted || last.is_some_and(|at| at.elapsed() < EVERY) {
                continue;
            }
            let new = scan(&mut **reader, log, seconds(SystemTime::now()));
            *last = Some(Instant::now());
            let mut slot = slot(*tool);
            if *slot.snapshot != new {
                slot.snapshot = Arc::new(new);
                slot.version += 1;
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

pub fn scan(reader: &mut dyn Reader, log: &mut Log, now: i64) -> Snapshot {
    let found = reader.scan(log, now - KEEP);
    log.snapshot(found, now)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Write;

    /// Thư mục tạm, tự xóa khi xong.
    pub struct Temp(pub PathBuf);

    impl Temp {
        pub fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("tomo-usage-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        pub fn append(&self, file: &str, text: &str) {
            let path = self.0.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut f = File::options().create(true).append(true).open(path).unwrap();
            f.write_all(text.as_bytes()).unwrap();
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn unfinished_lines_wait_and_shrunken_files_restart() {
        let dir = Temp::new("tail");
        let mut tail = Tail::default();
        let mut read = || {
            let mut out = Vec::new();
            tail.read(&dir.0, 0, &mut |_, l| {
                out.push(String::from_utf8_lossy(l).trim().to_owned());
            });
            out
        };
        dir.append("a/b.jsonl", "một\nha");
        assert_eq!(read(), ["một"]);
        assert!(read().is_empty());
        dir.append("a/b.jsonl", "i\nba\n");
        assert_eq!(read(), ["hai", "ba"]);
        fs::write(dir.0.join("a/b.jsonl"), "x\n").unwrap();
        assert_eq!(read(), ["x"]);
    }

    #[test]
    fn old_files_are_skipped() {
        let dir = Temp::new("old");
        dir.append("a.jsonl", "x\n");
        let mut n = 0;
        Tail::default().read(&dir.0, i64::MAX, &mut |_, _| n += 1);
        assert_eq!(n, 0);
    }

    #[test]
    fn unreadable_records_are_not_shown_as_zero() {
        let mut log = Log::default();
        assert_eq!(log.snapshot(false, 0).status, Status::Missing);
        assert_eq!(log.snapshot(true, 0).status, Status::Ready);
        log.reject();
        assert_eq!(log.snapshot(true, 0).status, Status::Broken);
        log.add("a".into(), Entry::default());
        log.reject();
        assert_eq!(log.snapshot(true, 0).status, Status::Ready, "một dòng hỏng thì bỏ qua");
        log.reject();
        log.reject();
        assert_eq!(log.snapshot(true, 0).status, Status::Broken);
    }

    /// Đọc dữ liệu thật trên máy để đối chiếu: `cargo test --release real_data -- --ignored --nocapture`
    #[test]
    #[ignore = "đọc dữ liệu thật của máy"]
    fn real_data() {
        let now = seconds(SystemTime::now());
        for tool in Tool::ALL {
            let (mut reader, mut log) = (reader(tool), Log::default());
            let start = Instant::now();
            let s = scan(&mut *reader, &mut log, now);
            let first = start.elapsed();
            let start = Instant::now();
            scan(&mut *reader, &mut log, now);
            let sum = |f: fn(&Entry) -> u64| s.entries.iter().map(f).sum::<u64>();
            println!(
                "{} {:?} n={} in={} out={} read={} write={} limits={:?} first={first:?} again={:?}",
                tool.id(),
                s.status,
                s.entries.len(),
                sum(|e| e.input),
                sum(|e| e.output),
                sum(|e| e.cache_read),
                sum(|e| e.cache_write),
                s.limits,
                start.elapsed()
            );
        }
    }
}
