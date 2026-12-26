//! Bài đang phát trên máy: đọc và điều khiển qua bảng media của hệ thống.
//!
//! Một luồng riêng lo việc này cho cả app, vì lời gọi tới app khác có thể treo.

use eframe::egui::{Color32, ColorImage, ecolor::Hsva};
use image::{Rgb, Rgb32FImage, imageops, imageops::FilterType};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};

#[cfg(target_os = "linux")]
mod mpris;
#[cfg(windows)]
pub(super) mod windows;

#[cfg(target_os = "linux")]
use self::mpris::{Memory, open};
#[cfg(windows)]
use self::windows::{Memory, open};

const EVERY: Duration = Duration::from_millis(400);
/// Không widget nào hỏi tới trong chừng này thì thôi đọc.
const IDLE: Duration = Duration::from_secs(5);
/// Trình duyệt thường gửi ảnh bìa sau tên bài một lúc.
const COVER_WAIT: Duration = Duration::from_secs(6);
const MAX_COVER: u64 = 16 << 20;
/// Bìa lớn trên màn hình nét chiếm cỡ này.
const COVER_SIDE: u32 = 640;
/// Trình duyệt trên Windows chỉ đưa ảnh cạnh khoảng 80 đến 150 điểm. Ảnh nhỏ hơn chừng này có thêm
/// bản phóng to.
const SMALL_COVER: usize = 400;
const LARGE_COVER: u32 = 512;

const LIMIT: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
}

/// Ảnh bìa vuông, thu nhỏ nếu quá lớn.
pub struct Cover {
    pub image: ColorImage,
    /// Bản phóng to đã làm mịn khi `image` quá nhỏ. Để card đồ họa kéo giãn thì ảnh vỡ ô.
    pub large: Option<ColorImage>,
    /// Màu nổi nhất trong ảnh.
    pub color: Color32,
}

impl Cover {
    pub fn new(image: ColorImage) -> Self {
        let color = main_color(&image);
        Self { large: (image.width() < SMALL_COVER).then(|| enlarge(&image)), image, color }
    }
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

/// Mốc thời gian app gửi: (vị trí, giờ ghi), theo giây.
type Mark = (f64, Option<SystemTime>);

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
        // App không ghi giờ thì Windows trả về năm 1601, còn MPRIS không có giờ.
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

/// Bài đang đọc và ảnh bìa của nó.
#[derive(Default)]
struct Current {
    track: Track,
    cover: Option<Arc<Cover>>,
    /// Lúc bài này xuất hiện.
    since: Option<Instant>,
    cover_bytes: Vec<u8>,
}

impl Current {
    /// Trả về `true` nếu là bài mới.
    fn set(&mut self, track: &Track) -> bool {
        let new = *track != self.track || self.since.is_none();
        if new {
            *self = Self { track: track.clone(), since: Some(Instant::now()), ..Self::default() };
        }
        new
    }

    /// Đọc lại ảnh trong vài giây đầu: có app gửi ảnh của bài trước rồi mới thay.
    fn wants_cover(&self) -> bool {
        self.since.is_some_and(|at| at.elapsed() < COVER_WAIT)
    }

