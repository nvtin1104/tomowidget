//! Antigravity lưu hội thoại trong SQLite.

use super::source::{Entry, Log, Reader, files, modified};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Result};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Dấu vết của một tệp dữ liệu và nhật ký ghi trước (WAL) của nó, đổi khi có gì mới.
type Stamp = [(std::time::SystemTime, u64); 2];

fn beside(db: &Path, suffix: &str) -> PathBuf {
    let mut name = db.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn stamp(db: &Path) -> Stamp {
    [db.to_owned(), beside(db, "-wal")].map(|p| {
        fs::metadata(p)
            .and_then(|m| Ok((m.modified()?, m.len())))
            .unwrap_or((std::time::UNIX_EPOCH, 0))
    })
}

/// Mở mà không để lại gì trong thư mục của công cụ. Mở chỉ đọc theo cách thường vẫn khiến SQLite
/// tạo tệp `-wal` và `-shm` nếu chưa có, nên khi không có WAL cần đọc thì mở dạng bất biến.
fn open(db: &Path) -> Result<Connection> {
    let live =
        fs::metadata(beside(db, "-wal")).is_ok_and(|m| m.len() > 0) && beside(db, "-shm").exists();
    let path = db.to_string_lossy().replace('\\', "/");
    let path = path.replace('%', "%25").replace('?', "%3f").replace('#', "%23");
    let mode = if live { "mode=ro" } else { "immutable=1" };
    let slash = if path.starts_with('/') { "" } else { "/" };
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
    let c = Connection::open_with_flags(format!("file:{slash}{path}?{mode}"), flags)?;
    c.busy_timeout(Duration::from_millis(250))?;
    Ok(c)
}

/// Lỗi do cấu trúc đã khác, thử lại cũng vô ích. Còn lại là bị khóa hoặc đang ghi dở.
fn permanent(e: &rusqlite::Error) -> bool {
    match e {
        rusqlite::Error::SqliteFailure(code, _) => code.code == rusqlite::ErrorCode::Unknown,
        rusqlite::Error::SqlInputError { .. } | rusqlite::Error::InvalidColumnType(..) => true,
        _ => false,
    }
}

/// Mỗi hội thoại một tệp. Bảng `gen_metadata` chứa protobuf không có tài liệu; số trường dưới đây
/// tìm ra bằng cách đối chiếu dữ liệu thật.
pub struct Antigravity {
    root: PathBuf,
    /// Dấu vết và dòng cuối đã đọc của từng tệp.
    seen: HashMap<PathBuf, (Stamp, i64)>,
}

impl Antigravity {
    pub fn new(root: PathBuf) -> Self {
        Self { root, seen: HashMap::new() }
    }

    fn folders(&self) -> Vec<PathBuf> {
        fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("antigravity"))
            .map(|e| e.path().join("conversations"))
            .filter(|p| p.is_dir())
            .collect()
    }
}

/// Đọc các lượt từ dòng `from`, trả về dòng cuối.
fn read_conversation(db: &Path, from: i64, log: &mut Log) -> Result<i64> {
    let c = open(db)?;
    let last: i64 =
        c.query_row("SELECT coalesce(max(idx), 0) FROM gen_metadata", [], |r| r.get(0))?;
    // Hội thoại bị quay lui thì đọc lại từ đầu. Dòng cuối luôn đọc lại vì có thể còn đang ghi.
    let from = if last < from { 0 } else { from };
    let mut rows = c.prepare("SELECT idx, data FROM gen_metadata WHERE idx >= ?1 ORDER BY idx")?;
    let mut step = c.prepare("SELECT metadata FROM steps WHERE idx = ?1")?;
    let mut rows = rows.query([from])?;
    while let Some(row) = rows.next()? {
        let idx: i64 = row.get(0)?;
        let Some(data) = row.get::<_, Option<Vec<u8>>>(1)? else { continue };
        let Some((key, mut entry, steps)) = generation(&data) else {
            log.reject();
            continue;
        };
        if empty(&entry) {
            continue;
        }
        let mut at = None;
        if let Some(i) = steps {
            let blob: Option<Option<Vec<u8>>> =
                step.query_row([i as i64], |r| r.get(0)).optional()?;
            at = blob.flatten().and_then(|b| number(bytes(&b, 1)?, 1));
        }
        // Bước chưa kịp ghi thì tạm lấy giờ của tệp; `Log::add` giữ mốc sớm hơn ở lần đọc sau.
        entry.at = match at {
            Some(at) => at as i64,
            None => fs::metadata(db).map_or(0, |m| modified(&m)),
        };
        let name = db.file_stem().unwrap_or_default().to_string_lossy();
        log.add(key.unwrap_or_else(|| format!("{name} {idx}")), entry);
    }
    Ok(last)
}

