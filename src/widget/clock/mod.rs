//! Widget đồng hồ.

pub(crate) mod engine;
mod faces;
mod panels;
mod settings;

use super::{Action, Cx, Manifest, SettingGroup, Sound, Tick, Values, Widget};
use crate::theme::{self, Icon, MUTED};
use eframe::egui::{Align2, Rect, Ui, UiBuilder, Vec2, pos2, vec2};
use engine::{Engine, Now, Phase, duration_text};
use panels::Draft;
use panels::Panel;
use serde_json::Value;
use settings::Look;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

const DAYS: [&str; 7] = ["T2", "T3", "T4", "T5", "T6", "T7", "CN"];
const PANEL_WIDTH: f32 = 292.0;
const PANEL_PAD: f32 = 14.0;

#[derive(Default)]
struct Inner {
    engine: Engine,
    draft: Draft,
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
        let Inner { engine, expanded, draft } = &mut *self.lock();
        let now = Now::read();
        let next =
            engine.alarms.iter().filter_map(|a| a.next.map(|at| (at, a))).min_by_key(|(at, _)| *at);
        let snooze = engine.snoozed.iter().min_by_key(|s| s.at);
        let label = if let Some(r) = engine.ringing.first() {
            format!("Đến giờ · {}", r.label)
        } else if let Some(s) = snooze {
            format!("Báo lại · {}", s.label)
        } else if let Some((at, a)) = next {
            format!("{:02}:{:02} · {}", at.hour(), at.minute(), a.label)
        } else if !engine.missed.is_empty() {
            "Đã lỡ báo thức".into()
        } else if engine.alarms.is_empty() {
            "Thêm báo thức".to_owned()
        } else {
            "Báo thức đã tắt".to_owned()
        };
        let full = ui.max_rect();
        size.x = size.x.max(174.);
        let viewport = ui.ctx().viewport_id();
        let open = expanded.contains(&viewport) && !cx.preview;
        let label =
            if open && engine.ringing.is_empty() { "Đóng báo thức".to_owned() } else { label };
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
            let response =
                ui.interact(rect, ui.scope_id().with("alarm-link"), eframe::egui::Sense::click());
            response.widget_info(|| {
                eframe::egui::WidgetInfo::labeled(
                    eframe::egui::Role::Button,
                    ui.is_enabled(),
                    "Quản lý báo thức",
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
            if panels::show(
                &mut editor,
                Panel::Alarm,
                engine,
                draft,
                now,
                cx.values.color("accent"),
            ) {
                cx.actions.push(Action::StateChanged);
            }
            size.y += editor.min_rect().height() + PANEL_PAD;
        }
        size
    }
    fn panel(&self, v: &Values) -> Option<Panel> {
        match self.id {
            "timer" if v.str("mode") == "countdown" => Some(Panel::Countdown),
            "timer" => Some(Panel::Timer),
            "countdown" => Some(Panel::Countdown),
            _ => None,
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
        settings::groups(if self.id == "clock" {
            v.str("face")
        } else if self.id == "timer" {
            v.str("mode")
        } else {
            self.id
        })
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
        let tone = values.str("tone");
        let sound = (e.sounding(now) && tone != "off")
            .then(|| Sound { tone: tone.into(), volume: values.f32("volume") });
        Tick { changed, sound }
    }

    fn has_countdowns(&self) -> bool {
        self.lock().engine.countdowns.iter().any(|c| c.phase != Phase::Ready)
    }
    fn pause_mode(&self) {
        let now = Now::read();
        let e = &mut self.lock().engine;
        if e.stopwatch.started.is_some() {
            e.stopwatch.toggle(now.ms);
        }
        if matches!(e.timer, engine::Timer::Running { .. }) {
            e.toggle_pause(now);
        }
        for c in &mut e.countdowns {
            if c.phase == Phase::Running {
                if c.target > now.local {
                    c.start = now.local;
                    c.phase = Phase::Ready;
                } else {
                    c.phase = Phase::Done;
                }
            }
        }
    }
    fn controls(&self, ui: &mut Ui, v: &Values) -> bool {
        let accent = v.color("accent");
        let panel = self.panel(v).unwrap_or(Panel::Alarm);
        let Inner { engine, draft, .. } = &mut *self.lock();
        let now = Now::read();
        let mut changed = false;
        if !engine.ringing.is_empty() || !engine.missed.is_empty() {
            changed = panels::alert(ui, engine, now);
            ui.separator();
        }
        if panel == Panel::Timer {
            changed |= panels::stopwatch(ui, engine, now, accent);
            ui.add_space(8.);
            ui.separator();
            ui.add_space(8.);
        }
        changed |= panels::show(ui, panel, engine, draft, now, accent);
        if engine.status(now).is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        changed
    }

    fn ui(&self, ui: &mut Ui, cx: &mut Cx<'_>) -> Vec2 {
        let now = Now::read();
        let v = cx.values;
        let scale = v.f32("scale");
        let full = ui.max_rect();
        let p = ui.painter().clone();
        let Some(panel) = self.panel(v) else {
            let look = Look::read(v.str("face"), v);
            let face = faces::measure(&p, &look, now.local);
            let pad = vec2(20., 17.) * scale;
            let mut size = vec2(face.x.max(116. * scale), face.y) + pad * 2.;
            let center = pos2(full.center().x, full.top() + pad.y + face.y / 2.);
            faces::paint(&p, &look, now.local, look.accent, center, 1.);
            if look.face == "date" {
                let date = faces::date_text(look.date_format, now.local);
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
        };
        if !cx.preview {
            let side = (scale * 23.).clamp(18., 32.);
            let r = Rect::from_center_size(
                full.right_top() + vec2(-side * 1.9, side * 0.78),
                Vec2::splat(side),
            );
            let (icon, label) = if panel == Panel::Timer {
                (Icon::Countdown, "Đổi sang đếm ngược")
            } else {
                (Icon::Timer, "Đổi sang đếm giờ")
            };
            if theme::icon_button(ui, r, icon, label, MUTED)
                .on_hover_text(format!("{label} · Tạm dừng chế độ hiện tại"))
                .clicked()
            {
                cx.actions.push(Action::SwitchMode);
            }
        }
        let mut inner = self.lock();
        let engine = &mut inner.engine;
        if panel == Panel::Countdown {
            return countdown_view(ui, cx, engine, now);
        }
        let ringing = engine.ringing.first();
        let alert = !cx.preview && (ringing.is_some() || !engine.missed.is_empty());
        let accent = v.color("accent");
        let (icon, mut label, text) = match panel {
            Panel::Timer => {
                let ms = engine.stopwatch.elapsed(now.ms);
                let timer =
                    engine.status(now).filter(|_| !matches!(engine.timer, engine::Timer::Idle));
                let (label, text) = if let Some(st) = timer {
                    (st.label, duration_text(st.left))
                } else {
                    let mut text =
                        format!("{:02}:{:02}:{:02}", ms / 3600000, ms / 60000 % 60, ms / 1000 % 60);
                    if v.bool("precision") {
                        text.push_str(&format!(".{:02}", ms / 10 % 100));
                    }
                    ("Đếm giờ".to_owned(), text)
                };
                (Icon::Timer, label, text)
            }
            Panel::Alarm | Panel::Countdown => unreachable!(),
        };
        if let Some(r) = ringing {
            label = r.label.clone();
        }
        let caption = v.bool("caption") || alert;
        let height = if caption { 94. } else { 72. };
        let mut size = vec2(246., height) * scale;
        let top = full.top();
        let center = full.center().x;
        let text_width = if panel == Panel::Timer { 186. } else { 218. };
        let y = top + size.y / 2. + if caption { 10. * scale } else { 0. };
        let left = full.left() + 18. * scale;
        if caption {
            let y = top + 20. * scale;
            theme::draw_icon(&p, pos2(left + 6. * scale, y), 6.5 * scale, icon, accent);
            let font = theme::semibold(12. * scale);
            let mut short = label.chars().take(35).collect::<String>();
            while p.layout_no_wrap(short.clone(), font.clone(), accent).size().x > 164. * scale {
                short.pop();
            }
            if short != label {
                short.push('…');
            }
            theme::text(&p, pos2(left + 21. * scale, y), Align2::LEFT_CENTER, &short, font, accent);
        }
        faces::counter(
            &p,
            &text,
            v.str("font"),
            32. * scale,
            Rect::from_center_size(
                pos2(center - if panel == Panel::Timer { 15. * scale } else { 0. }, y),
                vec2(text_width * scale, 42. * scale),
            ),
            v.color("digits"),
        );
        if v.bool("progress")
            && let Some(st) = engine.status(now)
        {
            faces::progress(
                &p,
                left,
                full.right() - 18. * scale,
                top + size.y - 6. * scale,
                st.fraction,
                if st.paused { MUTED } else { accent },
            );
        }
        if !cx.preview {
            if caption || ui.rect_contains_pointer(full) {
                settings_button(ui, cx);
            }
            if panel == Panel::Timer && !alert {
                let idle = matches!(engine.timer, engine::Timer::Idle);
                let running = if idle {
                    engine.stopwatch.started.is_some()
                } else {
                    matches!(engine.timer, engine::Timer::Running { .. })
                };
                let button = Rect::from_center_size(
                    pos2(full.right() - 25. * scale, y),
                    Vec2::splat(28. * scale),
                );
                let (symbol, hint) = if running {
                    (Icon::Pause, "Tạm dừng")
                } else {
                    (Icon::Play, "Bắt đầu")
                };
                if theme::icon_button(ui, button, symbol, hint, accent).clicked() {
                    if idle {
                        engine.stopwatch.toggle(now.ms)
                    } else {
                        engine.toggle_pause(now)
                    }
                    cx.actions.push(Action::StateChanged);
                }
            }
            if alert {
                size.x = size.x.max(PANEL_WIDTH);
                let rect = Rect::from_min_size(
                    pos2(full.left() + PANEL_PAD, top + size.y),
                    vec2(size.x - 2. * PANEL_PAD, 32.),
                );
                let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
                if panels::alert(&mut child, engine, now) {
                    cx.actions.push(Action::StateChanged);
                }
                size.y += 44.;
            }
        }
        let wait = if panel == Panel::Timer
            && engine.stopwatch.started.is_some()
            && v.bool("precision")
            && matches!(engine.timer, engine::Timer::Idle)
        {
            33
        } else {
            1000 - now.ms.rem_euclid(1000) + 5
        };
        ui.ctx().request_repaint_after(Duration::from_millis(wait as u64));
        size
    }
}

/// Hình minh họa tĩnh cho card ở trang Thêm widget.
pub fn thumbnail(ui: &Ui, mode: &str, area: Rect) {
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    let c = area.center();
    let clock = Clock::new("clock", "");
    let stored = [("face".to_owned(), Value::from("analog"))].into();
    let values = Values::resolve(&crate::widget::all_settings(&clock), &stored);
    let line = Rect::from_center_size(c, vec2(area.width() - 24., 40.));
    match mode {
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
    if theme::icon_button(ui, rect, Icon::Settings, "Cài đặt", MUTED).clicked() {
        cx.actions.push(Action::OpenSettings);
    }
}
fn countdown_view(ui: &mut Ui, cx: &mut Cx<'_>, e: &mut Engine, now: Now) -> Vec2 {
    use eframe::egui::{Align, Layout, RichText, ScrollArea};
    let v = cx.values;
    let scale = v.f32("scale");
    let full = ui.max_rect();
    let count = e.countdowns.iter().filter(|c| c.phase != Phase::Ready).count();
    let rows = if cx.preview { 1 } else { count.clamp(1, 3) };
    let row = if v.bool("caption") { 78. } else { 58. } * scale;
    let width = (290. * scale).max(226.);
    let size = vec2(width, rows as f32 * row + 14. * scale);
    let area = Rect::from_min_size(
        full.min + vec2(10., 7. * scale),
        vec2((full.width() - 20.).max(1.), row * rows as f32),
    );
    let mut child = ui.new_child(UiBuilder::new().max_rect(area));
    let mut remove = None;
    let mut restart = None;
    let accent = v.color("accent");
    if !cx.preview {
        settings_button(ui, cx);
    }
    if count == 0
        && let Some(c) = e.countdowns.first_mut()
    {
        let label = format!("Đang chờ · {}", c.name);
        let title = Rect::from_min_size(area.min, vec2((area.width() - 58.).max(1.), row * 0.36));
        ui.painter().with_clip_rect(title.intersect(ui.clip_rect())).text(
            title.left_center(),
            Align2::LEFT_CENTER,
            label,
            theme::semibold(12. * scale),
            accent,
        );
        let line = Rect::from_min_max(
            pos2(area.left(), title.bottom()),
            area.right_bottom() - vec2(38., 0.),
        );
        faces::counter(
            ui.painter(),
            &duration_text(c.left(now)),
            v.str("font"),
            28. * scale,
            line,
            v.color("digits"),
        );
        let play = Rect::from_center_size(line.right_center() + vec2(18., 0.), Vec2::splat(25.));
        if !cx.preview && theme::icon_button(ui, play, Icon::Play, "Bắt đầu", accent).clicked()
        {
            c.start_again(now);
            cx.actions.push(Action::StateChanged);
        }
        return size;
    }
    if count == 0 {
        theme::text(
            ui.painter(),
            area.center() - vec2(0., 16. * scale),
            Align2::CENTER_CENTER,
            "Cài đặt đếm ngược",
            theme::body(12. * scale),
            accent,
        );
        faces::counter(
            ui.painter(),
            "00:00:00",
            v.str("font"),
            26. * scale,
            area.translate(vec2(0., 8. * scale)),
            v.color("digits"),
        );
        return size;
    }
    child.spacing_mut().item_spacing.y = 0.;
    let items = || e.countdowns.iter().enumerate();
    let done = items().filter(|(_, c)| c.phase == Phase::Done);
    let running = items().filter(|(_, c)| c.phase == Phase::Running);
    let finished = done.clone().count();
    let marker = child.scope_id().with("finished-count");
    let mut scroll = ScrollArea::vertical().max_height(area.height()).auto_shrink(false);
    let old = child.data_mut(|data| {
        let old = data.get_temp::<usize>(marker).unwrap_or(0);
        data.insert_temp(marker, finished);
        old
    });
    if finished > old {
        scroll = scroll.vertical_scroll_offset(0.);
    }
    scroll.show(&mut child, |ui| {
        for (i, c) in done.chain(running).take(if cx.preview { 1 } else { usize::MAX }) {
            let (r, _) = ui
                .allocate_exact_size(vec2(ui.available_width(), row), eframe::egui::Sense::hover());
            if !ui.is_rect_visible(r) {
                continue;
            }
            let done = c.phase == Phase::Done;
            let name = if done {
                format!("Hết giờ · {}", c.name)
            } else if v.bool("show_target") {
                format!(
                    "{} · {} {:02}:{:02}",
                    c.name,
                    faces::date_text("full", c.target),
                    c.target.hour(),
                    c.target.minute()
                )
            } else {
                c.name.clone()
            };
            let p = ui.painter();
            let label = v.bool("caption") || done;
            if label {
                let center = pos2(r.left() + 9., r.top() + row * 0.23);
                theme::draw_icon(p, center, 6. * scale, Icon::Countdown, accent);
                let text = Rect::from_min_max(
                    center + vec2(12. * scale, -13. * scale),
                    pos2(r.right() - 58. * scale, center.y + 13. * scale),
                );
                p.with_clip_rect(text.intersect(ui.clip_rect())).text(
                    text.left_center(),
                    Align2::LEFT_CENTER,
                    &name,
                    theme::semibold(12. * scale),
                    accent,
                );
            }
            let line = Rect::from_center_size(
                pos2(r.center().x, r.center().y + if label { row * 0.12 } else { 0. }),
                vec2(r.width() - 12., row * 0.54),
            );
            if done && !cx.preview {
                let mut buttons = ui.new_child(
                    UiBuilder::new()
                        .id_salt(("done", i))
                        .max_rect(line)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                if theme::primary(&mut buttons, "Bắt đầu lại", accent).clicked() {
                    restart = Some(i);
                }
                if buttons.button(RichText::new("Tắt").color(theme::TEXT)).clicked() {
                    remove = Some(i);
                }
            } else {
                faces::counter(
                    p,
                    &duration_text(c.left(now)),
                    v.str("font"),
                    30. * scale,
                    line,
                    v.color("digits"),
                );
                if v.bool("progress") {
                    faces::progress(
                        p,
                        r.left() + 6.,
                        r.right() - 6.,
                        r.bottom() - 3.,
                        c.fraction(now),
                        accent,
                    );
                }
            }
        }
    });
    if let Some(i) = restart {
        e.countdowns[i].start_again(now);
        cx.actions.push(Action::StateChanged);
    }
    if let Some(i) = remove {
        e.countdowns.remove(i);
        cx.actions.push(Action::StateChanged);
        if e.countdowns.iter().all(|c| c.phase == Phase::Ready) {
            cx.actions.push(Action::HideCopy);
        }
    }
    if finished < count {
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
    size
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
            for label in ["Thêm báo thức", "Thêm", "Sửa", "Lưu", "Xóa", "Đóng báo thức"]
            {
                draw(vec![]);
                let (shapes, area, editing) = draw(vec![]);
                assert_eq!(editing, label != "Thêm báo thức");
                let mut pos = shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(t)
                            if t.galley.text() == if label == "Xóa" { "Sửa" } else { label } =>
                        {
                            Some(t.visual_bounding_rect().center())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("{face}: {label}"));
                if label == "Xóa" {
                    assert_eq!(clock.lock().engine.alarms.len(), 1);
                    pos.x = area.x - PANEL_PAD - 13.;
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
    fn completion_buttons_restart_or_hide_only_the_last_item() {
        let ctx = Context::default();
        theme::install(&ctx);
        let clock = Clock::new("countdown", "Đếm ngược");
        let values = Values::resolve(&crate::widget::all_settings(&clock), &Default::default());
        let now = Now::read();
        let done = Countdown {
            name: "Pha trà".into(),
            start: now.local.checked_sub(10.seconds()).unwrap(),
            target: now.local,
            phase: Phase::Done,
        };
        let mut e = Engine { countdowns: vec![done.clone(), done], ..Default::default() };
        let draw = |engine: &mut Engine, events| {
            let mut cx = Cx { values: &values, editing: false, preview: false, actions: vec![] };
            let mut out = ctx.run_ui(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(290., 170.))),
                    ..Default::default()
                },
                |ui| {
                    countdown_view(ui, &mut cx, engine, now);
                },
            );
            out.textures_delta.clear();
            (out.shapes, cx.actions)
        };
        for (label, last) in [("Bắt đầu lại", false), ("Tắt", false), ("Tắt", true)] {
            draw(&mut e, vec![]);
            let pos = draw(&mut e, vec![])
                .0
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap();
            for pressed in [true, false] {
                let (_, actions) = draw(
                    &mut e,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
                if !pressed {
                    assert!(actions.iter().any(|a| matches!(a, Action::StateChanged)));
                    assert_eq!(actions.iter().any(|a| matches!(a, Action::HideCopy)), last);
                }
            }
            if label == "Bắt đầu lại" {
                assert_eq!(e.countdowns[0].left(now), 10000);
                assert_eq!(e.countdowns[1].phase, Phase::Done);
                e.tick(Now {
                    local: now.local.checked_add(11.seconds()).unwrap(),
                    ms: now.ms + 11000,
                });
            }
        }
        assert!(e.countdowns.is_empty());
    }
}
