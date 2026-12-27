//! Trang báo thức: danh sách thẻ, trang sửa có bánh xe chọn giờ và trang chọn âm báo.
//! Dùng chung cho app quản lý và khung mở dưới mặt đồng hồ.

use super::DAYS;
use super::engine::{Alarm, AlarmSound, Engine, Now, until_text};
use crate::i18n::{self, t, tf};
use crate::sound;
use crate::theme::{self, Icon, colors};
use crate::widget::{Action, Cx, Values};
use eframe::egui::{
    self, Align, Align2, Color32, Event, EventFilter, Key, Layout, Rect, Response, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2, pos2, vec2,
};

pub const WHEEL_ROW: f32 = 40.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum View {
    #[default]
    List,
    Edit,
    /// Âm của báo thức đang sửa.
    Sound,
    /// Âm mặc định cho mọi báo thức chưa chọn âm riêng.
    DefaultSound,
}

pub struct Draft {
    view: View,
    entered: bool,
    /// Vị trí báo thức đang sửa; `None` là đang tạo mới.
    editing: Option<usize>,
    time: (i8, i8),
    days: [bool; 7],
    label: String,
    sound: Option<AlarmSound>,
    deleting: Option<String>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            view: View::List,
            entered: false,
            editing: None,
            time: (7, 0),
            days: [false; 7],
            label: String::new(),
            sound: None,
            deleting: None,
        }
    }
}

impl Draft {
    fn go(&mut self, view: View) {
        sound::stop();
        sound::take_added();
        self.deleting = None;
        self.view = view;
        self.entered = true;
    }

    fn open(&mut self, editing: Option<(usize, &Alarm)>) {
        *self = Self::default();
        if let Some((i, a)) = editing {
            self.editing = Some(i);
            self.time = (a.hour, a.minute);
            self.days = a.days;
            self.label = i18n::name(&a.label);
            self.sound.clone_from(&a.sound);
        }
        self.go(View::Edit);
    }

    fn alarm(&self, now: Now) -> Alarm {
        // Tên mặc định để trống, nhờ vậy vẫn đổi theo ngôn ngữ.
        let label = if self.label.trim() == t("Báo thức") { "" } else { &self.label };
        let alarm = Alarm::new(self.time.0, self.time.1, self.days, label, now);
        Alarm { sound: self.sound.clone(), ..alarm }
    }

    fn save(&mut self, e: &mut Engine, now: Now) {
        let alarm = self.alarm(now);
        match self.editing.and_then(|i| e.alarms.get_mut(i)) {
            Some(old) => *old = alarm,
            None => e.alarms.push(alarm),
        }
        e.alarms.sort_by_key(|a| (a.hour, a.minute));
        self.go(View::List);
    }
}

pub fn default_sound(v: &Values) -> AlarmSound {
    AlarmSound { tone: v.str("tone").into(), volume: (v.f32("volume") * 100.).round() as u8 }
}

/// Trả về `true` nếu engine vừa đổi. `compact` là khung hẹp trên widget.
pub fn show(
    ui: &mut Ui,
    e: &mut Engine,
    d: &mut Draft,
    now: Now,
    cx: &mut Cx<'_>,
    compact: bool,
) -> bool {
    ui.spacing_mut().item_spacing = vec2(8., 8.);
    if std::mem::take(&mut d.entered) {
        ui.scroll_to_cursor(Some(Align::TOP));
    }
    match d.view {
        View::List => list(ui, e, d, now, cx, compact),
        View::Edit => edit(ui, e, d, now, cx, compact),
        View::Sound | View::DefaultSound => {
            sounds(ui, d, cx, compact);
            false
        }
    }
}

fn day_summary(a: &Alarm, now: Now) -> String {
    match a.days {
        d if d == [false; 7] => match a.next {
            Some(at) if at.date() == now.local.date() => t("Hôm nay").into(),
            Some(_) => t("Ngày mai").into(),
            None => t("Một lần").into(),
        },
        d if d == [true; 7] => t("Hằng ngày").into(),
        [true, true, true, true, true, false, false] => t("T2 đến T6").into(),
        [false, false, false, false, false, true, true] => t("Cuối tuần").into(),
        d => DAYS
            .iter()
            .zip(d)
            .filter(|(_, on)| *on)
            .map(|(n, _)| t(n))
            .collect::<Vec<_>>()
            .join(" "),
    }
}

