//! Widget đồng hồ.

mod alarms;
mod controls;
pub(crate) mod engine;
mod faces;
mod panels;
mod settings;

use super::{Action, Cx, Manifest, SettingGroup, Sound, Tick, Values, Widget};
use crate::i18n::{self, t as tr, tf};
use crate::theme::{self, Icon, MUTED};
use controls::Press;
use eframe::egui::{Align2, Rect, Ui, UiBuilder, Vec2, pos2, vec2};
use engine::{Engine, Now, Phase, duration_text};
use serde_json::Value;
use settings::Look;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub(crate) const DAYS: [&str; 7] = ["T2", "T3", "T4", "T5", "T6", "T7", "CN"];
const PANEL_WIDTH: f32 = 292.0;
const PANEL_PAD: f32 = 14.0;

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
            tf("Đến giờ · {}", i18n::name(&r.label))
        } else if let Some(s) = snooze {
            tf("Báo lại · {}", i18n::name(&s.label))
        } else if let Some((at, a)) = next {
            format!("{:02}:{:02} · {}", at.hour(), at.minute(), i18n::name(&a.label))
        } else if !engine.missed.is_empty() {
            tr("Đã lỡ báo thức").into()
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
            if response.clicked()
                || (open && ui.input(|i| i.key_pressed(eframe::egui::Key::Escape)))
            {
                if !expanded.remove(&viewport) {
                    expanded.insert(viewport);
                }
                ui.ctx().request_repaint();
            }
        }
        theme::draw_icon(ui.painter(), rect.left_center() + vec2(13., 0.), 6., Icon::Alarm, fg);
        let text_rect = Rect::from_min_max(rect.min + vec2(26., 0.), rect.max - vec2(8., 0.));
        ui.painter().with_clip_rect(text_rect.intersect(ui.clip_rect())).text(
            text_rect.left_center(),
            Align2::LEFT_CENTER,
            label,
            theme::semibold(12.),
            fg,
        );
        size.y += 26.;
        if !cx.preview && (!engine.ringing.is_empty() || !engine.missed.is_empty()) {
            size.x = size.x.max(PANEL_WIDTH);
            let rect = Rect::from_min_size(
                pos2(full.left() + PANEL_PAD, full.top() + size.y),
                vec2(size.x - 2. * PANEL_PAD, 32.),
            );
            if panels::alert(&mut ui.new_child(UiBuilder::new().max_rect(rect)), engine, now) {
                cx.actions.push(Action::StateChanged);
            }
            size.y += 44.;
        }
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
        let engine = &mut self.lock().engine;
        match controls::overlay(ui, area, scale, t, running, accent) {
            Some(Press::Reset) => self.reset(engine, now),
            Some(Press::Toggle) => self.toggle(engine, now),
            Some(Press::Settings) => return cx.actions.push(Action::OpenSettings),
            None => return,
        }
        cx.actions.push(Action::StateChanged);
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
            let mut size = vec2(face.x.max(116. * scale), face.y) + pad * 2.;
            let center = pos2(full.center().x, full.top() + pad.y + face.y / 2.);
            faces::paint(&p, &look, now.local, look.accent, center, 1.);
            if look.face == "date" {
                let date = i18n::date(look.date_format, now.local);
                let font = theme::digits(v.str("date_font"), 12.5 * scale);
                size.y += 24. * scale;
                size.x = size.x.max(faces::foot_width(&p, &date, "", &font) + pad.x * 1.6);
                faces::foot(
                    &p,
                    pos2(center.x, full.top() + size.y - pad.y - 7. * scale),
                    &date,
                    "",
                    font,
                    [v.color("date_color"), MUTED],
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
        let t = if cx.preview { 0. } else { controls::reveal(ui, full) };
        if self.id == "countdown" {
            return self.countdown_view(ui, cx, t, now);
        }
        let (ms, running) = {
            let watch = &self.lock().engine.stopwatch;
            (watch.elapsed(now.ms), watch.started.is_some())
        };
        let mut text = format!("{:02}:{:02}:{:02}", ms / 3600000, ms / 60000 % 60, ms / 1000 % 60);
        if v.bool("precision") {
            text.push_str(&format!(".{:02}", ms / 10 % 100));
        }
        // Chỉ có chữ số. Nút điều khiển phủ lên khi di chuột.
        let size = vec2(if v.bool("precision") { 214. } else { 172. }, 66.) * scale;
        let area = Rect::from_min_size(full.min, size);
        let color = v.color("digits").gamma_multiply(1. - 0.95 * t);
        faces::counter(&p, &text, v.str("font"), 34. * scale, area.shrink(14. * scale), color);
        self.overlay(ui, cx, area, t, running, now);
        if running {
            let wait = if v.bool("precision") { 33 } else { 1000 - now.ms.rem_euclid(1000) + 5 };
            ui.ctx().request_repaint_after(Duration::from_millis(wait as u64));
        }
        size
    }
}

