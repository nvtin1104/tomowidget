//! Trình phát nhạc: hiện và điều khiển bài đang phát trong app khác, kèm sóng nhạc và lời.

mod lyrics;
mod session;
mod spectrum;
mod wave;

use super::clock::settings::{color, slider, toggle};
use super::{Cx, FieldKind, Manifest, SettingField, SettingGroup, Template, Tick, Values, Widget};
use super::{settings_button, truncated};
use crate::i18n::t;
use crate::theme::{self, Icon};
use eframe::egui::{
    Align, Align2, Color32, ColorImage, CornerRadius, Galley, Painter, Pos2, Rangef, Rect, Sense,
    TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
};
use eframe::egui::{epaint::RectShape, text::LayoutJob};
use lyrics::{Lookup, Lyrics};
use serde_json::Value;
use session::{Command, Playing, Track};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const PAD: Vec2 = vec2(16., 14.);
const HEADER: f32 = 48.;
const CONTROLS: f32 = 32.;
const GAP: f32 = 10.;
/// Chiều cao một dòng lời so với cỡ chữ.
const LINE: f32 = 1.65;
const FRAME: Duration = Duration::from_millis(33);

/// Phiên bản của bài đang phát và của lời.
type Seen = (u64, u64);

#[derive(Default)]
struct Motion {
    /// Độ cao các cột đang vẽ.
    levels: Vec<f32>,
    /// Vị trí cuộn của lời ở tỉ lệ 1.
    scroll: f32,
    track: Track,
    last: Option<Instant>,
    cover: Option<(Arc<ColorImage>, TextureHandle)>,
    /// Các câu đang thấy và mốc của chúng, để bấm vào thì tua tới.
    lines: Vec<(Rect, f64)>,
}