// ---------------------------------------------------------------- danh sách

fn list(
    ui: &mut Ui,
    e: &mut Engine,
    d: &mut Draft,
    now: Now,
    cx: &mut Cx<'_>,
    compact: bool,
) -> bool {
    let accent = cx.values.color("accent");
    let fallback = default_sound(cx.values);
    let next = e.alarms.iter().filter_map(|a| a.next).min();
    let (top, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
    let p = ui.painter();
    let at = pos2(top.left(), top.top() + 14.);
    theme::text(p, at, Align2::LEFT_CENTER, t("Báo thức"), theme::semibold(20.), colors().text);
    let hint = match next {
        Some(at) => until_text(now.local, at),
        None if e.alarms.is_empty() => t("Vẫn reo khi đồng hồ bị ẩn").to_owned(),
        None => t("Tất cả đang tắt").to_owned(),
    };
    let at = pos2(top.left(), top.top() + 37.);
    theme::text(p, at, Align2::LEFT_CENTER, &hint, theme::body(12.5), colors().muted);
    let add = Rect::from_center_size(pos2(top.right() - 20., top.center().y), Vec2::splat(38.));
    if round_button(ui, add, Icon::Plus, t("Tạo báo thức")) {
        d.open(None);
        return false;
    }

    let mut changed = false;
    if e.alarms.is_empty() {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.), Sense::hover());
        let hint = t("Bấm nút + để đặt giờ, ngày lặp và âm báo.");
        theme::empty(ui, rect, Icon::Alarm, t("Chưa có báo thức"), hint);
    }
    let mut open = None;
    let height = if compact { 268. } else { f32::INFINITY };
    let mut cards = |ui: &mut Ui| {
        for (i, a) in e.alarms.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                let tone = &a.sound.as_ref().unwrap_or(&fallback).tone;
                let mut about = format!("{} · {}", i18n::name(&a.label), day_summary(a, now));
                about.push_str(&format!(" · {}", sound::label(tone)));
                let mut on = a.next.is_some();
                let time = format!("{:02}:{:02}", a.hour, a.minute);
                let (rect, r) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 78.), Sense::click());
                let r = r.on_hover_cursor(theme::HAND);
                r.widget_info(|| {
                    let name = tf("Sửa báo thức {}", &time);
                    egui::WidgetInfo::labeled(egui::Role::Button, true, name)
                });
                surface(ui, rect, &r);
                let p = ui.painter();
                let fg = if on { colors().text } else { colors().muted };
                let left = rect.left() + 16.;
                let at = pos2(left, rect.top() + 29.);
                theme::text(p, at, Align2::LEFT_CENTER, &time, theme::digits("segoe", 32.), fg);
                let at = pos2(left, rect.bottom() - 19.);
                clipped(ui, at, rect.width() - 86., &about, 12.5, colors().muted);
                let place = Rect::from_center_size(
                    pos2(rect.right() - 34., rect.center().y),
                    vec2(36., 20.),
                );
                let mut side = ui.new_child(UiBuilder::new().max_rect(place));
                if theme::toggle(&mut side, &mut on, &time, accent).changed() {
                    a.set_enabled(on, now);
                    changed = true;
                } else if r.clicked() {
                    open = Some(i);
                }
            });
        }
    };
    if compact {
        ScrollArea::vertical().id_salt("alarm-list").max_height(height).show(ui, cards);
    } else {
        cards(ui);
    }
    if let Some((i, a)) = open.and_then(|i| e.alarms.get(i).map(|a| (i, a))) {
        d.open(Some((i, a)));
        return changed;
    }
    if link_row(ui, t("Âm mặc định"), &sound::label(&fallback.tone)) {
        d.go(View::DefaultSound);
    }
    changed
}

/// Nền thẻ bấm được.
fn surface(ui: &Ui, rect: Rect, r: &Response) {
    let line = if r.has_focus() { Stroke::new(1., theme::overlay(150)) } else { theme::hairline() };
    ui.painter().rect(rect, 12., colors().card, line, StrokeKind::Inside);
    if r.hovered() {
        ui.painter().rect_filled(rect, 12., theme::overlay(8));
    }
}

