//! Danh sách widget và cài đặt cho từng mục.

use crate::app::{self, App, Shared, TITLE};
use crate::theme::{self, ACCENT, BG, CARD, Icon, MUTED, SELECTED, SIDEBAR, TEXT};
use crate::widget::{FieldKind, SettingField, Values, Widget, window_settings};
use auto_launch::{AutoLaunch, AutoLaunchBuilder, WindowsEnableMode};
use eframe::egui::{
    self, Align, Align2, CentralPanel, Color32, CornerRadius, Frame, Id, Layout, Mesh, Panel, Rect,
    RichText, ScrollArea, Sense, Slider, Stroke, StrokeKind, TextEdit, Ui, ViewportCommand, pos2,
    vec2,
};
use serde_json::Value;

#[derive(Clone, PartialEq)]
enum Page {
    Add,
    Alarms,
    Settings,
    /// Trang tùy chỉnh của một mục: (mã widget, mã mục).
    Item(String, String),
}

pub struct State {
    /// `None` là chưa chọn: mở mục đang hiện đầu tiên.
    page: Option<Page>,
    deleting: Option<(String, String)>,
    autostart: Option<AutoLaunch>,
    autostart_on: bool,
    autostart_error: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        let autostart = std::env::current_exe().ok().and_then(|exe| {
            AutoLaunchBuilder::new()
                .set_app_name(TITLE)
                .set_app_path(&exe.to_string_lossy())
                .set_args(&[crate::TRAY_ARG])
                .set_windows_enable_mode(WindowsEnableMode::CurrentUser)
                .build()
                .ok()
        });
        let autostart_on = autostart.as_ref().is_some_and(|a| a.is_enabled().unwrap_or(false));
        Self { page: None, deleting: None, autostart, autostart_on, autostart_error: None }
    }
}

struct Entry {
    id: (String, String),
    name: String,
    kind: &'static str,
    icon: Icon,
    visible: bool,
}

/// Mọi mục đã tạo, đồng hồ đứng trước.
fn entries(shared: &Shared) -> Vec<Entry> {
    let mut out = Vec::new();
    for w in shared.widgets.iter().rev() {
        let id = w.manifest().id;
        for (key, item) in shared.widget_config(&id).copies {
            let (kind, icon) = if id == "clock" {
                ("Đồng hồ", Icon::Clock)
            } else if item.values.get("mode").is_some_and(|v| v == "countdown") {
                ("Đếm ngược", Icon::Countdown)
            } else {
                ("Đếm giờ", Icon::Timer)
            };
            let name = if item.name.trim().is_empty() { kind.to_owned() } else { item.name };
            out.push(Entry { id: (id.clone(), key), name, kind, icon, visible: item.visible });
        }
    }
    out
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let shared = &*app.shared;
    let state = &mut app.manager;
    if let Some((id, key)) = shared.focus.lock().unwrap().take() {
        state.page = Some(Page::Item(id, key));
    }
    let full = ui.max_rect();
    ui.painter().rect_filled(full, theme::RADIUS, BG);

    let left = CornerRadius { nw: theme::RADIUS.nw, sw: theme::RADIUS.sw, ne: 0, se: 0 };
    Panel::left("widgets")
        .exact_size(232.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::NONE.fill(SIDEBAR).corner_radius(left).inner_margin(egui::Margin {
            left: 12,
            right: 12,
            top: 0,
            bottom: 12,
        }))
        .show(ui, |ui| {
            let edge = ui.max_rect().right() + 12.;
            ui.painter().vline(edge, full.y_range(), theme::hairline());
            sidebar(shared, state, ui);
        });
    Panel::top("title")
        .exact_size(44.0)
        .frame(Frame::NONE)
        .show_separator_line(false)
        .show(ui, title_bar);
    CentralPanel::default()
        .frame(Frame::NONE.inner_margin(egui::Margin { left: 20, right: 16, top: 0, bottom: 0 }))
        .show(ui, |ui| match current_page(shared, state) {
            Page::Add => add_page(shared, ui, state),
            Page::Alarms => alarms_page(shared, ui),
            Page::Settings => settings_page(shared, ui, state),
            Page::Item(id, key) => {
                let Some(w) = shared.widgets.iter().find(|w| w.manifest().id == id) else { return };
                ui.push_id((&id, &key), |ui| detail(shared, ui, &**w, &key, state));
            }
        });
    ui.painter().rect_stroke(full, theme::RADIUS, theme::hairline(), StrokeKind::Inside);
}

