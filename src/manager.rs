//! Danh sách widget và cài đặt cho từng mục.

use crate::app::{self, App, Shared, TITLE};
use crate::theme::{self, IVORY, Icon, MINT, MUTED, OBSIDIAN};
use crate::widget::{FieldKind, SettingField, Values, Widget, window_settings};
use auto_launch::{AutoLaunch, AutoLaunchBuilder, WindowsEnableMode};
use eframe::egui::{
    self, Align, Align2, Button, CentralPanel, Color32, Frame, Id, Layout, Mesh, Panel, Rect,
    RichText, ScrollArea, Sense, Slider, Stroke, StrokeKind, TextEdit, Ui, ViewportCommand, pos2,
    vec2,
};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Clock,
    List,
}

pub struct State {
    page: Page,
    /// Mục đang tùy chỉnh trong trang danh sách: (mã widget, mã mục).
    open: Option<(String, String)>,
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
        Self {
            page: Page::Clock,
            open: None,
            deleting: None,
            autostart,
            autostart_on,
            autostart_error: None,
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    if let Some(item) = app.shared.focus.lock().unwrap().take() {
        app.manager.page = Page::List;
        app.manager.open = Some(item);
    }
    let full = ui.max_rect();
    ui.painter().rect(full, theme::RADIUS, OBSIDIAN, theme::hairline(), StrokeKind::Inside);

    Panel::top("title")
        .exact_size(44.0)
        .frame(Frame::NONE)
        .show_separator_line(false)
        .show(ui, title_bar);
    Panel::left("widgets")
        .exact_size(202.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::NONE.inner_margin(egui::Margin { left: 16, right: 12, top: 4, bottom: 16 }))
        .show(ui, |ui| sidebar(&mut app.manager, ui));
    CentralPanel::default()
        .frame(Frame::NONE.inner_margin(egui::Margin { left: 12, right: 16, top: 4, bottom: 0 }))
        .show(ui, |ui| match app.manager.page {
            Page::Clock => clock_page(&app.shared, ui, &mut app.manager),
            Page::List => {
                let found = app.manager.open.clone().and_then(|(id, key)| {
                    let w = app.shared.widgets.iter().find(|w| w.manifest().id == id)?.clone();
                    app.shared.widget_config(&id).copies.contains_key(&key).then_some((w, key))
                });
                let Some((w, key)) = found else {
                    app.manager.open = None;
                    list_page(&app.shared, ui, &mut app.manager);
                    return;
                };
                if ui.button("‹  Danh sách widget").clicked() {
                    app.manager.open = None;
                }
                ui.add_space(6.);
                ui.push_id((w.manifest().id, &key), |ui| {
                    detail(&app.shared, ui, &*w, &key, &mut app.manager)
                });
            }
        });
}

fn title_bar(ui: &mut Ui) {
    let rect = ui.max_rect();
    let drag = ui.interact(rect, Id::unique("title-drag"), Sense::DRAG);
    if drag.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    let p = ui.painter();
    let c = pos2(rect.left() + 27.0, rect.center().y);
    p.circle_stroke(c, 7.0, Stroke::new(1.8, MINT));
    p.line_segment([c, c - vec2(0.0, 4.0)], Stroke::new(1.5, IVORY));
    p.line_segment([c, c + vec2(2.8, 1.6)], Stroke::new(1.5, IVORY));
    theme::text(p, c + vec2(16.0, 0.0), Align2::LEFT_CENTER, TITLE, theme::semibold(13.5), IVORY);

    let close =
        Rect::from_center_size(pos2(rect.right() - 25.0, rect.center().y), vec2(30.0, 30.0));
    let r = theme::icon_button(ui, close, Icon::Close, "Thu về khay", MUTED);
    if r.on_hover_text("Thu về khay, widget vẫn chạy").clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
    }
}

fn sidebar(state: &mut State, ui: &mut Ui) {
    for (page, label) in [(Page::Clock, "Đồng hồ"), (Page::List, "Danh sách widget")] {
        let selected = state.page == page;
        let fill = if selected { theme::tint(MINT, 0.12) } else { theme::white(5) };
        let text = RichText::new(label).strong().color(if selected { MINT } else { IVORY });
        if ui.add_sized([ui.available_width(), 36.], Button::new(text).fill(fill)).clicked() {
            state.page = page;
            state.open = None;
        }
    }
}