/// Một dòng chữ, cắt bằng dấu ba chấm khi quá `width`.
fn clipped(ui: &Ui, left_center: egui::Pos2, width: f32, s: &str, size: f32, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(s.into(), theme::body(size), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(20.));
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(left_center - vec2(0., galley.size().y / 2.), galley, color);
}

fn round_button(ui: &mut Ui, rect: Rect, icon: Icon, name: &str) -> bool {
    let r =
        ui.interact(rect, ui.scope_id().with(name), Sense::click()).on_hover_cursor(theme::HAND);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let radius = rect.width() / 2.;
    let fill = if r.hovered() { colors().text } else { colors().accent };
    ui.painter().circle_filled(rect.center(), radius, fill);
    if r.has_focus() {
        ui.painter().circle_stroke(
            rect.center(),
            radius + 2.,
            Stroke::new(1., theme::overlay(150)),
        );
    }
    theme::draw_icon(ui.painter(), rect.center(), 8.5, icon, theme::contrast(fill));
    r.on_hover_text(name).clicked()
}

/// Hàng dẫn tới trang khác: nhãn bên trái, giá trị và mũi tên bên phải.
fn link_row(ui: &mut Ui, label: &str, value: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::click());
    let r = r.on_hover_cursor(theme::HAND);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    surface(ui, rect, &r);
    let p = ui.painter();
    let at = rect.left_center() + vec2(16., 0.);
    let name = theme::text(p, at, Align2::LEFT_CENTER, label, theme::body(13.5), colors().text);
    let arrow = rect.right_center() - vec2(20., 0.);
    theme::draw_icon(p, arrow, 5.5, Icon::Next, colors().muted);
    let room = Rect::from_min_max(
        pos2(name.right() + 16., rect.top()),
        pos2(arrow.x - 12., rect.bottom()),
    );
    let mut job =
        egui::text::LayoutJob::simple_singleline(value.into(), theme::body(12.5), colors().muted);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.width().max(20.));
    let galley = p.layout_job(job);
    p.galley(
        pos2(room.right() - galley.size().x, room.center().y - galley.size().y / 2.),
        galley,
        colors().muted,
    );
    r.clicked()
}

// ---------------------------------------------------------------- sửa

fn edit(
    ui: &mut Ui,
    e: &mut Engine,
    d: &mut Draft,
    now: Now,
    cx: &mut Cx<'_>,
    compact: bool,
) -> bool {
    let (mut cancel, mut save) = (false, false);
    let title = if d.editing.is_some() { t("Sửa báo thức") } else { t("Báo thức mới") };
    header(
        ui,
        title,
        |ui| cancel = ui.button(t("Hủy")).clicked(),
        |ui| {
            save = theme::primary(ui, t("Lưu"), colors().accent).clicked();
        },
    );
    if save {
        d.save(e, now);
        return true;
    }
    if cancel {
        d.go(View::List);
        return false;
    }

    let rows = if compact { 3 } else { 5 };
    let size = vec2(ui.available_width(), WHEEL_ROW * rows as f32);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let band = Rect::from_center_size(area.center(), vec2(236., WHEEL_ROW));
    ui.painter().rect_filled(band, 10., colors().selected);
    let font = theme::digits("segoe", 28.);
    let colon = area.center() - vec2(0., 2.);
    theme::text(ui.painter(), colon, Align2::CENTER_CENTER, ":", font, colors().text);
    for (x, value, count, name) in
        [(-59., &mut d.time.0, 24, t("Giờ")), (59., &mut d.time.1, 60, t("Phút"))]
    {
        let rect = Rect::from_center_size(area.center() + vec2(x, 0.), vec2(100., area.height()));
        wheel(ui, rect, value, count, name);
    }
    let alarm = d.alarm(now);
    ui.vertical_centered(|ui| {
        let text = alarm.next.map(|at| until_text(now.local, at)).unwrap_or_default();
        ui.label(RichText::new(text).size(12.5).color(colors().muted));
    });

    group().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("Lặp lại")).color(colors().text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(day_summary(&alarm, now)).size(12.5).color(colors().muted));
            });
        });
        let gap = ((ui.available_width() - 7. * 34.) / 6.).clamp(4., 14.);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (on, name) in d.days.iter_mut().zip(DAYS) {
                day(ui, on, t(name));
            }
        });
    });
    group().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("Tên")).color(colors().text));
            ui.add(
                TextEdit::singleline(&mut d.label)
                    .hint_text(t("Báo thức"))
                    .frame(egui::Frame::NONE)
                    .align(egui::Align2::RIGHT_CENTER)
                    .char_limit(48)
                    .desired_width(f32::INFINITY),
            );
        });
    });
    let tone = match &d.sound {
        Some(s) => sound::label(&s.tone),
        None => tf("Mặc định · {}", sound::label(&default_sound(cx.values).tone)),
    };
    if link_row(ui, t("Âm báo"), &tone) {
        d.go(View::Sound);
    }
    let mut removed = false;
    if let Some(i) = d.editing {
        ui.vertical_centered_justified(|ui| {
            if ui.add(theme::solid_button(t("Xóa báo thức")).min_size(vec2(0., 38.))).clicked()
            {
                if i < e.alarms.len() {
                    e.alarms.remove(i);
                }
                d.go(View::List);
                removed = true;
            }
        });
    }
    removed
}

