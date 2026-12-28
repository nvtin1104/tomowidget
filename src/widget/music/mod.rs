//! Trình phát nhạc: hiện và điều khiển bài đang phát trong app khác, kèm sóng nhạc và lời.

mod art;
mod backdrop;
mod bar;
mod lyrics;
pub(super) mod motion;
mod session;
mod settings;
mod spectrum;
mod tape;
mod wave;
pub mod web;

use super::settings_button;
use super::{Cx, Manifest, SettingGroup, Template, Tick, Values, Widget};
use crate::i18n::t;
use crate::theme::{self, Icon};
use eframe::egui::{
    Align, Align2, Color32, Galley, Painter, Pos2, Rangef, Rect, Sense, TextFormat, Ui, Vec2, pos2,
    text::{LayoutJob, TextWrapping},
    vec2,
};
use lyrics::{Lookup, Lyrics};
use motion::{Beat, Change, Drift};
use serde_json::Value;
use session::{Command, Cover, Playing, Track};
pub use settings::{offered, relevant};
use std::f32::consts::TAU;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const PAD: Vec2 = vec2(16., 14.);
const HEADER: f32 = 48.;
const CONTROLS: f32 = 32.;
const GAP: f32 = 10.;
/// Chiều cao tên bài và ca sĩ khi đứng dưới hình.
const TITLE: f32 = 40.;
/// Chiều cao phần chữ của bố cục tối giản: ca sĩ, tên bài hai hàng, thời gian.
const POSTER: f32 = 116.;
const BAR: f32 = 14.;
/// Bề rộng của ba nút đứng cạnh nhau.
const BUTTONS: f32 = 106.;
/// Chiều cao phần tên khi chỉ có một dòng.
const BRIEF: f32 = 24.;
/// Chiều cao một dòng lời so với cỡ chữ.
const LINE: f32 = 1.65;
/// Số giây ảnh bìa xoay hết một vòng.
const TURN: f32 = 20.;
/// Đĩa than thật quay một vòng 1,8 giây, nhưng ở góc màn hình thì nhanh như vậy gây rối mắt.
const RECORD_TURN: f32 = 8.;
const REEL_TURN: f32 = 7.;
const FRAME: Duration = Duration::from_millis(16);
/// Nhịp chỉ làm hình đổi chừng một điểm ảnh mỗi lần, nên khi chỉ có nó thì vẽ thưa cho nhẹ máy.
const BEAT_FRAME: Duration = Duration::from_millis(50);
/// Nhịp làm hình to thêm nhiều nhất chừng này khi độ mạnh là 1.
const SWELL: f32 = 0.02;
/// Bài mới chưa có ảnh bìa thì giữ ảnh cũ trong chừng này giây, vì ảnh thường tới sau tên bài.
const COVER_LATE: f32 = 1.;
/// Thời gian chuyển sang câu tiếp theo.
const GLIDE: f32 = 0.45;

/// Phiên bản của bài đang phát và của lời.
type Seen = (u64, u64);

/// Lần chuyển câu gần nhất: cuộn từ `from` tới `to`, câu `old` mờ đi và câu `line` sáng lên.
#[derive(Default)]
struct Glide {
    from: f32,
    to: f32,
    old: Option<usize>,
    line: Option<usize>,
    /// Số giây đã trôi qua.
    age: f32,
}

impl Glide {
    /// Phần đã đi được, chậm ở hai đầu.
    fn part(&self) -> f32 {
        motion::smooth(self.age / GLIDE)
    }
}

#[derive(Default)]
struct Motion {
    /// Độ cao các cột đang vẽ.
    levels: Vec<f32>,
    /// Vị trí cuộn của lời ở tỉ lệ 1.
    scroll: f32,
    glide: Glide,
    /// Bài và vị trí vẽ lần trước.
    heard: Option<(Track, f64)>,
    track: Track,
    last: Option<Instant>,
    /// Góc xoay của ảnh bìa, đĩa hoặc lõi băng.
    angle: f32,
    /// Cần đĩa, từ 0 (để bên ngoài) đến 1 (trên đĩa).
    arm: f32,
    /// Chỗ các ngọn sóng đã trôi tới.
    phase: f32,
    beat: Beat,
    drift: Drift,
    /// Tên và ảnh bìa đổi riêng, vì ảnh thường tới sau.
    names: Change<Track>,
    covers: Change<Option<Arc<Cover>>>,
    /// Phần đã phát ở khung hình trước, và lúc bài vừa đổi.
    progress: f32,
    left_at: f32,
    /// Khung đang có chỗ cho lời.
    words: bool,
    /// Các câu đang thấy và mốc của chúng, để bấm vào thì tua tới.
    lines: Vec<(Rect, f64)>,
}

