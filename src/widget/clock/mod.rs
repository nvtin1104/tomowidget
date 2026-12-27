//! Widget đồng hồ.

mod alarms;
mod controls;
mod counter;
mod dash;
pub(crate) mod engine;
mod faces;
mod frame;
mod panels;
mod pen;
pub(super) mod settings;

use super::{Action, Cx, Manifest, SettingGroup, Sound, Template, Tick, Values, Widget};
use super::{settings_button, truncated};
use crate::i18n::{self, t as tr, tf};
use crate::theme::{self, Icon, colors};
use controls::Press;
use counter::{Reading, Skin};
use dash::Display;
use eframe::egui::{Painter, Rect, Ui, UiBuilder, Vec2, pos2, vec2};
use engine::{Countdown, Engine, Now, Phase, duration_text};
pub use frame::animal_sample;
use serde_json::Value;
use settings::Look;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub(crate) const DAYS: [&str; 7] = ["T2", "T3", "T4", "T5", "T6", "T7", "CN"];
const PANEL_PAD: f32 = 14.0;
/// Bề rộng tối thiểu để đủ chỗ cho ba nút của đếm giờ, và cho tên cùng nút lúc hết giờ.
const TIMER_MIN: f32 = 140.;
const COUNTDOWN_MIN: f32 = 172.;

#[derive(Default)]
struct Inner {
    engine: Engine,
    alarms: alarms::Draft,
    expanded: std::collections::HashSet<eframe::egui::ViewportId>,
}

pub struct Clock {
    inner: Mutex<Inner>,
    id: &'static str,
    name: &'static str,
}

