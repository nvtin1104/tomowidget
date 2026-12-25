//! Bài đang phát trên Windows: đọc và điều khiển qua bảng media của hệ thống.
//!
//! Một luồng riêng lo việc này cho cả app, vì lời gọi tới app khác có thể treo.

use eframe::egui::{Color32, ColorImage, ecolor::Hsva};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Storage::Streams::DataReader;
use windows::core::Error;

const EVERY: Duration = Duration::from_millis(400);
/// Không widget nào hỏi tới trong chừng này thì thôi đọc.
const IDLE: Duration = Duration::from_secs(5);
/// Trình duyệt thường gửi ảnh bìa sau tên bài một lúc.
const COVER_WAIT: Duration = Duration::from_secs(6);
const MAX_COVER: u64 = 16 << 20;
const COVER_SIDE: u32 = 256;

/// Đợi một thao tác bất đồng bộ của WinRT, quá hạn thì hủy.
macro_rules! wait {
    ($operation:expr, $limit:expr) => {{
        let operation = $operation?;
        let start = std::time::Instant::now();
        loop {
            // 0 là đang chạy; xong hay lỗi thì `GetResults` nói rõ.
            if operation.Status()?.0 != 0 {
                break operation.GetResults();
            }
            if start.elapsed() > $limit {
                let _ = operation.Cancel();
                // ERROR_TIMEOUT
                break Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                    0x8007_05B4_u32 as i32,
                )));
            }
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    }};
}
pub(super) use wait;

const LIMIT: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
}

/// Ảnh bìa vuông đã thu nhỏ.
pub struct Cover {
    pub image: Arc<ColorImage>,
    /// Màu nổi nhất trong ảnh.
    pub color: Color32,
}

#[derive(Clone)]
pub struct Playing {
    pub track: Track,
    pub cover: Option<Arc<Cover>>,
    pub playing: bool,
    pub can_toggle: bool,
    pub can_next: bool,
    pub can_back: bool,
    pub can_seek: bool,
    /// Giây; `None` nếu app không báo, chẳng hạn khi phát trực tiếp.
    pub length: Option<f64>,
    pub rate: f64,
    /// Vị trí tại thời điểm `read`.
    pub at: f64,
    pub read: Instant,
}

impl Playing {
    pub fn position(&self, now: Instant) -> f64 {
        let run = if self.playing {
            now.saturating_duration_since(self.read).as_secs_f64() * self.rate
        } else {
            0.
        };
        (self.at + run).clamp(0., self.length.unwrap_or(f64::MAX))
    }

    /// Không khác gì về mặt hiển thị, ngoài việc thời gian trôi.
    fn continues(&self, new: &Self) -> bool {
        let cover = match (&self.cover, &new.cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        let flags = |p: &Self| (p.playing, p.can_toggle, p.can_next, p.can_back, p.can_seek);
        cover
            && self.track == new.track
            && flags(self) == flags(new)
            && self.length == new.length
            && (self.position(new.read) - new.at).abs() < 0.7
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Play,
    Pause,
    Next,
    Back,
    Seek(f64),
}

#[derive(Default)]
struct Slot {
    now: Option<Arc<Playing>>,
    version: u64,
    wanted: Option<Instant>,
}

static SLOT: Mutex<Slot> = Mutex::new(Slot { now: None, version: 0, wanted: None });

fn slot() -> MutexGuard<'static, Slot> {
    SLOT.lock().unwrap_or_else(PoisonError::into_inner)
}

fn sender() -> &'static Sender<Command> {
    static SENDER: OnceLock<Sender<Command>> = OnceLock::new();
    SENDER.get_or_init(|| {
        let (sender, receiver) = channel();
        if !cfg!(test) {
            std::thread::spawn(move || work(&receiver));
        }
        sender
    })
}

/// Báo là có widget đang theo dõi. Trả về bài hiện tại và số phiên bản, đổi khi cần vẽ lại.
pub fn watch() -> (Option<Arc<Playing>>, u64) {
    sender();
    let mut slot = slot();
    slot.wanted = Some(Instant::now());
    (slot.now.clone(), slot.version)
}

