//! Cửa sổ quản lý: danh sách widget bên trái, xem trước và cài đặt bên phải.

use crate::app::{self, App, Shared, TITLE};
use crate::theme::{self, IVORY, Icon, MINT, MUTED, OBSIDIAN};
use crate::widget::{FieldKind, SettingField, Values, Widget, all_settings};
use auto_launch::{AutoLaunch, AutoLaunchBuilder, WindowsEnableMode};
use eframe::egui::{
    self, Align, Align2, Button, CentralPanel, Color32, Frame, Id, Layout, Mesh, Panel, Rect,
    RichText, ScrollArea, Sense, Slider, Stroke, StrokeKind, TextEdit, Ui, ViewportCommand, pos2,
    vec2,
};
use serde_json::Value;

const LABEL_WIDTH: f32 = 128.0;

pub struct State {
    selected: usize,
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
        Self { selected: 0, autostart, autostart_on, autostart_error: None }
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let full = ui.max_rect();
    ui.painter().rect(full, theme::RADIUS, OBSIDIAN, theme::hairline(), StrokeKind::Inside);

    Panel::top("title")
        .exact_size(44.0)
        .frame(Frame::NONE)
        .show_separator_line(false)
        .show(ui, title_bar);
    Panel::left("widgets")
        .exact_size(232.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::NONE.inner_margin(egui::Margin { left: 16, right: 12, top: 4, bottom: 16 }))
        .show(ui, |ui| sidebar(app, ui));
    CentralPanel::default()
        .frame(Frame::NONE.inner_margin(egui::Margin { left: 12, right: 16, top: 4, bottom: 0 }))
        .show(ui, |ui| {
            if let Some(w) = app.shared.widgets.get(app.manager.selected).cloned() {
                detail(&app.shared, ui, &*w);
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

fn sidebar(app: &mut App, ui: &mut Ui) {
    for (i, w) in app.shared.widgets.iter().enumerate() {
        let m = w.manifest();
        let selected = i == app.manager.selected;
        let (rect, card) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::click());
        let fill = if selected {
            16
        } else if card.hovered() {
            10
        } else {
            0
        };
        ui.painter().rect_filled(rect, theme::RADIUS, theme::white(fill));
        if card.clicked() {
            app.manager.selected = i;
        }
        let mut enabled = app.shared.widget_config(&m.id).enabled;
        let state = if enabled { "Đang hiện" } else { "Đang tắt" };
        let p = ui.painter();
        let left = rect.left() + 14.0;
        theme::text(
            p,
            pos2(left, rect.top() + 20.0),
            Align2::LEFT_CENTER,
            &m.name,
            theme::semibold(14.0),
            IVORY,
        );
        theme::text(
            p,
            pos2(left, rect.top() + 39.0),
            Align2::LEFT_CENTER,
            state,
            theme::body(12.0),
            MUTED,
        );
        let spot =
            Rect::from_center_size(pos2(rect.right() - 32.0, rect.center().y), vec2(36.0, 20.0));
        let toggled = ui
            .scope_builder(egui::UiBuilder::new().max_rect(spot), |ui| {
                theme::toggle(ui, &mut enabled, &m.name, MINT).changed()
            })
            .inner;
        if toggled {
            app.shared.edit(ui.ctx(), &m.id, |c| c.enabled = enabled);
        }
    }

    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        let s = &mut app.manager;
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

fn detail(shared: &Shared, ui: &mut Ui, w: &dyn Widget) {
    let m = w.manifest();
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 196.0), Sense::hover());
    wallpaper(ui, area);
    app::preview(ui, shared, w, area);
    ui.painter().rect_stroke(area, theme::RADIUS, theme::hairline(), StrokeKind::Inside);
    ui.add_space(4.0);

    let values = shared.values(w);
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        heading(ui, "Màn hình");
        monitor_map(shared, ui, &m.id);
        for group in all_settings(w) {
            heading(ui, &group.title);
            for f in &group.fields {
                ui.horizontal(|ui| {
                    ui.set_min_height(28.0);
                    let label = vec2(LABEL_WIDTH, 26.0);
                    ui.allocate_ui_with_layout(label, Layout::left_to_right(Align::Center), |ui| {
                        ui.set_min_width(LABEL_WIDTH);
                        ui.label(RichText::new(&f.label).color(MUTED));
                    });
                    if let Some(new) = field(ui, f, &values) {
                        shared.edit(ui.ctx(), &m.id, |c| {
                            c.values.insert(f.key.clone(), new);
                        });
                    }
                });
            }
        }
        ui.add_space(12.0);
        ui.label(RichText::new(format!("{} {} · {}", m.name, m.version, m.description)).size(12.0));
        ui.add_space(16.0);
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
            ui.add(slider);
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

/// Sơ đồ thu nhỏ đúng cách sắp xếp màn hình; bấm để bật/tắt widget ở từng màn hình.
fn monitor_map(shared: &Shared, ui: &mut Ui, id: &str) {
    let monitors = shared.monitors();
    let shown = shared.shown_on(id);
    let left = monitors.iter().map(|m| m.rect.x).min().unwrap_or(0);
    let top = monitors.iter().map(|m| m.rect.y).min().unwrap_or(0);
    let right = monitors.iter().map(|m| m.rect.right()).max().unwrap_or(1);
    let bottom = monitors.iter().map(|m| m.rect.bottom()).max().unwrap_or(1);
    let (w, h) = ((right - left).max(1) as f32, (bottom - top).max(1) as f32);
    let k = (150.0 / h).min(ui.available_width() / w).min(0.055);
    let (area, _) = ui.allocate_exact_size(vec2(w * k, h * k), Sense::hover());

    for (i, m) in monitors.iter().enumerate() {
        let min = area.min + vec2((m.rect.x - left) as f32, (m.rect.y - top) as f32) * k;
        let rect = Rect::from_min_size(min, vec2(m.rect.w as f32, m.rect.h as f32) * k).shrink(2.0);
        let on = shown.contains(m);
        let name = format!("Màn hình {}", i + 1);
        let r = ui.interact(rect, Id::unique(("monitor", &m.id)), Sense::click());
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, &name));
        let (fill, line, fg) = match (on, r.hovered()) {
            (true, _) => (theme::tint(MINT, 0.14), theme::tint(MINT, 0.6), MINT),
            (false, true) => (theme::white(20), theme::white(50), IVORY),
            (false, false) => (theme::white(8), theme::white(26), MUTED),
        };
        let p = ui.painter();
        p.rect(rect, 5.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
        let c = rect.center();
        theme::text(p, c - vec2(0.0, 7.0), Align2::CENTER_CENTER, &name, theme::body(12.0), fg);
        let size = format!("{} × {}{}", m.rect.w, m.rect.h, if m.primary { ", chính" } else { "" });
        theme::text(p, c + vec2(0.0, 9.0), Align2::CENTER_CENTER, &size, theme::body(10.5), MUTED);

        // Luôn giữ ít nhất một màn hình; muốn ẩn hẳn thì tắt widget.
        if r.clicked() && !(on && shown.len() == 1) {
            let mut next: Vec<String> = shown.iter().map(|s| s.id.clone()).collect();
            if on {
                next.retain(|s| *s != m.id);
            } else {
                next.push(m.id.clone());
            }
            shared.edit(ui.ctx(), id, |c| c.monitors = next);
        }
    }
    if !shared.widget_config(id).positions.is_empty()
        && ui.add(Button::new("Đưa về góc mặc định")).clicked()
    {
        shared.edit(ui.ctx(), id, |c| c.positions.clear());
    }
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