pub fn group() -> egui::Frame {
    theme::card().corner_radius(12.).inner_margin(egui::Margin::symmetric(16, 12))
}

/// Thanh đầu trang: nút hai bên, tiêu đề ở giữa.
fn header(ui: &mut Ui, title: &str, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
    let font = theme::semibold(15.);
    theme::text(ui.painter(), rect.center(), Align2::CENTER_CENTER, title, font, colors().text);
    let side = |layout| UiBuilder::new().max_rect(rect).layout(layout);
    left(&mut ui.new_child(side(Layout::left_to_right(Align::Center)).id_salt("left")));
    right(&mut ui.new_child(side(Layout::right_to_left(Align::Center)).id_salt("right")));
}

fn day(ui: &mut Ui, on: &mut bool, name: &str) {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(34.), Sense::click());
    let r = r.on_hover_cursor(theme::HAND);
    if r.clicked() {
        *on = !*on;
    }
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, *on, name));
    let (fill, fg) = match (*on, r.hovered()) {
        (true, _) => (colors().accent, theme::contrast(colors().accent)),
        (false, true) => (theme::overlay(30), colors().text),
        (false, false) => (theme::overlay(12), colors().muted),
    };
    let line = if r.has_focus() { Stroke::new(1., theme::overlay(150)) } else { Stroke::NONE };
    ui.painter().circle(rect.center(), 17., fill, line);
    let font = theme::semibold(12.);
    theme::text(ui.painter(), rect.center(), Align2::CENTER_CENTER, name, font, fg);
}