#[derive(Default)]
pub struct Music {
    seen: Mutex<Option<Seen>>,
    motion: Mutex<Motion>,
    /// Bản xem trước có tỉ lệ khác nên xuống hàng khác, không dùng chung chuyển động được.
    preview: Mutex<Motion>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Widget for Music {
    fn spawn(&self) -> Arc<dyn Widget> {
        Arc::new(Self::default())
    }

    fn manifest(&self) -> Manifest {
        Manifest {
            id: "music".into(),
            name: "Trình phát nhạc".into(),
            version: "1.0.0".into(),
            description: "Trình phát nhạc".into(),
        }
    }

    fn settings(&self) -> Vec<SettingGroup> {
        settings::schema()
    }

    fn display_settings(&self, v: &Values) -> Vec<SettingGroup> {
        let unused = match v.str("show") {
            "wave" => "lyrics",
            "lyrics" => "wave",
            _ => "",
        };
        let mut all = self.settings();
        all.retain(|g| g.fields[0].key != unused);
        all
    }

    fn templates(&self) -> Vec<Template> {
        settings::templates()
    }

    fn custom_backdrop(&self, values: &Values) -> bool {
        backdrop::custom(values)
    }

    fn load_state(&self, _: &Value) {}

    fn save_state(&self) -> Value {
        Value::Null
    }

    fn tick(&self, values: &Values) -> Tick {
        let (now, version) = session::watch();
        let words = match &now {
            Some(now) if shows(values, "lyrics") => lyrics::watch(&now.track, now.length).1,
            _ => 0,
        };
        let new = Some((version, words));
        let mut seen = lock(&self.seen);
        Tick { changed: std::mem::replace(&mut *seen, new) != new, sound: None }
    }

    fn natural_size(&self, _: &Ui, values: &Values) -> Option<Vec2> {
        let mut values = values.clone();
        values.set("scale", 1.);
        Some(Layout::new(&values, Pos2::ZERO, true).size)
    }

    fn sample(&self, ui: &Ui, area: Rect, values: &Values) {
        let mut values = values.clone();
        values.set("scale", 1.);
        let size = Layout::new(&values, Pos2::ZERO, true).size;
        let scale = (area.width() / size.x).min(area.height() / size.y);
        values.set("scale", scale);
        let rect = Rect::from_center_size(area.center(), size * scale);
        let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        if !backdrop::custom(&values) {
            let back = values.color("window.background");
            p.rect_filled(rect, values.f32("window.radius") * scale, back);
        }
        let mut motion = Motion {
            levels: demo_levels(&values),
            angle: 0.5,
            arm: 1.,
            phase: 1.3,
            ..Default::default()
        };
        let scene = Scene::demo(&values);
        let layout = Layout::new(&values, rect.min, true);
        scene.draw_back(&p, &layout, &values, &motion, 1.);
        scene.draw(&p, &layout, &values, &mut motion, None);
    }

    fn pictured(&self, key: &str) -> Option<f32> {
        match key {
            "layout" => Some(104.),
            "show" => Some(72.),
            "backdrop" | "cover_shape" => Some(64.),
            "wave_style" => Some(52.),
            "bar" => Some(34.),
            _ => None,
        }
    }

    fn choice_sample(&self, ui: &Ui, area: Rect, key: &str, values: &Values) {
        let mut v = values.clone();
        v.set("window.opacity", 1.);
        if ["show", "layout"].contains(&key) {
            // Lời làm khung cao lên, nên chỉ hiện ở nơi nó là phần chính.
            if key == "layout" && v.str("layout") != "side" || v.str("show") == "all" {
                v.set("lyrics", v.str("layout") == "side");
            }
            v.set("controls", "always");
            return self.sample(ui, area, &v);
        }
        v.set("scale", 0.8);
        // Nhiều cột quá thì ở cỡ này chỉ còn một vệt.
        v.set("wave_bars", v.f64("wave_bars").min(28.));
        let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        let mut scene = Scene::demo(&v);
        if let Some(now) = scene.now.as_mut().map(Arc::make_mut) {
            now.cover = Some(art::demo_cover());
        }
        let sway = motion::Sway::default();
        let layout = Layout::new(&v, area.min, true);
        let motion = Motion { levels: demo_levels(&v), phase: 1.3, ..Default::default() };
        let cover = scene.cover();
        if key == "backdrop" {
            let source = backdrop::Source { accent: scene.accent(&v), cover };
            return backdrop::draw(&p, area, &v, source, None, sway, (1., 0.6));
        }
        p.rect_filled(area, 5., v.color("window.background"));
        let inner = area.shrink2(vec2(12., 7.));
        let square = Rect::from_center_size(area.center(), Vec2::splat(inner.height()));
        match key {
            "cover_shape" => art::picture(&p, square, &scene.picture(&layout, &v, &motion)),
            "bar" if v.str("bar") != "none" => {
                let colors = (scene.accent(&v), bar::rest(v.color("digits")));
                bar::draw(&p, inner, v.str("bar"), scene.progress(), colors, layout.s);
            }
            "wave_style" if v.str("wave_style") == "ring" => {
                let look = scene.wave_look(&v, &layout, &motion);
                let half = square.width() / 2. + 4.;
                let reach = (half * 0.72, half);
                wave::ring(&p, area.center(), reach, &motion.levels, &look);
                let picture = art::Picture {
                    shape: "round",
                    angle: None,
                    ..scene.picture(&layout, &v, &motion)
                };
                let middle = Rect::from_center_size(area.center(), Vec2::splat(half * 1.25));
                art::picture(&p, middle, &picture);
            }
            "wave_style" => {
                let look = scene.wave_look(&v, &layout, &motion);
                wave::draw(&p, inner, &motion.levels, scene.progress(), &look);
            }
            _ => {}
        }
    }

    fn ui(&self, ui: &mut Ui, cx: &mut Cx<'_>) -> Vec2 {
        let v = cx.values;
        let (now, _) = session::watch();
        // Trang tùy chỉnh luôn có cái để xem khi chỉnh, kể cả lúc không có nhạc.
        let demo = now.is_none() && cx.preview;
        let mut scene = match now {
            Some(now) => Scene::live(now, v),
            None if cx.preview => Scene::demo(v),
            None => Scene::default(),
        };
        let mut motion = lock(if cx.preview { &self.preview } else { &self.motion });
        // Đang tìm thì giữ nguyên khung, để các bài có lời nối nhau không làm khung co rồi giãn.
        motion.words = match &scene.words {
            Some(Lookup::Found(_)) => true,
            Some(Lookup::Searching) => motion.words,
            _ => false,
        };
        let layout = Layout::new(v, ui.max_rect().min, motion.words);
        let inside = ui.rect_contains_pointer(ui.max_rect());
        scene.controls = if layout.place == Place::Row {
            1.
        } else {
            let id = ui.scope_id().with("music-controls");
            ui.ctx().animate_bool_with_time(id, inside, 0.15)
        };
        let now = Instant::now();
        let dt = motion.last.replace(now).map_or(0., |at| now.duration_since(at).as_secs_f32());
        let dt = dt.min(0.25);
        let running = scene.now.as_ref().is_some_and(|p| p.playing);
        // App báo vị trí lệch nhau vài phần mười giây. Lùi một chút thì đứng đợi, nếu không câu
        // đang hát sẽ nhảy qua nhảy lại.
        if let (true, Some((track, at)), Some(now)) = (running, &motion.heard, &scene.now)
            && *track == now.track
            && (0. ..0.7).contains(&(at - scene.at))
        {
            scene.at = *at;
        }
        motion.heard = scene.now.as_ref().map(|now| (now.track.clone(), scene.at));

        let changing = scene.follow(&mut motion, v, dt);
        let turn = layout.turn(v).filter(|_| running);
        if let Some(turn) = turn {
            motion.angle = (motion.angle + dt * TAU / turn) % TAU;
        }
        if let Some((_, part)) = motion.names.before().filter(|_| layout.kind == Kind::Cassette) {
            // Tua băng về đầu: lõi quay ngược, nhanh nhất ở giữa chừng.
            motion.angle = (motion.angle - dt * 90. * part * (1. - part)) % TAU;
        }
        // Đổi bài thì nhấc cần lên rồi mới hạ xuống.
        let lifted = motion.names.before().is_some() && motion.names.age < motion::CHANGE / 2.;
        let rest = if (running && !lifted) || demo { 1. } else { 0. };
        let swinging = layout.kind == Kind::Vinyl && motion.arm != rest;
        if swinging {
            motion.arm += (rest - motion.arm) * (1. - (-dt / 0.18).exp());
            if (motion.arm - rest).abs() < 0.004 {
                motion.arm = rest;
            }
        }
        let beating = running && v.bool("beat") && layout.pulses(v);
        let sound = (running && (layout.waving || beating))
            .then(|| spectrum::listen(if layout.waving { v.f32("wave_bars") as usize } else { 0 }));
        if v.bool("beat") {
            let bass = sound.as_ref().filter(|_| beating).map_or(0., |s| s.bass);
            motion.beat.feel(bass, dt);
        } else {
            motion.beat = Beat::default();
        }
        let drifting = motion.drift.step(running && backdrop::drifts(v), dt);
        if layout.waving {
            let target = if demo {
                demo_levels(v)
            } else if let Some(sound) = sound {
                let gain = v.f32("wave_gain");
                sound.bands.into_iter().map(|l| (l * gain).min(1.)).collect()
            } else {
                vec![0.; v.f32("wave_bars") as usize]
            };
            let Motion { levels, phase, .. } = &mut *motion;
            wave::ease(levels, &target, v.f32("wave_smooth"), dt);
            if running {
                wave::drift(phase, levels, dt);
            }
        }
        // Trước các nút, vì nút tự vẽ nền khi có chuột ở trên.
        scene.draw_back(ui.painter(), &layout, v, &motion, v.f32("window.opacity"));
        if !cx.preview {
            scene.interact(ui, &layout, inside);
        }
        motion.lines.clear();
        let moving = scene.draw(ui.painter(), &layout, v, &mut motion, Some(dt)) || changing;
        motion.progress = scene.progress().unwrap_or(0.);
        let pulsing = beating || motion.beat.level > 0.;
        let settling = motion.levels.iter().any(|l| *l > 0.004) && layout.waving;
        let lines = std::mem::take(&mut motion.lines);
        drop(motion);
        if !cx.preview && scene.now.as_ref().is_some_and(|n| n.can_seek) {
            // Nút đè lên lời thì nút được ưu tiên.
            let covered =
                |rect: &Rect| layout.place == Place::Middle && rect.intersects(layout.pill());
            for (i, (mut rect, at)) in lines.into_iter().enumerate() {
                if covered(&rect) {
                    rect.max.x = rect.max.x.min(layout.pill().left());
                }
                let r = ui.interact(rect, ui.scope_id().with(("music-line", i)), Sense::click());
                if r.on_hover_cursor(theme::HAND).clicked() {
                    session::send(Command::Seek((at - scene.shift).max(0.)));
                    ui.ctx().request_repaint();
                }
            }
        }

        let turning = turn.is_some() || swinging;
        if moving || (settling && !demo) || (running && layout.waving) || turning {
            ui.ctx().request_repaint_after(FRAME);
        } else if pulsing {
            ui.ctx().request_repaint_after(BEAT_FRAME);
        } else if running || drifting {
            // Nền trôi rất chậm nên nhịp vẽ của đồng hồ bài hát là đủ.
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        } else if cx.preview {
            // Mục đang ẩn thì không ai báo vẽ lại khi có bài mới.
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        if !cx.preview && inside {
            settings_button(ui, cx);
        }
        layout.size
    }
}

/// Dáng sóng cố định cho ảnh mẫu.
fn demo_levels(v: &Values) -> Vec<f32> {
    let count = v.f32("wave_bars") as usize;
    let gain = v.f32("wave_gain");
    (0..count)
        .map(|i| {
            let x = i as f32 / count as f32;
            let wave = (x * 21.).sin() * 0.22 + (x * 47.).sin() * 0.16 + 0.62 - x * 0.3;
            (wave * gain).clamp(0., 1.)
        })
        .collect()
}

// ---------------------------------------------------------------- bố cục

/// Phần `part` ("wave" hoặc "lyrics") có được chọn hiện không.
fn shows(v: &Values, part: &str) -> bool {
    match v.str("show") {
        "all" => v.bool(part),
        only => only == part,
    }
}

/// Chỗ đặt các nút điều khiển. Ngoài `Row`, nút chỉ hiện khi chuột ở trong khung.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// Hàng riêng, có thời gian ở hai bên.
    Row,
    /// Góc dưới phải của phần tên bài.
    Header,
    /// Đè lên giữa khung.
    Middle,
}

/// Cách xếp khi hiện đầy đủ.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// Ảnh bìa nhỏ và tên trên một hàng.
    Row,
    Cover,
    Vinyl,
    Cassette,
    /// Chỉ có chữ, tên bài thật lớn.
    Text,
    /// Ảnh bìa và tên bên trái, lời bên phải.
    Side,
}

/// Chỗ của từng phần, tính từ cài đặt và việc bài có lời hay không.
struct Layout {
    s: f32,
    kind: Kind,
    frame: Rect,
    size: Vec2,
    header: Option<Rect>,
    /// Phần tên chỉ có một dòng, không ảnh bìa: chọn chỉ hiện lời mà bài không có lời.
    brief: bool,
    /// Hình lớn: ảnh bìa, đĩa hoặc băng, kể cả chỗ cho sóng chạy quanh.
    art: Option<Rect>,
    /// Tên bài khi không nằm trong `header`.
    title: Option<Rect>,
    /// Có vẽ sóng, dù ở hàng riêng, sau nội dung hay quanh bìa.
    waving: bool,
    ring: bool,
    wave: Option<Rect>,
    bar: Option<Rect>,
    controls: Rect,
    /// Tâm của ba nút.
    focus: Pos2,
    place: Place,
    lyrics: Option<Rect>,
}

impl Layout {
    fn new(v: &Values, origin: Pos2, words: bool) -> Self {
        let s = v.f32("scale");
        let inner = v.f32("width") - PAD.x * 2.;
        let width = inner * s;
        let left = origin.x + PAD.x * s;
        let mut y = origin.y + PAD.y * s;
        let mut take = |height: f32| {
            let rect = Rect::from_min_size(pos2(left, y), vec2(width, height * s));
            y = rect.bottom() + GAP * s;
            rect
        };
        let all = v.str("show") == "all";
        let lyrics = words && shows(v, "lyrics");
        let brief = !lyrics && v.str("show") == "lyrics";
        let kind = match v.str("layout") {
            _ if !all => Kind::Row,
            "cover" => Kind::Cover,
            "vinyl" => Kind::Vinyl,
            "cassette" => Kind::Cassette,
            "text" => Kind::Text,
            // Không có lời thì nửa bên phải trống, nên quay về hàng ngang.
            "side" if lyrics => Kind::Side,
            _ => Kind::Row,
        };
        let lines = v.f32("lyrics_lines") * v.f32("lyrics_size") * LINE;
        let (mut header, mut art, mut title, mut beside) = (None, None, None, None);
        match kind {
            Kind::Row => {
                header = (all || brief).then(|| take(if brief { BRIEF } else { HEADER }));
            }
            Kind::Cover | Kind::Vinyl | Kind::Cassette => {
                let wide = inner * v.f32("art_size");
                let high = if kind == Kind::Cassette { wide / tape::TAPE } else { wide };
                art = Some(Rect::from_center_size(take(high).center(), vec2(wide, high) * s));
                // Tên bài viết ngay trên cuộn băng.
                title = (kind != Kind::Cassette).then(|| take(TITLE));
            }
            Kind::Text => title = Some(take(POSTER)),
            Kind::Side => {
                let wide = (inner * 0.34).min(136.);
                let high = wide + GAP + TITLE;
                let room = take(high.max(lines));
                let top = room.center().y - high / 2. * s;
                let at = |y: f32, h: f32| {
                    Rect::from_min_size(pos2(left, top + y * s), vec2(wide, h) * s)
                };
                (art, title) = (Some(at(0., wide)), Some(at(wide + GAP, TITLE)));
                let mut words = room;
                words.min.x += (wide + 18.) * s;
                beside = Some(words.shrink2(vec2(0., (room.height() - lines * s) / 2.)));
            }
        }
        let waving = shows(v, "wave");
        let ring =
            waving && matches!(kind, Kind::Cover | Kind::Vinyl) && v.str("wave_style") == "ring";
        let behind = all && v.str("wave_place") == "back";
        let wave = (waving && !ring && !behind).then(|| take(v.f32("wave_height")));
        let bar = (all && v.str("bar") != "none").then(|| take(BAR));
        let place = match kind {
            _ if all && v.str("controls") == "always" => Place::Row,
            Kind::Row if all => Place::Header,
            _ => Place::Middle,
        };
        let row = (place == Place::Row).then(|| take(CONTROLS));
        let lyrics = beside.or_else(|| lyrics.then(|| take(lines)));
        let size = vec2(v.f32("width") * s, y - origin.y + (PAD.y - GAP) * s);
        let controls = match (row, header) {
            (Some(row), _) => row,
            (None, Some(header)) if place == Place::Header => {
                let size = vec2(BUTTONS, CONTROLS) * s;
                Rect::from_min_size(header.max - size + vec2(0., 3. * s), size)
            }
            _ => {
                let mut center = art.map_or(origin + size / 2., |art| art.center());
                // Ảnh bìa ở bên trái có thể hẹp hơn dãy nút.
                center.x = center.x.max(origin.x + (BUTTONS / 2. + 12.) * s);
                Rect::from_center_size(center, vec2(BUTTONS, CONTROLS) * s)
            }
        };
        let mut focus = controls.center();
        if place == Place::Row {
            match align(v, kind) {
                Align::Min => focus.x = controls.left() + BUTTONS / 2. * s,
                Align::Max => focus.x = controls.right() - BUTTONS / 2. * s,
                Align::Center => {}
            }
        }
        let frame = Rect::from_min_size(origin, size);
        Self {
            s,
            kind,
            frame,
            size,
            header,
            brief,
            art,
            title,
            waving,
            ring,
            wave,
            bar,
            controls,
            focus,
            place,
            lyrics,
        }
    }