fn clock_page(shared: &Shared, ui: &mut Ui, state: &mut State) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_width((ui.available_width() - 8.).max(300.));
        heading(ui, "Thêm widget");
        ui.horizontal(|ui| {
            for (mode, label) in
                [("clock", "Đồng hồ"), ("timer", "Đếm giờ"), ("countdown", "Đếm ngược")]
            {
                if ui.button(RichText::new(format!("+  {label}")).color(MINT)).clicked() {
                    add(shared, ui, state, mode, label);
                }
            }
        });
        if let Some(clock) = shared.widgets.iter().find(|w| w.manifest().id == "clock") {
            alarms(shared, ui, &**clock, &shared.values(&**clock, ""));
        }
        startup(ui, state);
        ui.add_space(18.);
    });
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
    state.page = Page::List;
    state.open = Some((id.into(), key));
}

fn list_page(shared: &Shared, ui: &mut Ui, state: &mut State) {
    heading(ui, "Danh sách widget");
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_width((ui.available_width() - 8.).max(300.));
        let mut empty = true;
        for w in &shared.widgets {
            let m = w.manifest();
            for (key, item) in shared.widget_config(&m.id).copies {
                empty = false;
                let kind = if m.id == "clock" {
                    "Đồng hồ"
                } else if item.values.get("mode").is_some_and(|v| v == "countdown") {
                    "Đếm ngược"
                } else {
                    "Đếm giờ"
                };
                let name = if item.name.trim().is_empty() { kind } else { &item.name };
                let id = (m.id.clone(), key.clone());
                ui.push_id(&id, |ui| {
                    Frame::NONE.fill(theme::white(6)).corner_radius(8.).inner_margin(10.).show(
                        ui,
                        |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let mut on = item.visible;
                                if theme::toggle(ui, &mut on, name, MINT).changed() {
                                    shared.set_copy(ui.ctx(), &m.id, &key, on);
                                }
                                ui.vertical(|ui| {
                                    ui.set_width((ui.available_width() - 190.).max(80.));
                                    let title = RichText::new(name).strong().color(IVORY);
                                    ui.add(egui::Label::new(title).truncate());
                                    let status = if on { "Đang hiện" } else { "Đã ẩn" };
                                    let line = format!("{kind} · {status}");
                                    ui.label(RichText::new(line).size(11.).color(MUTED));
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if state.deleting.as_ref() == Some(&id) {
                                        if ui.button("Hủy").clicked() {
                                            state.deleting = None;
                                        }
                                        let sure =
                                            RichText::new("Xác nhận xóa").color(theme::AMBER);
                                        if ui.button(sure).clicked() {
                                            shared.remove_item(ui.ctx(), &m.id, &key);
                                            state.deleting = None;
                                        }
                                    } else {
                                        if ui.button("Xóa").clicked() {
                                            state.deleting = Some(id.clone());
                                        }
                                        if ui.button("Tùy chỉnh").clicked() {
                                            state.open = Some(id.clone());
                                        }
                                    }
                                });
                            });
                        },
                    );
                });
                ui.add_space(4.);
            }
        }
        if empty {
            ui.label("Chưa có widget nào. Thêm ở trang Đồng hồ.");
        }
    });
}

fn alarms(shared: &Shared, ui: &mut Ui, w: &dyn Widget, values: &Values) {
    heading(ui, "Báo thức chung");
    ui.label(
        RichText::new("Báo thức vẫn chạy khi ẩn đồng hồ. Lịch dùng chung cho mọi đồng hồ.")
            .size(12.)
            .color(MUTED),
    );
    Frame::NONE.fill(theme::white(8)).inner_margin(12.).corner_radius(10.).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if shared.instance(w, "").controls(ui, values) {
            shared.edit(ui.ctx(), "clock", |_| {});
        }
    });
    ui.collapsing("Âm báo chung", |ui| {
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
    heading(ui, "Cài đặt chung");
    ui.vertical(|ui| {
        if let Some(e) = &s.autostart_error {
            ui.label(RichText::new(e).size(12.0).color(theme::AMBER));
        }
        ui.horizontal(|ui| {
            ui.label("Khởi động cùng Windows");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let Some(auto) = &s.autostart else { return };
                let mut on = s.autostart_on;
                if theme::toggle(ui, &mut on, "Khởi động cùng Windows", MINT).changed() {
                    let done = if on { auto.enable() } else { auto.disable() };
                    s.autostart_error = done.err().map(|e| format!("Không đổi được: {e}"));
                    s.autostart_on = auto.is_enabled().unwrap_or(false);
                }
            });
        });
    });
}

