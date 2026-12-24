//! Âm báo: âm có sẵn được tổng hợp tại chỗ, âm tải lên nằm trong thư mục `sounds` cạnh cấu hình.

use crate::i18n::{t, tf};
use crate::widget::Sound;
use rodio::buffer::SamplesBuffer;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::f32::consts::TAU;
use std::fs::File;
use std::io::BufReader;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

const RATE: u32 = 44_100;
const PREVIEW: Duration = Duration::from_secs(10);
const MAX_BYTES: u64 = 50 << 20;
const EXTENSIONS: [&str; 5] = ["mp3", "wav", "ogg", "flac", "m4a"];
/// Tiền tố phân biệt tệp tải lên với âm có sẵn trong giá trị lưu.
const FILE: &str = "file:";
pub const OFF: &str = "off";
pub const DEFAULT: &str = "chime";

/// (giá trị lưu, nhãn)
pub const TONES: &[(&str, &str)] = &[
    (DEFAULT, "Chuông"),
    ("pulse", "Nhịp"),
    ("dawn", "Bình minh"),
    ("bell", "Chuông cổ điển"),
    ("digital", "Bíp điện tử"),
    ("drops", "Giọt nước"),
    (OFF, "Im lặng"),
];

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---------------------------------------------------------------- phát

#[derive(Default)]
pub struct Speaker {
    playing: Option<(Sound, Option<(Player, MixerDeviceSink)>)>,
}

impl Speaker {
    /// Chỉ mở thiết bị âm thanh khi thực sự cần kêu.
    pub fn set(&mut self, want: Option<Sound>) {
        if self.playing.as_ref().map(|(s, _)| s) == want.as_ref() {
            return;
        }
        self.playing = want.map(|sound| {
            let output = open(&sound, None);
            (sound, output)
        });
    }
}

fn open(sound: &Sound, limit: Option<Duration>) -> Option<(Player, MixerDeviceSink)> {
    let mut device = DeviceSinkBuilder::open_default_sink()
        .inspect_err(|e| eprintln!("không mở được loa: {e}"))
        .ok()?;
    device.log_on_drop(false);
    let player = Player::connect_new(device.mixer());
    player.set_volume(sound.volume);
    let source = source(&sound.tone)?;
    match limit {
        Some(limit) => player.append(source.take_duration(limit)),
        None => player.append(source),
    }
    Some((player, device))
}

/// Nguồn âm lặp vô hạn. Tệp bị mất hoặc hỏng thì dùng chuông mặc định, vì báo thức không được câm.
fn source(tone: &str) -> Option<Box<dyn Source + Send>> {
    if let Some(path) = file_path(tone) {
        match decode_looped(&path) {
            Ok(source) => return Some(source),
            Err(e) => eprintln!("không phát được {}: {e}", path.display()),
        }
    }
    let (mono, rate) = (NonZero::new(1)?, NonZero::new(RATE)?);
    Some(Box::new(SamplesBuffer::new(mono, rate, samples(tone)).repeat_infinite()))
}

fn decode_looped(path: &Path) -> Result<Box<dyn Source + Send>, Box<dyn std::error::Error>> {
    let file = File::open(path)?;
    let len = file.metadata()?.len();
    let decoder = Decoder::builder().with_data(BufReader::new(file)).with_byte_len(len);
    Ok(Box::new(decoder.build_looped()?))
}

fn samples(tone: &str) -> Vec<f32> {
    // (bắt đầu, tần số, độ tắt dần)
    let (length, notes): (f32, &[(f32, f32, f32)]) = match tone {
        "pulse" => (1.3, &[(0.0, 988.0, 22.0), (0.16, 988.0, 22.0), (0.32, 1319.0, 14.0)]),
        "dawn" => (
            4.0,
            &[
                (0.0, 392.0, 2.2),
                (0.45, 494.0, 2.2),
                (0.9, 587.0, 2.2),
                (1.35, 784.0, 1.8),
                (2.1, 587.0, 2.2),
                (2.55, 784.0, 1.6),
            ],
        ),
        "bell" => (
            1.6,
            &[
                (0.0, 1568.0, 16.0),
                (0.08, 1865.0, 16.0),
                (0.16, 1568.0, 16.0),
                (0.24, 1865.0, 16.0),
                (0.32, 1568.0, 16.0),
                (0.4, 1865.0, 16.0),
                (0.48, 1568.0, 16.0),
                (0.56, 1865.0, 10.0),
            ],
        ),
        "digital" => (
            1.2,
            &[
                (0.0, 2093.0, 26.0),
                (0.13, 2093.0, 26.0),
                (0.26, 2093.0, 26.0),
                (0.39, 2093.0, 26.0),
            ],
        ),
        "drops" => {
            (2.8, &[(0.0, 1175.0, 9.0), (0.3, 880.0, 9.0), (0.75, 1397.0, 9.0), (1.3, 1047.0, 8.0)])
        }
        _ => (2.2, &[(0.0, 659.0, 3.2), (0.22, 988.0, 3.0), (0.44, 1319.0, 2.8)]),
    };
    (0..(length * RATE as f32) as u32)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let sum: f32 = notes
                .iter()
                .filter(|(at, ..)| t >= *at)
                .map(|(at, hz, decay)| {
                    let t = t - at;
                    let body = (TAU * hz * t).sin() + 0.25 * (TAU * hz * 2.0 * t).sin();
                    body * (-decay * t).exp() * (t * 200.0).min(1.0)
                })
                .sum();
            // Nhỏ dần ở cuối để vòng lặp không có tiếng "tách".
            sum * 0.3 * ((length - t) * 50.0).min(1.0)
        })
        .collect()
}

