//! Trình phát nhạc: hiện và điều khiển bài đang phát trong app khác, kèm sóng nhạc và lời.

mod lyrics;
mod session;
mod spectrum;
mod wave;
mod web;

use super::clock::settings::{color, slider, toggle};
use super::{Cx, FieldKind, Manifest, SettingField, SettingGroup, Template, Tick, Values, Widget};
use super::{settings_button, truncated};
use crate::i18n::t;
use crate::theme::{self, Icon};
use eframe::egui::{
    Align, Align2, Color32, CornerRadius, Galley, Painter, Pos2, Rangef, Rect, Sense, Stroke,
    TextureHandle, TextureId, TextureOptions, Ui, Vec2, pos2, vec2,
};
use eframe::egui::{
    epaint::{Mesh, RectShape, Vertex},
    text::LayoutJob,
};
use lyrics::{Lookup, Lyrics};
use serde_json::Value;
use session::{Command, Cover, Playing, Track};
use std::f32::consts::TAU;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const PAD: Vec2 = vec2(16., 14.);
const HEADER: f32 = 48.;
const CONTROLS: f32 = 32.;
const GAP: f32 = 10.;
/// Bề rộng của ba nút đứng cạnh nhau.
const BUTTONS: f32 = 106.;
/// Chiều cao phần tên khi chỉ có một dòng.
const BRIEF: f32 = 24.;
/// Chiều cao một dòng lời so với cỡ chữ.
const LINE: f32 = 1.65;
/// Số giây ảnh bìa xoay hết một vòng.
const TURN: f32 = 12.;
const FRAME: Duration = Duration::from_millis(16);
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
        let x = (self.age / GLIDE).clamp(0., 1.);
        x * x * (3. - 2. * x)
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
    cover: Option<(Arc<Cover>, TextureHandle)>,
    /// Góc xoay của ảnh bìa.
    angle: f32,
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
        use SettingField as F;
        let styles = [
            ("bars", t("Cột")),
            ("mirror", t("Cột đối xứng")),
            ("line", t("Đường sóng")),
            ("dots", t("Chấm")),
        ];
        let shift = FieldKind::Slider { min: -5., max: 5., step: 0.1, percent: false };
        vec![
            SettingGroup::new(
                t("Nội dung"),
                vec![
                    F::choice(
                        "show",
                        t("Kiểu hiển thị"),
                        &[("all", t("Đầy đủ")), ("wave", t("Chỉ sóng")), ("lyrics", t("Chỉ lời"))],
                    ),
                    F::choice(
                        "controls",
                        t("Nút điều khiển"),
                        &[("always", t("Luôn hiện")), ("hover", t("Khi di chuột vào"))],
                    ),
                    toggle("cover", t("Hiện ảnh bìa"), true),
                    F::choice(
                        "cover_motion",
                        t("Ảnh bìa"),
                        &[("still", t("Đứng yên")), ("spin", t("Xoay theo nhạc"))],
                    ),
                    toggle("times", t("Hiện thời gian"), true),
                ],
            ),
            SettingGroup::new(
                t("Sóng nhạc"),
                vec![
                    toggle("wave", t("Hiện sóng nhạc"), true),
                    F::choice("wave_style", t("Kiểu"), &styles),
                    slider("wave_bars", t("Số cột"), [12., 96., 1.], 48.),
                    slider("wave_height", t("Chiều cao"), [16., 120., 1.], 36.),
                    slider("wave_gain", t("Độ nhạy"), [0.3, 2., 0.05], 1.),
                    slider("wave_smooth", t("Độ mượt"), [0., 1., 0.05], 0.5),
                    F::choice(
                        "wave_tint",
                        t("Màu sóng"),
                        &[("own", t("Tự chọn")), ("cover", t("Theo ảnh bìa"))],
                    ),
                    color("wave_color", t("Màu phần đã phát"), "#DADADA"),
                    color("wave_rest", t("Màu phần còn lại"), "#5C5C5C"),
                ],
            ),
            SettingGroup::new(
                t("Lời bài hát"),
                vec![
                    toggle("lyrics", t("Hiện lời, tra trên lrclib.net"), true),
                    slider("lyrics_lines", t("Số dòng"), [1., 9., 1.], 3.),
                    slider("lyrics_size", t("Cỡ chữ"), [10., 32., 1.], 14.),
                    F::choice(
                        "lyrics_align",
                        t("Căn lề"),
                        &[("center", t("Giữa")), ("left", t("Trái"))],
                    ),
                    color("lyrics_color", t("Màu dòng đang hát"), "#DADADA"),
                    color("lyrics_rest", t("Màu dòng khác"), "#8F8F8F"),
                    F::new("lyrics_shift", t("Hiện lời sớm hơn (giây)"), shift, 0.),
                ],
            ),
            SettingGroup::new(
                t("Giao diện"),
                vec![
                    slider("scale", t("Kích thước"), [0.7, 2.5, 0.05], 1.),
                    slider("width", t("Chiều rộng"), [220., 560., 10.], 300.),
                    color("digits", t("Màu chữ"), "#DADADA"),
                    color("label_color", t("Màu chữ phụ"), "#8F8F8F"),
                ],
            ),
        ]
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
        let s = |text: &str| Value::from(text);
        let n = |x: f64| Value::from(x);
        vec![
            Template::new(t("Mặc định"), []),
            Template::new(
                t("Gọn"),
                [
                    ("lyrics_lines", n(2.)),
                    ("times", false.into()),
                    ("wave_height", n(20.)),
                    ("width", n(240.)),
                ],
            ),
            Template::new(
                "Karaoke",
                [
                    ("width", n(520.)),
                    // Đủ cho câu đang hát cùng câu trước và sau, kể cả khi hai câu đó dài hai hàng.
                    ("lyrics_lines", n(5.)),
                    ("lyrics_size", n(22.)),
                    ("lyrics_color", s("#FFFFFF")),
                    ("wave_style", s("line")),
                    ("wave_height", n(28.)),
                    ("wave_bars", n(32.)),
                    ("window.background", s("#0E0E0E")),
                    ("window.opacity", n(0.85)),
                ],
            ),
            Template::new(
                t("Sóng lớn"),
                [
                    ("lyrics", false.into()),
                    ("width", n(420.)),
                    ("wave_style", s("mirror")),
                    ("wave_height", n(96.)),
                    ("wave_bars", n(64.)),
                ],
            ),
        ]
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
        let back = values.color("window.background");
        p.rect_filled(rect, values.f32("window.radius") * scale, back);
        let mut motion = Motion { levels: demo_levels(&values), ..Default::default() };
        let scene = Scene::demo();
        scene.draw(&p, &Layout::new(&values, rect.min, true), &values, &mut motion, None);
    }

    fn ui(&self, ui: &mut Ui, cx: &mut Cx<'_>) -> Vec2 {
        let v = cx.values;
        let (now, _) = session::watch();
        // Trang tùy chỉnh luôn có cái để xem khi chỉnh, kể cả lúc không có nhạc.
        let demo = now.is_none() && cx.preview;
        let mut scene = match now {
            Some(now) => Scene::live(now, v),
            None if cx.preview => Scene::demo(),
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

        let spinning = running && layout.spins(v);
        if spinning {
            motion.angle = (motion.angle + dt * TAU / TURN) % TAU;
        }
        if layout.wave.is_some() {
            let target = if demo {
                demo_levels(v)
            } else if running {
                let gain = v.f32("wave_gain");
                let bands = spectrum::bands(v.f32("wave_bars") as usize);
                bands.into_iter().map(|l| (l * gain).min(1.)).collect()
            } else {
                vec![0.; v.f32("wave_bars") as usize]
            };
            wave::ease(&mut motion.levels, &target, v.f32("wave_smooth"), dt);
        }
        if !cx.preview {
            scene.interact(ui, &layout, inside);
        }
        motion.lines.clear();
        let moving = scene.draw(ui.painter(), &layout, v, &mut motion, Some(dt));
        let settling = motion.levels.iter().any(|l| *l > 0.004) && layout.wave.is_some();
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

        if moving || (settling && !demo) || (running && layout.wave.is_some()) || spinning {
            ui.ctx().request_repaint_after(FRAME);
        } else if running {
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

/// Chỗ của từng phần, tính từ cài đặt và việc bài có lời hay không.
struct Layout {
    s: f32,
    size: Vec2,
    header: Option<Rect>,
    /// Phần tên chỉ có một dòng, không ảnh bìa: chọn chỉ hiện lời mà bài không có lời.
    brief: bool,
    wave: Option<Rect>,
    controls: Rect,
    place: Place,
    lyrics: Option<Rect>,
}

impl Layout {
    fn new(v: &Values, origin: Pos2, words: bool) -> Self {
        let s = v.f32("scale");
        let width = v.f32("width") * s - PAD.x * 2. * s;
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
        let header = (all || brief).then(|| take(if brief { BRIEF } else { HEADER }));
        let wave = shows(v, "wave").then(|| take(v.f32("wave_height")));
        let place = match header {
            Some(_) if all && v.str("controls") == "always" => Place::Row,
            Some(_) if all => Place::Header,
            _ => Place::Middle,
        };
        let row = (place == Place::Row).then(|| take(CONTROLS));
        let lyrics = lyrics.then(|| take(v.f32("lyrics_lines") * v.f32("lyrics_size") * LINE));
        let size = vec2(v.f32("width") * s, y - origin.y + (PAD.y - GAP) * s);
        let controls = match (row, header) {
            (Some(row), _) => row,
            (None, Some(header)) if place == Place::Header => {
                let size = vec2(BUTTONS, CONTROLS) * s;
                Rect::from_min_size(header.max - size + vec2(0., 3. * s), size)
            }
            _ => Rect::from_center_size(origin + size / 2., vec2(BUTTONS, CONTROLS) * s),
        };
        Self { s, size, header, brief, wave, controls, place, lyrics }
    }

    /// Nền của các nút khi chúng đè lên nội dung.
    fn pill(&self) -> Rect {
        self.controls.expand2(vec2(8., 2.) * self.s)
    }

    fn spins(&self, v: &Values) -> bool {
        self.header.is_some() && !self.brief && v.bool("cover") && v.str("cover_motion") == "spin"
    }

    /// Ba nút: bài trước, phát, bài sau.
    fn buttons(&self) -> [Rect; 3] {
        let c = self.controls.center();
        [(-40., 26.), (0., CONTROLS), (40., 26.)].map(|(x, side)| {
            Rect::from_center_size(c + vec2(x * self.s, 0.), Vec2::splat(side * self.s))
        })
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

    fn demo() -> Self {
        let line = |i: usize| (i as f64 * 10., t("Lời bài hát").to_owned());
        Self {
            now: Some(Arc::new(Playing {
                track: Track {
                    title: t("Tên bài hát").into(),
                    artist: t("Ca sĩ").into(),
                    album: String::new(),
                },
                cover: None,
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
        let length = now.length.filter(|_| now.can_seek);
        if let (Some(area), Some(length)) = (layout.wave, length) {
            let id = ui.scope_id().with("music-seek");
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
        if layout.place == Place::Middle && layout.wave.is_none() {
            content.multiply_opacity(1. - 0.85 * self.controls);
        }
        self.draw_header(&content, layout, v, motion);

        let now = self.now.as_deref();
        let shown = self.dragging.unwrap_or(self.at);
        let length = now.and_then(|n| n.length);
        if let Some(area) = layout.wave {
            let cover =
                now.and_then(|n| n.cover.as_ref()).filter(|_| v.str("wave_tint") == "cover");
            let (played, rest) = match cover {
                Some(cover) => {
                    let color = readable(cover.color, v.color("window.background"));
                    (color, theme::tint(color, 0.35))
                }
                None => (v.color("wave_color"), v.color("wave_rest")),
            };
            let look = wave::Look { style: v.str("wave_style"), played, rest, scale: s };
            let progress = match (now, length) {
                (None, _) => Some(0.),
                (_, length) => length.map(|l| (shown / l) as f32),
            };
            wave::draw(p, area, &motion.levels, progress, &look);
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
            if layout.wave.is_some() {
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
            let color = if on { strong } else { theme::tint(label, 0.35) };
            theme::draw_icon(p, rect.center(), rect.height() * 0.27, icon, color);
        }
        if v.bool("times") && layout.place == Place::Row {
            let font = theme::body(11. * s);
            let c = layout.controls;
            let color = if self.dragging.is_some() { text } else { label };
            let at = clock(shown);
            theme::text(p, c.left_center(), Align2::LEFT_CENTER, &at, font.clone(), color);
            if let Some(length) = now.length {
                let end = clock(length);
                theme::text(p, c.right_center(), Align2::RIGHT_CENTER, &end, font, label);
            }
        }
    }

    fn draw_header(&self, p: &Painter, layout: &Layout, v: &Values, motion: &mut Motion) {
        let s = layout.s;
        let (text, label) = (v.color("digits"), v.color("label_color"));
        let Some(mut area) = layout.header else { return };
        if v.bool("cover") && !layout.brief {
            let rect = Rect::from_min_size(area.min, Vec2::splat(area.height()));
            let spin = layout.spins(v);
            let round = if spin { rect.height() / 2. } else { 6. * s };
            let radius = CornerRadius::same(round as u8);
            match self.now.as_ref().and_then(|n| n.cover.as_ref()) {
                Some(cover) => {
                    if motion.cover.as_ref().is_none_or(|(old, _)| !Arc::ptr_eq(old, cover)) {
                        let texture = p.ctx().load_texture(
                            "cover",
                            cover.image.clone(),
                            TextureOptions::LINEAR,
                        );
                        motion.cover = Some((cover.clone(), texture));
                    }
                    if let Some((_, texture)) = motion.cover.as_ref().filter(|_| spin) {
                        let edge = theme::tint(label, 0.5);
                        p.add(disc(texture.id(), rect, motion.angle));
                        // Viền che mép răng cưa của hình tròn ghép từ tam giác.
                        p.circle_stroke(rect.center(), round, Stroke::new(1.5 * s, edge));
                        p.circle_filled(rect.center(), 4. * s, v.color("window.background"));
                    } else if let Some((_, texture)) = &motion.cover {
                        let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
                        let shape = RectShape::filled(rect, radius, Color32::WHITE);
                        p.add(shape.with_texture(texture.id(), uv));
                    }
                }
                None => {
                    motion.cover = None;
                    p.rect_filled(rect, radius, theme::tint(label, 0.2));
                    theme::draw_icon(p, rect.center(), rect.height() * 0.22, Icon::Music, label);
                }
            }
            area.min.x = rect.right() + 12. * s;
        }
        // Chừa chỗ cho nút cài đặt ở góc.
        let width = area.width() - 16. * s;
        let hover = layout.place == Place::Header && self.now.is_some();
        // Nút chỉ chiếm nửa dưới, nên dòng tên giữ nguyên còn dòng ca sĩ nhường chỗ.
        let below = if hover && self.controls > 0. { area.width() - BUTTONS * s } else { width };
        let line = |text: String, font, color, width| truncated(p, text, font, color, width);
        let lines: Vec<(Arc<Galley>, Color32)> = match self.now.as_deref() {
            Some(now) if layout.brief => {
                let words = [now.track.title.clone(), lyrics::clean_artist(&now.track.artist)];
                let words = words.into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>();
                vec![(line(words.join("  ·  "), theme::body(13. * s), label, width), label)]
            }
            Some(now) => {
                // Không có hàng nút thì thời gian tạm thay tên ca sĩ khi cần tới.
                let busy = self.dragging.is_some() || self.controls > 0.5;
                let second = if hover && busy && v.bool("times") {
                    let at = clock(self.dragging.unwrap_or(self.at));
                    now.length.map_or(at.clone(), |l| format!("{at} / {}", clock(l)))
                } else {
                    lyrics::clean_artist(&now.track.artist)
                };
                [
                    (now.track.title.clone(), theme::semibold(14.5 * s), text, width),
                    (second, theme::body(12. * s), label, below),
                ]
                .into_iter()
                .filter(|(words, ..)| !words.is_empty())
                .map(|(words, font, color, width)| (line(words, font, color, width), color))
                .collect()
            }
            None => {
                let words = t("Chưa có nhạc đang phát").into();
                vec![(line(words, theme::body(13. * s), label, width), label)]
            }
        };
        let gap = 3. * s;
        let height: f32 = lines.iter().map(|(g, _)| g.size().y + gap).sum::<f32>() - gap;
        let mut y = area.center().y - height / 2.;
        for (galley, color) in lines {
            let next = y + galley.size().y + gap;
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
                let mut job = LayoutJob::simple(
                    line.into(),
                    theme::semibold(size),
                    Color32::PLACEHOLDER,
                    area.width(),
                );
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

/// Hình tròn cắt từ giữa ảnh, xoay `angle` radian.
fn disc(texture: TextureId, rect: Rect, angle: f32) -> Mesh {
    const SIDES: u32 = 64;
    let mut mesh = Mesh::with_texture(texture);
    let vertex = |pos, uv| Vertex { pos, uv, color: Color32::WHITE };
    mesh.vertices.push(vertex(rect.center(), pos2(0.5, 0.5)));
    for i in 0..SIDES {
        let a = i as f32 / SIDES as f32 * TAU;
        let pos = rect.center() + Vec2::angled(a + angle) * rect.width() / 2.;
        mesh.vertices.push(vertex(pos, pos2(0.5, 0.5) + Vec2::angled(a) * 0.5));
        mesh.add_triangle(0, i + 1, (i + 1) % SIDES + 1);
    }
    mesh
}

/// Chỉnh độ sáng của `color` cho đủ nổi trên nền `back`, giữ sắc màu.
fn readable(color: Color32, back: Color32) -> Color32 {
    let dark = theme::contrast(back) == theme::TEXT;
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
            scene.draw(ui.painter(), &Layout::new(v, Pos2::ZERO, words), v, motion, None);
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
        for style in ["bars", "mirror", "line", "dots"] {
            let v = values(&[("wave_style", style.into())]);
            let mut motion = Motion { levels: demo_levels(&v), ..Default::default() };
            assert!(draw(&Scene::demo(), &v, &mut motion).contains(&"1:24".to_owned()));
        }
        let v = values(&[]);
        let texts = draw(&song(Lookup::Searching), &v, &mut Motion::default());
        assert!(texts.iter().any(|t| t == "Đang tìm lời…"), "{texts:?}");
        let texts = draw(&Scene::default(), &v, &mut Motion::default());
        assert_eq!(texts, ["Chưa có nhạc đang phát"]);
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
        assert_eq!(keys("wave"), ["show", "wave", "scale"]);
        assert_eq!(keys("lyrics"), ["show", "lyrics", "scale"]);
    }

    #[test]
    fn cover_colors_stay_readable() {
        let light = |c: Color32| theme::contrast(c) != theme::TEXT;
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
        ]);
        for template in music.templates() {
            template.apply(&music.settings(), &mut stored);
            let v = Values::resolve(&all_settings(&music), &stored);
            assert_eq!(v.f64("lyrics_shift"), 1.5);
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