pub fn send(command: Command) {
    #[cfg(test)]
    tests::SENT.with_borrow_mut(|sent| sent.push(command));
    if let Command::Seek(to) = command {
        // Hiện ngay chỗ mới, khỏi đợi app kia trả lời.
        let mut slot = slot();
        if let Some(now) = &slot.now {
            let moved = Playing { at: to, read: Instant::now(), ..Playing::clone(now) };
            slot.now = Some(Arc::new(moved));
            slot.version += 1;
        }
    }
    let _ = sender().send(command);
}

fn work(commands: &Receiver<Command>) {
    let mut manager = None;
    let mut memory = Memory::default();
    loop {
        match commands.recv_timeout(EVERY) {
            Ok(command) => {
                if let Err(e) = memory.run(command) {
                    eprintln!("không điều khiển được trình phát: {e}");
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if slot().wanted.is_none_or(|at| at.elapsed() > IDLE) {
            memory = Memory::default();
            continue;
        }
        if manager.is_none() {
            manager = open().inspect_err(|e| eprintln!("không đọc được bảng media: {e}")).ok();
        }
        // Lỗi ở đây thường là app vừa đóng; lượt sau sẽ thấy phiên khác.
        let new = manager.as_ref().and_then(|m| memory.read(m).ok().flatten()).map(Arc::new);
        let mut slot = slot();
        let same = match (&slot.now, &new) {
            (Some(old), Some(new)) => old.continues(new),
            (old, new) => old.is_none() && new.is_none(),
        };
        slot.now = new;
        if !same {
            slot.version += 1;
        }
    }
}

fn open() -> Result<Manager, Error> {
    wait!(Manager::RequestAsync(), LIMIT)
}

fn is_playing(session: &Session) -> bool {
    session
        .GetPlaybackInfo()
        .and_then(|i| i.PlaybackStatus())
        .is_ok_and(|s| s == PlaybackStatus::Playing)
}

/// Phiên hệ thống đang chọn, trừ khi nó im còn phiên khác đang phát.
fn pick(manager: &Manager) -> Option<Session> {
    let current = manager.GetCurrentSession().ok();
    if current.as_ref().is_some_and(is_playing) {
        return current;
    }
    let all = manager.GetSessions().ok()?;
    let count = all.Size().unwrap_or(0);
    (0..count).filter_map(|i| all.GetAt(i).ok()).find(is_playing).or(current)
}

/// Mốc thời gian app gửi: (vị trí, giờ ghi), theo giây.
type Mark = (f64, Option<SystemTime>);

/// Những gì cần nhớ giữa các lượt đọc.
#[derive(Default)]
struct Memory {
    session: Option<Session>,
    track: Track,
    cover: Option<Arc<Cover>>,
    /// Lúc bài này xuất hiện.
    since: Option<Instant>,
    cover_bytes: Vec<u8>,
    clock: Clock,
}

/// Suy ra vị trí hiện tại, vì nhiều app chỉ báo vị trí vài giây hoặc vài phút một lần.
#[derive(Default)]
struct Clock {
    mark: Option<Mark>,
    /// Lúc thấy mốc này lần đầu.
    seen: Option<Instant>,
    /// Lúc bắt đầu phát lại mà app không gửi mốc mới.
    resumed: Option<Instant>,
    playing: bool,
    /// Vừa tua tới đây, app chưa kịp báo mốc mới.
    sought: Option<(f64, Instant)>,
}

impl Clock {
    fn position(
        &mut self,
        mark: Mark,
        playing: bool,
        rate: f64,
        now: Instant,
        wall: SystemTime,
    ) -> f64 {
        if self.mark != Some(mark) {
            self.sought = None;
            // Mốc mới thì tính theo mốc; lần phát lại trước đó không còn ý nghĩa.
            (self.mark, self.seen, self.resumed) = (Some(mark), Some(now), None);
        } else if playing && !self.playing {
            self.resumed = Some(now);
        }
        self.playing = playing;
        let since = |at: Instant| now.saturating_duration_since(at).as_secs_f64();
        if let Some((to, at)) = self.sought {
            if since(at) < 2. {
                return to + if playing { since(at) * rate } else { 0. };
            }
            self.sought = None;
        }
        if !playing {
            return mark.0;
        }
        // App không ghi giờ thì Windows trả về năm 1601.
        let written = mark
            .1
            .and_then(|at| wall.duration_since(at).ok())
            .map(|d| d.as_secs_f64())
            .filter(|s| *s < 86400.);
        let mut run = written.unwrap_or_else(|| self.seen.map_or(0., since));
        if let Some(at) = self.resumed {
            run = run.min(since(at));
        }
        mark.0 + run * rate
    }
}

impl Memory {
    fn run(&mut self, command: Command) -> Result<(), Error> {
        let Some(session) = &self.session else { return Ok(()) };
        let done = match command {
            Command::Play => wait!(session.TryPlayAsync(), LIMIT),
            Command::Pause => wait!(session.TryPauseAsync(), LIMIT),
            Command::Next => wait!(session.TrySkipNextAsync(), LIMIT),
            Command::Back => wait!(session.TrySkipPreviousAsync(), LIMIT),
            Command::Seek(to) => {
                let start = seconds(session.GetTimelineProperties()?.StartTime()?);
                let ticks = ((start + to) * 1e7) as i64;
                let done = wait!(session.TryChangePlaybackPositionAsync(ticks), LIMIT);
                if matches!(done, Ok(true)) {
                    self.clock.sought = Some((to, Instant::now()));
                }
                done
            }
        }?;
        if !done {
            eprintln!("trình phát từ chối {command:?}");
        }
        Ok(())
    }

    fn read(&mut self, manager: &Manager) -> Result<Option<Playing>, Error> {
        self.session = pick(manager);
        let Some(session) = self.session.clone() else {
            *self = Self::default();
            return Ok(None);
        };
        let properties = wait!(session.TryGetMediaPropertiesAsync(), LIMIT)?;
        let text = |s: Result<windows::core::HSTRING, Error>| {
            s.map(|s| s.to_string_lossy().trim().to_owned()).unwrap_or_default()
        };
        let mut artist = text(properties.Artist());
        if artist.is_empty() {
            artist = text(properties.AlbumArtist());
        }
        let track =
            Track { title: text(properties.Title()), artist, album: text(properties.AlbumTitle()) };
        if track.title.is_empty() && track.artist.is_empty() {
            return Ok(None);
        }
        if track != self.track || self.since.is_none() {
            self.track = track.clone();
            self.since = Some(Instant::now());
            self.cover = None;
            self.cover_bytes.clear();
        }
        if self.since.is_some_and(|at| at.elapsed() < COVER_WAIT) {
            self.read_cover(&properties);
        }

        let info = session.GetPlaybackInfo()?;
        let playing = info.PlaybackStatus()? == PlaybackStatus::Playing;
        let rate = info.PlaybackRate().and_then(|r| r.Value()).unwrap_or(1.);
        let rate = if rate > 0. { rate } else { 1. };
        let controls = info.Controls()?;
        let timeline = session.GetTimelineProperties()?;
        let start = timeline.StartTime().map_or(0., seconds);
        let length = timeline.EndTime().map_or(0., seconds) - start;
        let length = (length > 0.5).then_some(length);
        let mark = (
            timeline.Position().map_or(0., seconds) - start,
            timeline.LastUpdatedTime().ok().and_then(|t| SystemTime::try_from(t).ok()),
        );
        let read = Instant::now();
        let at = self.clock.position(mark, playing, rate, read, SystemTime::now());
        let on = |flag: Result<bool, Error>| flag.unwrap_or(false);
        Ok(Some(Playing {
            track,
            cover: self.cover.clone(),
            playing,
            can_toggle: on(controls.IsPlayPauseToggleEnabled())
                || on(if playing { controls.IsPauseEnabled() } else { controls.IsPlayEnabled() }),
            can_next: on(controls.IsNextEnabled()),
            can_back: on(controls.IsPreviousEnabled()),
            can_seek: length.is_some() && on(controls.IsPlaybackPositionEnabled()),
            length,
            rate,
            at: at.clamp(0., length.unwrap_or(f64::MAX)),
            read,
        }))
    }

    /// Đọc lại ảnh trong vài giây đầu: có app gửi ảnh của bài trước rồi mới thay.
    fn read_cover(&mut self, properties: &Properties) {
        let Ok(bytes) = cover_bytes(properties) else { return };
        if bytes.is_empty() || bytes == self.cover_bytes {
            return;
        }
        self.cover = decode(&bytes).map(|image| {
            let color = main_color(&image);
            Arc::new(Cover { image: Arc::new(image), color })
        });
        self.cover_bytes = bytes;
    }
}

fn cover_bytes(properties: &Properties) -> Result<Vec<u8>, Error> {
    let stream = wait!(properties.Thumbnail()?.OpenReadAsync(), LIMIT)?;
    let size = stream.Size()?;
    if size > MAX_COVER {
        return Ok(Vec::new());
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let got = wait!(reader.LoadAsync(size as u32), LIMIT)?;
    let mut bytes = vec![0; got as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

/// Cắt phần vuông ở giữa rồi thu nhỏ.
fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let image = image::load_from_memory(bytes).ok()?;
    let side = image.width().min(image.height());
    let (x, y) = ((image.width() - side) / 2, (image.height() - side) / 2);
    let mut square = image.crop_imm(x, y, side, side);
    if side > COVER_SIDE {
        square = square.thumbnail_exact(COVER_SIDE, COVER_SIDE);
    }
    let square = square.to_rgba8();
    let size = [square.width() as usize, square.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, &square))
}

/// Màu nổi nhất: gom điểm ảnh theo sắc, điểm càng tươi và sáng càng nặng. Ảnh xám cho màu xám.
fn main_color(image: &ColorImage) -> Color32 {
    const HUES: usize = 12;
    // Mỗi nhóm: tổng trọng số và tổng màu đã nhân trọng số.
    let mut groups = [[0_f32; 4]; HUES + 1];
    for p in image.pixels() {
        let hsv = Hsva::from(*p);
        let vivid = hsv.s * hsv.v;
        let (group, weight) = if vivid > 0.15 {
            ((hsv.h * HUES as f32) as usize % HUES, vivid * vivid)
        } else {
            // Vùng xám chỉ thắng khi gần như không có màu nào.
            (HUES, 0.0005 + 0.002 * hsv.v)
        };
        let color = [1., p.r().into(), p.g().into(), p.b().into()];
        for (sum, part) in groups[group].iter_mut().zip(color) {
            *sum += part * weight;
        }
    }
    let [weight, r, g, b] = groups.into_iter().max_by(|a, b| a[0].total_cmp(&b[0])).unwrap();
    if weight <= 0. {
        return Color32::GRAY;
    }
    let [r, g, b] = [r, g, b].map(|sum| (sum / weight).round() as u8);
    Color32::from_rgb(r, g, b)
}

fn seconds(span: impl TryInto<Duration>) -> f64 {
    span.try_into().map_or(0., |d| d.as_secs_f64())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    thread_local! {
        pub static SENT: std::cell::RefCell<Vec<Command>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    pub fn playing(at: f64, length: Option<f64>) -> Playing {
        Playing {
            track: Track { title: "Bài".into(), artist: "Ca sĩ".into(), album: String::new() },
            cover: None,
            playing: true,
            can_toggle: true,
            can_next: true,
            can_back: true,
            can_seek: length.is_some(),
            length,
            rate: 1.,
            at,
            read: Instant::now(),
        }
    }

    #[test]
    fn position_runs_while_playing_and_stops_at_the_end() {
        let mut p = playing(10., Some(12.));
        let later = |s| p.read + Duration::from_secs(s);
        assert_eq!(p.position(later(1)), 11.);
        assert_eq!(p.position(later(9)), 12.);
        let after = later(9);
        p.playing = false;
        assert_eq!(p.position(after), 10.);
        assert_eq!(playing(-3., None).position(Instant::now()).floor(), 0.);
    }

    #[test]
    fn only_visible_changes_count() {
        let old = playing(10., Some(100.));
        let step =
            |s: f64, at| Playing { read: old.read + Duration::from_secs_f64(s), at, ..old.clone() };
        assert!(old.continues(&step(5., 15.2)));
        assert!(!old.continues(&step(5., 40.)), "đã tua");
        assert!(!old.continues(&Playing { playing: false, ..step(5., 15.) }));
    }

    #[test]
    fn clock_fills_the_gaps_between_reports() {
        let (start, wall) = (Instant::now(), SystemTime::now());
        let mut clock = Clock::default();
        let mut at = |mark: Mark, playing, s: u64| {
            let gone = Duration::from_secs(s);
            clock.position(mark, playing, 1., start + gone, wall + gone).round()
        };
        // App ghi giờ: mốc cũ 5 giây vẫn ra đúng chỗ ngay lần đọc đầu.
        let old = (30., Some(wall - Duration::from_secs(5)));
        assert_eq!(at(old, true, 0), 35.);
        assert_eq!(at(old, true, 10), 45.);
        // Phát lại mà không có mốc mới thì không tính quãng đang dừng.
        let paused = (45., Some(wall + Duration::from_secs(10)));
        assert_eq!(at(paused, false, 60), 45.);
        assert_eq!(at(paused, true, 100), 45.);
        assert_eq!(at(paused, true, 103), 48.);
        // App không ghi giờ: đếm từ lúc thấy mốc.
        assert_eq!(at((7., None), true, 200), 7.);
        assert_eq!(at((7., None), true, 204), 11.);
    }

    #[test]
    fn a_seek_holds_until_the_app_reports_it() {
        let (start, wall) = (Instant::now(), SystemTime::now());
        let mut clock = Clock::default();
        let old = (10., Some(wall));
        clock.position(old, true, 1., start, wall);
        clock.sought = Some((90., start));
        let second = Duration::from_secs(1);
        assert_eq!(clock.position(old, true, 1., start + second, wall + second).round(), 91.);
        // App không nhận thì quay về vị trí thật.
        let late = second * 3;
        assert_eq!(clock.position(old, true, 1., start + late, wall + late).round(), 13.);
    }

    #[test]
    fn covers_become_small_squares() {
        let wide = image::DynamicImage::new_rgb8(800, 450);
        let mut bytes = std::io::Cursor::new(Vec::new());
        wide.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        assert_eq!(decode(bytes.get_ref()).unwrap().resolution(), [256, 256]);
        assert!(decode(b"hong").is_none());
    }

    #[test]
    fn the_most_vivid_color_wins() {
        let picture = |parts: &[(usize, Color32)]| {
            let pixels: Vec<_> = parts.iter().flat_map(|(n, c)| vec![*c; *n]).collect();
            main_color(&ColorImage::new([pixels.len(), 1], pixels))
        };
        let (red, gray) = (Color32::from_rgb(220, 30, 40), Color32::from_gray(120));
        assert_eq!(picture(&[(80, gray), (15, red), (5, Color32::BLUE)]), red);
        assert_eq!(picture(&[(10, gray)]), gray);
        assert_eq!(picture(&[]), Color32::GRAY);
    }

    /// Tạm dừng, phát lại và tua bài đang mở: `cargo test real_control -- --ignored --nocapture`
    #[test]
    #[ignore = "điều khiển trình phát thật trên máy"]
    fn real_control() {
        let manager = open().unwrap();
        let mut memory = Memory::default();
        let first = memory.read(&manager).unwrap().expect("cần có bài đang phát");
        let mut after = |command, wait| {
            memory.run(command).unwrap();
            std::thread::sleep(Duration::from_secs(wait));
            let p = memory.read(&manager).unwrap().unwrap();
            println!("{command:?}: playing={} at={:.1}/{:?}", p.playing, p.at, p.length);
            p
        };
        assert!(!after(Command::Pause, 8).playing);
        assert!(after(Command::Play, 1).playing);
        let to = first.length.unwrap() / 2.;
        assert!((after(Command::Seek(to), 3).at - to - 3.).abs() < 1.5);
        assert_ne!(after(Command::Next, 4).track, first.track);
    }

    /// `cargo test real_session -- --ignored --nocapture`
    #[test]
    #[ignore = "đọc bài đang phát thật trên máy"]
    fn real_session() {
        let manager = open().unwrap();
        let mut memory = Memory::default();
        for _ in 0..4 {
            match memory.read(&manager).unwrap() {
                Some(p) => println!(
                    "{:?} playing={} at={:.1}/{:?} seek={} next={} cover={:?}",
                    p.track,
                    p.playing,
                    p.at,
                    p.length,
                    p.can_seek,
                    p.can_next,
                    p.cover.map(|c| (c.image.resolution(), c.color))
                ),
                None => println!("không có bài nào"),
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}