/// Bánh xe số: kéo, cuộn chuột, bấm vào số, phím mũi tên hoặc gõ thẳng số.
pub fn wheel(ui: &mut Ui, rect: Rect, value: &mut i8, count: i32, name: &str) {
    let r = ui.interact(rect, ui.scope_id().with(name), Sense::click_and_drag());
    let r = if r.dragged() {
        r.on_hover_and_drag_cursor(egui::CursorIcon::Grabbing)
    } else {
        r.on_hover_cursor(theme::HAND)
    };
    let current = f64::from(*value);
    r.widget_info(|| egui::WidgetInfo::slider(true, current, name));
    // Khoảng lệch của số đang chọn so với giữa, tính theo hàng.
    let mut offset: f32 = ui.data(|data| data.get_temp(r.id)).unwrap_or(0.);
    let step = |value: &mut i8, n: i32| *value = (i32::from(*value) + n).rem_euclid(count) as i8;

    let mut moved = r.drag_delta().y;
    if r.hovered() {
        moved += ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
    }
    if r.clicked() || r.drag_started() {
        r.request_focus();
    }
    if let Some(at) = r.interact_pointer_pos().filter(|_| r.clicked()) {
        let n = ((at.y - rect.center().y) / WHEEL_ROW).round();
        step(value, n as i32);
        offset += n;
    }
    if r.has_focus() {
        let filter = EventFilter { vertical_arrows: true, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        for event in ui.input(|i| i.events.clone()) {
            match event {
                Event::Key { key: Key::ArrowDown, pressed: true, .. } => {
                    step(value, 1);
                    offset += 1.;
                }
                Event::Key { key: Key::ArrowUp, pressed: true, .. } => {
                    step(value, -1);
                    offset -= 1.;
                }
                Event::Text(text) => {
                    if let Some(digit) = text.chars().next().and_then(|c| c.to_digit(10)) {
                        let digit = digit as i32;
                        let two = i32::from(*value) % 10 * 10 + digit;
                        *value = if two < count { two } else { digit } as i8;
                        offset = 0.;
                    }
                }
                _ => {}
            }
        }
    }
    if moved != 0. {
        offset += moved / WHEEL_ROW;
        while offset > 0.5 {
            step(value, -1);
            offset -= 1.;
        }
        while offset < -0.5 {
            step(value, 1);
            offset += 1.;
        }
    } else if offset != 0. && !r.dragged() {
        offset *= (-14. * ui.input(|i| i.stable_dt).min(0.05)).exp();
        if offset.abs() < 0.01 {
            offset = 0.;
        }
        ui.ctx().request_repaint();
    }
    ui.data_mut(|data| data.insert_temp(r.id, offset));

    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    // Ô đang nhận phím được báo bằng số đậm dần lên. Bộ nhớ hiệu ứng dùng chung cho mọi cửa sổ.
    let id = r.id.with(("focus", ui.ctx().viewport_id()));
    let focus = ui.ctx().animate_bool_with_time(id, r.has_focus(), 0.2);
    let focus = focus * focus * (3. - 2. * focus);
    let reach = (rect.height() / WHEEL_ROW / 2.).ceil() as i32 + 1;
    for k in -reach - 2..=reach + 2 {
        let distance = k as f32 + offset;
        let at = rect.center() + vec2(0., distance * WHEEL_ROW);
        if !rect.expand(WHEEL_ROW / 2.).contains(at) {
            continue;
        }
        let n = (i32::from(*value) + k).rem_euclid(count);
        let near = distance.abs() < 0.5;
        let fade = 1. - distance.abs() / (rect.height() / WHEEL_ROW / 2. + 0.4);
        let color = if near {
            colors().text
        } else {
            colors().text.gamma_multiply(fade.clamp(0.08, 1.) * 0.7)
        };
        let (size, strong) = if near { (30., focus) } else { (21., 0.) };
        theme::digits_weighted(&p, at, &format!("{n:02}"), size, strong, color);
    }
}

// ---------------------------------------------------------------- âm báo

fn sounds(ui: &mut Ui, d: &mut Draft, cx: &mut Cx<'_>, compact: bool) {
    let shared = d.view == View::DefaultSound;
    let fallback = default_sound(cx.values);
    let before = if shared { Some(fallback.clone()) } else { d.sound.clone() };
    let mut chosen = before.clone();
    let mut back = false;
    let title = if shared { t("Âm mặc định") } else { t("Âm báo") };
    header(
        ui,
        title,
        |ui| back = theme::icon_button_inline(ui, Icon::Back, t("Quay lại")).clicked(),
        |_| {},
    );
    group().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("Âm lượng")).color(colors().text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let now = chosen.as_ref().unwrap_or(&fallback);
                let mut volume = f64::from(now.volume) / 100.;
                if theme::slider(ui, &mut volume, 0. ..=1., 0.05, true) {
                    let volume = (volume * 100.).round() as u8;
                    chosen = Some(AlarmSound { volume, ..now.clone() });
                    sound::set_volume(f32::from(volume) / 100.);
                }
            });
        });
    });
    let mut body = |ui: &mut Ui| {
        let volume = chosen.as_ref().unwrap_or(&fallback).volume;
        let mut pick = |tone: &str| chosen = Some(AlarmSound { tone: tone.into(), volume });
        let current = before.as_ref().map(|s| s.tone.as_str());
        let mut follow = false;
        ui.horizontal(|ui| {
            caption(ui, t("Âm thanh của bạn"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let busy = sound::busy();
                let label = if busy { t("Đang tải…") } else { t("Tải lên") };
                if ui.add_enabled(!busy, theme::solid_button(label)).clicked() {
                    sound::upload(ui.ctx());
                }
            });
        });
        if let Some(error) = sound::error() {
            ui.add(egui::Label::new(RichText::new(error).size(12.5).color(colors().text)).wrap());
        }
        let files = sound::files();
        group().inner_margin(egui::Margin::symmetric(4, 4)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.;
            if files.is_empty() {
                let hint = t(
                    t("Chưa có âm nào. Chọn tệp MP3, WAV, OGG, FLAC hoặc M4A; app giữ một bản sao để dùng lại cho mọi báo thức."),
                );
                egui::Frame::NONE.inner_margin(12.).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(hint).size(12.5).color(colors().muted)).wrap());
                });
            }
            for (tone, label) in &files {
                let selected = current == Some(tone);
                let row = tone_row(ui, tone, label, selected, true, &mut d.deleting);
                if row == Some(Row::Remove) {
                    sound::remove(tone);
                    if selected {
                        if shared {
                            pick(sound::DEFAULT);
                        } else {
                            follow = true;
                        }
                    }
                }
                handle(row, tone, volume, &mut pick);
            }
        });
        ui.add_space(4.);
        caption(ui, t("Có sẵn"));
        group().inner_margin(egui::Margin::symmetric(4, 4)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            if !shared {
                let label = tf("Mặc định · {}", sound::label(&fallback.tone));
                let row = tone_row(ui, "", &label, before.is_none(), false, &mut None);
                if row == Some(Row::Pick) {
                    sound::play(&fallback.tone, f32::from(fallback.volume) / 100.);
                    follow = true;
                }
            }
            for (tone, label) in sound::TONES {
                let row = tone_row(ui, tone, t(label), current == Some(tone), false, &mut None);
                handle(row, tone, volume, &mut pick);
            }
        });
        if let Some(tone) = sound::take_added() {
            pick(&tone);
        }
        if follow {
            chosen = None;
        }
        ui.add_space(4.);
    };
    if compact {
        ScrollArea::vertical().id_salt("tones").max_height(330.).show(ui, body);
    } else {
        body(ui);
    }
    if sound::playing().is_some() || sound::busy() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
    }

    if chosen != before {
        if !shared {
            d.sound = chosen;
        } else if let Some(s) = chosen {
            let volume = f64::from(s.volume) / 100.;
            cx.actions.push(Action::SetShared("tone", s.tone.into()));
            cx.actions.push(Action::SetShared("volume", volume.into()));
        }
    }
    if back {
        d.go(if shared { View::List } else { View::Edit });
    }
}