impl Clock {
    pub fn new(id: &'static str, name: &'static str) -> Self {
        Self { inner: Mutex::default(), id, name }
    }
    fn alarm_footer(&self, ui: &mut Ui, cx: &mut Cx<'_>, mut size: Vec2) -> Vec2 {
        let Inner { engine, expanded, alarms: draft } = &mut *self.lock();
        let now = Now::read();
        let next =
            engine.alarms.iter().filter_map(|a| a.next.map(|at| (at, a))).min_by_key(|(at, _)| *at);
        let snooze = engine.snoozed.iter().min_by_key(|s| s.at);
        let label = if let Some(r) = engine.ringing.first() {
            i18n::name(&r.label)
        } else if !engine.missed.is_empty() {
            let names: Vec<_> = engine.missed.iter().map(|n| i18n::name(n)).collect();
            tf("Đã lỡ: {}", names.join(", "))
        } else if let Some(s) = snooze {
            tf("Báo lại · {}", i18n::name(&s.label))
        } else if let Some((at, a)) = next {
            format!("{:02}:{:02} · {}", at.hour(), at.minute(), i18n::name(&a.label))
        } else if engine.alarms.is_empty() {
            tr("Thêm báo thức").to_owned()
        } else {
            tr("Báo thức đã tắt").to_owned()
        };
        let full = ui.max_rect();
        size.x = size.x.max(174.);
        let viewport = ui.ctx().viewport_id();
        let open = expanded.contains(&viewport) && !cx.preview;
        let label = if open && engine.ringing.is_empty() {
            tr("Đóng báo thức").to_owned()
        } else {
            label
        };
        let y = full.top() + size.y + 5.;
        let ringing = !engine.ringing.is_empty();
        let accent = cx.values.color("accent");
        // Đang reo thì đảo màu: nền sáng, chữ tối.
        let fg = if ringing { theme::contrast(accent) } else { accent };
        let rect = Rect::from_min_size(
            pos2(full.left() + 12., y - 12.),
            vec2((full.width() - 24.).max(1.), 24.),
        );
        ui.painter().rect_filled(rect, 6., theme::tint(accent, if ringing { 1.0 } else { 0.08 }));
        if !cx.preview {
            let response = ui
                .interact(rect, ui.scope_id().with("alarm-link"), eframe::egui::Sense::click())
                .on_hover_cursor(theme::HAND);
            let response = match engine.ringing.first() {
                Some(r) => response.on_hover_text(tf("Đến giờ · {}", i18n::name(&r.label))),
                None if !engine.missed.is_empty() => response.on_hover_text(&label),
                None => response,
            };
            response.widget_info(|| {
                eframe::egui::WidgetInfo::labeled(
                    eframe::egui::Role::Button,
                    ui.is_enabled(),
                    tr("Quản lý báo thức"),
                )
            });
            if !ringing && (response.hovered() || open) {
                ui.painter().rect_filled(rect, 6., theme::tint(accent, 0.11));
            }
            // Đang reo thì bấm trượt nút không làm widget bung ra.
            if (response.clicked() && !ringing)
                || (open && ui.input(|i| i.key_pressed(eframe::egui::Key::Escape)))
            {
                if !expanded.remove(&viewport) {
                    expanded.insert(viewport);
                }
                ui.ctx().request_repaint();
            }
        }
        theme::draw_icon(ui.painter(), rect.left_center() + vec2(13., 0.), 6., Icon::Alarm, fg);
        // Nút nằm ngay trong dòng này nên widget không đổi kích thước khi reo.
        let mut right = rect.right() - 2.;
        let mut icon = |ui: &mut Ui, kind, name: &str| {
            right -= 24.;
            let place = Rect::from_min_size(pos2(right, rect.top()), Vec2::splat(24.));
            theme::icon_button(ui, place, kind, name, fg).on_hover_text(name).clicked()
        };
        let mut changed = false;
        if cx.preview {
        } else if ringing {
            if icon(ui, Icon::Stop, tr("Tắt")) {
                engine.dismiss();
                changed = true;
            }
            let name = tf("Báo lại sau {} phút", engine::SNOOZE_MINUTES);
            if icon(ui, Icon::Snooze, &name) {
                engine.snooze(now);
                changed = true;
            }
        } else if !engine.missed.is_empty() && icon(ui, Icon::Check, tr("Đã hiểu")) {
            engine.dismiss();
            changed = true;
        }
        if changed {
            cx.actions.push(Action::StateChanged);
        }
        let left = rect.left() + 26.;
        let text = truncated(ui.painter(), label, theme::semibold(12.), fg, right - 6. - left);
        ui.painter().galley(pos2(left, rect.center().y - text.size().y / 2.), text, fg);
        size.y += 26.;
        if expanded.contains(&viewport) && !cx.preview {
            cx.editing = true;
            size.x = size.x.max(366.);
            let rect = Rect::from_min_size(
                pos2(full.left() + PANEL_PAD, full.top() + size.y),
                vec2(size.x - 2. * PANEL_PAD, 420.),
            );
            let mut editor = ui.new_child(
                UiBuilder::new()
                    .id_salt("alarm-editor")
                    .max_rect(rect)
                    .layout(eframe::egui::Layout::top_down(eframe::egui::Align::Min)),
            );
            editor.separator();
            if alarms::show(&mut editor, engine, draft, now, cx, true) {
                cx.actions.push(Action::StateChanged);
            }
            size.y += editor.min_rect().height() + PANEL_PAD;
        }
        size
    }
    fn toggle(&self, e: &mut Engine, now: Now) {
        if self.id == "timer" {
            e.stopwatch.toggle(now.ms);
        } else {
            e.countdown(now).toggle(now);
        }
    }
    fn reset(&self, e: &mut Engine, now: Now) {
        if self.id == "timer" {
            e.stopwatch = Default::default();
        } else {
            e.countdown(now).reset(now);
        }
    }
    /// Gợn sáng và lớp nút phủ chung của đếm giờ và đếm ngược.
    fn overlay(&self, ui: &mut Ui, cx: &mut Cx<'_>, area: Rect, t: f32, running: bool, now: Now) {
        if cx.preview {
            return;
        }
        controls::ripple(ui, ui.max_rect());
        let (scale, accent) = (cx.values.f32("scale"), cx.values.color("accent"));
        let press = controls::overlay(ui, area, scale, t, running, accent);
        self.press(cx, press, now);
    }
    /// Tên người dùng đặt, không có thì là tên loại widget.
    fn title(&self, v: &Values) -> String {
        let name = Some(v.str("item.name")).filter(|n| !n.trim().is_empty());
        name.map_or_else(|| i18n::name(self.name), i18n::name)
    }
    fn press(&self, cx: &mut Cx<'_>, press: Option<Press>, now: Now) {
        let engine = &mut self.lock().engine;
        match press {
            Some(Press::Reset) => self.reset(engine, now),
            Some(Press::Toggle) => self.toggle(engine, now),
            Some(Press::Settings) => return cx.actions.push(Action::OpenSettings),
            None => return,
        }
        cx.actions.push(Action::StateChanged);
    }
    fn mood(&self, now: Now) -> frame::Mood {
        {
            let engine = &mut self.lock().engine;
            if self.id == "timer" {
                let watch = &engine.stopwatch;
                match (watch.started.is_some(), watch.elapsed(now.ms) > 0) {
                    (true, _) => frame::Mood::Running,
                    (false, true) => frame::Mood::Paused,
                    (false, false) => frame::Mood::Idle,
                }
            } else {
                let c = engine.countdown(now);
                match c.phase {
                    Phase::Ready => frame::Mood::Idle,
                    Phase::Running => frame::Mood::Running,
                    Phase::Paused(_) => frame::Mood::Paused,
                    Phase::Done if (0..300).contains(&c.late(now)) => frame::Mood::Ringing,
                    Phase::Done => frame::Mood::Waiting,
                }
            }
        }
    }
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Widget for Clock {
    fn spawn(&self) -> std::sync::Arc<dyn Widget> {
        std::sync::Arc::new(Self::new(self.id, self.name))
    }
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.into(),
            name: self.name.into(),
            version: "1.0.0".into(),
            description: self.name.into(),
        }
    }

    fn settings(&self) -> Vec<SettingGroup> {
        settings::schema(self.id)
    }
    fn display_settings(&self, v: &Values) -> Vec<SettingGroup> {
        settings::groups(if self.id == "clock" { v.str("face") } else { self.id })
    }

    fn templates(&self) -> Vec<Template> {
        settings::templates(self.id)
    }

    fn sample(&self, ui: &Ui, area: Rect, values: &Values) {
        let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        counter::sample(&p, area, self.id, values, &self.title(values));
    }

    fn headroom(&self, values: &Values) -> f32 {
        frame::ears(values, values.f32("scale"))
    }

    fn extra_space(&self, values: &Values) -> Vec2 {
        frame::extra(values, values.f32("scale"))
    }

    fn custom_backdrop(&self, values: &Values) -> bool {
        frame::has_ears(values)
    }

    fn natural_size(&self, ui: &Ui, values: &Values) -> Option<Vec2> {
        let mut values = values.clone();
        values.set("scale", 1.);
        let extra = vec2(0., self.headroom(&values)) + self.extra_space(&values);
        if self.id == "clock" {
            // Dòng báo thức có chiều cao cố định, được trừ riêng khi thu bản xem trước.
            let height = match values.str("face") {
                "analog" => 150.,
                "date" => 96.,
                _ => 72.,
            };
            return Some(vec2(226., height + frame::face_height(&values)) + extra);
        }
        let skin = Skin::read(&values);
        let size = if self.id == "countdown" {
            let c = self.lock().engine.countdown(Now::read()).clone();
            countdown_size(ui.painter(), &skin, &c, Now::read())
        } else {
            let ms = self.lock().engine.stopwatch.elapsed(Now::read().ms);
            let text = stopwatch_text(ms, &values, skin.short());
            skin.size(ui.painter(), &text, TIMER_MIN)
        };
        Some(size + extra)
    }

    fn load_state(&self, state: &Value) {
        self.lock().engine = serde_json::from_value(state.clone()).unwrap_or_default();
    }

    fn save_state(&self) -> Value {
        serde_json::to_value(&self.lock().engine).unwrap_or_default()
    }

    fn tick(&self, values: &Values) -> Tick {
        let e = &mut self.lock().engine;
        let now = Now::read();
        let skipped = self.id == "clock" && !values.bool("alarms") && e.skip_alarms(now);
        let changed = e.tick(now) || skipped;
        let sound = e
            .sound(now, &alarms::default_sound(values))
            .map(|s| Sound { tone: s.tone, volume: f32::from(s.volume) / 100. });
        Tick { changed, sound }
    }

    fn running(&self) -> bool {
        let e = &self.lock().engine;
        e.stopwatch.started.is_some() || e.countdowns.iter().any(|c| c.phase != Phase::Ready)
    }
    fn controls(&self, ui: &mut Ui, cx: &mut Cx<'_>) -> bool {
        let Inner { engine, alarms, .. } = &mut *self.lock();
        let now = Now::read();
        if self.id == "countdown" {
            return panels::countdown(ui, engine.countdown(now), now);
        }
        let mut changed = false;
        if !engine.ringing.is_empty() || !engine.missed.is_empty() {
            changed = panels::alert(ui, engine, now);
            ui.separator();
        }
        changed | alarms::show(ui, engine, alarms, now, cx, false)
    }

    fn preview_controls(&self, ui: &mut Ui, area: Rect, v: &Values) -> bool {
        use eframe::egui::{Align, Layout};
        if self.id == "clock" {
            return false;
        }
        let now = Now::read();
        let engine = &mut self.lock().engine;
        // (nhãn nút chính, bấm được, có gì để đặt lại)
        let (name, enabled, dirty) = if self.id == "timer" {
            let elapsed = engine.stopwatch.elapsed(now.ms) > 0;
            match (engine.stopwatch.started.is_some(), elapsed) {
                (true, _) => (tr("Tạm dừng"), true, true),
                (false, true) => (tr("Tiếp tục"), true, true),
                (false, false) => (tr("Bắt đầu"), true, false),
            }
        } else {
            let c = engine.countdown(now);
            match c.phase {
                Phase::Ready => (tr("Bắt đầu"), c.left(now) > 0, false),
                Phase::Running if c.fixed => (tr("Dừng"), true, true),
                Phase::Running => (tr("Tạm dừng"), true, true),
                Phase::Paused(_) => (tr("Tiếp tục"), true, true),
                Phase::Done => (tr("Bắt đầu lại"), !c.fixed, true),
            }
        };
        let mut changed = false;
        let mut left =
            ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::left_to_right(Align::Max)));
        if left.add_enabled(dirty, theme::solid_button(tr("Đặt lại"))).clicked() {
            self.reset(engine, now);
            changed = true;
        }
        let mut right =
            ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Max)));
        right.add_enabled_ui(enabled, |ui| {
            if theme::primary(ui, name, v.color("accent")).clicked() {
                self.toggle(engine, now);
                changed = true;
            }
        });
        changed
    }

    fn ui(&self, ui: &mut Ui, cx: &mut Cx<'_>) -> Vec2 {
        let now = Now::read();
        let v = cx.values;
        let scale = v.f32("scale");
        let full = ui.max_rect();
        let p = ui.painter().clone();
        if self.id == "clock" {
            let look = Look::read(v.str("face"), v);
            let face = faces::measure(&p, &look, now.local);
            let pad = vec2(20., 17.) * scale;
            // Bề rộng tính theo giờ và ngày dài nhất, nên không đổi lúc sang giờ hay sang ngày.
            let mut size = vec2(face.x.max(116. * scale), face.y) + pad * 2.;
            let eyes = frame::face_height(v) * scale;
            size.y += eyes;
            let center = pos2(full.center().x, full.top() + eyes + pad.y + face.y / 2.);
            let mood = if self.lock().engine.ringing.is_empty() {
                frame::Mood::Idle
            } else {
                frame::Mood::Ringing
            };
            frame::show(ui, cx, mood);
            faces::paint(&p, &look, now.local, look.accent, center, 1.);
            if look.face == "date" {
                let date = i18n::date(look.date_format, now.local);
                let font = theme::digits(v.str("date_font"), 12.5 * scale);
                size.y += 24. * scale;
                size.x = size
                    .x
                    .max(faces::date_width(&p, look.date_format, now.local, &font) + pad.x * 1.6);
                faces::foot(
                    &p,
                    pos2(center.x, full.top() + size.y - pad.y - 7. * scale),
                    &date,
                    "",
                    font,
                    [v.color("date_color"), colors().muted],
                );
            }
            if !cx.preview && ui.rect_contains_pointer(full) {
                settings_button(ui, cx);
            }
            let wait = if look.face == "analog" && look.seconds && v.str("motion") == "smooth" {
                33
            } else {
                let period = if look.seconds { 1000 } else { 60000 };
                period - now.ms.rem_euclid(period) + 4
            };
            ui.ctx().request_repaint_after(Duration::from_millis(wait as u64));
            return if v.bool("alarms") { self.alarm_footer(ui, cx, size) } else { size };
        }
        // Nhận bấm trên khung trước để các nút điều khiển vẽ sau được ưu tiên.
        let mut skin = Skin::read(v);
        if frame::has_ears(v) {
            let mood = self.mood(now);
            let (ears, tapped) = frame::show(ui, cx, mood);
            skin.ears = ears;
            if tapped && mood == frame::Mood::Ringing && !cx.preview {
                self.press(cx, Some(Press::Reset), now);
            }
        }
        let t = if cx.preview { 0. } else { controls::reveal(ui, full) };
        if self.id == "countdown" {
            return self.countdown_view(ui, cx, &skin, t, now);
        }
        let (ms, running) = {
            let watch = &self.lock().engine.stopwatch;
            (watch.elapsed(now.ms), watch.started.is_some())
        };
        let text = stopwatch_text(ms, v, skin.short());
        let to_next = 1000 - ms % 1000;
        let size = skin.size(&p, &text, TIMER_MIN);
        let area = Rect::from_min_size(full.min, size);
        let reading = Reading {
            text: &text,
            tail: 2,
            caption: &self.title(v),
            // Mỗi phút một vòng.
            fraction: Some((ms % 60000) as f32 / 60000.),
            next: dash::rolled(to_next).filter(|_| running).map(|roll| {
                // Phần trăm giây đổi quá nhanh để lăn, nên giữ nguyên.
                let mut next = stopwatch_text(ms - ms % 1000 + 1000, v, skin.short());
                if v.bool("precision") {
                    next.replace_range(next.len() - 2.., &text[text.len() - 2..]);
                }
                (next, roll)
            }),
            down: false,
            fade: 1. - 0.95 * t,
            dim: 1.,
        };
        skin.paint(&p, area, &reading);
        self.overlay(ui, cx, skin.content(area), t, running, now);
        if running {
            let wait = match skin.display {
                Display::Reel if to_next <= dash::ROLL_MS => 16,
                _ if v.bool("precision") => 33,
                Display::Reel => dash::next_frame(to_next),
                _ => to_next + 5,
            };
            ui.ctx().request_repaint_after(Duration::from_millis(wait as u64));
        }
        size
    }
}