/// Trang đang mở. Mục không còn tồn tại thì chuyển sang mục đang hiện đầu tiên,
/// hoặc trang Thêm widget nếu danh sách trống.
fn current_page(shared: &Shared, state: &mut State) -> Page {
    let missing = match &state.page {
        None => true,
        Some(Page::Item(id, key)) => !shared.widget_config(id).copies.contains_key(key),
        Some(Page::Alarms) => !alarms_on(shared),
        Some(_) => false,
    };
    if missing {
        let all = entries(shared);
        let next = all.iter().find(|e| e.visible).or(all.first());
        state.page = Some(next.map_or(Page::Add, |e| Page::Item(e.id.0.clone(), e.id.1.clone())));
    }
    state.page.clone().unwrap_or(Page::Add)
}

/// Đồng hồ giữ báo thức chung, nên công tắc cũng nằm ở giá trị chung của nó.
fn clock(shared: &Shared) -> Option<&dyn Widget> {
    shared.widgets.iter().find(|w| w.manifest().id == "clock").map(|w| &**w)
}

fn alarms_on(shared: &Shared) -> bool {
    clock(shared).is_some_and(|w| shared.values(w, "").bool("alarms"))
}

/// Khối thông báo khi chưa có gì, căn giữa trong `rect`.
fn empty(ui: &Ui, rect: Rect, icon: Icon, title: &str, hint: &str) {
    let p = ui.painter();
    let c = rect.center() - vec2(0., 34.);
    p.circle(c, 24., CARD, theme::hairline());
    theme::draw_icon(p, c, 10., icon, MUTED);
    let at = c + vec2(0., 36.);
    let title = theme::text(p, at, Align2::CENTER_TOP, title, theme::semibold(13.5), TEXT);
    let mut job = egui::text::LayoutJob::simple(
        hint.to_owned(),
        theme::body(12.),
        MUTED,
        (rect.width() - 24.).min(300.),
    );
    job.halign = Align::Center;
    p.galley(pos2(at.x, title.bottom() + 4.), p.layout_job(job), MUTED);
}

fn drag_window(ui: &Ui, rect: Rect, id: &str) {
    if ui.interact(rect, Id::unique(id), Sense::DRAG).drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

fn title_bar(ui: &mut Ui) {
    let rect = ui.max_rect();
    drag_window(ui, rect, "title-drag");
    let close =
        Rect::from_center_size(pos2(rect.right() - 25.0, rect.center().y), vec2(30.0, 30.0));
    let r = theme::icon_button(ui, close, Icon::Close, "Thu về khay", MUTED);
    if r.on_hover_text("Thu về khay, widget vẫn chạy").clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
    }
}