    /// Nền của các nút khi chúng đè lên nội dung.
    fn pill(&self) -> Rect {
        self.controls.expand2(vec2(8., 2.) * self.s)
    }

    /// Nút đè lên hình thì cần nền; đè lên chữ thì làm mờ chữ.
    fn needs_pill(&self) -> bool {
        self.wave.is_some() || self.art.is_some()
    }

    fn spins(&self, v: &Values) -> bool {
        let picture = match self.kind {
            Kind::Row => self.header.is_some() && !self.brief && v.bool("cover"),
            kind => matches!(kind, Kind::Cover | Kind::Side),
        };
        picture && v.str("cover_motion") == "spin"
    }

    /// Có hình lớn hoặc ánh sáng nền để phập phồng theo nhịp.
    fn pulses(&self, v: &Values) -> bool {
        self.art.is_some() || v.str("backdrop") == "glow"
    }

    /// Số giây hình quay hết một vòng khi nhạc đang phát.
    fn turn(&self, v: &Values) -> Option<f32> {
        match self.kind {
            Kind::Vinyl => Some(RECORD_TURN),
            Kind::Cassette => Some(REEL_TURN),
            _ => self.spins(v).then_some(TURN),
        }
    }

    /// Ba nút: bài trước, phát, bài sau.
    fn buttons(&self) -> [Rect; 3] {
        [(-40., 26.), (0., CONTROLS), (40., 26.)].map(|(x, side)| {
            Rect::from_center_size(self.focus + vec2(x * self.s, 0.), Vec2::splat(side * self.s))
        })
    }

    /// Chỗ vẽ sóng nằm sau nội dung.
    fn behind(&self, v: &Values, style: &str) -> Rect {
        let radius = v.f32("window.radius") * self.s;
        // Hình chữ nhật lùi vào chừng này thì nằm trọn trong góc bo. Đồi sóng tự né góc.
        let area = if style == "flow" { self.frame } else { self.frame.shrink(0.3 * radius) };
        // Khung cao thấp khác nhau nhiều, nên chiều cao là phần của khung.
        let high = area.height() * (v.f32("wave_height") / 120.).min(1.);
        let mut middle = area.bottom() - high / 2.;
        if ["mirror", "string", "glow"].contains(&style) {
            middle = self.art.map_or(area.center().y, |art| art.center().y);
            middle = middle.clamp(area.top() + high / 2., area.bottom() - high / 2.);
        }
        Rect::from_center_size(pos2(area.center().x, middle), vec2(area.width(), high))
    }
}

/// Căn lề của tên bài và các nút. Hai bố cục có chỗ cố định cho tên thì luôn ở giữa.
fn align(v: &Values, kind: Kind) -> Align {
    match v.str("text_align") {
        _ if matches!(kind, Kind::Row | Kind::Side) => Align::Center,
        "left" => Align::LEFT,
        "right" => Align::RIGHT,
        _ => Align::Center,
    }
}

// ---------------------------------------------------------------- nội dung

/// Bài hát và lời tại thời điểm vẽ.
#[derive(Default)]
struct Scene {
    now: Option<Arc<Playing>>,
    at: f64,
    /// Chỗ đang kéo tới trên sóng.
    dragging: Option<f64>,
    words: Option<Lookup>,
    shift: f64,
    /// Nút nào đang có chuột ở trên.
    hovered: Option<usize>,
    /// Độ rõ của các nút điều khiển.
    controls: f32,
    /// Tên và ảnh bìa của bài trước cùng phần đã chuyển xong, khi vừa đổi bài.
    old_names: Option<(Track, f32)>,
    old_cover: Option<(Option<Arc<Cover>>, f32)>,
}

impl Scene {
    fn live(now: Arc<Playing>, v: &Values) -> Self {
        Self {
            at: now.position(Instant::now()),
            words: shows(v, "lyrics").then(|| lyrics::watch(&now.track, now.length).0),
            shift: v.f64("lyrics_shift"),
            now: Some(now),
            ..Self::default()
        }
    }

    fn demo(v: &Values) -> Self {
        // Hàng ngang vẫn để khung trống như khi bài không có ảnh.
        let pictured = v.str("layout") != "row" || v.str("backdrop") == "cover";
        let line = |i: usize| (i as f64 * 10., t("Lời bài hát").to_owned());
        Self {
            now: Some(Arc::new(Playing {
                track: Track {
                    title: t("Tên bài hát").into(),
                    artist: t("Ca sĩ").into(),
                    album: String::new(),
                },
                cover: pictured.then(art::demo_cover),
                playing: false,
                can_toggle: true,
                can_next: true,
                can_back: true,
                can_seek: true,
                length: Some(210.),
                rate: 1.,
                at: 84.,
                read: Instant::now(),
            })),
            at: 84.,
            words: Some(Lookup::Found(Arc::new(Lyrics {
                synced: (0..21).map(line).collect(),
                plain: Vec::new(),
            }))),
            ..Self::default()
        }
    }

    /// Theo dõi việc đổi bài để chuyển từ từ. Trả về `true` khi còn đang chuyển.
    fn follow(&mut self, motion: &mut Motion, v: &Values, dt: f32) -> bool {
        let on = v.bool("change");
        let track = self.now.as_ref().map(|now| &now.track);
        if motion.names.follow(track, |a, b| a == b, on, dt) {
            motion.left_at = motion.progress;
        }
        let waiting = on
            && motion.names.age < COVER_LATE
            && self.now.as_ref().is_some_and(|now| now.cover.is_none())
            && matches!(motion.covers.now, Some(Some(_)));
        if waiting && let Some(now) = self.now.as_mut().map(Arc::make_mut) {
            now.cover = motion.covers.now.clone().flatten();
        }
        let cover = self.now.as_ref().map(|now| now.cover.clone());
        let same = |a: &Option<Arc<Cover>>, b: &Option<Arc<Cover>>| {
            a.as_ref().map(Arc::as_ptr) == b.as_ref().map(Arc::as_ptr)
        };
        motion.covers.follow(cover.as_ref(), same, on, dt);
        self.old_names = motion.names.before().map(|(old, part)| (old.clone(), part));
        self.old_cover = motion.covers.before().map(|(old, part)| (old.clone(), part));
        waiting || self.old_names.is_some() || self.old_cover.is_some()
    }