#[derive(Default)]
pub struct Music {
    seen: Mutex<Option<Seen>>,
    motion: Mutex<Motion>,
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
                t("Sóng nhạc"),
                vec![
                    toggle("wave", t("Hiện sóng nhạc"), true),
                    F::choice("wave_style", t("Kiểu"), &styles),
                    slider("wave_bars", t("Số cột"), [12., 96., 1.], 48.),
                    slider("wave_height", t("Chiều cao"), [16., 120., 1.], 36.),
                    slider("wave_gain", t("Độ nhạy"), [0.3, 2., 0.05], 1.),
                    slider("wave_smooth", t("Độ mượt"), [0., 1., 0.05], 0.5),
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
                    toggle("cover", t("Hiện ảnh bìa"), true),
                    toggle("times", t("Hiện thời gian"), true),
                    color("digits", t("Màu chữ"), "#DADADA"),
                    color("label_color", t("Màu chữ phụ"), "#8F8F8F"),
                ],
            ),
        ]
    }

    fn templates(&self) -> Vec<Template> {
        let s = |text: &str| Value::from(text);
        let n = |x: f64| Value::from(x);
        vec![
            Template::new(t("Mặc định"), []),
            Template::new(
                t("Gọn"),
                [
                    ("lyrics", false.into()),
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
            Some(now) if values.bool("lyrics") => lyrics::watch(&now.track, now.length).1,
            _ => 0,
        };
        let new = Some((version, words));
        let mut seen = lock(&self.seen);
        Tick { changed: std::mem::replace(&mut *seen, new) != new, sound: None }
    }

    fn natural_size(&self, _: &Ui, values: &Values) -> Option<Vec2> {
        let mut values = values.clone();
        values.set("scale", 1.);
        Some(Layout::new(&values, Pos2::ZERO).size)
    }

    fn sample(&self, ui: &Ui, area: Rect, values: &Values) {
        let mut values = values.clone();
        values.set("scale", 1.);
        let size = Layout::new(&values, Pos2::ZERO).size;
        let scale = (area.width() / size.x).min(area.height() / size.y);
        values.set("scale", scale);
        let rect = Rect::from_center_size(area.center(), size * scale);
        let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        let back = values.color("window.background");
        p.rect_filled(rect, values.f32("window.radius") * scale, back);
        let mut motion = Motion { levels: demo_levels(&values), ..Default::default() };
        let scene = Scene::demo();
        scene.draw(&p, &Layout::new(&values, rect.min), &values, &mut motion, None);
    }

    fn ui(&self, ui: &mut Ui, cx: &mut Cx<'_>) -> Vec2 {
        let v = cx.values;
        let layout = Layout::new(v, ui.max_rect().min);
        let (now, _) = session::watch();
        // Trang tùy chỉnh luôn có cái để xem khi chỉnh, kể cả lúc không có nhạc.
        let demo = now.is_none() && cx.preview;
        let mut scene = match now {
            Some(now) => Scene::live(now, v),
            None if cx.preview => Scene::demo(),
            None => Scene::default(),
        };
        let mut motion = lock(&self.motion);
        let now = Instant::now();
        let dt = motion.last.replace(now).map_or(0., |at| now.duration_since(at).as_secs_f32());
        let dt = dt.min(0.25);
        let running = scene.now.as_ref().is_some_and(|p| p.playing);

        if v.bool("wave") {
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
            scene.interact(ui, &layout);
        }
        motion.lines.clear();
        let moving = scene.draw(ui.painter(), &layout, v, &mut motion, Some(dt));
        let settling = motion.levels.iter().any(|l| *l > 0.004) && v.bool("wave");
        let lines = std::mem::take(&mut motion.lines);
        drop(motion);
        if !cx.preview && scene.now.as_ref().is_some_and(|n| n.can_seek) {
            for (i, (rect, at)) in lines.into_iter().enumerate() {
                let r = ui.interact(rect, ui.scope_id().with(("music-line", i)), Sense::click());
                if r.on_hover_cursor(theme::HAND).clicked() {
                    session::send(Command::Seek((at - scene.shift).max(0.)));
                    ui.ctx().request_repaint();
                }
            }
        }

        if moving || (settling && !demo) || (running && v.bool("wave")) {
            ui.ctx().request_repaint_after(FRAME);
        } else if running {
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        } else if cx.preview {
            // Mục đang ẩn thì không ai báo vẽ lại khi có bài mới.
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        if !cx.preview && ui.rect_contains_pointer(ui.max_rect()) {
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

/// Chỗ của từng phần. Chỉ phụ thuộc cài đặt, nên khung không đổi cỡ khi đổi bài.
struct Layout {
    s: f32,
    size: Vec2,
    header: Rect,
    wave: Option<Rect>,
    controls: Rect,
    lyrics: Option<Rect>,
}

impl Layout {
    fn new(v: &Values, origin: Pos2) -> Self {
        let s = v.f32("scale");
        let width = v.f32("width") * s - PAD.x * 2. * s;
        let left = origin.x + PAD.x * s;
        let mut y = origin.y + PAD.y * s;
        let mut take = |height: f32| {
            let rect = Rect::from_min_size(pos2(left, y), vec2(width, height * s));
            y = rect.bottom() + GAP * s;
            rect
        };
        let header = take(HEADER);
        let wave = v.bool("wave").then(|| take(v.f32("wave_height")));
        let controls = take(CONTROLS);
        let lyrics =
            v.bool("lyrics").then(|| take(v.f32("lyrics_lines") * v.f32("lyrics_size") * LINE));
        let size = vec2(v.f32("width") * s, y - origin.y + (PAD.y - GAP) * s);
        Self { s, size, header, wave, controls, lyrics }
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
}

impl Scene {
    fn live(now: Arc<Playing>, v: &Values) -> Self {
        Self {
            at: now.position(Instant::now()),
            words: v.bool("lyrics").then(|| lyrics::watch(&now.track, now.length).0),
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

    fn interact(&mut self, ui: &mut Ui, layout: &Layout) {
        let Some(now) = self.now.clone() else { return };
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
        let length = now.length.filter(|_| now.can_seek);
        if let (Some(area), Some(length)) = (layout.wave, length) {
            let id = ui.scope_id().with("music-seek");
            let r = ui.interact(area, id, Sense::click_and_drag()).on_hover_cursor(theme::HAND);
            // Bài đổi giữa lúc kéo thì bỏ, không tua nhầm bài mới.
            let started = id.with("track");
            if r.drag_started() || r.is_pointer_button_down_on() && !r.dragged() {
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
        let (text, label) = (v.color("digits"), v.color("label_color"));
        self.draw_header(p, layout, v, motion);

        let now = self.now.as_deref();
        let shown = self.dragging.unwrap_or(self.at);
        let length = now.and_then(|n| n.length);
        if let Some(area) = layout.wave {
            let look = wave::Look {
                style: v.str("wave_style"),
                played: v.color("wave_color"),
                rest: v.color("wave_rest"),
                scale: s,
            };
            let progress = match (now, length) {
                (None, _) => Some(0.),
                (_, length) => length.map(|l| (shown / l) as f32),
            };
            wave::draw(p, area, &motion.levels, progress, &look);
        }
        if let Some(now) = now {
            for (i, (rect, icon, _, _, on)) in buttons(now, layout).into_iter().enumerate() {
                let strong = if i == 1 || self.hovered == Some(i) { text } else { label };
                let color = if on { strong } else { theme::tint(label, 0.35) };
                theme::draw_icon(p, rect.center(), rect.height() * 0.27, icon, color);
            }
            if v.bool("times") {
                let font = theme::body(11. * s);
                let c = layout.controls;
                let color = if self.dragging.is_some() { text } else { label };
                let at = clock(shown);
                theme::text(p, c.left_center(), Align2::LEFT_CENTER, &at, font.clone(), color);
                if let Some(length) = length {
                    let end = clock(length);
                    theme::text(p, c.right_center(), Align2::RIGHT_CENTER, &end, font, label);
                }
            }
        }
        layout.lyrics.is_some_and(|area| self.draw_lyrics(p, area, v, motion, dt))
    }

    fn draw_header(&self, p: &Painter, layout: &Layout, v: &Values, motion: &mut Motion) {
        let s = layout.s;
        let (text, label) = (v.color("digits"), v.color("label_color"));
        let mut area = layout.header;
        if v.bool("cover") {
            let rect = Rect::from_min_size(area.min, Vec2::splat(area.height()));
            let radius = CornerRadius::same((6. * s) as u8);
            match self.now.as_ref().and_then(|n| n.cover.as_ref()) {
                Some(cover) => {
                    if motion.cover.as_ref().is_none_or(|(old, _)| !Arc::ptr_eq(old, cover)) {
                        let texture =
                            p.ctx().load_texture("cover", cover.clone(), TextureOptions::LINEAR);
                        motion.cover = Some((cover.clone(), texture));
                    }
                    if let Some((_, texture)) = &motion.cover {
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
        let line = |text: String, font, color| truncated(p, text, font, color, width);
        let lines: Vec<(Arc<Galley>, Color32)> = match self.now.as_deref() {
            Some(now) => [
                (now.track.title.clone(), theme::semibold(14.5 * s), text),
                (lyrics::clean_artist(&now.track.artist), theme::body(12. * s), label),
            ]
            .into_iter()
            .filter(|(words, ..)| !words.is_empty())
            .map(|(words, font, color)| (line(words, font, color), color))
            .collect(),
            None => {
                vec![(line(t("Chưa có nhạc đang phát").into(), theme::body(13. * s), label), label)]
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
            Some(Lookup::Searching) => return message(t("Đang tìm lời…")),
            Some(Lookup::Missing) => return message(t("Không tìm thấy lời")),
            Some(Lookup::Instrumental) => return message(t("Nhạc không lời")),
            Some(Lookup::Offline) => return message(t("Không kết nối được LRCLIB")),
            None => return false,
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
            .enumerate()
            .map(|(i, line)| {
                let color = if current == Some(i) || !synced { bright } else { rest };
                // Đoạn nhạc dạo giữa bài.
                let line = if line.is_empty() && synced { "· · ·" } else { line };
                let mut job =
                    LayoutJob::simple(line.into(), theme::semibold(size), color, area.width());
                job.halign = if left { Align::LEFT } else { Align::Center };
                (p.layout_job(job), color)
            })
            .collect();
        let gap = size * (LINE - 1.33);
        let mut tops = Vec::with_capacity(galleys.len());
        let mut total = 0.;
        for (galley, _) in &galleys {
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
            let target = tops[i] + galleys[i].0.size().y / 2. - area.height() / 2.;
            let far = (target / s - motion.scroll).abs() > area.height() / s * 3.;
            match dt {
                Some(dt) if !fresh && !far => {
                    motion.scroll += (target / s - motion.scroll) * (1. - (-dt / 0.12).exp());
                    moving = (target / s - motion.scroll).abs() > 0.3;
                }
                _ => motion.scroll = target / s,
            }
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
        for (i, ((galley, color), top)) in galleys.into_iter().zip(tops).enumerate() {
            let y = area.top() + top - offset;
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
                    .map(|r| (r, row_opacity(r, area.y_range())))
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

/// Độ rõ của một hàng chữ: 1 khi nằm trọn trong `area`, mờ hẳn trước khi nét chữ chạm mép.
fn row_opacity(row: Rangef, area: Rangef) -> f32 {
    let outside = (area.min - row.min).max(row.max - area.max);
    // Bỏ qua sai số làm tròn; phần lề của hàng chiếm khoảng một phần tư chiều cao.
    (1. - (outside - 0.5).max(0.) / (row.span() * 0.25)).clamp(0., 1.)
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
            scene.draw(ui.painter(), &Layout::new(v, Pos2::ZERO), v, motion, None);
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
        for (state, text) in [
            (Lookup::Searching, "Đang tìm lời…"),
            (Lookup::Missing, "Không tìm thấy lời"),
            (Lookup::Instrumental, "Nhạc không lời"),
            (Lookup::Offline, "Không kết nối được LRCLIB"),
        ] {
            let texts = draw(&song(state), &v, &mut Motion::default());
            assert!(texts.iter().any(|t| t == text), "{texts:?}");
        }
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
            let area = Layout::new(&v, Pos2::ZERO).lyrics.unwrap();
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
    fn long_lines_are_never_cut_through() {
        let area = Rangef::new(100., 200.);
        let opacity = |min| row_opacity(Rangef::new(min, min + 20.), area);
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
        let layout = Layout::new(&values(&[]), Pos2::ZERO);
        let mut now = session::tests::playing(12., Some(100.));
        let act = |now: &Playing, from: Pos2, to: Pos2| {
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let mut dragging = None;
            for events in [
                vec![],
                vec![Event::PointerMoved(from)],
                vec![button(from, true)],
                vec![Event::PointerMoved(to)],
                vec![button(to, false)],
            ] {
                let input = eframe::egui::RawInput { events, ..Default::default() };
                let mut frame = ctx.run_ui(input, |ui| {
                    let mut scene = Scene { now: Some(Arc::new(now.clone())), ..Scene::default() };
                    scene.interact(ui, &layout);
                    dragging = scene.dragging.or(dragging);
                });
                frame.textures_delta.clear();
            }
            (session::tests::SENT.take(), dragging.is_some())
        };
        let [back, toggle, next] = layout.buttons().map(|r| r.center());
        assert_eq!(act(&now, back, back).0, [Command::Back]);
        assert_eq!(act(&now, toggle, toggle).0, [Command::Pause]);
        assert_eq!(act(&now, next, next).0, [Command::Next]);
        now.playing = false;
        assert_eq!(act(&now, toggle, toggle).0, [Command::Play]);

        let wave = layout.wave.unwrap();
        let at = |part: f32| pos2(wave.left() + wave.width() * part, wave.center().y);
        let seek = |(sent, dragging): (Vec<Command>, bool)| match sent[..] {
            [Command::Seek(to)] => (to.round(), dragging),
            _ => panic!("{sent:?}"),
        };
        assert_eq!(seek(act(&now, at(0.25), at(0.25))).0, 25.);
        // Kéo ra ngoài khung vẫn dừng ở cuối bài, và chỉ tua một lần khi thả.
        assert_eq!(seek(act(&now, at(0.25), at(0.75))), (75., true));
        assert_eq!(seek(act(&now, at(0.5), at(3.))).0, 100.);

        (now.can_seek, now.can_next) = (false, false);
        assert!(act(&now, at(0.5), at(0.5)).0.is_empty());
        assert!(act(&now, next, next).0.is_empty());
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
    fn size_depends_only_on_settings() {
        let size = |v: &Values| Layout::new(v, Pos2::ZERO).size;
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