fn stopwatch_text(ms: i64, v: &Values, short: bool) -> String {
    let text = format!("{:02}:{:02}:{:02}", ms / 3600000, ms / 60000 % 60, ms / 1000 % 60);
    let mut text = counter::trim_hours(text, short);
    if v.bool("precision") {
        text.push_str(&format!(".{:02}", ms / 10 % 100));
    }
    text
}

/// Tính theo cả lượt đếm để cửa sổ không co lại giữa chừng.
fn countdown_size(p: &Painter, skin: &Skin<'_>, c: &Countdown, now: Now) -> Vec2 {
    let longest = duration_text(c.total().max(c.left(now)));
    skin.size(p, &counter::trim_hours(longest, skin.short()), COUNTDOWN_MIN)
}

/// Hình minh họa tĩnh cho card ở trang Thêm widget.
pub fn thumbnail(ui: &Ui, id: &str, area: Rect) {
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    let c = area.center();
    let clock = Clock::new("clock", "");
    let stored = [("face".to_owned(), Value::from("analog"))].into();
    let values = Values::resolve(&crate::widget::all_settings(&clock), &stored);
    match id {
        "clock" => {
            let look = Look::read("analog", &values);
            let time = jiff::civil::date(2026, 1, 1).at(10, 9, 36, 0);
            let size = faces::measure(&p, &look, time);
            faces::paint(&p, &look, time, look.accent, c, (area.height() - 24.) / size.y);
        }
        _ => {
            let widget = Clock::new(if id == "timer" { "timer" } else { "countdown" }, "");
            let short = [("format".to_owned(), Value::from("short"))].into();
            let mut values = Values::resolve(&crate::widget::all_settings(&widget), &short);
            values.set("window.opacity", 0.);
            values.set("window.border", false);
            counter::sample(&p, area.shrink(12.), id, &values, "");
        }
    }
}