fn empty(e: &Entry) -> bool {
    e.input + e.output + e.cache_read == 0
}

/// Mã lượt gọi, số token và bước cuối mà lượt đó tạo ra.
fn generation(data: &[u8]) -> Option<(Option<String>, Entry, Option<u64>)> {
    let usage = bytes(bytes(data, 1)?, 4)?;
    // Protobuf bỏ qua trường bằng 0.
    let get = |field| number(usage, field).unwrap_or(0);
    let entry = Entry { at: 0, input: get(2), output: get(3), cache_read: get(5), cache_write: 0 };
    let key = bytes(usage, 11).and_then(|b| String::from_utf8(b.to_vec()).ok());
    // Lượt gọi hỏng chỉ có mã mô hình (trường 1). Đã có phản hồi mà không thấy token là sai định dạng.
    if empty(&entry) && (key.is_some() || number(usage, 1).is_none()) {
        return None;
    }
    let steps = bytes(data, 2).and_then(|mut packed| {
        let mut last = None;
        while !packed.is_empty() {
            last = Some(varint(&mut packed)?);
        }
        last
    });
    Some((key, entry, steps))
}

impl Reader for Antigravity {
    fn scan(&mut self, log: &mut Log, since: i64) -> bool {
        let folders = self.folders();
        for db in folders.iter().flat_map(|dir| files(dir, "db", 0)) {
            let now = stamp(&db);
            let old = self.seen.get(&db).copied();
            let newest = now.iter().map(|(t, _)| *t).max();
            let stale = newest
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .is_some_and(|d| (d.as_secs() as i64) < since);
            if stale || old.is_some_and(|(stamp, _)| stamp == now) {
                continue;
            }
            let from = old.map_or(0, |(_, last)| last);
            match read_conversation(&db, from, log) {
                Ok(last) => {
                    self.seen.insert(db, (now, last));
                }
                Err(e) if permanent(&e) => {
                    log.reject();
                    self.seen.insert(db, (now, from));
                }
                Err(_) => {}
            }
        }
        !folders.is_empty()
    }
}

// ---------------------------------------------------------------- protobuf

fn varint(b: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = b.split_first()?;
        *b = rest;
        value |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return Some(value);
        }
    }
    None
}

enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// Trường đầu tiên mang số `wanted`.
fn field(mut b: &[u8], wanted: u64) -> Option<Field<'_>> {
    while !b.is_empty() {
        let key = varint(&mut b)?;
        let value = match key & 7 {
            0 => Some(Field::Number(varint(&mut b)?)),
            kind @ (1 | 2 | 5) => {
                let len = match kind {
                    1 => 8,
                    5 => 4,
                    _ => usize::try_from(varint(&mut b)?).ok()?,
                };
                let (head, rest) = b.split_at_checked(len)?;
                b = rest;
                (kind == 2).then_some(Field::Bytes(head))
            }
            _ => return None,
        };
        if key >> 3 == wanted {
            return value;
        }
    }
    None
}

fn number(b: &[u8], wanted: u64) -> Option<u64> {
    match field(b, wanted)? {
        Field::Number(n) => Some(n),
        Field::Bytes(_) => None,
    }
}