/// Hình minh họa tĩnh cho card ở trang Thêm widget.
pub fn thumbnail(ui: &Ui, id: &str, area: Rect) {
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    let c = area.center();
    let clock = Clock::new("clock", "");
    let stored = [("face".to_owned(), Value::from("analog"))].into();
    let values = Values::resolve(&crate::widget::all_settings(&clock), &stored);
    let line = Rect::from_center_size(c, vec2(area.width() - 24., 40.));
    match id {
        "clock" => {
            let look = Look::read("analog", &values);
            let time = jiff::civil::date(2026, 1, 1).at(10, 9, 36, 0);
            let size = faces::measure(&p, &look, time);
            faces::paint(&p, &look, time, look.accent, c, (area.height() - 24.) / size.y);
        }
        "countdown" => {
            faces::counter(&p, "04:59", "bahnschrift", 34., line, theme::TEXT);
            let y = line.bottom() + 6.;
            faces::progress(&p, c.x - 42., c.x + 42., y, 0.7, theme::ACCENT);
        }
        _ => faces::counter(&p, "00:12.48", "bahnschrift", 34., line, theme::TEXT),
    }
}

fn settings_button(ui: &mut Ui, cx: &mut Cx<'_>) {
    let full = ui.max_rect();
    let side = (cx.values.f32("scale") * 23.).clamp(18., 32.);
    let rect = Rect::from_center_size(
        full.right_top() + vec2(-side * 0.78, side * 0.78),
        Vec2::splat(side),
    );
    if theme::icon_button(ui, rect, Icon::Settings, tr("Cài đặt"), MUTED).clicked() {
        cx.actions.push(Action::OpenSettings);
    }
}
impl Clock {
    fn countdown_view(&self, ui: &mut Ui, cx: &mut Cx<'_>, t: f32, now: Now) -> Vec2 {
        let v = cx.values;
        let scale = v.f32("scale");
        let c = self.lock().engine.countdown(now).clone();
        let done = c.phase == Phase::Done;
        let running = c.phase == Phase::Running;
        let caption = v.bool("caption") || done;
        let text = duration_text(c.left(now));
        // Từ 100 giờ trở lên cần thêm chỗ.
        let extra = text.len().saturating_sub(8) as f32 * 19.;
        let size = vec2(172. + extra, if caption { 86. } else { 66. }) * scale;
        let full = ui.max_rect();
        let accent = v.color("accent");
        let mut area = Rect::from_min_size(full.min, vec2(full.width().max(size.x), size.y));
        let fade = 1. - 0.95 * t;
        let p = ui.painter().clone();

        if done && !cx.preview {
            // Nhịp sáng nhẹ trong lúc đang kêu.
            let late = c.target.duration_until(now.local).as_secs();
            if (0..300).contains(&late) {
                let beat = (now.ms.rem_euclid(1400) as f32 / 1400. * std::f32::consts::TAU).sin();
                let glow = theme::tint(accent, 0.07 + 0.06 * beat);
                p.rect_filled(full, v.f32("window.radius"), glow);
                ui.ctx().request_repaint_after(Duration::from_millis(33));
            }
        }
        if caption {
            let name = Some(v.str("item.name")).filter(|n| !n.trim().is_empty());
            let name = name.map_or_else(|| tr("Đếm ngược").to_owned(), i18n::name);
            let label = if done {
                tf("Hết giờ · {}", name)
            } else if v.bool("show_target") && c.fixed {
                format!("{name} · {}", i18n::date("full", c.target))
            } else {
                name
            };
            let color = if done { accent } else { MUTED.gamma_multiply(fade) };
            let font = theme::semibold(12. * scale);
            let mut job = eframe::egui::text::LayoutJob::simple_singleline(label, font, color);
            job.wrap =
                eframe::egui::text::TextWrapping::truncate_at_width(area.width() - 24. * scale);
            let galley = p.layout_job(job);
            let at = pos2(area.center().x - galley.size().x / 2., area.top() + 11. * scale);
            p.galley(at, galley, color);
            area.min.y += 22. * scale;
        }
        if done && !cx.preview {
            controls::ripple(ui, full);
            let mut row = ui.new_child(
                UiBuilder::new()
                    .max_rect(area.shrink2(vec2(12. * scale, 0.)))
                    .layout(eframe::egui::Layout::left_to_right(eframe::egui::Align::Center)),
            );
            row.spacing_mut().item_spacing.x = 6.;
            let half = (row.available_width() - 6.) / 2.;
            let button = |label: &str, fill, fg| {
                let text = eframe::egui::RichText::new(label).font(theme::semibold(12.5)).color(fg);
                eframe::egui::Button::new(text).fill(fill).min_size(vec2(half, 30.))
            };
            let fixed = c.fixed;
            let restart = !fixed
                && row.add(button(tr("Chạy lại"), accent, theme::contrast(accent))).clicked();
            let stop = row.add(button(tr("Tắt"), theme::white(24), theme::TEXT)).clicked();
            if restart || stop {
                let engine = &mut self.lock().engine;
                if restart {
                    self.toggle(engine, now)
                } else {
                    self.reset(engine, now)
                }
                cx.actions.push(Action::StateChanged);
            }
            return size;
        }

        let paused = matches!(c.phase, Phase::Paused(_));
        let dim = if paused { 0.55 } else { 1. };
        let color = v.color("digits").gamma_multiply(fade * dim);
        let line = area.shrink2(vec2(14., if caption { 6. } else { 14. }) * scale);
        faces::counter(&p, &text, v.str("font"), 34. * scale, line, color);
        if v.bool("progress") && c.phase != Phase::Ready {
            let inset = 14. * scale;
            let y = area.bottom() - 6. * scale;
            let color = accent.gamma_multiply(dim);
            faces::progress(
                &p,
                full.left() + inset,
                full.right() - inset,
                y,
                c.fraction(now),
                color,
            );
        }
        self.overlay(ui, cx, area, t, running, now);
        if running || c.fixed {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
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
                let mut cx =
                    Cx { values: &values, editing: false, preview: false, actions: vec![] };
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
                let mut cx =
                    Cx { values: &values, editing: false, preview: false, actions: vec![] };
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
    #[test]
    fn finished_countdown_can_restart_or_stop() {
        let ctx = Context::default();
        theme::install(&ctx);
        let clock = Clock::new("countdown", "Đếm ngược");
        let values = Values::resolve(&crate::widget::all_settings(&clock), &Default::default());
        for (label, phase) in [("Chạy lại", Phase::Running), ("Tắt", Phase::Ready)] {
            let now = Now::read();
            let mut done = Countdown::new(now);
            done.start = now.local.checked_sub(300.seconds()).unwrap();
            (done.target, done.phase) = (now.local, Phase::Done);
            clock.lock().engine.countdowns = vec![done];
            assert!(clock.tick(&values).sound.is_some());
            let draw = |events| {
                let mut cx =
                    Cx { values: &values, editing: false, preview: false, actions: vec![] };
                let input = RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(172., 86.))),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    clock.ui(ui, &mut cx);
                });
                out.textures_delta.clear();
                out.shapes
            };
            draw(vec![]);
            let pos = draw(vec![])
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap();
            for pressed in [true, false] {
                let button = PointerButton::Primary;
                let modifiers = Default::default();
                draw(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton { pos, button, pressed, modifiers },
                ]);
            }
            let c = clock.lock().engine.countdowns[0].clone();
            assert_eq!(c.phase, phase);
            assert!((299_000..=300_000).contains(&c.left(Now::read())));
            assert!(clock.tick(&values).sound.is_none());
        }
    }
}