    /// Ảnh bìa cũ và phần còn lại của nó.
    fn leaving(&self) -> art::Leaving<'_> {
        self.old_cover.as_ref().map(|(cover, part)| (cover.as_ref(), 1. - part))
    }

    /// `inside`: chuột đang ở trong khung.
    fn interact(&mut self, ui: &mut Ui, layout: &Layout, inside: bool) {
        let Some(now) = self.now.clone() else { return };
        self.seek(ui, layout, &now);
        if layout.place != Place::Row && (!inside || self.dragging.is_some()) {
            return;
        }
        for (i, (rect, icon, name, command, on)) in buttons(&now, layout).into_iter().enumerate() {
            if !on {
                continue;
            }
            let r = theme::icon_button(ui, rect, icon, name, Color32::TRANSPARENT);
            if r.hovered() {
                self.hovered = Some(i);
            }
            if r.on_hover_text(name).clicked() {
                session::send(command);
            }
        }
    }

    fn seek(&mut self, ui: &mut Ui, layout: &Layout, now: &Playing) {
        let Some(length) = now.length.filter(|_| now.can_seek) else { return };
        for (area, name) in [(layout.wave, "music-seek"), (layout.bar, "music-seek-bar")] {
            let Some(area) = area else { continue };
            let id = ui.scope_id().with(name);
            let r = ui.interact(area, id, Sense::click_and_drag()).on_hover_cursor(theme::HAND);
            // Bài đổi giữa lúc kéo thì bỏ, không tua nhầm bài mới.
            let started = id.with("track");
            // Chạm nhẹ thì nhấn và thả nằm gọn trong một khung hình.
            let tapped = r.clicked() && ui.input(|i| i.pointer.any_pressed());
            if r.drag_started() || tapped || r.is_pointer_button_down_on() && !r.dragged() {
                ui.data_mut(|d| d.insert_temp(started, now.track.clone()));
            }
            let same = ui.data(|d| d.get_temp::<Track>(started)).is_some_and(|t| t == now.track);
            let to = r.interact_pointer_pos().map(|p| wave::time_at(area, p.x, length));
            if let Some(to) = to.filter(|_| same) {
                if r.clicked() || r.drag_stopped() {
                    session::send(Command::Seek(to));
                    self.at = to;
                } else {
                    self.dragging = Some(to);
                }
            }
        }
    }

    fn cover(&self) -> Option<&Arc<Cover>> {
        self.now.as_ref()?.cover.as_ref()
    }

    /// Màu nhấn, chuyển dần từ bài cũ sang bài mới.
    fn accent(&self, v: &Values) -> Color32 {
        self.blend(accent_of(v, self.cover()), |old| accent_of(v, old))
    }

    fn blend(&self, now: Color32, color: impl Fn(Option<&Arc<Cover>>) -> Color32) -> Color32 {
        match &self.old_cover {
            Some((old, part)) => color(old.as_ref()).lerp_to_gamma(now, *part),
            None => now,
        }
    }

    /// Phần đã phát, `None` nếu app không báo độ dài bài.
    fn progress(&self) -> Option<f32> {
        let Some(now) = &self.now else { return Some(0.) };
        now.length.map(|l| (self.dragging.unwrap_or(self.at) / l) as f32)
    }

    fn wave_look<'a>(&self, v: &'a Values, layout: &Layout, motion: &Motion) -> wave::Look<'a> {
        let colors = |cover: Option<&Arc<Cover>>| match cover {
            Some(cover) if v.str("wave_tint") == "cover" => {
                let color = readable(cover.color, v.color("window.background"));
                (color, theme::tint(color, 0.35))
            }
            _ => (v.color("wave_color"), v.color("wave_rest")),
        };
        let (played, rest) = colors(self.cover());
        let (played, rest) =
            (self.blend(played, |old| colors(old).0), self.blend(rest, |old| colors(old).1));
        let clear = |c| theme::tint(c, v.f32("wave_opacity"));
        wave::Look {
            style: match v.str("wave_style") {
                // Không có bìa lớn để chạy quanh.
                "ring" => "flow",
                style => style,
            },
            played: clear(played),
            rest: clear(rest),
            second: (v.str("wave_tint") == "two").then(|| clear(v.color("wave_second"))),
            scale: layout.s,
            phase: motion.phase,
            radius: 0.,
        }
    }

    /// Vẽ nền riêng và sóng nằm sau nội dung.
    fn draw_back(&self, p: &Painter, layout: &Layout, v: &Values, motion: &Motion, opacity: f32) {
        if backdrop::custom(v) {
            let source = |cover| backdrop::Source { accent: accent_of(v, cover), cover };
            let old = self.leaving().map(|(cover, left)| (source(cover), left));
            let sway = motion.drift.sway(motion.beat.level * v.f32("beat_size").min(1.));
            let (now, clear) = (source(self.cover()), (opacity, layout.s));
            backdrop::draw(p, layout.frame, v, now, old, sway, clear);
        }
        if layout.waving && !layout.ring && layout.wave.is_none() {
            let mut look = self.wave_look(v, layout, motion);
            look.radius = v.f32("window.radius") * layout.s;
            // Chữ và nút nằm đè lên nên sóng ở đây luôn nhạt hơn, dù để rõ hết mức.
            look.played = theme::tint(look.played, 0.6);
            look.second = look.second.map(|c| theme::tint(c, 0.6));
            let area = layout.behind(v, look.style);
            wave::draw(p, area, &motion.levels, None, &look);
        }
    }

    /// Vẽ toàn bộ. `dt` là `None` với ảnh tĩnh. Trả về `true` nếu lời còn đang cuộn.
    fn draw(
        &self,
        p: &Painter,
        layout: &Layout,
        v: &Values,
        motion: &mut Motion,
        dt: Option<f32>,
    ) -> bool {
        let s = layout.s;
        // Nút đè lên lời thì làm mờ lời cho dễ nhìn.
        let mut content = p.clone();
        if layout.place == Place::Middle && !layout.needs_pill() {
            content.multiply_opacity(1. - 0.85 * self.controls);
        }
        self.draw_header(&content, layout, v, motion);
        self.draw_art(&content, layout, v, motion);
        self.draw_title(&content, layout, v);

        let now = self.now.as_deref();
        if let Some(area) = layout.wave {
            let look = self.wave_look(v, layout, motion);
            wave::draw(p, area, &motion.levels, self.progress(), &look);
        }
        if let Some(area) = layout.bar {
            let colors = (self.accent(v), bar::rest(v.color("digits")));
            let progress = self.now.as_ref().and_then(|_| self.progress());
            bar::draw(p, area, v.str("bar"), progress, colors, s);
        }
        let moving =
            layout.lyrics.is_some_and(|area| self.draw_lyrics(&content, area, v, motion, dt));
        if let Some(now) = now {
            self.draw_controls(p, layout, v, now);
        }
        moving
    }

    fn draw_controls(&self, p: &Painter, layout: &Layout, v: &Values, now: &Playing) {
        let s = layout.s;
        let (text, label) = (v.color("digits"), v.color("label_color"));
        let shown = self.dragging.unwrap_or(self.at);
        let middle = layout.place == Place::Middle;
        let mut p = p.clone();
        if layout.place != Place::Row {
            // Đang kéo thì chuột có thể ra ngoài khung, mà vẫn cần thấy thời gian.
            let held = middle && self.dragging.is_some();
            p.multiply_opacity(if held { 1. } else { self.controls });
        }
        let p = &p;
        if middle {
            let pill = layout.pill();
            let back = v.color("window.background").gamma_multiply(0.92);
            if layout.needs_pill() {
                p.rect_filled(pill, pill.height() / 2., back);
            }
            if self.dragging.is_some() {
                let at = clock(shown);
                let font = theme::semibold(13. * s);
                theme::text(p, pill.center(), Align2::CENTER_CENTER, &at, font, text);
                return;
            }
        }
        for (i, (rect, icon, _, _, on)) in buttons(now, layout).into_iter().enumerate() {
            let strong = if i == 1 || self.hovered == Some(i) { text } else { label };
            let mut color = if on { strong } else { theme::tint(label, 0.35) };
            if i == 1 && on && v.bool("play_filled") {
                let accent = self.accent(v);
                p.circle_filled(rect.center(), rect.height() / 2., accent);
                color = theme::contrast(accent);
            }
            theme::draw_icon(p, rect.center(), rect.height() * 0.27, icon, color);
        }
        // Bố cục chữ đã có thời gian ở trên.
        if v.bool("times") && layout.place == Place::Row && layout.kind != Kind::Text {
            let c = layout.controls;
            let color = if self.dragging.is_some() { text } else { label };
            let write = |at: Pos2, align, words: &str, color| {
                art::line(p, at, align, words, face(v, 11. * s, false, color), c.width());
            };
            match align(v, layout.kind) {
                Align::Center => {
                    write(c.left_center(), Align2::LEFT_CENTER, &clock(shown), color);
                    if let Some(length) = now.length {
                        write(c.right_center(), Align2::RIGHT_CENTER, &clock(length), label);
                    }
                }
                // Các nút chiếm một bên nên cả hai mốc dồn sang bên kia.
                Align::Min => {
                    write(c.right_center(), Align2::RIGHT_CENTER, &self.times(now), color);
                }
                Align::Max => {
                    write(c.left_center(), Align2::LEFT_CENTER, &self.times(now), color);
                }
            }
        }
    }

    /// "1:24 / 3:30"
    fn times(&self, now: &Playing) -> String {
        let at = clock(self.dragging.unwrap_or(self.at));
        now.length.map_or(at.clone(), |l| format!("{at} / {}", clock(l)))
    }

    fn picture<'a>(&'a self, layout: &Layout, v: &'a Values, motion: &Motion) -> art::Picture<'a> {
        art::Picture {
            cover: self.cover(),
            old: self.leaving(),
            moving: false,
            shape: v.str("cover_shape"),
            angle: layout.spins(v).then_some(motion.angle),
            line: v.color("label_color"),
            back: v.color("window.background"),
            scale: layout.s,
        }
    }

    fn draw_art(&self, p: &Painter, layout: &Layout, v: &Values, motion: &Motion) {
        let Some(area) = layout.art else { return };
        let mut progress = self.progress().unwrap_or(0.);
        if let Some((_, part)) = &self.old_names {
            // Kim và băng chạy về đầu bài thay vì nhảy.
            progress = motion.left_at + (progress - motion.left_at) * part;
        }
        let swell = 1. + SWELL * v.f32("beat_size") * motion.beat.level;
        let moving = swell != 1.;
        let mut rect = area;
        if layout.ring {
            // Hình phải nằm trọn trong vòng, kể cả bốn góc của ảnh vuông.
            const INNER: f32 = 0.8;
            let round =
                layout.kind == Kind::Vinyl || layout.spins(v) || v.str("cover_shape") == "round";
            rect = Rect::from_center_size(
                area.center(),
                area.size() * if round { 0.75 } else { 0.55 },
            );
            let half = area.width() / 2.;
            let look = self.wave_look(v, layout, motion);
            wave::ring(p, area.center(), (half * INNER, half), &motion.levels, &look);
        }
        // Băng tự phóng to, vì cỡ chữ trên nhãn phải giữ nguyên.
        if moving && layout.kind != Kind::Cassette {
            rect = Rect::from_center_size(rect.center(), rect.size() * swell);
        }
        match layout.kind {
            Kind::Vinyl => {
                let look = art::Record {
                    cover: self.cover(),
                    old: self.leaving(),
                    accent: self.accent(v),
                    angle: motion.angle,
                    arm: motion.arm,
                    progress,
                    moving,
                };
                art::record(p, rect, &look);
            }
            Kind::Cassette => {
                let (title, artist, clear) = self.names();
                let back = v.color("window.background");
                let look = tape::Tape {
                    title: &title,
                    artist: &artist,
                    fonts: &|size, strong, color| face(v, size, strong, color),
                    clear,
                    // Vỏ là ảnh dựng sẵn theo màu, nên chồng hai ảnh chứ không pha màu từng lúc.
                    accent: accent_of(v, self.cover()),
                    old: self.leaving().map(|(cover, left)| (accent_of(v, cover), left)),
                    swell,
                    shell: v.color("digits").lerp_to_gamma(back, 0.2),
                    progress,
                    angle: motion.angle,
                };
                tape::cassette(p, rect, &look);
            }
            _ => {
                let look = art::Picture { moving, ..self.picture(layout, v, motion) };
                art::picture(p, rect, &look);
            }
        }
    }

    /// Tên bài, ca sĩ và độ rõ. Khi đổi bài, tên cũ mờ hẳn rồi tên mới mới hiện.
    fn names(&self) -> (String, String, f32) {
        let Some(now) = &self.now else {
            return (t("Chưa có nhạc đang phát").into(), String::new(), 1.);
        };
        let (track, clear) = match &self.old_names {
            Some((old, part)) if *part < 0.5 => (old, 1. - 2. * part),
            Some((_, part)) => (&now.track, 2. * part - 1.),
            None => (&now.track, 1.),
        };
        (track.title.clone(), lyrics::clean_artist(&track.artist), clear)
    }

    /// Tên bài đứng riêng, dưới hình hoặc chiếm cả khung.
    fn draw_title(&self, p: &Painter, layout: &Layout, v: &Values) {
        let Some(area) = layout.title else { return };
        let s = layout.s;
        let (text, label) = (v.color("digits"), v.color("label_color"));
        let (title, artist, clear) = self.names();
        let mut rows = vec![];
        if layout.kind == Kind::Text {
            rows.push((artist, face(v, 13. * s, false, self.accent(v)), 1, clear));
            rows.push((title, face(v, 25. * s, true, text), 2, clear));
            if let Some(now) = self.now.as_deref().filter(|_| v.bool("times")) {
                rows.push((self.times(now), face(v, 15. * s, false, label), 1, 1.));
            }
        } else {
            rows.push((title, face(v, 15.5 * s, true, text), 1, clear));
            rows.push((artist, face(v, 12.5 * s, false, label), 1, clear));
        }
        let align = align(v, layout.kind);
        let x = align.align_size_within_range(0., area.x_range()).min;
        let galleys: Vec<_> = rows
            .into_iter()
            .filter(|(words, ..)| !words.is_empty())
            .map(|(words, format, lines, clear)| {
                let mut job = LayoutJob::single_section(words, format);
                job.wrap.max_width = area.width();
                job.wrap.max_rows = lines;
                // Một hàng thì cắt ở chữ cái cuối còn vừa, hai hàng thì xuống hàng theo từ.
                job.wrap.break_anywhere = lines == 1;
                job.halign = align;
                (p.layout_job(job), clear)
            })
            .collect();
        let gap = 3. * s;
        let height: f32 = galleys.iter().map(|(g, _)| g.size().y + gap).sum::<f32>() - gap;
        let mut y = area.center().y - height / 2.;
        for (galley, clear) in galleys {
            let next = y + galley.size().y + gap;
            let mut p = p.clone();
            p.multiply_opacity(clear);
            p.galley(pos2(x, y), galley, text);
            y = next;
        }
    }

    fn draw_header(&self, p: &Painter, layout: &Layout, v: &Values, motion: &Motion) {
        let s = layout.s;
        let (text, label) = (v.color("digits"), v.color("label_color"));
        let Some(mut area) = layout.header else { return };
        if v.bool("cover") && !layout.brief {
            let rect = Rect::from_min_size(area.min, Vec2::splat(area.height()));
            art::picture(p, rect, &self.picture(layout, v, motion));
            area.min.x = rect.right() + 12. * s;
        }
        // Chừa chỗ cho nút cài đặt ở góc.
        let width = area.width() - 16. * s;
        let hover = layout.place == Place::Header && self.now.is_some();
        // Nút chỉ chiếm nửa dưới, nên dòng tên giữ nguyên còn dòng ca sĩ nhường chỗ.
        let below = if hover && self.controls > 0. { area.width() - BUTTONS * s } else { width };
        let line = |text: String, size, strong, color, width| {
            let mut job = LayoutJob::single_section(text, face(v, size * s, strong, color));
            job.wrap = TextWrapping::truncate_at_width(width);
            p.layout_job(job)
        };
        let (title, artist, clear) = self.names();
        let lines: Vec<(Arc<Galley>, Color32, f32)> = match self.now.as_deref() {
            Some(_) if layout.brief => {
                let words = [title, artist];
                let words = words.into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>();
                vec![(line(words.join("  ·  "), 13., false, label, width), label, clear)]
            }
            Some(now) => {
                // Không có hàng nút thì thời gian tạm thay tên ca sĩ khi cần tới.
                let busy = self.dragging.is_some() || self.controls > 0.5;
                let second = if hover && busy && v.bool("times") {
                    (self.times(now), 1.)
                } else {
                    (artist, clear)
                };
                [
                    (title, 14.5, true, text, width, clear),
                    (second.0, 12., false, label, below, second.1),
                ]
                .into_iter()
                .filter(|(words, ..)| !words.is_empty())
                .map(|(words, size, strong, color, width, clear)| {
                    (line(words, size, strong, color, width), color, clear)
                })
                .collect()
            }
            None => {
                vec![(line(title, 13., false, label, width), label, 1.)]
            }
        };
        let gap = 3. * s;
        let height: f32 = lines.iter().map(|(g, ..)| g.size().y + gap).sum::<f32>() - gap;
        let mut y = area.center().y - height / 2.;
        for (galley, color, clear) in lines {
            let next = y + galley.size().y + gap;
            let mut p = p.clone();
            p.multiply_opacity(clear);
            p.galley(pos2(area.left(), y), galley, color);
            y = next;
        }
    }

    fn draw_lyrics(
        &self,
        p: &Painter,
        area: Rect,
        v: &Values,
        motion: &mut Motion,
        dt: Option<f32>,
    ) -> bool {
        let Some(now) = self.now.as_deref() else { return false };
        let s = v.f32("scale");
        let (bright, rest) = (v.color("lyrics_color"), v.color("lyrics_rest"));
        let message = |text: &str| {
            let font = theme::body(12. * s);
            theme::text(p, area.center(), Align2::CENTER_CENTER, text, font, rest);
            false
        };
        let lyrics = match &self.words {
            Some(Lookup::Found(lyrics)) => lyrics,
            // Không có lời thì khung đã bỏ hẳn phần này.
            _ => return message(t("Đang tìm lời…")),
        };
        let synced = !lyrics.synced.is_empty();
        let time = self.dragging.unwrap_or(self.at) + self.shift;
        let current = lyrics::current(&lyrics.synced, time);
        let size = v.f32("lyrics_size") * s;
        let left = v.str("lyrics_align") == "left";
        let galleys: Vec<_> = lyrics
            .synced
            .iter()
            .map(|(_, line)| line)
            .chain(lyrics.plain.iter().filter(|_| !synced))
            .map(|line| {
                // Đoạn nhạc dạo giữa bài.
                let line = if line.is_empty() && synced { "· · ·" } else { line };
                let format = face(v, size, true, Color32::PLACEHOLDER);
                let mut job = LayoutJob::single_section(line.into(), format);
                job.wrap.max_width = area.width();
                job.halign = if left { Align::LEFT } else { Align::Center };
                p.layout_job(job)
            })
            .collect();
        let gap = size * (LINE - 1.33);
        let mut tops = Vec::with_capacity(galleys.len());
        let mut total = 0.;
        for galley in &galleys {
            tops.push(total);
            total += galley.size().y.max(size) + gap;
        }

        let fresh = motion.track != now.track;
        if fresh {
            motion.track = now.track.clone();
            motion.scroll = 0.;
        }
        let mut moving = false;
        let offset = if synced {
            let i = current.unwrap_or(0);
            let (height, slot) = (galleys[i].size().y, size * LINE);
            // Câu đang hát ở dòng giữa. Số dòng chẵn thì ở dòng ngay trên giữa, để thấy câu sau.
            let row = ((v.f32("lyrics_lines") - 1.) / 2.).floor();
            let center = (row + 0.5) * slot;
            let place = (center - height / 2.).min(area.height() - height).max(0.);
            let to = (tops[i] - place) / s;
            let glide = &mut motion.glide;
            let far = (to - motion.scroll).abs() > area.height() / s * 3.;
            match dt {
                Some(dt) if !fresh && !far => {
                    if glide.line != current || (glide.to - to).abs() > 0.5 {
                        let old = if glide.line == current { glide.old } else { glide.line };
                        *glide = Glide { from: motion.scroll, to, old, line: current, age: 0. };
                    } else {
                        glide.age += dt;
                    }
                }
                _ => *glide = Glide { from: to, to, old: None, line: current, age: GLIDE },
            }
            motion.scroll = glide.from + (glide.to - glide.from) * glide.part();
            moving = glide.age < GLIDE;
            motion.scroll * s
        } else {
            if dt.is_some() {
                let wheel = p.ctx().input(|i| {
                    let over = i.pointer.hover_pos().is_some_and(|at| area.contains(at));
                    if over { i.smooth_scroll_delta().y } else { 0. }
                });
                motion.scroll -= wheel / s;
            }
            motion.scroll = motion.scroll.clamp(0., ((total - gap - area.height()) / s).max(0.));
            motion.scroll * s
        };

        let clipped = p.with_clip_rect(area.intersect(p.clip_rect()));
        let x = if left { area.left() } else { area.center().x };
        // Chữ luôn được vẽ ở điểm ảnh tròn. Làm tròn chung một lần thì các dòng trượt cùng nhau,
        // không dòng nào rung so với dòng bên cạnh.
        let scale = p.ctx().pixels_per_point();
        let snap = |y: f32| (y * scale).round() / scale;
        let start = snap(area.top() - offset);
        let part = motion.glide.part();
        // Đang cuộn thì hàng ở mép mờ dần theo cả chiều cao, để câu mới hiện ra từ từ.
        let band = 0.25 + if synced { 3. * part * (1. - part) } else { 0. };
        for (i, (galley, top)) in galleys.into_iter().zip(tops).enumerate() {
            let color = match Some(i) {
                _ if !synced => bright,
                line if line == current => rest.lerp_to_gamma(bright, part),
                line if line == motion.glide.old => bright.lerp_to_gamma(rest, part),
                _ => rest,
            };
            let y = start + snap(top);
            let bottom = y + galley.size().y;
            if y < area.bottom() && bottom > area.top() {
                if synced {
                    let row = Rect::from_x_y_ranges(area.x_range(), y..=bottom);
                    motion.lines.push((row.intersect(area), lyrics.synced[i].0));
                }
                // Hàng chữ nào không lọt hẳn vào khung thì mờ đi, thay vì bị cắt ngang.
                let rows: Vec<_> = galley
                    .rows
                    .iter()
                    .map(|row| row.rect().y_range())
                    .map(|r| Rangef::new(r.min + y, r.max + y))
                    .map(|r| (r, row_opacity(r, area.y_range(), band)))
                    .collect();
                if rows.iter().all(|(_, opacity)| *opacity == 1.) {
                    clipped.galley(pos2(x, y), galley, color);
                    continue;
                }
                for (row, opacity) in rows.into_iter().filter(|(_, opacity)| *opacity > 0.) {
                    let strip = Rect::from_x_y_ranges(area.x_range(), row);
                    let mut p = clipped.with_clip_rect(strip.intersect(clipped.clip_rect()));
                    p.multiply_opacity(opacity);
                    p.galley(pos2(x, y), galley.clone(), color);
                }
            }
        }
        moving
    }
}