    fn set_cover(&mut self, bytes: Vec<u8>) {
        if bytes.is_empty() || bytes == self.cover_bytes {
            return;
        }
        self.cover = decode(&bytes).map(|image| Arc::new(Cover::new(image)));
        self.cover_bytes = bytes;
    }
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

/// Phóng to mà không vỡ: nội suy bậc ba, vuốt các cạnh răng cưa, rồi làm nét trong phạm vi màu của
/// các điểm gốc lân cận để cạnh rõ hơn mà không có quầng.
fn enlarge(image: &ColorImage) -> ColorImage {
    const SIDE: u32 = LARGE_COVER;
    let [w, h] = image.resolution();
    if w == 0 || h == 0 {
        return image.clone();
    }
    let source = Rgb32FImage::from_fn(w as u32, h as u32, |x, y| {
        let p = image.pixels()[y as usize * w + x as usize];
        // Ảnh số thực của crate `image` chỉ giữ giá trị từ 0 đến 1.
        Rgb([p.r(), p.g(), p.b()].map(|part| f32::from(part) / 255.))
    });
    // Màu nhỏ nhất và lớn nhất quanh mỗi điểm gốc.
    let around = |pick: fn(f32, f32) -> f32| {
        Rgb32FImage::from_fn(w as u32, h as u32, |x, y| {
            let mut found = *source.get_pixel(x, y);
            for y in y.saturating_sub(1)..=(y + 1).min(h as u32 - 1) {
                for x in x.saturating_sub(1)..=(x + 1).min(w as u32 - 1) {
                    let near = source.get_pixel(x, y);
                    for (a, b) in found.0.iter_mut().zip(near.0) {
                        *a = pick(*a, b);
                    }
                }
            }
            found
        })
    };
    let grow = |image: &Rgb32FImage, filter| imageops::resize(image, SIDE, SIDE, filter);
    let half = imageops::resize(&source, SIDE / 2, SIDE / 2, FilterType::CatmullRom);
    let (low, high) = (around(f32::min), around(f32::max));
    let (low, high) = (grow(&low, FilterType::Triangle), grow(&high, FilterType::Triangle));
    let smooth = grow(&comb(half, 10), FilterType::CatmullRom);
    // Ảnh chỉ vài điểm thì có làm nét cũng vô ích, mà bán kính lớn lại rất chậm.
    let soft = imageops::blur(&smooth, (SIDE as f32 / w as f32 * 0.6).min(6.));
    let pixels = smooth.pixels().zip(soft.pixels()).zip(low.pixels().zip(high.pixels()));
    let pixels = pixels.map(|((c, soft), (low, high))| {
        let part = |i: usize| {
            let sharp = c.0[i] + 1.1 * (c.0[i] - soft.0[i]);
            (sharp.clamp(low.0[i], high.0[i].max(low.0[i])) * 255.).round() as u8
        };
        Color32::from_rgb(part(0), part(1), part(2))
    });
    ColorImage::new([SIDE as usize; 2], pixels.collect())
}

/// Làm mượt dọc theo cạnh chứ không cắt ngang cạnh, nên bậc thang mất đi mà cạnh vẫn rõ.
fn comb(mut image: Rgb32FImage, rounds: usize) -> Rgb32FImage {
    let (w, h) = image.dimensions();
    let (w, h) = (w as usize, h as usize);
    for _ in 0..rounds {
        let old = image.clone();
        let old = old.as_raw();
        for (i, new) in image.iter_mut().enumerate() {
            let (x, y, part) = (i / 3 % w, i / 3 / w, i % 3);
            let (left, right) = (x.saturating_sub(1), (x + 1).min(w - 1));
            let (up, down) = (y.saturating_sub(1), (y + 1).min(h - 1));
            let at = |x: usize, y: usize| old[(y * w + x) * 3 + part];
            let c = at(x, y);
            let (dx, dy) = ((at(right, y) - at(left, y)) / 2., (at(x, down) - at(x, up)) / 2.);
            let xx = at(right, y) + at(left, y) - 2. * c;
            let yy = at(x, down) + at(x, up) - 2. * c;
            let xy = (at(right, down) + at(left, up) - at(right, up) - at(left, down)) / 4.;
            // Độ cong của đường đồng màu đi qua điểm này.
            let bend = xx * dy * dy - 2. * xy * dx * dy + yy * dx * dx;
            *new = (c + 0.22 * bend / (dx * dx + dy * dy + 1e-5)).clamp(0., 1.);
        }
    }
    image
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
        assert_eq!(decode(bytes.get_ref()).unwrap().resolution(), [450, 450]);
        assert!(decode(b"hong").is_none());
    }

    #[test]
    fn small_covers_grow_without_blocks_or_halos() {
        // Cạnh đứng giữa hai màu.
        let half = |i: usize| Color32::from_gray(if i % 80 < 40 { 60 } else { 180 });
        let cover = Cover::new(ColorImage::new([80, 80], (0..80 * 80).map(half).collect()));
        let large = cover.large.unwrap();
        let side = large.width();
        assert_eq!(large.resolution(), [LARGE_COVER as usize; 2]);
        let row: Vec<i32> = large.pixels()[..side].iter().map(|p| p.r().into()).collect();
        // Sáng dần, không bậc nào lớn, và không vượt khỏi hai màu gốc. Cho lệch một chút do làm tròn.
        assert!(row.windows(2).all(|p| (-2..40).contains(&(p[1] - p[0]))), "{row:?}");
        assert!(row.iter().all(|x| (60..=180).contains(x)), "{row:?}");
        assert_eq!((row[0], row[side - 1]), (60, 180));
        // Ảnh đủ lớn thì giữ nguyên.
        let big = ColorImage::filled([SMALL_COVER; 2], Color32::RED);
        assert!(Cover::new(big).large.is_none());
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