/// Đồng hồ kim với màu mặc định của `theme`, cho thẻ chọn theme.
pub fn theme_sample(p: &eframe::egui::Painter, area: Rect, theme: theme::Theme) {
    let stored = [("face".to_owned(), Value::from("analog"))].into();
    let groups = crate::widget::all_settings(&Clock::new("clock", ""));
    let values = Values::resolve_in(theme, &groups, &stored);
    let look = Look::read("analog", &values);
    let time = jiff::civil::date(2026, 1, 1).at(10, 9, 36, 0);
    let zoom = area.height() / faces::measure(p, &look, time).y;
    faces::paint(p, &look, time, look.accent, area.center(), zoom);
}

impl Clock {
    fn countdown_view(
        &self,
        ui: &mut Ui,
        cx: &mut Cx<'_>,
        skin: &Skin<'_>,
        t: f32,
        now: Now,
    ) -> Vec2 {
        let v = cx.values;
        let scale = v.f32("scale");
        let c = self.lock().engine.countdown(now).clone();
        let done = c.phase == Phase::Done;
        let running = c.phase == Phase::Running;
        let full = ui.max_rect();
        let accent = v.color("accent");
        let p = ui.painter().clone();
        let size = countdown_size(&p, skin, &c, now);
        let area = Rect::from_min_size(full.min, vec2(full.width().max(size.x), size.y));
        let name = self.title(v);
        if done {
            let area = skin.content(area);
            let colors = [accent, v.color("caption_color")];
            // Nhịp sáng nhẹ trong lúc đang kêu.
            if !cx.preview && (0..300).contains(&c.late(now)) {
                let beat = (now.ms.rem_euclid(1400) as f32 / 1400. * std::f32::consts::TAU).sin();
                let glow = theme::tint(accent, 0.07 + 0.06 * beat);
                p.rect_filled(full, v.f32("window.radius"), glow);
                ui.ctx().request_repaint_after(Duration::from_millis(33));
            }
            if cx.preview {
                controls::finished_label(&p, area, scale, 0., name, colors);
            } else {
                controls::ripple(ui, full);
                let press = controls::finished(ui, area, scale, t, c.fixed, name, colors);
                self.press(cx, press, now);
            }
            return size;
        }
        // Giờ vẫn hiện khi lượt đếm dài hơn một giờ, để số không đổi chỗ giữa chừng.
        let short = skin.short() && c.total().max(c.left(now)) < 3_600_000;
        let text = counter::trim_hours(duration_text(c.left(now)), short);
        // Số đổi khi thời gian còn lại chạm bội số của một giây.
        let to_next = c.left(now) % 1000;
        let caption = if v.bool("show_target") && c.fixed {
            format!("{name} · {}", i18n::date("full", c.target))
        } else {
            name
        };
        let left = c.fraction(now);
        let reading = Reading {
            text: &text,
            tail: 2,
            caption: &caption,
            fraction: (c.phase != Phase::Ready).then_some(if v.bool("progress_grow") {
                1. - left
            } else {
                left
            }),
            next: dash::rolled(to_next).filter(|_| running).map(|roll| {
                (counter::trim_hours(duration_text(c.left(now) - to_next), short), roll)
            }),
            down: true,
            fade: 1. - 0.95 * t,
            dim: if matches!(c.phase, Phase::Paused(_)) { 0.55 } else { 1. },
        };
        skin.paint(&p, area, &reading);
        self.overlay(ui, cx, skin.content(area), t, running, now);
        if running || c.fixed {
            let wait = match skin.display {
                Display::Reel if running => dash::next_frame(to_next).min(100),
                _ => 100,
            };
            ui.ctx().request_repaint_after(Duration::from_millis(wait as u64));
        }
        size
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, Event, PointerButton, Pos2, RawInput, Shape};
    use engine::Countdown;
    use jiff::ToSpan;
    #[test]
    fn bell_opens_inline_editor_on_every_face() {
        let ctx = Context::default();
        theme::install(&ctx);
        for face in ["minimal", "date", "analog"] {
            let clock = Clock::new("clock", "Đồng hồ");
            let values = Values::resolve(
                &crate::widget::all_settings(&clock),
                &[("face".to_owned(), face.into())].into(),
            );
            let mut size = vec2(200., 100.);
            let mut draw = |events| {
                let mut cx = Cx {
                    values: &values,
                    editing: false,
                    preview: false,
                    hit: Vec::new(),
                    pointer: None,
                    actions: vec![],
                };
                let mut out = ctx.run_ui(
                    RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ui| {
                        size = clock.ui(ui, &mut cx);
                    },
                );
                out.textures_delta.clear();
                assert!(!cx.actions.iter().any(|a| matches!(a, Action::OpenSettings)));
                (out.shapes, size, cx.editing)
            };
            for label in [
                "Thêm báo thức",
                "+",
                "T2",
                "Âm báo",
                "Nhịp",
                "<",
                "Lưu",
                "07:00",
                "Xóa báo thức",
                "Đóng báo thức",
            ] {
                draw(vec![]);
                let (shapes, area, editing) = draw(vec![]);
                assert_eq!(editing, label != "Thêm báo thức");
                let text = |name: &str| {
                    shapes.iter().find_map(|s| match &s.shape {
                        Shape::Text(t) if t.galley.text() == name => {
                            Some(t.visual_bounding_rect().center())
                        }
                        _ => None,
                    })
                };
                // Nút chỉ có icon nằm ngang hàng với tiêu đề trang.
                let pos = match label {
                    "+" => text("Báo thức").map(|p| pos2(area.x - PANEL_PAD - 20., p.y + 8.)),
                    "<" => text("Âm báo").map(|p| pos2(PANEL_PAD + 13., p.y)),
                    _ => text(label),
                }
                .unwrap_or_else(|| panic!("{face}: {label}"));
                if label == "07:00" {
                    let alarm = &clock.lock().engine.alarms[0];
                    assert_eq!(alarm.sound.as_ref().unwrap().tone, "pulse");
                    assert!(alarm.days[0] && alarm.next.is_some());
                }
                assert!(Rect::from_min_size(Pos2::ZERO, area).contains(pos));
                for pressed in [true, false] {
                    draw(vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ]);
                }
            }
            assert!(!draw(vec![]).2);
            assert!(clock.lock().engine.alarms.is_empty());
        }
    }
    #[test]
    fn controls_appear_on_hover_for_both_counters() {
        for id in ["timer", "countdown"] {
            let ctx = Context::default();
            theme::install(&ctx);
            let clock = Clock::new(id, "");
            let values = Values::resolve(&crate::widget::all_settings(&clock), &Default::default());
            let mut size = vec2(200., 66.);
            let mut draw = |events| {
                let mut cx = Cx {
                    values: &values,
                    editing: false,
                    preview: false,
                    hit: Vec::new(),
                    pointer: None,
                    actions: vec![],
                };
                let input = RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| size = clock.ui(ui, &mut cx));
                out.textures_delta.clear();
                (out.shapes.len(), size, cx.actions, out.platform_output.cursor_icon)
            };
            draw(vec![]);
            let (idle, size, ..) = draw(vec![]);
            let center = (size / 2.).to_pos2();
            let mut click = |dx: f32| {
                let pos = center + vec2(dx, 0.);
                draw(vec![Event::PointerMoved(pos)]);
                let hovered = draw(vec![]);
                assert!(hovered.0 > idle, "Chưa hiện nút khi di chuột");
                assert_eq!(hovered.3, theme::HAND);
                let mut actions = vec![];
                for pressed in [true, false] {
                    let button = PointerButton::Primary;
                    let modifiers = Default::default();
                    actions =
                        draw(vec![Event::PointerButton { pos, button, pressed, modifiers }]).2;
                }
                actions
            };
            assert!(matches!(click(0.)[..], [Action::StateChanged]), "{id}");
            assert!(clock.running());
            assert!(matches!(click(50.)[..], [Action::OpenSettings]), "{id}");
            assert!(matches!(click(-50.)[..], [Action::StateChanged]), "{id}");
            assert!(!clock.running());
            // Rời chuột thì lớp nút mờ dần rồi biến mất.
            draw(vec![Event::PointerGone]);
            for _ in 0..60 {
                draw(vec![]);
            }
            assert_eq!(draw(vec![]).0, idle, "{id}");
        }
    }
    /// Vẽ hai khung hình rồi trả về cỡ widget và các chữ đang hiện.
    fn render(
        ctx: &Context,
        clock: &Clock,
        values: &Values,
        area: Vec2,
        events: Vec<Event>,
    ) -> (Vec2, Vec<String>) {
        let mut size = area;
        let mut cx = Cx {
            values,
            editing: false,
            preview: false,
            hit: Vec::new(),
            pointer: None,
            actions: vec![],
        };
        let input = RawInput {
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, area)),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| size = clock.ui(ui, &mut cx));
        out.textures_delta.clear();
        let texts = out.shapes.iter().filter_map(|s| match &s.shape {
            Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        });
        (size, texts.collect())
    }

    fn click(ctx: &Context, clock: &Clock, values: &Values, area: Vec2, pos: Pos2) {
        for pressed in [true, false] {
            let (button, modifiers) = (PointerButton::Primary, Default::default());
            let press = Event::PointerButton { pos, button, pressed, modifiers };
            render(ctx, clock, values, area, vec![Event::PointerMoved(pos), press]);
        }
    }

    #[test]
    fn finished_countdown_can_restart_or_stop() {
        let clock = Clock::new("countdown", "Đếm ngược");
        let values = Values::resolve(&crate::widget::all_settings(&clock), &Default::default());
        let area = vec2(172., 66.);
        for (x, phase) in [(141., Phase::Running), (60., Phase::Ready)] {
            let ctx = Context::default();
            theme::install(&ctx);
            let now = Now::read();
            let mut done = Countdown::new(now);
            done.start = now.local.checked_sub(300.seconds()).unwrap();
            (done.target, done.phase) = (now.local, Phase::Done);
            clock.lock().engine.countdowns = vec![done];
            assert!(clock.tick(&values).sound.is_some());
            render(&ctx, &clock, &values, area, vec![]);
            let (size, texts) = render(&ctx, &clock, &values, area, vec![]);
            let label = ["Đã hết giờ", "Đếm ngược"].map(str::to_owned).to_vec();
            assert_eq!((size, texts), (area, label));
            // Nút chạy lại chỉ có khi chuột ở trên widget.
            let pos = pos2(x, 33.);
            let shapes = |events| {
                let mut cx = Cx {
                    values: &values,
                    editing: false,
                    preview: false,
                    hit: Vec::new(),
                    pointer: None,
                    actions: vec![],
                };
                let input = RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, area)),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    clock.ui(ui, &mut cx);
                });
                out.textures_delta.clear();
                out.shapes.iter().filter(|s| matches!(s.shape, Shape::Circle(_))).count()
            };
            assert_eq!(shapes(vec![]), 0);
            shapes(vec![Event::PointerMoved(pos)]);
            for _ in 0..30 {
                shapes(vec![]);
            }
            assert!(shapes(vec![]) > 0);
            click(&ctx, &clock, &values, area, pos);
            let c = clock.lock().engine.countdowns[0].clone();
            assert_eq!(c.phase, phase);
            assert!((299_000..=300_000).contains(&c.left(Now::read())));
            assert!(clock.tick(&values).sound.is_none());
            assert_eq!(render(&ctx, &clock, &values, area, vec![]).0, area);
        }
    }

    #[test]
    fn clicking_an_ear_only_stops_a_finished_countdown_on_the_desktop() {
        let ctx = Context::default();
        theme::install(&ctx);
        let clock = Clock::new("countdown", "");
        let mut time = 0.;
        let values = Values::resolve(
            &crate::widget::all_settings(&clock),
            &[("shape".to_owned(), "dog".into())].into(),
        );
        let now = Now::read();
        let mut done = Countdown::new(now);
        done.start = now.local.checked_sub(300.seconds()).unwrap();
        (done.target, done.phase) = (now.local, Phase::Done);
        clock.lock().engine.countdowns = vec![done];
        assert!(clock.tick(&values).sound.is_some());
        let head = clock.headroom(&values);
        let mut draw = |events, preview| {
            time += 0.05;
            let mut cx = Cx {
                values: &values,
                editing: false,
                preview,
                hit: Vec::new(),
                pointer: None,
                actions: vec![],
            };
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(172., 66. + head));
            let input = RawInput {
                events,
                time: Some(time),
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let mut panel = screen;
                panel.min.y += head;
                let mut inner = ui.new_child(UiBuilder::new().max_rect(panel));
                clock.ui(&mut inner, &mut cx);
            });
            out.textures_delta.clear();
            let hit = cx.hit[0];
            assert!(screen.contains_rect(hit), "{hit:?}");
            hit
        };
        for preview in [true, false] {
            draw(vec![], preview);
            let pos = draw(vec![], preview).left_center() + vec2(12., 0.);
            for pressed in [true, false] {
                let (button, modifiers) = (PointerButton::Primary, Default::default());
                let press = Event::PointerButton { pos, button, pressed, modifiers };
                draw(vec![Event::PointerMoved(pos), press], preview);
            }
            assert_eq!(clock.tick(&values).sound.is_some(), preview);
        }
        assert_eq!(clock.lock().engine.countdowns[0].phase, Phase::Ready);
        assert!(clock.tick(&values).sound.is_none());
        // Đang vui mừng thì bấm không khởi động lại gì.
        draw(vec![], false);
        assert!(!clock.running());
    }

    #[test]
    fn finished_label_makes_room_for_the_button() {
        let ctx = Context::default();
        theme::install(&ctx);
        let area = Rect::from_min_size(Pos2::ZERO, vec2(172., 66.));
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            controls::finished(
                ui,
                area,
                1.,
                1.,
                false,
                "Đếm ngược 6".into(),
                [theme::colors().accent, colors().muted],
            );
        });
        out.textures_delta.clear();
        let button = out.shapes.iter().find_map(|s| match &s.shape {
            Shape::Circle(c) => Some(c.center.x - c.radius),
            _ => None,
        });
        let mut labels = 0;
        for s in &out.shapes {
            if let Shape::Text(t) = &s.shape {
                labels += 1;
                assert!(!t.galley.elided, "{}", t.galley.text());
                assert!(t.visual_bounding_rect().right() < button.unwrap());
            }
        }
        assert_eq!(labels, 2);
    }

    #[test]
    fn long_countdown_keeps_its_width_until_the_end() {
        let ctx = Context::default();
        theme::install(&ctx);
        let clock = Clock::new("countdown", "");
        let values = Values::resolve(&crate::widget::all_settings(&clock), &Default::default());
        let now = Now::read();
        let mut c = Countdown::new(now);
        c.start = now.local.checked_sub(120.hours()).unwrap();
        c.target = now.local.checked_add(1.hours()).unwrap();
        let sizes = [Phase::Ready, Phase::Running, Phase::Done].map(|phase| {
            c.phase = phase;
            clock.lock().engine.countdowns = vec![c.clone()];
            render(&ctx, &clock, &values, vec2(200., 66.), vec![]).0
        });
        assert_eq!(sizes, [sizes[0]; 3]);
    }

    #[test]
    fn countdowns_under_an_hour_hide_the_hours() {
        let ctx = Context::default();
        theme::install(&ctx);
        let clock = Clock::new("countdown", "");
        let values = Values::resolve(&crate::widget::all_settings(&clock), &Default::default());
        let now = Now::read();
        for (minutes, expected) in [(30, "30:00"), (60, "01:00:00"), (90, "01:30:00")] {
            let mut c = Countdown::new(now);
            c.start = now.local;
            c.target = now.local.checked_add(minutes.minutes()).unwrap();
            c.phase = Phase::Ready;
            clock.lock().engine.countdowns = vec![c];
            let texts = render(&ctx, &clock, &values, vec2(172., 66.), vec![]).1;
            assert_eq!(texts.concat(), expected);
        }
    }

    #[test]
    fn ringing_and_missed_alarms_do_not_resize_the_clock() {
        for face in ["minimal", "date", "analog"] {
            let ctx = Context::default();
            theme::install(&ctx);
            let clock = Clock::new("clock", "Đồng hồ");
            let values = Values::resolve(
                &crate::widget::all_settings(&clock),
                &[("face".to_owned(), face.into())].into(),
            );
            let area = render(&ctx, &clock, &values, vec2(200., 100.), vec![]).0;
            let row = area.y - 26. + 5.;
            for (state, button, snoozed) in [
                (serde_json::json!({"ringing": [{"label": "Trà", "since": 0}]}), 1., 0),
                (serde_json::json!({"ringing": [{"label": "Trà", "since": 0}]}), 2., 1),
                (serde_json::json!({"missed": ["Trà"]}), 1., 0),
            ] {
                clock.load_state(&state);
                render(&ctx, &clock, &values, area, vec![]);
                assert_eq!(render(&ctx, &clock, &values, area, vec![]).0, area, "{face}");
                let pos = pos2(area.x - 14. - 24. * button + 12., row);
                click(&ctx, &clock, &values, area, pos);
                let e = clock.lock().engine.clone();
                assert!(e.ringing.is_empty() && e.missed.is_empty(), "{face} {state}");
                assert_eq!(e.snoozed.len(), snoozed);
            }
        }
    }
}