fn sidebar(shared: &Shared, state: &mut State, ui: &mut Ui) {
    let page = current_page(shared, state);
    ui.spacing_mut().item_spacing.y = 4.;
    let (brand, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
    drag_window(ui, brand, "brand-drag");
    let c = pos2(brand.left() + 14., brand.center().y);
    theme::draw_logo(ui.painter(), c, 10.);
    let font = theme::semibold(13.5);
    theme::text(ui.painter(), c + vec2(19., 0.), Align2::LEFT_CENTER, TITLE, font, TEXT);

    if nav(ui, Icon::Plus, "Thêm widget", page == Page::Add, true) {
        state.page = Some(Page::Add);
    }
    if alarms_on(shared) && nav(ui, Icon::Alarm, "Báo thức", page == Page::Alarms, false) {
        state.page = Some(Page::Alarms);
    }
    let all = entries(shared);
    let height = (ui.available_height() - 52.).max(0.);
    ScrollArea::vertical().max_height(height).auto_shrink(false).show(ui, |ui| {
        if all.is_empty() {
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            let hint = "Bấm Thêm widget để đặt đồng hồ hoặc bộ đếm lên desktop.";
            empty(ui, rect, Icon::Clock, "Chưa có widget", hint);
        }
        for (title, visible) in [("Đang hoạt động", true), ("Đã ẩn", false)] {
            let mut group = all.iter().filter(|e| e.visible == visible).peekable();
            if group.peek().is_none() {
                continue;
            }
            ui.add_space(12.);
            ui.label(RichText::new(title).size(11.5).color(MUTED));
            for e in group {
                let selected = page == Page::Item(e.id.0.clone(), e.id.1.clone());
                ui.push_id(&e.id, |ui| entry_row(shared, state, ui, e, selected));
            }
        }
    });
    let y = ui.cursor().top() + 4.;
    ui.painter().hline(ui.max_rect().x_range(), y, theme::hairline());
    ui.add_space(10.);
    if nav(ui, Icon::Settings, "Cài đặt", page == Page::Settings, false) {
        state.page = Some(Page::Settings);
    }
}

/// Nền của một hàng bấm được trong sidebar.
fn row_fill(selected: bool, hovered: bool) -> Color32 {
    match (selected, hovered) {
        (true, _) => SELECTED,
        (false, true) => theme::white(12),
        (false, false) => Color32::TRANSPARENT,
    }
}

fn nav(ui: &mut Ui, icon: Icon, label: &str, selected: bool, outlined: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let line = if outlined || r.has_focus() {
        Stroke::new(1., theme::white(if r.hovered() || r.has_focus() { 70 } else { 40 }))
    } else {
        Stroke::NONE
    };
    let p = ui.painter();
    p.rect(rect, 6., row_fill(selected, r.hovered()), line, StrokeKind::Inside);
    theme::draw_icon(p, rect.left_center() + vec2(18., 0.), 6.5, icon, TEXT);
    let at = rect.left_center() + vec2(36., 0.);
    theme::text(p, at, Align2::LEFT_CENTER, label, theme::semibold(13.), TEXT);
    r.clicked()
}

fn entry_row(shared: &Shared, state: &mut State, ui: &mut Ui, e: &Entry, selected: bool) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &e.name));
    let line = if r.has_focus() { Stroke::new(1., theme::white(70)) } else { Stroke::NONE };
    let p = ui.painter();
    p.rect(rect, 6., row_fill(selected, r.hovered()), line, StrokeKind::Inside);
    let color = if e.visible { TEXT } else { MUTED };
    theme::draw_icon(p, rect.left_center() + vec2(18., 0.), 7., e.icon, color);
    let mut job =
        egui::text::LayoutJob::simple_singleline(e.name.clone(), theme::semibold(13.), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 36. - 52.);
    let name = p.layout_job(job);
    p.galley(rect.left_top() + vec2(36., 6.), name, color);
    let at = rect.left_bottom() + vec2(36., -7.);
    theme::text(p, at, Align2::LEFT_BOTTOM, e.kind, theme::body(11.), MUTED);

    let place = Rect::from_center_size(rect.right_center() - vec2(26., 0.), vec2(36., 20.));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(place));
    let mut on = e.visible;
    let hint = if on { "Ẩn khỏi desktop" } else { "Hiện trên desktop" };
    if theme::toggle(&mut child, &mut on, &e.name, ACCENT).on_hover_text(hint).changed() {
        shared.set_copy(ui.ctx(), &e.id.0, &e.id.1, on);
    }
    if r.clicked() {
        state.page = Some(Page::Item(e.id.0.clone(), e.id.1.clone()));
    }
}