/// Kiểu chữ theo phông đã chọn.
fn face(v: &Values, size: f32, strong: bool, color: Color32) -> TextFormat {
    theme::text_format(v.str("font"), size, strong, color)
}

/// Màu nhấn của bài có ảnh bìa này.
fn accent_of(v: &Values, cover: Option<&Arc<Cover>>) -> Color32 {
    match cover.filter(|_| v.str("accent_tint") == "cover") {
        Some(cover) => readable(cover.color, v.color("window.background")),
        None => v.color("accent"),
    }
}

/// Chỉnh độ sáng của `color` cho đủ nổi trên nền `back`, giữ sắc màu.
fn readable(color: Color32, back: Color32) -> Color32 {
    let dark = theme::is_dark(back);
    let aim = if dark { Color32::WHITE } else { Color32::BLACK };
    let clear = |c: Color32| {
        let [r, g, b, _] = c.to_array().map(f32::from);
        let light = 0.299 * r + 0.587 * g + 0.114 * b;
        if dark { light > 140. } else { light < 110. }
    };
    (0..=10).map(|i| color.lerp_to_gamma(aim, i as f32 / 10.)).find(|c| clear(*c)).unwrap_or(aim)
}

/// Độ rõ của một hàng chữ: 1 khi nằm trọn trong `area`, 0 khi phần `band` chiều cao đã ra ngoài.
fn row_opacity(row: Rangef, area: Rangef, band: f32) -> f32 {
    let outside = (area.min - row.min).max(row.max - area.max);
    // Bỏ qua sai số làm tròn. Lề của hàng chiếm khoảng 0,25 nên mức đó không cắt vào nét chữ.
    (1. - (outside - 0.5).max(0.) / (row.span() * band)).clamp(0., 1.)
}