fn bytes(b: &[u8], wanted: u64) -> Option<&[u8]> {
    match field(b, wanted)? {
        Field::Bytes(b) => Some(b),
        Field::Number(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::usage::source::{Status, scan, tests::Temp};

    fn put(out: &mut Vec<u8>, mut n: u64) {
        while n > 127 {
            out.push(n as u8 | 128);
            n >>= 7;
        }
        out.push(n as u8);
    }
    fn num(field: u64, n: u64) -> Vec<u8> {
        let mut out = Vec::new();
        put(&mut out, field << 3);
        put(&mut out, n);
        out
    }
    fn msg(field: u64, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        put(&mut out, field << 3 | 2);
        put(&mut out, body.len() as u64);
        out.extend(body);
        out
    }
    fn reply(id: &str, step: u8, output: u64) -> Vec<u8> {
        let usage = [num(2, 300), num(3, output), num(5, 9000), msg(11, id.as_bytes())].concat();
        [msg(1, &msg(4, &usage)), msg(2, &[step])].concat()
    }

    #[test]
    fn antigravity_follows_a_growing_conversation() {
        let dir = Temp::new("antigravity");
        let folder = dir.0.join("antigravity/conversations");
        fs::create_dir_all(&folder).unwrap();
        let db = Connection::open(folder.join("a.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE gen_metadata (idx integer, data blob);
            CREATE TABLE steps (idx integer, metadata blob);",
        )
        .unwrap();
        let add = |idx: i64, data: Vec<u8>| {
            db.execute("INSERT INTO gen_metadata VALUES (?1, ?2)", (idx, data)).unwrap();
        };
        add(0, reply("x", 1, 20));
        add(1, reply("y", 2, 30));
        for idx in [1, 2] {
            let at = msg(1, &num(1, 1_000_000 + idx as u64));
            db.execute("INSERT INTO steps VALUES (?1, ?2)", (idx, at)).unwrap();
        }
        let (mut reader, mut log) = (Antigravity::new(dir.0.clone()), Log::default());
        let s = scan(&mut reader, &mut log, 1_000_100);
        assert_eq!((s.status, s.entries.len()), (Status::Ready, 2));
        let first =
            Entry { at: 1_000_001, input: 300, output: 20, cache_read: 9000, cache_write: 0 };
        assert_eq!(s.entries[0], first);
        // Chưa có bước tương ứng thì vẫn tính, theo giờ của tệp.
        add(2, reply("z", 9, 40));
        reader.seen.values_mut().for_each(|(stamp, _)| stamp[0].1 = 0);
        assert_eq!(scan(&mut reader, &mut log, 1_000_100).entries.len(), 3);
    }

    #[test]
    fn unknown_antigravity_data_is_reported() {
        assert!(generation(&reply("x", 1, 20)).is_some());
        let failed = msg(1, &msg(4, &num(1, 1526)));
        assert!(empty(&generation(&failed).unwrap().1), "lượt gọi hỏng không phải sai định dạng");
        for bad in [&b""[..], &[255; 40], &msg(1, &num(4, 1)), &reply("x", 1, 20)[..9]] {
            assert!(generation(bad).is_none());
        }
        let dir = Temp::new("antigravity-format");
        let folder = dir.0.join("antigravity/conversations");
        fs::create_dir_all(&folder).unwrap();
        Connection::open(folder.join("a.db")).unwrap().execute("CREATE TABLE x (y)", ()).unwrap();
        let s = scan(&mut Antigravity::new(dir.0.clone()), &mut Log::default(), 0);
        assert_eq!(s.status, Status::Broken);
    }

    #[test]
    fn reading_leaves_no_files_behind() {
        let dir = Temp::new("sqlite");
        let path = dir.0.join("hội thoại #1.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode = WAL; CREATE TABLE x (y); INSERT INTO x VALUES (7);",
        )
        .unwrap();
        let read = || open(&path)?.query_row("SELECT y FROM x", (), |r| r.get::<_, i64>(0));
        // Đang mở: số liệu còn nằm trong WAL.
        assert_eq!(read().unwrap(), 7);
        drop(db);
        assert_eq!(read().unwrap(), 7);
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    }
}