fn caption(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(colors().muted));
}

#[derive(Clone, Copy, PartialEq)]
enum Row {
    Pick,
    Play,
    Stop,
    Remove,
}

fn handle(row: Option<Row>, tone: &str, volume: u8, pick: &mut impl FnMut(&str)) {
    let volume = f32::from(volume) / 100.;
    match row {
        // Chọn cũng phát thử, như trên điện thoại.
        Some(Row::Pick) => {
            pick(tone);
            sound::play(tone, volume);
        }
        Some(Row::Play) => sound::play(tone, volume),
        Some(Row::Stop) => sound::stop(),
        Some(Row::Remove) | None => {}
    }
}

/// Một âm trong danh sách. `tone` rỗng là hàng "theo mặc định", không có nút nghe thử.
fn tone_row(
    ui: &mut Ui,
    tone: &str,
    label: &str,
    selected: bool,
    removable: bool,
    deleting: &mut Option<String>,
) -> Option<Row> {
    ui.push_id(tone, |ui| {
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click());
        let r = r.on_hover_cursor(theme::HAND);
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, label)
        });
        if r.hovered() || r.has_focus() {
            ui.painter().rect_filled(rect, 8., theme::overlay(12));
        }
        let c = rect.left_center() + vec2(20., 0.);
        let line = Stroke::new(1.5, if selected { colors().accent } else { theme::overlay(80) });
        ui.painter().circle_stroke(c, 7.5, line);
        if selected {
            ui.painter().circle_filled(c, 4., colors().accent);
        }
        let mut out = r.clicked().then_some(Row::Pick);
        let mut right = rect.right() - 8.;
        let confirming = removable && deleting.as_deref() == Some(tone);
        if confirming {
            let layout = Layout::right_to_left(Align::Center);
            let place = Rect::from_min_max(rect.min, pos2(right, rect.bottom()));
            let mut side = ui.new_child(UiBuilder::new().max_rect(place).layout(layout));
            if theme::primary(&mut side, t("Xóa"), colors().accent).clicked() {
                *deleting = None;
                out = Some(Row::Remove);
            }
            if side.button(t("Hủy")).clicked() {
                *deleting = None;
                out = None;
            }
            right = side.min_rect().left();
        } else {
            let mut slot = || {
                right -= 30.;
                Rect::from_center_size(pos2(right + 15., rect.center().y), Vec2::splat(28.))
            };
            if removable {
                let place = slot();
                if theme::icon_button(ui, place, Icon::Trash, t("Xóa âm"), colors().muted).clicked()
                {
                    *deleting = Some(tone.to_owned());
                    out = None;
                }
            }
            if !tone.is_empty() && tone != sound::OFF {
                let on = sound::playing().as_deref() == Some(tone);
                let (icon, name, action) = if on {
                    (Icon::Stop, t("Dừng"), Row::Stop)
                } else {
                    (Icon::Play, t("Nghe thử"), Row::Play)
                };
                let color = if on { colors().text } else { colors().muted };
                if theme::icon_button(ui, slot(), icon, name, color).clicked() {
                    out = Some(action);
                }
            }
        }
        let left = rect.left_center() + vec2(38., 0.);
        clipped(
            ui,
            left,
            right - left.x - 8.,
            label,
            13.5,
            if selected { colors().text } else { colors().text.gamma_multiply(0.85) },
        );
        out
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{self, Font};
    use eframe::egui::{Context, PointerButton, Pos2, RawInput};

    #[test]
    fn focused_digits_grow_bolder_step_by_step() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            for strong in [0., 0.5, 1.] {
                theme::digits_weighted(
                    ui.painter(),
                    pos2(50., 50.),
                    "05",
                    30.,
                    strong,
                    colors().text,
                );
            }
        });
        out.textures_delta.clear();
        let widths: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.size().x),
                _ => None,
            })
            .collect();
        // Font dự phòng không đổi được độ đậm.
        if cfg!(windows) && platform::font(Font::Segoe).is_some() {
            assert!(widths[0] < widths[1] && widths[1] < widths[2], "{widths:?}");
        }
        // Còn chỗ cho chữ "giờ", "phút" nằm cách tâm 22.
        assert!(widths[2] < 44., "{widths:?}");
    }
    #[test]
    fn wheel_accepts_clicks_drags_arrows_and_typed_digits() {
        let ctx = Context::default();
        theme::install(&ctx);
        let area = Rect::from_min_size(Pos2::ZERO, vec2(100., WHEEL_ROW * 5.));
        let mut value = 23;
        let mut send = |events: Vec<Event>| {
            let input = RawInput { events, screen_rect: Some(area), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| wheel(ui, area, &mut value, 24, "Giờ"));
            out.textures_delta.clear();
            value
        };
        let press = |pos: Pos2, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        let below = area.center() + vec2(0., WHEEL_ROW);
        send(vec![]);
        send(vec![Event::PointerMoved(below)]);
        send(vec![press(below, true)]);
        assert_eq!(send(vec![press(below, false)]), 0, "qua nửa đêm quay về 00");
        assert_eq!(send(vec![key(Key::ArrowUp)]), 23);
        send(vec![Event::Text("0".into())]);
        assert_eq!(send(vec![Event::Text("7".into())]), 7);
        assert_eq!(send(vec![Event::Text("5".into())]), 5, "75 giờ không hợp lệ");

        let c = area.center();
        send(vec![Event::PointerMoved(c)]);
        send(vec![press(c, true)]);
        for i in 1..=8 {
            send(vec![Event::PointerMoved(c - vec2(0., 10. * i as f32))]);
        }
        assert_eq!(send(vec![press(c - vec2(0., 80.), false)]), 7, "kéo lên hai hàng");
    }
}