fn add_page(shared: &Shared, ui: &mut Ui, state: &mut State) {
    heading(ui, "Thêm widget");
    ui.label(RichText::new("Chọn loại bạn muốn đặt lên desktop.").size(12.5).color(MUTED));
    ui.add_space(8.);
    ui.horizontal(|ui| {
        const GAP: f32 = 12.;
        ui.spacing_mut().item_spacing.x = GAP;
        let width = ((ui.available_width() - 2. * GAP) / 3.).floor();
        for (mode, label, about) in [
            ("clock", "Đồng hồ", "Xem giờ, ngày và đặt báo thức."),
            ("countdown", "Đếm ngược", "Đếm tới một thời lượng hoặc ngày giờ."),
            ("timer", "Đếm giờ", "Bấm giờ hoặc hẹn giờ."),
        ] {
            if add_card(ui, width, mode, label, about) {
                add(shared, ui, state, mode, label);
            }
        }
    });
}

fn add_card(ui: &mut Ui, width: f32, mode: &str, label: &str, about: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(width, 228.), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    let active = r.hovered() || r.has_focus();
    let (fill, line) = if active { (SELECTED, 90) } else { (CARD, 24) };
    let line = Stroke::new(1., theme::white(line));
    ui.painter().rect(rect, 12., fill, line, StrokeKind::Inside);
    let art = Rect::from_min_size(rect.min + vec2(8., 8.), vec2(width - 16., 128.));
    ui.painter().rect_filled(art, 8., BG);
    crate::widget::clock::thumbnail(ui, mode, art);
    let p = ui.painter();
    let at = pos2(rect.left() + 16., art.bottom() + 12.);
    let title = theme::text(p, at, Align2::LEFT_TOP, label, theme::semibold(14.5), TEXT);
    let text = p.layout(about.to_owned(), theme::body(12.), MUTED, width - 32.);
    p.galley(pos2(at.x, title.bottom() + 4.), text, MUTED);
    r.clicked()
}

fn alarms_page(shared: &Shared, ui: &mut Ui) {
    let Some(w) = clock(shared) else { return };
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_width((ui.available_width() - 8.).max(300.));
        alarms(shared, ui, w, &shared.values(w, ""));
        ui.add_space(18.);
    });
}

fn settings_page(shared: &Shared, ui: &mut Ui, state: &mut State) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_width((ui.available_width() - 8.).max(300.));
        heading(ui, "Cài đặt");
        theme::card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let mut on = alarms_on(shared);
            let hint = "Hiện tab Báo thức và nút chuông trên đồng hồ. Khi tắt, lịch được giữ nhưng không reo.";
            if switch_row(ui, "Bật báo thức", hint, &mut on) {
                shared.edit(ui.ctx(), "clock", |c| {
                    c.shared.values.insert("alarms".into(), on.into());
                });
            }
            ui.separator();
            startup(ui, state);
        });
        ui.add_space(18.);
    });
}

/// Một dòng cài đặt có mô tả và công tắc. Trả về `true` khi vừa đổi.
fn switch_row(ui: &mut Ui, label: &str, hint: &str, on: &mut bool) -> bool {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 60.).max(120.));
            ui.spacing_mut().item_spacing.y = 2.;
            ui.label(RichText::new(label).color(TEXT));
            ui.add(egui::Label::new(RichText::new(hint).size(12.).color(MUTED)).wrap());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            theme::toggle(ui, on, label, ACCENT).changed()
        })
        .inner
    })
    .inner
}

/// Tạo mục mới trên màn hình chính rồi mở trang tùy chỉnh của nó.
fn add(shared: &Shared, ui: &Ui, state: &mut State, mode: &str, label: &str) {
    let id = if mode == "clock" { "clock" } else { "timer" };
    let screen =
        shared.monitors().into_iter().find(|m| m.primary).map(|m| m.id).unwrap_or_default();
    let mut item =
        crate::config::CopyConfig { screen, visible: mode != "countdown", ..Default::default() };
    if mode != "clock" {
        item.values.insert("mode".into(), mode.into());
    }
    let mut key = String::new();
    shared.edit(ui.ctx(), id, |c| key = c.add(item, label));
    state.page = Some(Page::Item(id.into(), key));
}