fn detail(shared: &Shared, ui: &mut Ui, w: &dyn Widget, source: &str, state: &mut State) {
    let m = w.manifest();
    let cfg = shared.widget_config(&m.id);
    let Some(item) = cfg.copies.get(source) else { return };
    let mut name = item.name.clone();
    let mut on = item.visible;
    let key = (m.id.clone(), source.to_owned());
    ui.horizontal(|ui| {
        if theme::toggle(ui, &mut on, "Hiển thị trên desktop", MINT).changed() {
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
                if ui.button(RichText::new("Xác nhận xóa").color(theme::AMBER)).clicked() {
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
                if theme::chip(ui, label, active, MINT)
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
                ui.label(RichText::new("Mặt đồng hồ").color(IVORY));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (face, label) in
                        [("analog", "Kim"), ("date", "Kèm ngày"), ("minimal", "Tối giản")]
                    {
                        if theme::chip(ui, label, values.str("face") == face, MINT).clicked() {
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
            alarms(shared, ui, w, &values);
        } else {
            let instance = shared.instance(w, source);
            let countdown = values.str("mode") == "countdown";
            heading(ui, if countdown { "Đếm ngược" } else { "Đếm giờ" });
            if !on {
                ui.label(RichText::new("Widget tự hiện khi bắt đầu.").size(12.).color(MINT));
            }
            Frame::NONE.fill(theme::white(8)).inner_margin(12.).corner_radius(10.).show(ui, |ui| {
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
            Frame::NONE.fill(theme::white(6)).corner_radius(8.).inner_margin(10.).show(ui, |ui| {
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
    ui.label(RichText::new(text).font(theme::semibold(14.0)).color(IVORY));
    ui.add_space(2.0);
}

/// Dựng control cho một mục cài đặt chỉ từ khai báo của nó.
fn field(ui: &mut Ui, f: &SettingField, values: &Values) -> Option<Value> {
    match &f.kind {
        FieldKind::Toggle => {
            let mut on = values.bool(&f.key);
            theme::toggle(ui, &mut on, &f.label, MINT).changed().then(|| on.into())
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
            ui.visuals_mut().selection.bg_fill = MINT;
            let width = (ui.available_width() - 8.).clamp(166., 310.);
            ui.allocate_ui_with_layout(
                vec2(width, 26.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().slider_width = width - 65.;
                    ui.spacing_mut().interact_size.y = 21.;
                    let visuals = ui.visuals_mut();
                    visuals.widgets.inactive.bg_fill = Color32::from_rgb(51, 60, 70);
                    visuals.widgets.inactive.fg_stroke = Stroke::new(3., MINT);
                    visuals.widgets.hovered.bg_fill = MINT;
                    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5, IVORY);
                    visuals.widgets.active.bg_fill = IVORY;
                    visuals.widgets.active.fg_stroke = Stroke::new(2., MINT);
                    ui.add(slider);
                },
            );
            // So giá trị thay vì tin changed(): slider làm tròn theo bước nên hay báo đổi giả.
            let x = (x * 1000.0).round() / 1000.0;
            (x != before).then(|| x.into())
        }
        FieldKind::Choice(options) => {
            theme::segmented(ui, values.str(&f.key), options, MINT).map(Value::from)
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
        ui.painter().circle_filled(rect.center(), 8.5, c);
        if c == current || r.hovered() || r.has_focus() {
            let ring = if c == current { IVORY } else { theme::white(90) };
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
            let color = Color32::from_rgb(
                mix(18.0, 20.0, 150.0, 40.0),
                mix(24.0, 110.0, 84.0, 60.0),
                mix(38.0, 120.0, 60.0, 130.0),
            );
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