// ---------------------------------------------------------------- nghe thử

enum Command {
    Play(Sound),
    Volume(f32),
    Stop,
}

static PLAYING: Mutex<Option<String>> = Mutex::new(None);

fn send(command: Command) {
    static PLAYER: OnceLock<Sender<Command>> = OnceLock::new();
    // Mở loa có thể mất vài trăm ms nên không làm ở luồng vẽ.
    let sender = PLAYER.get_or_init(|| {
        let (sender, receiver) = channel();
        std::thread::spawn(move || preview_loop(&receiver));
        sender
    });
    let _ = sender.send(command);
}

/// Nghe thử tối đa 10 giây.
pub fn play(tone: &str, volume: f32) {
    if cfg!(test) || tone == OFF {
        return stop();
    }
    let mut playing = lock(&PLAYING);
    *playing = Some(tone.to_owned());
    send(Command::Play(Sound { tone: tone.to_owned(), volume }));
}

pub fn set_volume(volume: f32) {
    if playing().is_some() {
        send(Command::Volume(volume));
    }
}

pub fn stop() {
    if lock(&PLAYING).take().is_some() {
        send(Command::Stop);
    }
}

pub fn playing() -> Option<String> {
    lock(&PLAYING).clone()
}

fn preview_loop(commands: &Receiver<Command>) {
    let mut output: Option<(Player, MixerDeviceSink)> = None;
    loop {
        let next = if output.is_some() {
            commands.recv_timeout(Duration::from_millis(150))
        } else {
            commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match next {
            Ok(Command::Play(sound)) => {
                output = None;
                output = open(&sound, Some(PREVIEW)).or(output);
            }
            Ok(Command::Volume(v)) => {
                if let Some((player, _)) = &output {
                    player.set_volume(v);
                }
            }
            Ok(Command::Stop) => output = None,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if output.as_ref().is_none_or(|(player, _)| player.empty()) {
            output = None;
            let mut playing = lock(&PLAYING);
            // Lệnh mới có thể vừa được gửi; `play` giữ khóa này khi gửi nên kiểm tra ở đây là đủ.
            match commands.try_recv() {
                Ok(Command::Play(sound)) => {
                    drop(playing);
                    output = open(&sound, Some(PREVIEW));
                }
                _ => *playing = None,
            }
        }
    }
}

// ---------------------------------------------------------------- âm tải lên

#[derive(Default)]
struct Library {
    loaded: bool,
    files: Vec<String>,
    busy: bool,
    error: Option<String>,
    added: Option<String>,
}

static LIBRARY: Mutex<Library> =
    Mutex::new(Library { loaded: false, files: Vec::new(), busy: false, error: None, added: None });

fn folder() -> PathBuf {
    crate::config::path().with_file_name("sounds")
}

/// Chỉ nhận tên tệp, để giá trị sửa tay không trỏ ra ngoài thư mục.
fn file_path(tone: &str) -> Option<PathBuf> {
    let name = Path::new(tone.strip_prefix(FILE)?).file_name()?;
    Some(folder().join(name))
}

fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|known| known.eq_ignore_ascii_case(e)))
}

fn scan(folder: &Path) -> Vec<String> {
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file() && supported(&e.path()))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    files.sort_by_key(|name| name.to_lowercase());
    files
}

fn library() -> MutexGuard<'static, Library> {
    let mut library = lock(&LIBRARY);
    if !library.loaded {
        library.files = scan(&folder());
        library.loaded = true;
    }
    library
}

/// Âm đã tải lên: (giá trị lưu, nhãn).
pub fn files() -> Vec<(String, String)> {
    library().files.iter().map(|name| (format!("{FILE}{name}"), stem(name))).collect()
}

fn stem(name: &str) -> String {
    Path::new(name).file_stem().map_or_else(|| name.into(), |s| s.to_string_lossy().into_owned())
}

pub fn label(tone: &str) -> String {
    if let Some((_, label)) = TONES.iter().find(|(value, _)| *value == tone) {
        return t(label).to_owned();
    }
    match tone.strip_prefix(FILE) {
        Some(name) if library().files.iter().any(|f| f == name) => stem(name),
        _ => t("Chuông (thiếu tệp)").to_owned(),
    }
}

pub fn busy() -> bool {
    lock(&LIBRARY).busy
}

pub fn error() -> Option<String> {
    lock(&LIBRARY).error.clone()
}