fn alarms(shared: &Shared, ui: &mut Ui, w: &dyn Widget, values: &Values) {
    heading(ui, "Báo thức");
    ui.label(
        RichText::new("Vẫn reo khi đồng hồ bị ẩn. Lịch dùng chung cho mọi đồng hồ.")
            .size(12.)
            .color(MUTED),
    );
    if shared.instance(w, "").save_state()["alarms"].as_array().is_none_or(Vec::is_empty) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.), Sense::hover());
        let hint = "Đặt giờ và chọn ngày lặp ở bên dưới, rồi bấm Thêm.";
        empty(ui, rect, Icon::Alarm, "Chưa có báo thức", hint);
    }
    theme::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if shared.instance(w, "").controls(ui, values) {
            shared.edit(ui.ctx(), "clock", |_| {});
        }
    });
    heading(ui, "Âm báo");
    theme::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        for f in w
            .display_settings(values)
            .into_iter()
            .flat_map(|g| g.fields)
            .filter(|f| matches!(f.key.as_str(), "tone" | "volume"))
        {
            ui.horizontal(|ui| {
                ui.label(&f.label);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(new) = field(ui, &f, values) {
                        shared.edit(ui.ctx(), "clock", |c| {
                            c.shared.values.insert(f.key.clone(), new);
                        });
                    }
                });
            });
        }
    });
}

fn startup(ui: &mut Ui, s: &mut State) {
    if let Some(auto) = &s.autostart {
        let mut on = s.autostart_on;
        let hint = "Mở TomoWidget ở khay hệ thống khi bật máy.";
        if switch_row(ui, "Khởi động cùng Windows", hint, &mut on) {
            let done = if on { auto.enable() } else { auto.disable() };
            s.autostart_error = done.err().map(|e| format!("Không đổi được: {e}"));
            s.autostart_on = auto.is_enabled().unwrap_or(false);
        }
    }
    if let Some(e) = &s.autostart_error {
        ui.label(RichText::new(e).size(12.0).color(TEXT));
    }
}

