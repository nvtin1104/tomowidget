//! Cất file nhận được: tên an toàn, không ghi đè, và chỉ hiện ra khi đã nhận đủ.

use eframe::egui::ColorImage;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Đuôi của file đang nhận dở. Đặt riêng để lúc dọn không nhầm sang file của người dùng.
const PART: &str = ".tomopart";
/// Hệ thống file cho tên dài 255, chừa chỗ cho số thứ tự và đuôi tạm.
const LONGEST: usize = if cfg!(windows) { 180 } else { 210 };
/// Thư mục lồng nhau sâu hơn chừng này thì phần giữa bị bỏ.
const DEEPEST: usize = 24;
pub const BLOCK: usize = 256 << 10;
/// Cạnh của hình nhỏ, đủ nét cả khi widget phóng to trên màn hình nét.
const THUMB: u32 = 160;

/// Ký tự vô hình đổi được chiều của chữ, hay dùng để giấu đuôi thật của file.
fn disguise(c: char) -> bool {
    matches!(c, '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

fn weight(text: &str) -> usize {
    if cfg!(windows) { text.encode_utf16().count() } else { text.len() }
}

/// Tách phần đuôi, kể cả dấu chấm. `a.tar.gz` có đuôi `.tar.gz`.
fn split(name: &str) -> (&str, &str) {
    let dot = |s: &str| s.rfind('.').filter(|&at| at > 0 && s.len() - at <= 16);
    let Some(at) = dot(name) else { return (name, "") };
    let at = match dot(&name[..at]) {
        Some(tar) if name[tar..at].eq_ignore_ascii_case(".tar") => tar,
        _ => at,
    };
    name.split_at(at)
}

/// Windows coi những tên này là thiết bị, dù có đuôi gì.
fn reserved(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let port =
        |rest: &str| matches!(rest.chars().collect::<Vec<_>>()[..], ['0'..='9' | '¹' | '²' | '³']);
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ["COM", "LPT"].iter().any(|kind| base.strip_prefix(kind).is_some_and(port))
}

/// Tên dùng được trên mọi hệ điều hành. Máy kia gửi tên gì thì file cũng không ra khỏi thư mục nhận.
pub fn clean(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let kept: String = last
        .chars()
        .filter(|&c| !c.is_control() && !disguise(c))
        .map(|c| if "<>:\"|?*".contains(c) { '_' } else { c })
        .collect();
    // Windows tự bỏ dấu chấm và khoảng trắng ở cuối tên.
    let kept = kept.trim_start().trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    let kept = match kept {
        "" => "file".to_owned(),
        name if reserved(name) => format!("_{name}"),
        name => name.to_owned(),
    };
    let (stem, extension) = split(&kept);
    let mut stem = stem.to_owned();
    while weight(&stem) + weight(extension) > LONGEST {
        stem.pop();
    }
    stem + extension
}

/// Đường dẫn bên trong một thư mục được gửi. Ổ đĩa và các phần `..` không đưa đi đâu được.
pub fn clean_path(path: &str) -> PathBuf {
    let mut parts: Vec<_> =
        path.split(['/', '\\']).filter(|p| !matches!(*p, "" | "." | "..")).map(clean).collect();
    if parts.len() > DEEPEST {
        parts.drain(DEEPEST - 1..parts.len() - 1);
    }
    if parts.is_empty() { clean("").into() } else { parts.iter().collect() }
}

/// `a.txt`, `a (2).txt`, `a (3).txt`…
pub fn numbered(path: &Path, n: u32) -> PathBuf {
    if n == 1 {
        return path.to_owned();
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let (stem, extension) = split(&name);
    path.with_file_name(format!("{stem} ({n}){extension}"))
}

fn first_free<T>(path: &Path, take: impl Fn(&Path) -> io::Result<T>) -> io::Result<(PathBuf, T)> {
    for n in 1..10_000 {
        let path = numbered(path, n);
        if path.symlink_metadata().is_ok() {
            continue;
        }
        match take(&path) {
            Ok(taken) => return Ok((path, taken)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

fn create(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// Tạo thư mục mới để nhận trọn một thư mục, thêm số nếu tên đã có.
pub fn new_folder(inside: &Path, name: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(inside)?;
    first_free(&inside.join(clean(name)), |path| fs::create_dir(path)).map(|(path, ())| path)
}

/// Vì sao ngừng ghi giữa chừng.
#[derive(Debug)]
pub enum Halt {
    /// Máy kia ngừng gửi hoặc lượt gửi bị hủy. Gửi tiếp được.
    Line,
    /// Ổ đĩa không ghi được nữa.
    Disk(io::Error),
}

/// Một file đang nhận. Bỏ dở thì phần đã nhận bị xóa.
pub struct Incoming {
    file: Option<File>,
    part: PathBuf,
    to: PathBuf,
    size: u64,
    /// Đã nhận được chừng này. Máy kia đứt mạng thì gửi tiếp từ đây.
    pub got: u64,
}

impl Incoming {
    pub fn new(to: PathBuf, size: u64) -> io::Result<Self> {
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut part = to.clone().into_os_string();
        part.push(PART);
        let (part, file) = first_free(Path::new(&part), create)?;
        let incoming = Self { file: Some(file), part, to, size, got: 0 };
        // Trên Windows, thiếu chỗ thì hỏng ngay ở đây thay vì sau khi đã gửi nửa chừng.
        incoming.file.as_ref().unwrap().set_len(size)?;
        Ok(incoming)
    }

    /// Ghi tiếp `len` byte từ chỗ đang dở. `seen` biết mỗi khối vừa ghi; trả về `false` thì dừng.
    pub fn write(
        &mut self,
        from: &mut dyn Read,
        len: u64,
        seen: &mut dyn FnMut(u64) -> bool,
    ) -> Result<(), Halt> {
        let Some(file) = &mut self.file else { return Err(Halt::Line) };
        if len > self.size - self.got {
            return Err(Halt::Line);
        }
        file.seek(SeekFrom::Start(self.got)).map_err(Halt::Disk)?;
        let mut block = vec![0; BLOCK.min(len as usize)];
        let mut left = len;
        while left > 0 {
            let room = block.len().min(left as usize);
            let n = match from.read(&mut block[..room]) {
                Ok(n) if n > 0 => n,
                _ => return Err(Halt::Line),
            };
            file.write_all(&block[..n]).map_err(Halt::Disk)?;
            self.got += n as u64;
            left -= n as u64;
            if !seen(n as u64) {
                return Err(Halt::Line);
            }
        }
        Ok(())
    }

    pub fn full(&self) -> bool {
        self.got == self.size
    }

    /// Còn thiếu bao nhiêu byte.
    pub fn left(&self) -> u64 {
        self.size - self.got
    }

    /// Đặt tên thật cho file đã nhận đủ. Trả về chỗ cất.
    pub fn finish(mut self, modified: Option<SystemTime>) -> io::Result<PathBuf> {
        if !self.full() {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        self.file = None;
        // Tạo sẵn file rỗng để giữ tên, vì đổi tên sẽ ghi đè file có sẵn.
        let (path, _) = first_free(&self.to, create)?;
        if let Err(e) = fs::rename(&self.part, &path) {
            let _ = fs::remove_file(&path);
            return Err(e);
        }
        self.part.clear();
        mark(&path);
        if let Some(time) = modified {
            // Giữ ngày chụp của ảnh. Đặt sau cùng, vì ghi dấu cũng làm đổi giờ của file.
            let file = OpenOptions::new().write(true).open(&path);
            let _ = file.and_then(|f| f.set_modified(time));
        }
        Ok(path)
    }
}

impl Drop for Incoming {
    fn drop(&mut self) {
        // Windows không cho xóa khi file còn mở.
        self.file = None;
        if !self.part.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.part);
        }
    }
}

/// Báo cho Windows biết file đến từ máy khác, để hệ thống cảnh báo khi mở chương trình lạ.
fn mark(path: &Path) {
    if cfg!(windows) {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        // Ổ đĩa định dạng FAT không có chỗ ghi.
        let _ = fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
}

/// Kiểu nội dung của ảnh mà mọi trình duyệt đều hiện được.
pub fn image_type(name: &str) -> Option<&'static str> {
    Some(match Path::new(name).extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        _ => return None,
    })
}

/// Kiểu nội dung để điện thoại biết cất file vào đâu và mở bằng app nào. Kiểu có thể chạy mã trong
/// trình duyệt thì không có ở đây.
pub fn content_type(name: &str) -> &'static str {
    let extension = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or_default();
    image_type(name).unwrap_or(match extension.to_ascii_lowercase().as_str() {
        "heic" => "image/heic",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "txt" => "text/plain; charset=utf-8",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "apk" => "application/vnd.android.package-archive",
        _ => "application/octet-stream",
    })
}

/// Hình vuông nhỏ của một ảnh, xoay đúng chiều lúc chụp. `None` nếu không đọc được.
pub fn thumbnail(path: &Path) -> Option<ColorImage> {
    let mut reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(20_000), Some(20_000));
    limits.max_alloc = Some(400 << 20);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let turn = decoder.orientation().ok()?;
    let image = DynamicImage::from_decoder(decoder).ok()?;
    let mut small = image.resize_to_fill(THUMB, THUMB, FilterType::Triangle);
    small.apply_orientation(turn);
    let small = small.to_rgba8();
    let size = [small.width() as usize, small.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, &small))
}

/// Xóa phần nhận dở còn sót từ lần app tắt đột ngột.
pub fn sweep(folder: &Path) {
    let old = |path: &Path| {
        let age = path.metadata().and_then(|m| m.modified()).ok()?.elapsed().ok()?;
        Some(age > Duration::from_secs(24 * 3600))
    };
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        let named = file.file_name().to_string_lossy().contains(PART);
        if named && old(&file.path()) == Some(true) {
            let _ = fs::remove_file(file.path());
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Thư mục tạm tự dọn.
    pub struct Temp(pub PathBuf);

    impl Temp {
        pub fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("tomo-share-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        pub fn names(&self) -> Vec<String> {
            let mut names: Vec<_> = fs::read_dir(&self.0)
                .unwrap()
                .map(|f| f.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn receive(to: PathBuf, content: &[u8]) -> io::Result<PathBuf> {
        let mut incoming = Incoming::new(to, content.len() as u64)?;
        incoming.write(&mut &content[..], content.len() as u64, &mut |_| true).unwrap();
        incoming.finish(None)
    }

    #[test]
    fn names_are_safe_everywhere() {
        for (given, kept) in [
            ("ảnh chụp số 1.jpg", "ảnh chụp số 1.jpg"),
            ("../../etc/passwd", "passwd"),
            ("..\\..\\Windows\\win.ini", "win.ini"),
            ("C:\\a.txt", "a.txt"),
            ("a.txt:Zone.Identifier", "a.txt_Zone.Identifier"),
            ("what?<is>|this*\".txt", "what__is__this__.txt"),
            ("..", "file"),
            ("", "file"),
            (" . . ", "file"),
            ("run.exe. .", "run.exe"),
            ("dòng\nmới\0.txt", "dòngmới.txt"),
            ("ảnh\u{202E}gpj.exe", "ảnhgpj.exe"),
            ("con", "_con"),
            ("Nul.txt", "_Nul.txt"),
            ("COM1 .log", "_COM1 .log"),
            ("lpt³", "_lpt³"),
            ("console.log", "console.log"),
            (".gitignore", ".gitignore"),
            ("gia đình 👨‍👩‍👧.png", "gia đình 👨‍👩‍👧.png"),
        ] {
            assert_eq!(clean(given), kept, "{given:?}");
        }
        for long in ["ă".repeat(600) + ".tar.gz", "x".repeat(600)] {
            let kept = clean(&long);
            assert!(weight(&kept) <= LONGEST);
            assert_eq!(kept.ends_with(".tar.gz"), long.ends_with(".tar.gz"));
        }
    }

    #[test]
    fn paths_stay_inside_the_folder() {
        for (given, kept) in [
            ("Ảnh/Đà Lạt/1.jpg", "Ảnh/Đà Lạt/1.jpg"),
            ("../../a/../b.txt", "a/b.txt"),
            ("/etc/passwd", "etc/passwd"),
            ("C:\\Windows\\x", "C_/Windows/x"),
            ("//máy/ổ/x", "máy/ổ/x"),
            ("../..", "file"),
        ] {
            assert_eq!(clean_path(given), kept.split('/').collect::<PathBuf>(), "{given:?}");
        }
        let deep = clean_path(&("a/".repeat(500) + "cuối.txt"));
        assert_eq!(deep.components().count(), DEEPEST);
        assert!(deep.ends_with("cuối.txt"));
    }

    #[test]
    fn existing_files_are_never_overwritten() {
        let temp = Temp::new("keep");
        let to = temp.0.join("a.txt");
        fs::write(&to, "cũ").unwrap();
        fs::create_dir(temp.0.join("a (2).txt")).unwrap();
        let first = receive(to.clone(), b"moi").unwrap();
        let second = receive(to.clone(), b"").unwrap();
        assert_eq!(first, temp.0.join("a (3).txt"));
        assert_eq!(second, temp.0.join("a (4).txt"));
        assert_eq!(fs::read(&to).unwrap(), "cũ".as_bytes());
        assert_eq!(fs::read(first).unwrap(), b"moi");
        assert_eq!(new_folder(&temp.0, "a.txt").unwrap(), temp.0.join("a (5).txt"));
        assert_eq!(numbered(Path::new("x.tar.gz"), 2), Path::new("x (2).tar.gz"));
    }

    #[test]
    fn a_broken_transfer_continues_where_it_stopped() {
        let temp = Temp::new("resume");
        let mut file = Incoming::new(temp.0.join("phim.mp4"), 10).unwrap();
        // Mạng đứt sau 4 byte.
        let broken = file.write(&mut &b"0123"[..], 8, &mut |_| true);
        assert!(matches!(broken, Err(Halt::Line)));
        assert_eq!((file.got, file.full()), (4, false));
        assert!(temp.names()[0].ends_with(PART), "chưa đủ thì chưa được mang tên thật");
        // Nhiều hơn đã hứa thì không nhận.
        assert!(file.write(&mut &b"4567890"[..], 7, &mut |_| true).is_err());
        file.write(&mut &b"456789"[..], 6, &mut |_| true).unwrap();
        let day = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let path = file.finish(Some(day)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"0123456789");
        assert_eq!(path.metadata().unwrap().modified().unwrap(), day);
        assert_eq!(temp.names(), ["phim.mp4"]);
        #[cfg(windows)]
        {
            let stream = format!("{}:Zone.Identifier", path.display());
            assert!(fs::read_to_string(stream).unwrap().contains("ZoneId=3"));
        }
    }

    #[test]
    fn abandoned_transfers_leave_nothing_behind() {
        let temp = Temp::new("drop");
        let mut file = Incoming::new(temp.0.join("a"), 4).unwrap();
        // Bị hủy giữa chừng.
        let stopped = file.write(&mut &b"0123"[..], 4, &mut |_| false);
        assert!(matches!(stopped, Err(Halt::Line)));
        assert_eq!(temp.names().len(), 1);
        drop(file);
        assert!(Incoming::new(temp.0.join("b"), 4).unwrap().finish(None).is_err());
        assert!(temp.names().is_empty());

        let (old, new) = (temp.0.join("a.tomopart"), temp.0.join("b.tomopart"));
        for path in [&old, &new] {
            fs::write(path, "x").unwrap();
        }
        let before = SystemTime::now() - Duration::from_secs(48 * 3600);
        File::options().write(true).open(&old).unwrap().set_modified(before).unwrap();
        sweep(&temp.0);
        assert_eq!(temp.names(), ["b.tomopart"]);
    }
}