/// Âm vừa tải lên xong, để tự chọn nó.
pub fn take_added() -> Option<String> {
    lock(&LIBRARY).added.take()
}

/// Mở hộp thoại chọn tệp ở luồng riêng, rồi chép các tệp hợp lệ vào thư viện.
pub fn upload(ctx: &eframe::egui::Context) {
    {
        let mut library = library();
        if library.busy {
            return;
        }
        library.busy = true;
        library.error = None;
    }
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let picked = rfd::FileDialog::new()
            .set_title(t("Chọn âm báo"))
            .add_filter(t("Âm thanh"), &EXTENSIONS)
            .pick_files()
            .unwrap_or_default();
        let folder = folder();
        let mut problems = Vec::new();
        let mut added = None;
        for path in picked {
            match import(&folder, &path) {
                Ok(name) => added = Some(format!("{FILE}{name}")),
                Err(e) => problems.push(e),
            }
        }
        let mut library = lock(&LIBRARY);
        library.files = scan(&folder);
        library.busy = false;
        library.added = added;
        library.error = (!problems.is_empty()).then(|| problems.join("\n"));
        drop(library);
        ctx.request_repaint();
    });
}

fn import(folder: &Path, path: &Path) -> Result<String, String> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("tệp").to_owned();
    let fail = |why: &str| format!("{name}: {why}");
    let file = File::open(path).map_err(|_| fail(t("không mở được tệp")))?;
    if file.metadata().is_ok_and(|m| m.len() > MAX_BYTES) {
        return Err(fail(t("tệp lớn hơn 50 MB")));
    }
    // Đọc thử mẫu đầu tiên: tệp rỗng sẽ lặp mãi mà không có tiếng.
    let playable = supported(path) && Decoder::try_from(file).is_ok_and(|mut d| d.next().is_some());
    if !playable {
        return Err(fail(t("không đọc được âm thanh")));
    }
    std::fs::create_dir_all(folder).map_err(|_| fail(t("không tạo được thư mục lưu")))?;
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    let free = (1..)
        .map(|n| if n == 1 { name.clone() } else { format!("{} ({n}).{extension}", stem(&name)) })
        .find(|candidate| !folder.join(candidate).exists())
        .unwrap_or_else(|| name.clone());
    std::fs::copy(path, folder.join(&free)).map_err(|_| fail(t("không chép được tệp")))?;
    Ok(free)
}

/// Xóa bản sao của app; tệp gốc không bị ảnh hưởng.
pub fn remove(tone: &str) {
    if playing().as_deref() == Some(tone) {
        stop();
    }
    let Some(path) = file_path(tone) else { return };
    let result = std::fs::remove_file(&path);
    let mut library = library();
    library.files = scan(&folder());
    library.error = result.err().map(|e| tf("Không xóa được tệp: {}", e));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_do_not_clip_and_loop_cleanly() {
        for (tone, _) in TONES.iter().filter(|(t, _)| *t != OFF) {
            let s = samples(tone);
            assert!(s.iter().all(|x| x.abs() <= 1.0), "{tone}");
            assert!(s[0].abs() < 0.01 && s[s.len() - 1].abs() < 0.01, "{tone}");
        }
    }

    fn wav(samples: &[i16]) -> Vec<u8> {
        let bytes = samples.len() as u32 * 2;
        let mut out = b"RIFF".to_vec();
        out.extend((36 + bytes).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend([1, 0, 1, 0]);
        out.extend(8000u32.to_le_bytes());
        out.extend(16000u32.to_le_bytes());
        out.extend([2, 0, 16, 0]);
        out.extend(b"data");
        out.extend(bytes.to_le_bytes());
        out.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        out
    }

    #[test]
    fn uploads_are_checked_copied_and_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("tomo-sounds-{}", std::process::id()));
        let store = dir.join("store");
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("Gà gáy.wav");
        std::fs::write(&good, wav(&[9000; 4000])).unwrap();
        assert_eq!(import(&store, &good).unwrap(), "Gà gáy.wav");
        assert_eq!(import(&store, &good).unwrap(), "Gà gáy (2).wav");

        let bad = dir.join("giả.mp3");
        std::fs::write(&bad, "không phải âm thanh").unwrap();
        assert!(import(&store, &bad).unwrap_err().contains("giả.mp3"));
        let empty = dir.join("rỗng.wav");
        std::fs::write(&empty, wav(&[])).unwrap();
        assert!(import(&store, &empty).is_err());
        assert_eq!(scan(&store).len(), 2);

        // Lặp quá cuối tệp vẫn có tiếng.
        let mut looped = decode_looped(&store.join("Gà gáy.wav")).unwrap();
        assert!(looped.nth(9000).is_some_and(|x| x > 0.1));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_files_fall_back_to_the_chime() {
        assert_eq!(label("file:không có.mp3"), "Chuông (thiếu tệp)");
        assert!(source("file:không có.mp3").is_some());
        assert_eq!(file_path(r"file:..\..\a.mp3").unwrap(), folder().join("a.mp3"));
    }
}