fn detail(shared: &Shared, ui: &mut Ui, w: &dyn Widget, source: &str, state: &mut State) {
    let m = w.manifest();
    let cfg = shared.widget_config(&m.id);
    let Some(item) = cfg.copies.get(source) else { return };
    let mut name = item.name.clone();
    let mut on = item.visible;
    let key = (m.id.clone(), source.to_owned());
    ui.horizontal(|ui| {
        if theme::toggle(ui, &mut on, "Hiển thị trên desktop", ACCENT).changed() {
            shared.set_copy(ui.ctx(), &m.id, source, on);
        }
        ui.label(if on { "Đang hiện" } else { "Đang tắt" });
        if ui
            .add(
                TextEdit::singleline(&mut name)
                    .desired_width((ui.available_width() - 170.).clamp(95., 270.))
                    .hint_text("Tên widget")
                    .char_limit(48),
            )
            .changed()
        {
            shared.edit(ui.ctx(), &m.id, |c| c.copies.get_mut(source).unwrap().name = name);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if state.deleting.as_ref() == Some(&key) {
                if ui.button("Hủy").clicked() {
                    state.deleting = None;
                }
                if theme::primary(ui, "Xác nhận xóa", ACCENT).clicked() {
                    shared.remove_item(ui.ctx(), &m.id, source);
                    state.deleting = None;
                }
            } else if ui.button("Xóa").clicked() {
                state.deleting = Some(key);
            }
        });
    });
    if !shared.widget_config(&m.id).copies.contains_key(source) {
        return;
    }
    ui.horizontal(|ui| {
        if m.id == "timer" {
            let values = shared.values(w, source);
            for (mode, label) in [("timer", "Đếm giờ"), ("countdown", "Đếm ngược")] {
                let active = values.str("mode") == mode;
                if theme::chip(ui, label, active)
                    .on_hover_text("Đổi chế độ sẽ tạm dừng bộ đếm hiện tại")
                    .clicked()
                    && !active
                {
                    shared.switch_mode(ui.ctx(), w, source);
                }
            }
        } else {
            ui.label(
                RichText::new("Kéo widget để đổi vị trí hoặc màn hình").size(12.).color(MUTED),
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Đặt lại vị trí").clicked() {
                let main = shared.monitors().into_iter().find(|m| m.primary);
                shared.edit(ui.ctx(), &m.id, |c| {
                    let item = c.copies.get_mut(source).unwrap();
                    item.position = None;
                    if let Some(m) = main {
                        item.screen = m.id;
                    }
                });
            }
        });
    });
    let values = shared.values(w, source);
    let h = (ui.available_height() * 0.32).clamp(120., 240.);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    wallpaper(ui, area);
    app::preview(ui, &values, &*shared.instance(w, source), area);
    ui.painter().rect_stroke(area, theme::RADIUS, theme::hairline(), StrokeKind::Inside);
    ui.add_space(6.);
    ScrollArea::vertical().id_salt(&m.id).auto_shrink(false).show(ui, |ui| {
        ui.set_width((ui.available_width() - 8.).max(300.));

        let values = shared.values(w, source);
        if m.id == "clock" {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Mặt đồng hồ").color(TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (face, label) in
                        [("analog", "Kim"), ("date", "Kèm ngày"), ("minimal", "Tối giản")]
                    {
                        if theme::chip(ui, label, values.str("face") == face).clicked() {
                            shared.edit(ui.ctx(), &m.id, |c| {
                                c.copies
                                    .entry(source.to_owned())
                                    .or_default()
                                    .values
                                    .insert("face".into(), face.into());
                            });
                        }
                    }
                });
            });
        } else {
            let instance = shared.instance(w, source);
            let countdown = values.str("mode") == "countdown";
            heading(ui, if countdown { "Đếm ngược" } else { "Đếm giờ" });
            if !on {
                ui.label(RichText::new("Widget tự hiện khi bắt đầu.").size(12.).color(TEXT));
            }
            theme::card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let before = instance.has_countdowns();
                if instance.controls(ui, &values) {
                    if countdown
                        && !before
                        && let Some(label) = instance.save_state()["countdowns"][0]["name"].as_str()
                        && label != "Đếm ngược"
                    {
                        shared.edit(ui.ctx(), &m.id, |c| {
                            c.copies.get_mut(source).unwrap().name = label.to_owned()
                        });
                    }
                    let running = instance.has_countdowns();
                    if !countdown || running != before || (running && !on) {
                        shared.set_copy(ui.ctx(), &m.id, source, !countdown || running);
                    }
                    shared.state_changed(ui.ctx());
                }
            });
        }
        for group in std::iter::once(window_settings()).chain(w.display_settings(&values)) {
            if m.id == "clock" && group.fields.iter().any(|f| f.key == "tone") {
                continue;
            }
            heading(ui, &group.title);
            theme::card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                for f in &group.fields {
                    if (f.key == "window.edge" && !values.bool("window.border"))
                        || (matches!(f.key.as_str(), "second" | "motion")
                            && !values.bool("seconds"))
                    {
                        continue;
                    }
                    ui.push_id((&m.id, source, &f.key), |ui| {
                        ui.horizontal(|ui| {
                            ui.set_min_height(30.);
                            ui.label(RichText::new(&f.label).color(MUTED));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if let Some(new) = field(ui, f, &values) {
                                    shared.edit(ui.ctx(), &m.id, |c| {
                                        let target = c.copies.get_mut(source).unwrap();
                                        target.values.insert(f.key.clone(), new);
                                    });
                                }
                            });
                        });
                    });
                }
            });
        }
        ui.add_space(18.);
    });
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(text).font(theme::semibold(14.0)).color(TEXT));
    ui.add_space(2.0);
}