type Button = (Rect, Icon, &'static str, Command, bool);

fn buttons(now: &Playing, layout: &Layout) -> [Button; 3] {
    let [back, toggle, next] = layout.buttons();
    let (icon, name, command) = if now.playing {
        (Icon::Pause, t("Tạm dừng"), Command::Pause)
    } else {
        (Icon::Play, t("Phát"), Command::Play)
    };
    [
        (back, Icon::SkipBack, t("Bài trước"), Command::Back, now.can_back),
        (toggle, icon, name, command, now.can_toggle),
        (next, Icon::SkipNext, t("Bài sau"), Command::Next, now.can_next),
    ]
}

fn clock(seconds: f64) -> String {
    let s = seconds.max(0.) as u64;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

/// Hình minh họa tĩnh cho card ở trang Thêm widget.
pub fn thumbnail(ui: &Ui, area: Rect) {
    let values = Values::resolve(&super::all_settings(&Music::default()), &Default::default());
    Music::default().sample(ui, area.shrink(8.), &values);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::all_settings;
    use eframe::egui::{Context, Shape};
    use std::collections::BTreeMap;

    fn values(changes: &[(&str, Value)]) -> Values {
        let stored = changes.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();
        Values::resolve(&all_settings(&Music::default()), &stored)
    }

    /// Các chữ được vẽ và vị trí cuộn sau đó.
    fn draw(scene: &Scene, v: &Values, motion: &mut Motion) -> Vec<String> {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut frame = ctx.run_ui(Default::default(), |ui| {
            let words = matches!(scene.words, Some(Lookup::Found(_) | Lookup::Searching));
            let layout = Layout::new(v, Pos2::ZERO, words);
            scene.draw_back(ui.painter(), &layout, v, motion, 1.);
            scene.draw(ui.painter(), &layout, v, motion, None);
        });
        frame.textures_delta.clear();
        let texts = frame.shapes.iter().filter_map(|s| match &s.shape {
            Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        });
        texts.collect()
    }

    fn song(lyrics: Lookup) -> Scene {
        let now = session::tests::playing(12., Some(100.));
        Scene { now: Some(Arc::new(now)), at: 12., words: Some(lyrics), ..Scene::default() }
    }

    #[test]
    fn every_style_and_state_draws() {
        for style in ["bars", "mirror", "line", "dots", "flow", "string", "ring", "glow", "sparks"]
        {
            let v = values(&[("wave_style", style.into())]);
            let mut motion = Motion { levels: demo_levels(&v), ..Default::default() };
            assert!(draw(&Scene::demo(&v), &v, &mut motion).contains(&"1:24".to_owned()));
        }
        let v = values(&[]);
        let texts = draw(&song(Lookup::Searching), &v, &mut Motion::default());
        assert!(texts.iter().any(|t| t == "Đang tìm lời…"), "{texts:?}");
        let texts = draw(&Scene::default(), &v, &mut Motion::default());
        assert_eq!(texts, ["Chưa có nhạc đang phát"]);
    }

    const LAYOUTS: [&str; 6] = ["row", "cover", "vinyl", "cassette", "text", "side"];

    #[test]
    fn every_look_draws_its_parts_inside_the_frame() {
        let options = |key: &str| {
            let all = settings::schema();
            let field = all.iter().flat_map(|g| &g.fields).find(|f| f.key == key).unwrap();
            let crate::widget::FieldKind::Choice(options) = &field.kind else { panic!("{key}") };
            options.iter().map(|(value, _)| value.clone()).collect::<Vec<_>>()
        };
        assert_eq!(options("layout"), LAYOUTS);
        let choices = ["wave_style", "wave_place", "wave_tint", "bar", "cover_shape", "backdrop"];
        let choices = choices.into_iter().chain(["cover_motion", "text_align", "font", "controls"]);
        for key in choices {
            for value in options(key) {
                for name in LAYOUTS {
                    let mut v = values(&[("layout", name.into()), ("window.radius", 30.into())]);
                    v.set(key, value.clone());
                    let mut motion = Motion { levels: demo_levels(&v), ..Default::default() };
                    let texts = draw(&Scene::demo(&v), &v, &mut motion);
                    assert!(texts.iter().any(|t| t == "Tên bài hát"), "{name} {key}={value}");
                    let l = Layout::new(&v, Pos2::ZERO, true);
                    let parts = [l.header, l.art, l.title, l.wave, l.bar, l.lyrics];
                    let mut parts: Vec<_> =
                        parts.into_iter().flatten().chain(l.buttons()).collect();
                    parts.push(l.behind(&v, v.str("wave_style")));
                    let frame = l.frame.expand(0.01);
                    assert!(parts.iter().all(|r| frame.contains_rect(*r)), "{name} {key}={value}");
                }
            }
        }
    }

    #[test]
    fn choices_with_pictures_draw_something() {
        let music = Music::default();
        let all = settings::schema();
        let fields: Vec<_> = all
            .iter()
            .flat_map(|g| &g.fields)
            .filter_map(|f| Some((&f.key, music.pictured(&f.key)?, &f.kind)))
            .collect();
        assert_eq!(fields.len(), 6);
        // Dùng chung để mỗi texture có mã riêng.
        let ctx = Context::default();
        theme::install(&ctx);
        for (key, height, kind) in fields {
            let crate::widget::FieldKind::Choice(options) = kind else { panic!("{key}") };
            let mut seen = Vec::new();
            for (value, _) in options {
                let mut v = values(&[]);
                v.set(key, value.clone());
                let mut frame = ctx.run_ui(Default::default(), |ui| {
                    let area = Rect::from_min_size(Pos2::ZERO, vec2(140., height));
                    music.choice_sample(ui, area, key, &v);
                });
                frame.textures_delta.clear();
                assert!(!frame.shapes.is_empty(), "{key}={value}");
                seen.push(format!("{:?}", frame.shapes));
            }
            // Mỗi lựa chọn một hình khác nhau.
            seen.sort();
            seen.dedup();
            assert_eq!(seen.len(), options.len(), "{key}");
        }
    }

    #[test]
    fn a_ring_needs_a_big_round_or_square_cover() {
        let layout = |name: &str, more: &[(&str, Value)]| {
            let mut all = vec![("layout", name.into()), ("wave_style", "ring".into())];
            all.extend_from_slice(more);
            Layout::new(&values(&all), Pos2::ZERO, true)
        };
        for name in LAYOUTS {
            let l = layout(name, &[]);
            let around = ["cover", "vinyl"].contains(&name);
            assert_eq!((l.ring, l.wave.is_none()), (around, around), "{name}");
        }
        assert!(!layout("cover", &[("show", "wave".into())]).ring);
        assert!(!layout("cover", &[("wave", false.into())]).waving);
        // Sóng sau nội dung không chiếm hàng nào.
        let back = layout("row", &[("wave_place", "back".into())]);
        assert!(back.waving && back.wave.is_none());
        assert!(back.size.y < layout("row", &[]).size.y);
    }

    #[test]
    fn lyrics_beside_the_cover_fall_back_when_there_are_none() {
        let v = values(&[("layout", "side".into())]);
        let layout = |words| Layout::new(&v, Pos2::ZERO, words);
        let (with, without) = (layout(true), layout(false));
        assert_eq!((with.kind, without.kind), (Kind::Side, Kind::Row));
        assert!(with.lyrics.unwrap().left() > with.art.unwrap().right());
        assert!(without.header.is_some() && without.lyrics.is_none());
        // Nút hiện khi di chuột nằm trên ảnh bìa, và không tràn khỏi khung hẹp.
        for (width, over) in [(460., false), (220., true)] {
            let more = [("controls", "hover".into()), ("width", width.into())];
            let v = values(&[("layout", "side".into()), more[0].clone(), more[1].clone()]);
            let l = Layout::new(&v, Pos2::ZERO, true);
            assert!(l.frame.contains_rect(l.pill()));
            assert_eq!(l.pill().right() > l.lyrics.unwrap().left(), over, "{width}");
        }
    }

    #[test]
    fn buttons_follow_the_alignment() {
        let focus = |name: &str, align: &str| {
            let v = values(&[("layout", name.into()), ("text_align", align.into())]);
            let l = Layout::new(&v, Pos2::ZERO, true);
            (l.focus.x - l.frame.center().x).signum() * f32::from(l.focus != l.controls.center())
        };
        assert_eq!(["left", "center", "right"].map(|a| focus("vinyl", a)), [-1., 0., 1.]);
        // Hàng ngang có tên cố định bên trái nên không đổi.
        assert_eq!(["left", "center", "right"].map(|a| focus("row", a)), [0.; 3]);
    }

    #[test]
    fn the_line_being_sung_stays_in_the_middle() {
        let synced = (0..40).map(|i| (f64::from(i) * 5., format!("câu {i}"))).collect();
        let mut scene = song(Lookup::Found(Arc::new(Lyrics { synced, plain: vec![] })));
        let v = values(&[]);
        let middle = |scene: &Scene| {
            let mut motion = Motion::default();
            draw(scene, &v, &mut motion);
            let area = Layout::new(&v, Pos2::ZERO, true).lyrics.unwrap();
            let row = motion.lines.iter().find(|(r, _)| r.contains(area.center()));
            (motion.lines.len(), row.unwrap().1)
        };
        // 12 giây thuộc câu bắt đầu ở giây 10.
        let (count, at) = middle(&scene);
        assert!((3..=5).contains(&count));
        assert_eq!(at, 10.);
        scene.shift = 4.;
        assert_eq!(middle(&scene).1, 15.);
        // Đang kéo thì lời đi theo chỗ kéo tới.
        scene.dragging = Some(101.);
        assert_eq!(middle(&scene).1, 105.);
    }

    #[test]
    fn two_lines_show_the_current_and_the_next() {
        let music = Music::default();
        let mut stored = BTreeMap::new();
        music.templates()[1].apply(&music.settings(), &mut stored);
        let v = Values::resolve(&all_settings(&music), &stored);
        let shown = |lines: [&str; 4]| {
            let synced = (0..4).map(|i| (i as f64 * 5., lines[i].to_owned())).collect();
            let scene = song(Lookup::Found(Arc::new(Lyrics { synced, plain: vec![] })));
            let texts = draw(&scene, &v, &mut Motion::default());
            texts.into_iter().filter(|t| lines.contains(&t.as_str())).collect::<Vec<_>>()
        };
        // Giây 12 là câu thứ ba.
        assert_eq!(shown(["a", "b", "c", "d"]), ["c", "d"]);
        let long = "câu này dài nên chiếm trọn cả hai hàng của khung";
        assert_eq!(shown(["a", "b", long, "d"]), [long]);
    }

    #[test]
    fn lyrics_glide_without_jumps() {
        let ctx = Context::default();
        theme::install(&ctx);
        let v = values(&[]);
        let synced = (0..40).map(|i| (f64::from(i) * 5., format!("câu {i}"))).collect();
        let mut scene = song(Lookup::Found(Arc::new(Lyrics { synced, plain: vec![] })));
        let mut motion = Motion::default();
        let mut step = |scene: &Scene, dt| {
            let mut moving = false;
            let mut frame = ctx.run_ui(Default::default(), |ui| {
                let layout = Layout::new(&v, Pos2::ZERO, true);
                moving = scene.draw(ui.painter(), &layout, &v, &mut motion, Some(dt));
            });
            frame.textures_delta.clear();
            (motion.scroll, moving)
        };
        let (start, moving) = step(&scene, 0.);
        assert!(!moving);
        scene.at = 15.;
        // Khung đầu sau một quãng nghỉ dài không được nhảy.
        let mut last = step(&scene, 0.25).0;
        assert_eq!(last, start);
        let mut biggest = 0_f32;
        for _ in 0..40 {
            let (now, _) = step(&scene, 0.016);
            assert!(now >= last);
            biggest = biggest.max(now - last);
            last = now;
        }
        let total = last - start;
        assert!((total - 14. * LINE).abs() < 2., "{total}");
        assert!(biggest < total * 0.08, "{biggest}");
        assert!(!step(&scene, 0.016).1);
    }

    #[test]
    fn long_lines_are_never_cut_through() {
        let area = Rangef::new(100., 200.);
        let opacity = |min| row_opacity(Rangef::new(min, min + 20.), area, 0.25);
        assert_eq!((opacity(100.), opacity(180.)), (1., 1.));
        assert!((0.1..0.9).contains(&opacity(98.)));
        assert_eq!((opacity(94.), opacity(186.)), (0., 0.));

        // Mẫu Karaoke chứa trọn câu đang hát và hai câu dài hai hàng ở hai bên.
        let music = Music::default();
        let mut stored = BTreeMap::new();
        music.templates()[2].apply(&music.settings(), &mut stored);
        let v = Values::resolve(&all_settings(&music), &stored);
        let long = |i: usize| format!("câu {i} dài hơn bề rộng của khung nên phải xuống hàng");
        let line = |i| (i as f64 * 5., if i == 2 { "ngắn".into() } else { long(i) });
        let lyrics = Lyrics { synced: (0..5).map(line).collect(), plain: vec![] };
        let mut motion = Motion::default();
        draw(&song(Lookup::Found(Arc::new(lyrics))), &v, &mut motion);
        let height = |i: usize| {
            let row = motion.lines.iter().find(|(_, at)| *at == i as f64 * 5.);
            row.unwrap().0.height() / v.f32("lyrics_size")
        };
        // Hai hàng chữ cao hơn 2,5 lần cỡ chữ; thấp hơn tức là đã bị khung cắt bớt.
        assert!(height(2) < 1.5 && height(1) > 2.5, "{} {}", height(2), height(1));
        assert!((height(1) - height(3)).abs() < 0.01);
    }

    #[test]
    fn clicks_and_drags_become_commands() {
        use eframe::egui::{Event, PointerButton};
        let ctx = Context::default();
        theme::install(&ctx);
        let mut layout = Layout::new(&values(&[]), Pos2::ZERO, true);
        let mut now = session::tests::playing(12., Some(100.));
        let act = |layout: &Layout, now: &Playing, from: Pos2, to: Pos2| {
            // Giữ nguyên chỗ là chạm nhẹ: nhấn và thả trong cùng một khung hình.
            let tap = from == to;
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let mut dragging = None;
            let steps = if tap {
                vec![vec![button(from, true), button(to, false)]]
            } else {
                vec![
                    vec![button(from, true)],
                    vec![Event::PointerMoved(to)],
                    vec![button(to, false)],
                ]
            };
            for events in [vec![], vec![Event::PointerMoved(from)]].into_iter().chain(steps) {
                let input = eframe::egui::RawInput { events, ..Default::default() };
                let mut frame = ctx.run_ui(input, |ui| {
                    let mut scene = Scene { now: Some(Arc::new(now.clone())), ..Scene::default() };
                    let inside =
                        ui.rect_contains_pointer(Rect::from_min_size(Pos2::ZERO, layout.size));
                    scene.interact(ui, layout, inside);
                    dragging = scene.dragging.or(dragging);
                });
                frame.textures_delta.clear();
            }
            (session::tests::SENT.take(), dragging.is_some())
        };
        let [back, toggle, next] = layout.buttons().map(|r| r.center());
        assert_eq!(act(&layout, &now, back, back).0, [Command::Back]);
        assert_eq!(act(&layout, &now, toggle, toggle).0, [Command::Pause]);
        assert_eq!(act(&layout, &now, next, next).0, [Command::Next]);
        now.playing = false;
        assert_eq!(act(&layout, &now, toggle, toggle).0, [Command::Play]);

        let wave = layout.wave.unwrap();
        let at = |part: f32| pos2(wave.left() + wave.width() * part, wave.center().y);
        let seek = |(sent, dragging): (Vec<Command>, bool)| match sent[..] {
            [Command::Seek(to)] => (to.round(), dragging),
            _ => panic!("{sent:?}"),
        };
        assert_eq!(seek(act(&layout, &now, at(0.25), at(0.25))).0, 25.);
        assert_eq!(seek(act(&layout, &now, at(0.25), at(0.251))).0, 25.);
        // Kéo ra ngoài khung vẫn dừng ở cuối bài, và chỉ tua một lần khi thả.
        assert_eq!(seek(act(&layout, &now, at(0.25), at(0.75))), (75., true));
        assert_eq!(seek(act(&layout, &now, at(0.5), at(3.))).0, 100.);

        // Thanh tua dùng được cả khi sóng không ở hàng riêng.
        let v = values(&[("bar", "wavy".into()), ("wave_place", "back".into())]);
        let with_bar = Layout::new(&v, Pos2::ZERO, true);
        let bar = with_bar.bar.unwrap();
        let on = |part: f32| pos2(bar.left() + bar.width() * part, bar.center().y);
        assert_eq!(seek(act(&with_bar, &now, on(0.25), on(0.25))).0, 25.);
        assert_eq!(seek(act(&with_bar, &now, on(0.25), on(0.75))), (75., true));

        (now.can_seek, now.can_next) = (false, false);
        assert!(act(&layout, &now, at(0.5), at(0.5)).0.is_empty());
        assert!(act(&layout, &now, next, next).0.is_empty());

        // Nút ẩn vẫn bấm được khi chuột vào khung, ở cả ba kiểu bố cục.
        for show in ["all", "wave", "lyrics"] {
            let v = values(&[("show", show.into()), ("controls", "hover".into())]);
            layout = Layout::new(&v, Pos2::ZERO, true);
            let toggle = layout.buttons()[1].center();
            assert_eq!(act(&layout, &now, toggle, toggle).0, [Command::Play], "{show}");
        }
    }

    #[test]
    fn only_the_chosen_part_takes_room() {
        let layout = |show: &str, words| {
            let v = values(&[("show", show.into()), ("controls", "hover".into())]);
            Layout::new(&v, Pos2::ZERO, words)
        };
        let parts = |l: &Layout| (l.header.is_some(), l.wave.is_some(), l.lyrics.is_some());
        assert_eq!(parts(&layout("all", true)), (true, true, true));
        assert_eq!(parts(&layout("wave", true)), (false, true, false));
        assert_eq!(parts(&layout("lyrics", true)), (false, false, true));
        // Không có lời thì bỏ phần lời; chỉ hiện lời thì còn một dòng tên để widget không mất hẳn.
        assert_eq!(parts(&layout("all", false)), (true, true, false));
        assert!(layout("all", false).size.y < layout("all", true).size.y);
        let bare = layout("lyrics", false);
        assert!(bare.brief && parts(&bare) == (true, false, false));
        let v = values(&[("show", "lyrics".into())]);
        let texts = draw(&song(Lookup::Missing), &v, &mut Motion::default());
        assert!(texts.contains(&"Bài  ·  Ca sĩ".to_owned()), "{texts:?}");
        // Nút nằm trong khung, và không đè lên dòng tên bài.
        for (show, words) in [("all", true), ("wave", true), ("lyrics", false)] {
            let l = layout(show, words);
            let frame = Rect::from_min_size(Pos2::ZERO, l.size);
            assert!(l.buttons().iter().all(|b| frame.contains_rect(*b)), "{show}");
        }
        // Chỉ hiện sóng thì không tra lời.
        assert!(!shows(&values(&[("show", "wave".into())]), "lyrics"));
        // Cài đặt chỉ còn nhóm liên quan.
        let keys = |show: &str| {
            let all = Music::default().display_settings(&values(&[("show", show.into())]));
            all.iter().map(|g| g.fields[0].key.clone()).collect::<Vec<_>>()
        };
        assert_eq!(keys("wave"), ["show", "wave", "beat", "scale"]);
        assert_eq!(keys("lyrics"), ["show", "lyrics", "beat", "scale"]);
    }

    #[test]
    fn settings_without_effect_are_hidden() {
        let shown = |changes: &[(&str, Value)]| {
            let v = values(changes);
            let all = settings::schema();
            let keys = all.iter().flat_map(|g| &g.fields).map(|f| f.key.clone());
            keys.filter(|key| relevant(key, &v)).collect::<Vec<_>>()
        };
        let has = |changes: &[(&str, Value)], key: &str| shown(changes).contains(&key.to_owned());
        let ring = [("layout", "vinyl".into()), ("wave_style", "ring".into())];
        assert!(has(&ring, "art_size") && !has(&ring, "wave_place") && !has(&ring, "cover_shape"));
        assert!(has(&[], "wave_rest") && !has(&[], "wave_second") && !has(&[], "art_size"));
        let two = [("wave_tint", "two".into())];
        assert!(has(&two, "wave_second") && !has(&two, "wave_rest"));
        assert!(!has(&[("show", "wave".into())], "layout"));
        assert!(has(&[("backdrop", "cover".into())], "backdrop_blur"));
        assert!(!has(&[("cover", false.into())], "cover_shape"));
    }

    /// Mọi đỉnh tam giác gửi cho card đồ họa, để so chính xác hai hình.
    fn drawn(ctx: &Context, scene: &Scene, v: &Values, motion: &mut Motion) -> Vec<[u32; 5]> {
        let mut frame = ctx.run_ui(Default::default(), |ui| {
            let layout = Layout::new(v, Pos2::ZERO, true);
            scene.draw_back(ui.painter(), &layout, v, motion, 0.8);
            scene.draw(ui.painter(), &layout, v, motion, None);
        });
        frame.textures_delta.clear();
        let mut all = Vec::new();
        for part in ctx.tessellate(frame.shapes, 1.) {
            let eframe::egui::epaint::Primitive::Mesh(mesh) = part.primitive else { continue };
            all.extend(mesh.vertices.iter().map(|at| {
                let [x, y, u, v] = [at.pos.x, at.pos.y, at.uv.x, at.uv.y].map(f32::to_bits);
                [x, y, u, v, u32::from_le_bytes(at.color.to_array())]
            }));
        }
        all
    }

    #[test]
    fn stopped_music_looks_exactly_like_the_still_picture() {
        let ctx = Context::default();
        theme::install(&ctx);
        for name in LAYOUTS {
            for backdrop in ["plain", "glow", "gradient", "cover"] {
                let v = values(&[("layout", name.into()), ("backdrop", backdrop.into())]);
                let scene = Scene::demo(&v);
                let still = drawn(&ctx, &scene, &v, &mut Motion::default());
                let mut motion = Motion::default();
                let step = |motion: &mut Motion, on: bool| {
                    motion.beat.feel(if on { 0.3 } else { 0. }, 0.016);
                    motion.drift.step(on && backdrop::drifts(&v), 0.016);
                };
                for _ in 0..10 {
                    step(&mut motion, true);
                }
                let lively = Layout::new(&v, Pos2::ZERO, true).pulses(&v) || backdrop::drifts(&v);
                let now = drawn(&ctx, &scene, &v, &mut motion);
                assert_eq!(now != still, lively, "{name} {backdrop}");
                for _ in 0..200 {
                    step(&mut motion, false);
                }
                assert!(drawn(&ctx, &scene, &v, &mut motion) == still, "{name} {backdrop}");
            }
        }
    }

    #[test]
    fn pulses_never_leave_the_frame() {
        for name in ["cover", "vinyl", "cassette", "side"] {
            let v = values(&[("layout", name.into()), ("art_size", 1.into())]);
            let l = Layout::new(&v, Pos2::ZERO, true);
            let most = 1. + SWELL * 1.5;
            assert!(most <= 1.031);
            let art = l.art.unwrap();
            let big = Rect::from_center_size(art.center(), art.size() * most);
            assert!(l.frame.contains_rect(big), "{name}");
        }
    }

    #[test]
    fn a_new_song_replaces_the_old_one_gradually() {
        let cover = |r| {
            let image = eframe::egui::ColorImage::filled([2, 2], Color32::from_rgb(r, 90, 90));
            Some(Arc::new(Cover { color: image.pixels()[0], image, large: None }))
        };
        let v = values(&[("accent_tint", "cover".into()), ("layout", "cover".into())]);
        let mut motion = Motion::default();
        let mut step = |title: &str, cover: &Option<Arc<Cover>>, v: &Values| {
            let mut now = session::tests::playing(12., Some(100.));
            (now.track.title, now.cover) = (title.into(), cover.clone());
            let mut scene = Scene { now: Some(Arc::new(now)), ..Scene::default() };
            let changing = scene.follow(&mut motion, v, 0.1);
            (scene, changing)
        };
        let (first, second) = (cover(250), cover(160));
        assert!(!step("a", &first, &v).1);
        // Tên đổi trước, ảnh cũ ở lại cho tới khi ảnh mới tới.
        let (scene, changing) = step("b", &None, &v);
        assert!(changing && scene.leaving().is_none());
        assert_eq!((scene.names().0.as_str(), scene.names().2), ("a", 1.));
        assert_eq!(scene.cover().map(Arc::as_ptr), first.as_ref().map(Arc::as_ptr));
        let (scene, _) = step("b", &second, &v);
        assert_eq!(scene.accent(&v), accent_of(&v, first.as_ref()));
        let mut last = 1.;
        for _ in 0..5 {
            let (scene, changing) = step("b", &second, &v);
            let left = scene.leaving().unwrap().1;
            assert!(changing && left < last);
            last = left;
        }
        let (scene, changing) = step("b", &second, &v);
        assert!(!changing && scene.leaving().is_none());
        assert_eq!((scene.names().0.as_str(), scene.names().2), ("b", 1.));
        assert_eq!(scene.accent(&v), accent_of(&v, second.as_ref()));
        // Bài không có ảnh thì chỉ đợi một lúc.
        assert!(step("c", &None, &v).0.cover().is_some());
        for _ in 0..20 {
            step("c", &None, &v);
        }
        let (scene, changing) = step("c", &None, &v);
        assert!(!changing && scene.cover().is_none());
        // Tắt đi thì đổi ngay.
        let off = values(&[("change", false.into())]);
        assert!(!step("d", &first, &off).1);
    }

    #[test]
    fn motion_settings_show_only_where_they_matter() {
        let on = |key: &str, changes: &[(&str, Value)]| relevant(key, &values(changes));
        // Hàng ngang nền một màu không có gì phập phồng, nên cũng không nghe loa vì nó.
        assert!(!on("beat", &[]) && !on("drift", &[]) && on("change", &[]));
        assert!(on("beat", &[("layout", "vinyl".into())]));
        assert!(!on("drift", &[("layout", "vinyl".into())]));
        assert!(on("beat", &[("backdrop", "glow".into())]));
        let off = [("backdrop", "glow".into()), ("beat", false.into())];
        assert!(on("beat", &off) && !on("beat_size", &off));
        assert!(on("drift", &[("backdrop", "cover".into())]));
        for name in LAYOUTS {
            let v = values(&[("layout", name.into())]);
            let pulses = Layout::new(&v, Pos2::ZERO, true).pulses(&v);
            assert_eq!(relevant("beat", &v), pulses, "{name}");
        }
    }

    #[test]
    fn cover_colors_stay_readable() {
        let light = |c: Color32| !theme::is_dark(c);
        for color in [Color32::BLACK, Color32::from_rgb(20, 0, 90), Color32::WHITE] {
            assert!(light(readable(color, Color32::BLACK)));
            assert!(!light(readable(color, Color32::WHITE)));
        }
        let vivid = Color32::from_rgb(250, 160, 40);
        assert_eq!(readable(vivid, Color32::BLACK), vivid);
    }

    #[test]
    fn templates_change_the_look_but_not_the_timing() {
        let music = Music::default();
        let mut stored = BTreeMap::from([
            ("lyrics_shift".to_owned(), Value::from(1.5)),
            ("wave_bars".to_owned(), Value::from(90.)),
            ("beat".to_owned(), Value::from(false)),
        ]);
        for template in music.templates() {
            template.apply(&music.settings(), &mut stored);
            let v = Values::resolve(&all_settings(&music), &stored);
            assert_eq!((v.f64("lyrics_shift"), v.bool("beat")), (1.5, false));
            // Giá trị của mẫu phải hợp lệ, nếu không sẽ lặng lẽ về mặc định.
            for (key, value) in &template.values {
                assert_eq!(v.0.get(key), Some(value), "{}: {key}", template.name);
            }
        }
    }

    #[test]
    fn size_follows_settings() {
        let size = |v: &Values| Layout::new(v, Pos2::ZERO, true).size;
        let small = size(&values(&[("wave", false.into()), ("lyrics", false.into())]));
        assert_eq!(small, vec2(300., 14. + HEADER + GAP + CONTROLS + 14.));
        assert!(size(&values(&[])).y > small.y);
        assert_eq!(size(&values(&[("scale", 2.0.into())])), size(&values(&[])) * 2.);
        assert_eq!(
            (clock(65.4), clock(3725.), clock(-1.)),
            ("1:05".into(), "1:02:05".into(), "0:00".into())
        );
    }
}