/// Dựng control cho một mục cài đặt chỉ từ khai báo của nó.
fn field(ui: &mut Ui, f: &SettingField, values: &Values) -> Option<Value> {
    match &f.kind {
        FieldKind::Toggle => {
            let mut on = values.bool(&f.key);
            theme::toggle(ui, &mut on, &f.label, ACCENT).changed().then(|| on.into())
        }
        FieldKind::Slider { min, max, step, percent } => {
            let before = values.f64(&f.key);
            let mut x = before;
            let mut slider = Slider::new(&mut x, *min..=*max).step_by(*step);
            if *percent {
                slider =
                    slider.custom_formatter(|n, _| format!("{:.0}%", n * 100.0)).custom_parser(
                        |s| s.trim_end_matches('%').trim().parse().ok().map(|n: f64| n / 100.0),
                    );
            }
            ui.visuals_mut().selection.bg_fill = ACCENT;
            let width = (ui.available_width() - 8.).clamp(166., 310.);
            ui.allocate_ui_with_layout(
                vec2(width, 26.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().slider_width = width - 65.;
                    ui.spacing_mut().interact_size.y = 21.;
                    let visuals = ui.visuals_mut();
                    visuals.widgets.inactive.bg_fill = SELECTED;
                    visuals.widgets.inactive.fg_stroke = Stroke::new(3., ACCENT);
                    visuals.widgets.hovered.bg_fill = ACCENT;
                    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5, TEXT);
                    visuals.widgets.active.bg_fill = ACCENT;
                    visuals.widgets.active.fg_stroke = Stroke::new(2., TEXT);
                    ui.add(slider);
                },
            );
            // So giá trị thay vì tin changed(): slider làm tròn theo bước nên hay báo đổi giả.
            let x = (x * 1000.0).round() / 1000.0;
            (x != before).then(|| x.into())
        }
        FieldKind::Choice(options) => {
            theme::segmented(ui, values.str(&f.key), options).map(Value::from)
        }
        FieldKind::Color(swatches) => color(ui, swatches, values.color(&f.key)),
        FieldKind::Text => {
            let mut s = values.str(&f.key).to_owned();
            let edit = TextEdit::singleline(&mut s).desired_width(220.0);
            ui.add(edit).changed().then(|| s.into())
        }
    }
}

fn color(ui: &mut Ui, swatches: &[String], current: Color32) -> Option<Value> {
    let mut picked = None;
    for hex in swatches {
        let Ok(c) = Color32::from_hex(hex) else { continue };
        let (rect, r) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, c == current, hex)
        });
        ui.painter().circle(rect.center(), 8.5, c, theme::hairline());
        if c == current || r.hovered() || r.has_focus() {
            let ring = if c == current { TEXT } else { theme::white(90) };
            ui.painter().circle_stroke(rect.center(), 11.5, Stroke::new(1.5, ring));
        }
        if r.clicked() {
            picked = Some(hex.clone());
        }
    }
    let mut rgb = [current.r(), current.g(), current.b()];
    if ui.color_edit_button_srgb(&mut rgb).on_hover_text("Màu khác").changed() {
        picked = Some(format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]));
    }
    picked.map(Value::from)
}

/// Hình nền trừu tượng để thấy độ trong của kính.
fn wallpaper(ui: &Ui, area: Rect) {
    const COLS: u32 = 24;
    const ROWS: u32 = 10;
    let mut mesh = Mesh::default();
    for row in 0..=ROWS {
        for col in 0..=COLS {
            let (u, v) = (col as f32 / COLS as f32, row as f32 / ROWS as f32);
            let blob = |cx: f32, cy: f32, r: f32| {
                (-((u - cx).powi(2) * 6.0 + (v - cy).powi(2)) / (r * r)).exp()
            };
            let (a, b, c) = (blob(0.30, 0.15, 0.55), blob(0.62, 0.85, 0.50), blob(0.95, 0.1, 0.45));
            let mix =
                |base: f32, x: f32, y: f32, z: f32| (base + a * x + b * y + c * z).min(255.0) as u8;
            let color = Color32::from_gray(mix(24.0, 70.0, 50.0, 90.0));
            mesh.colored_vertex(area.min + vec2(u * area.width(), v * area.height()), color);
            if row < ROWS && col < COLS {
                let i = row * (COLS + 1) + col;
                mesh.add_triangle(i, i + 1, i + COLS + 1);
                mesh.add_triangle(i + 1, i + COLS + 1, i + COLS + 2);
            }
        }
    }
    ui.painter().add(mesh);
}
