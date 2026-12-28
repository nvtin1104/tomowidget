//! Giao diện của app: theme màu, font và các control dùng chung.

mod palette;

use crate::platform::{self, Font, SEGOE_WEIGHT};
use eframe::egui::{
    self, Align2, Color32, Context, CornerRadius, FontDefinitions, FontFamily, FontId, Painter,
    Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

pub use palette::{Palette, Role, Theme, colors, current, ratio, set_current, with};

/// Màu chữ trên nền tự chọn, không theo theme. Logo cũng dùng hai màu này.
const DARK: Color32 = Color32::from_gray(0x16);
const LIGHT: Color32 = Color32::from_gray(0xDA);
/// Khớp với góc bo mà Windows 11 cắt cho cửa sổ.
pub const RADIUS: CornerRadius = CornerRadius::same(8);
const CONTROL_RADIUS: CornerRadius = CornerRadius::same(6);

pub fn hairline() -> Stroke {
    Stroke::new(1.0, overlay(24))
}

/// Lớp phủ làm nổi lên khỏi nền: trắng ở theme tối, đen ở theme sáng.
pub fn overlay(alpha: u8) -> Color32 {
    if colors().light { Color32::from_black_alpha(alpha) } else { Color32::from_white_alpha(alpha) }
}

pub fn tint(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a)
}

pub fn is_dark(fill: Color32) -> bool {
    let [r, g, b, _] = fill.to_array().map(f32::from);
    0.299 * r + 0.587 * g + 0.114 * b <= 128.0
}

/// Màu chữ đọc được trên nền `fill`: tối hoặc sáng.
pub fn contrast(fill: Color32) -> Color32 {
    if is_dark(fill) { LIGHT } else { DARK }
}

/// Khung nhóm nội dung: nền sáng hơn trang một bậc, viền mảnh.
pub fn card() -> egui::Frame {
    egui::Frame::NONE
        .fill(colors().card)
        .stroke(hairline())
        .corner_radius(RADIUS)
        .inner_margin(12.0)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Chữ số "segoe" căn giữa tại `at`, `strong` từ 0 (nét mảnh) đến 1 (đậm).
pub fn digits_weighted(p: &Painter, at: Pos2, s: &str, size: f32, strong: f32, c: Color32) {
    // Chia thành ít nấc để không phải dựng hình chữ mới ở mọi khung hình.
    let weight = SEGOE_WEIGHT + (strong.clamp(0., 1.) * 14.).round() * 25.;
    let mut format = egui::TextFormat::simple(digits("segoe", size), c);
    format.coords.push(b"wght", weight);
    let galley = p.layout_job(egui::text::LayoutJob::single_section(s.to_owned(), format));
    p.galley(at - galley.size() / 2., galley, c);
}

/// Họ font chữ số chọn được: (giá trị lưu, nhãn).
#[cfg(windows)]
pub const DIGIT_FONTS: &[(&str, &str)] =
    &[("bahnschrift", "Bahnschrift"), ("segoe", "Segoe UI"), ("mono", "Cascadia")];
/// Font thật tùy máy nên gọi theo kiểu.
#[cfg(not(windows))]
pub const DIGIT_FONTS: &[(&str, &str)] =
    &[("bahnschrift", "Condensed"), ("segoe", "Sans"), ("mono", "Mono")];

pub fn digits(name: &str, size: f32) -> FontId {
    let known = DIGIT_FONTS.iter().find(|(v, _)| *v == name).unwrap_or(&DIGIT_FONTS[0]);
    FontId::new(size, FontFamily::Name(known.0.into()))
}

/// Phông chữ chọn được cho tên bài và lời bài hát: (giá trị lưu, nhãn).
#[cfg(windows)]
pub const TEXT_FONTS: &[(&str, &str)] = &[
    ("sans", "Segoe UI"),
    ("serif", "Cambria"),
    ("mono", "Cascadia"),
    ("bahnschrift", "Bahnschrift"),
];
#[cfg(not(windows))]
pub const TEXT_FONTS: &[(&str, &str)] =
    &[("sans", "Sans"), ("serif", "Serif"), ("mono", "Mono"), ("bahnschrift", "Condensed")];

pub fn text_format(font: &str, size: f32, strong: bool, color: Color32) -> egui::TextFormat {
    let id = match (font, strong) {
        ("serif", true) => FontId::new(size, FontFamily::Name("serif-bold".into())),
        ("serif", false) => FontId::new(size, FontFamily::Name("serif".into())),
        ("mono" | "bahnschrift", _) => digits(font, size),
        (_, true) => semibold(size),
        _ => body(size),
    };
    let mut format = egui::TextFormat::simple(id, color);
    if ["mono", "bahnschrift"].contains(&font) {
        // Hai phông này đổi được độ đậm, và mặc định để mảnh cho chữ số lớn.
        format.coords.push(b"wght", if strong { 600. } else { 400. });
    }
    format
}

/// Con trỏ khi di chuột vào chỗ bấm được.
pub const HAND: egui::CursorIcon = egui::CursorIcon::PointingHand;

pub fn install(ctx: &Context) {
    install_fonts(ctx);
    // Theme của app tự quyết định sáng hay tối, không theo hệ thống.
    ctx.set_theme(egui::Theme::Dark);
    ctx.options_mut(|o| {
        // Ctrl + lăn chuột để cuộn ngang. egui mặc định dùng Ctrl để phóng to, app không cần.
        o.input_options.zoom_modifier = egui::Modifiers::NONE;
        o.input_options.horizontal_scroll_modifier =
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
    });
    install_colors(ctx);
}

/// Gọi lại khi đổi theme.
pub fn install_colors(ctx: &Context) {
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.visuals = if colors().light { egui::Visuals::light() } else { egui::Visuals::dark() };
        let v = &mut style.visuals;
        v.panel_fill = colors().bg;
        v.window_fill = colors().card;
        v.window_stroke = hairline();
        v.window_corner_radius = RADIUS;
        v.menu_corner_radius = RADIUS;
        v.popup_shadow = egui::Shadow::NONE;
        v.extreme_bg_color = colors().bg;
        v.override_text_color = None;
        v.selection.bg_fill = tint(colors().text, 0.28);
        v.selection.stroke = Stroke::new(1.0, colors().text);
        v.interact_cursor = Some(HAND);
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        let w = &mut v.widgets;
        for (state, fill, line, text) in [
            (&mut w.noninteractive, 0, 24, colors().muted),
            (&mut w.inactive, 10, 36, colors().text),
            (&mut w.hovered, 20, 64, colors().text),
            (&mut w.active, 32, 90, colors().text),
            (&mut w.open, 20, 64, colors().text),
        ] {
            state.bg_fill = overlay(fill.max(14));
            state.weak_bg_fill = overlay(fill);
            state.bg_stroke = Stroke::new(1.0, overlay(line));
            state.fg_stroke = Stroke::new(1.0, text);
            state.corner_radius = CONTROL_RADIUS;
            state.expansion = 0.0;
        }
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(10.0, 5.0);
        style.spacing.interact_size = vec2(36.0, 26.0);
        style.spacing.slider_width = 170.0;
        style.spacing.slider_rail_height = 4.0;
        for font in style.text_styles.values_mut() {
            font.size = 13.5;
        }
        style.interaction.selectable_labels = false;
    });
}

/// Gọi lại khi đổi ngôn ngữ, vì thứ tự font chữ Hán phụ thuộc ngôn ngữ.
pub fn install_fonts(ctx: &Context) {
    ctx.set_fonts(fonts(crate::i18n::lang()));
}

fn fonts(lang: crate::i18n::Lang) -> FontDefinitions {
    use crate::i18n::Lang;
    let mut defs = FontDefinitions::default();
    let fallback = defs.families[&FontFamily::Proportional].clone();

    // Cùng một mã chữ Hán có nét khác nhau giữa các nước, nên font của ngôn ngữ đang dùng đứng
    // trước. Các font kia vẫn có mặt để hiện đúng tên do người dùng nhập.
    let order: [fn(bool) -> Font; 3] = match lang {
        Lang::Ja => [Font::Ja, Font::Zh, Font::Ko],
        Lang::Ko => [Font::Ko, Font::Zh, Font::Ja],
        _ => [Font::Zh, Font::Ja, Font::Ko],
    };
    let mut east = [Vec::new(), Vec::new()];
    for of in order {
        for (list, bold) in east.iter_mut().zip([false, true]) {
            if let Some(data) = platform::font(of(bold)) {
                let name = format!("{:?}", of(bold));
                defs.font_data.insert(name.clone(), Arc::new(data));
                list.push(name);
            }
        }
    }

    let mut add = |family: FontFamily, font: Font| {
        let mut chain =
            east[usize::from(matches!(font, Font::Semibold | Font::Serif(true)))].clone();
        chain.extend(fallback.iter().cloned());
        if let Some(data) = platform::font(font) {
            let name = format!("{font:?}");
            defs.font_data.insert(name.clone(), Arc::new(data));
            chain.insert(0, name);
        }
        defs.families.insert(family, chain);
    };
    let named = |n: &str| FontFamily::Name(n.into());
    add(FontFamily::Proportional, Font::Body);
    add(named("semibold"), Font::Semibold);
    add(named("bahnschrift"), Font::Bahnschrift);
    add(named("segoe"), Font::Segoe);
    add(named("mono"), Font::Mono);
    add(named("serif"), Font::Serif(false));
    add(named("serif-bold"), Font::Serif(true));
    defs
}

pub fn text(p: &Painter, pos: Pos2, align: Align2, s: &str, font: FontId, c: Color32) -> Rect {
    p.text(pos, align, s, font, c)
}

// ---------------------------------------------------------------- control

pub fn toggle(ui: &mut Ui, on: &mut bool, name: &str, accent: Color32) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    let mut r = r.on_hover_cursor(HAND);
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let selected = *on;
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), selected, name)
    });
    let t = ui.ctx().animate_bool_responsive(r.id, *on);
    let p = ui.painter();
    let off = overlay(if r.hovered() { 60 } else { 40 });
    p.rect_filled(rect, 10.0, off.lerp_to_gamma(accent, t));
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t);
    p.circle_filled(
        pos2(x, rect.center().y),
        7.0,
        colors().text.lerp_to_gamma(contrast(accent), t),
    );
    focus_ring(ui, &r);
    r
}

pub fn segmented(ui: &mut Ui, current: &str, options: &[(String, String)]) -> Option<String> {
    let mut picked = None;
    ui.spacing_mut().item_spacing.x = 4.;
    for (value, label) in options.iter().rev() {
        if chip(ui, label, value == current).clicked() {
            picked = Some(value.clone());
        }
    }
    picked
}

pub fn chip(ui: &mut Ui, label: &str, selected: bool) -> Response {
    chip_sized(ui, label, selected, 28.0)
}

/// Như [`chip`], rộng ít nhất `width`.
pub fn chip_sized(ui: &mut Ui, label: &str, selected: bool, width: f32) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), body(12.5), Color32::PLACEHOLDER);
    let size = vec2((galley.size().x + 18.0).max(width), 26.0);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let r = r.on_hover_cursor(HAND);
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, label)
    });
    let (fill, line, fg) = match (selected, r.hovered()) {
        (true, _) => (colors().selected, overlay(90), colors().text),
        (false, true) => (overlay(16), overlay(60), colors().text),
        (false, false) => (Color32::TRANSPARENT, overlay(28), colors().muted),
    };
    let p = ui.painter();
    p.rect(rect, CONTROL_RADIUS, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    p.galley(rect.center() - galley.size() / 2.0, galley, fg);
    focus_ring(ui, &r);
    r
}

/// Nút chính: nền màu nhấn, chữ tương phản.
pub fn primary(ui: &mut Ui, label: &str, accent: Color32) -> Response {
    let button =
        egui::Button::new(egui::RichText::new(label).color(contrast(accent)).font(semibold(13.0)))
            .fill(accent)
            .stroke(Stroke::NONE);
    ui.add(button)
}

/// Nút phụ có nền đặc, dùng khi nằm trên hình.
pub fn solid_button(label: &str) -> egui::Button<'_> {
    egui::Button::new(label).fill(colors().card)
}

/// Khối thông báo khi chưa có gì, căn giữa trong `rect`.
pub fn empty(ui: &Ui, rect: Rect, icon: Icon, title: &str, hint: &str) {
    let p = ui.painter();
    let c = rect.center() - vec2(0., 34.);
    p.circle(c, 24., colors().card, hairline());
    draw_icon(p, c, 10., icon, colors().muted);
    let at = c + vec2(0., 36.);
    let title = text(p, at, Align2::CENTER_TOP, title, semibold(13.5), colors().text);
    let mut job = egui::text::LayoutJob::simple(
        hint.to_owned(),
        body(12.),
        colors().muted,
        (rect.width() - 24.).min(300.),
    );
    job.halign = egui::Align::Center;
    p.galley(pos2(at.x, title.bottom() + 4.), p.layout_job(job), colors().muted);
}

/// Thanh trượt kèm ô số. Trả về `true` khi giá trị thực sự đổi.
pub fn slider(
    ui: &mut Ui,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    step: f64,
    percent: bool,
) -> bool {
    let before = *value;
    let mut slider = egui::Slider::new(value, range).step_by(step);
    if percent {
        slider = slider
            .custom_formatter(|n, _| format!("{:.0}%", n * 100.0))
            .custom_parser(|s| s.trim_end_matches('%').trim().parse().ok().map(|n: f64| n / 100.0));
    }
    let width = (ui.available_width() - 8.).clamp(166., 310.);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(vec2(width, 26.), layout, |ui| {
        ui.spacing_mut().slider_width = width - 65.;
        ui.spacing_mut().interact_size.y = 21.;
        let visuals = ui.visuals_mut();
        visuals.selection.bg_fill = colors().accent;
        visuals.widgets.inactive.bg_fill = colors().selected;
        visuals.widgets.inactive.fg_stroke = Stroke::new(3., colors().accent);
        visuals.widgets.hovered.bg_fill = colors().accent;
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.5, colors().text);
        visuals.widgets.active.bg_fill = colors().accent;
        visuals.widgets.active.fg_stroke = Stroke::new(2., colors().text);
        if ui.add(slider).hovered() {
            // Ô số bên cạnh có con trỏ riêng, chỉ đổi khi chưa ai đặt.
            ui.output_mut(|o| {
                if o.cursor_icon == egui::CursorIcon::Default {
                    o.cursor_icon = HAND;
                }
            });
        }
    });
    // So giá trị thay vì tin changed(): slider làm tròn theo bước nên hay báo đổi giả.
    *value = (*value * 1000.0).round() / 1000.0;
    *value != before
}

fn focus_ring(ui: &Ui, r: &Response) {
    if r.has_focus() {
        let ring = Stroke::new(1.0, overlay(150));
        ui.painter().rect_stroke(r.rect.expand(2.0), 8.0, ring, StrokeKind::Outside);
    }
}

// ---------------------------------------------------------------- icon

/// Logo dạng vector, `r` là nửa cạnh ô. Viền mảnh tách ô đen khỏi nền đen.
pub fn draw_logo(p: &Painter, c: Pos2, r: f32) {
    use crate::logo::{CORNER, DIAL, HAND, HOUR, MINUTE};
    let tile = Rect::from_center_size(c, Vec2::splat(r * 2.0));
    p.rect(tile, r * CORNER, DARK, Stroke::new(1.0, overlay(50)), StrokeKind::Outside);
    p.circle_filled(c, r * DIAL, LIGHT);
    for (x, y) in [MINUTE, HOUR] {
        let tip = c + vec2(x, y) * r;
        p.line_segment([c, tip], Stroke::new(r * HAND * 2.0, DARK));
        p.circle_filled(tip, r * HAND, DARK);
    }
    p.circle_filled(c, r * HAND, DARK);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Plus,
    Clock,
    Timer,
    Alarm,
    Countdown,
    Settings,
    Minimize,
    Maximize,
    Restore,
    Close,
    Play,
    Pause,
    Reset,
    Stop,
    Next,
    Back,
    Trash,
    Hide,
    Check,
    Snooze,
    Usage,
    Limits,
    Music,
    SkipBack,
    SkipNext,
    Share,
    Phone,
    Tablet,
    Computer,
    Qr,
    Power,
    Inbox,
    Folder,
    Wifi,
    Globe,
    Hotspot,
}

pub fn icon_button(ui: &mut Ui, rect: Rect, icon: Icon, name: &str, color: Color32) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(name), Sense::click()).on_hover_cursor(HAND);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    if r.hovered() {
        ui.painter().rect_filled(rect, CONTROL_RADIUS, overlay(24));
    }
    let color = if r.hovered() && color == colors().muted { colors().text } else { color };
    draw_icon(ui.painter(), rect.center(), rect.height() * 0.27, icon, color);
    focus_ring(ui, &r);
    r
}

pub fn icon_button_inline(ui: &mut Ui, icon: Icon, name: &str) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
    icon_button(ui, rect, icon, name, colors().muted)
}

/// Icon nét mảnh, `r` là nửa cạnh.
pub fn draw_icon(p: &Painter, c: Pos2, r: f32, icon: Icon, color: Color32) {
    draw_icon_turned(p, c, r, icon, color, 0.);
}

/// Như [`draw_icon`], xoay quanh tâm `turn` radian. Chỉ áp dụng cho nét và đa giác.
pub fn draw_icon_turned(p: &Painter, c: Pos2, r: f32, icon: Icon, color: Color32, turn: f32) {
    let (sin, cos) = turn.sin_cos();
    let s = Stroke::new((r * 0.2).max(1.1), color);
    let at = |x: f32, y: f32| pos2(c.x + (x * cos - y * sin) * r, c.y + (x * sin + y * cos) * r);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), s));
    };
    let arc = |cx: f32, cy: f32, rad: f32, from: f32, to: f32| {
        let pts = (0..=20)
            .map(|i| {
                let a = from + (to - from) * i as f32 / 20.0;
                at(cx + rad * a.cos(), cy + rad * a.sin())
            })
            .collect();
        p.add(Shape::line(pts, s));
    };
    match icon {
        Icon::Plus => {
            line(&[(-0.8, 0.0), (0.8, 0.0)]);
            line(&[(0.0, -0.8), (0.0, 0.8)]);
        }
        Icon::Clock => {
            p.circle_stroke(c, r * 0.95, s);
            line(&[(0.0, -0.55), (0.0, 0.0), (0.4, 0.25)]);
        }
        Icon::Timer => {
            p.circle_stroke(at(0.0, 0.15), r * 0.82, s);
            line(&[(-0.3, -1.0), (0.3, -1.0)]);
            line(&[(0.0, 0.15), (0.35, -0.25)]);
        }
        Icon::Alarm => {
            arc(0.0, -0.2, 0.62, PI, TAU);
            line(&[
                (-0.62, -0.2),
                (-0.62, 0.3),
                (-0.9, 0.6),
                (0.9, 0.6),
                (0.62, 0.3),
                (0.62, -0.2),
            ]);
            line(&[(-0.22, 0.95), (0.22, 0.95)]);
        }
        Icon::Countdown => {
            line(&[(-0.7, -0.95), (0.7, -0.95)]);
            line(&[(-0.7, 0.95), (0.7, 0.95)]);
            line(&[(-0.5, -0.95), (-0.5, -0.5), (0.5, 0.5), (0.5, 0.95)]);
            line(&[(0.5, -0.95), (0.5, -0.5), (-0.5, 0.5), (-0.5, 0.95)]);
        }
        Icon::Settings => {
            for (y, x) in [(-0.6, 0.35), (0.0, -0.35), (0.6, 0.15)] {
                line(&[(-0.95, y), (0.95, y)]);
                p.circle_filled(at(x, y), r * 0.26, color);
            }
        }
        Icon::Minimize => line(&[(-0.7, 0.0), (0.7, 0.0)]),
        Icon::Maximize => {
            line(&[(-0.7, -0.7), (0.7, -0.7), (0.7, 0.7), (-0.7, 0.7), (-0.7, -0.7)]);
        }
        Icon::Restore => {
            line(&[(-0.8, -0.35), (0.35, -0.35), (0.35, 0.8), (-0.8, 0.8), (-0.8, -0.35)]);
            line(&[(-0.35, -0.35), (-0.35, -0.8), (0.8, -0.8), (0.8, 0.35), (0.35, 0.35)]);
        }
        Icon::Close => {
            line(&[(-0.7, -0.7), (0.7, 0.7)]);
            line(&[(0.7, -0.7), (-0.7, 0.7)]);
        }
        Icon::Play => {
            let pts = vec![at(-0.55, -0.8), at(0.8, 0.0), at(-0.55, 0.8)];
            p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Pause => {
            for x in [-0.42, 0.42] {
                let bar = Rect::from_center_size(at(x, 0.0), vec2(r * 0.38, r * 1.5));
                p.rect_filled(bar, 1.0, color);
            }
        }
        Icon::Reset => {
            arc(0.0, 0.0, 0.8, -0.3 * PI, 1.35 * PI);
            line(&[(-0.95, -0.95), (-0.42, -0.72), (-0.6, -0.15)]);
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_center_size(c, Vec2::splat(r * 1.4)), 1.5, color);
        }
        Icon::Next => line(&[(-0.4, -0.85), (0.45, 0.0), (-0.4, 0.85)]),
        Icon::Back => line(&[(0.4, -0.85), (-0.45, 0.0), (0.4, 0.85)]),
        Icon::Check => line(&[(-0.8, 0.05), (-0.25, 0.6), (0.8, -0.55)]),
        Icon::Snooze => line(&[(-0.6, -0.7), (0.6, -0.7), (-0.6, 0.7), (0.6, 0.7)]),
        Icon::Music => {
            line(&[(-0.35, 0.6), (-0.35, -0.8), (0.75, -0.95), (0.75, 0.4)]);
            p.circle_filled(at(-0.62, 0.62), r * 0.3, color);
            p.circle_filled(at(0.48, 0.42), r * 0.3, color);
        }
        Icon::SkipBack | Icon::SkipNext => {
            let side = if icon == Icon::SkipNext { 1. } else { -1. };
            let pts = vec![at(-0.7 * side, -0.75), at(0.5 * side, 0.), at(-0.7 * side, 0.75)];
            p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
            line(&[(0.75 * side, -0.75), (0.75 * side, 0.75)]);
        }
        Icon::Usage => {
            for (x, top) in [(-0.65, 0.1), (0.0, -0.8), (0.65, -0.3)] {
                line(&[(x, 0.8), (x, top)]);
            }
        }
        Icon::Limits => {
            arc(0.0, 0.0, 0.95, -0.5 * PI, 0.9 * PI);
            arc(0.0, 0.0, 0.45, -0.5 * PI, 0.4 * PI);
        }
        Icon::Hide => {
            arc(0.0, 0.75, 1.2, 1.22 * PI, 1.78 * PI);
            arc(0.0, -0.75, 1.2, 0.22 * PI, 0.78 * PI);
            p.circle_stroke(c, r * 0.3, s);
            line(&[(-0.8, 0.85), (0.8, -0.85)]);
        }
        // Một vệ tinh trên quỹ đạo, giống hình widget chia sẻ.
        Icon::Share => {
            p.circle_filled(c, r * 0.34, color);
            arc(0.0, 0.0, 0.88, 0.02 * PI, 1.52 * PI);
            p.circle_filled(at(0.64, -0.62), r * 0.28, color);
        }
        Icon::Phone | Icon::Tablet => {
            let w = if icon == Icon::Phone { 0.56 } else { 0.76 };
            let body = Rect::from_center_size(c, vec2(w * 2.0, 2.0) * r);
            p.rect_stroke(body, r * 0.24, s, StrokeKind::Middle);
            line(&[(-0.18, 0.68), (0.18, 0.68)]);
        }
        Icon::Computer => {
            let screen = Rect::from_center_size(at(0.0, -0.2), vec2(1.6, 1.1) * r);
            p.rect_stroke(screen, r * 0.16, s, StrokeKind::Middle);
            line(&[(-1.05, 0.72), (1.05, 0.72)]);
        }
        Icon::Qr => {
            for (x, y) in [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5)] {
                let eye = Rect::from_center_size(at(x, y), Vec2::splat(r * 0.66));
                p.rect_stroke(eye, r * 0.08, s, StrokeKind::Middle);
            }
            for (x, y) in [(0.28, 0.28), (0.72, 0.28), (0.5, 0.5), (0.28, 0.72), (0.72, 0.72)] {
                let dot = Rect::from_center_size(at(x, y), Vec2::splat(r * 0.22));
                p.rect_filled(dot, 0.0, color);
            }
        }
        Icon::Power => {
            arc(0.0, 0.08, 0.82, -0.3 * PI, 1.3 * PI);
            line(&[(0.0, -0.95), (0.0, -0.05)]);
        }
        Icon::Inbox => {
            line(&[(0.0, -0.95), (0.0, 0.28)]);
            line(&[(-0.42, -0.14), (0.0, 0.3), (0.42, -0.14)]);
            line(&[(-0.9, 0.3), (-0.9, 0.85), (0.9, 0.85), (0.9, 0.3)]);
        }
        Icon::Folder => {
            line(&[
                (-0.95, 0.7),
                (-0.95, -0.7),
                (-0.25, -0.7),
                (0.0, -0.4),
                (0.95, -0.4),
                (0.95, 0.7),
                (-0.95, 0.7),
            ]);
        }
        Icon::Wifi => {
            p.circle_filled(at(0.0, 0.68), r * 0.17, color);
            for rad in [0.55, 1.0, 1.45] {
                arc(0.0, 0.72, rad, -0.75 * PI, -0.25 * PI);
            }
        }
        Icon::Globe => {
            arc(0.0, 0.0, 0.92, 0.0, 2.0 * PI);
            line(&[(-0.92, 0.0), (0.92, 0.0)]);
            for side in [-1.0, 1.0] {
                let bow = |i: i32| {
                    let a = PI * (i as f32 / 12.0 - 0.5);
                    (side * 0.42 * a.cos(), 0.92 * a.sin())
                };
                line(&(0..=12).map(bow).collect::<Vec<_>>());
            }
        }
        Icon::Hotspot => {
            p.circle_filled(at(0.0, -0.12), r * 0.2, color);
            line(&[(0.0, 0.1), (0.0, 0.95)]);
            for rad in [0.55, 1.0] {
                arc(0.0, -0.12, rad, -0.3 * PI, 0.3 * PI);
                arc(0.0, -0.12, rad, 0.7 * PI, 1.3 * PI);
            }
        }
        Icon::Trash => {
            line(&[(-0.8, -0.6), (0.8, -0.6)]);
            line(&[(-0.3, -0.6), (-0.3, -0.95), (0.3, -0.95), (0.3, -0.6)]);
            line(&[(-0.6, -0.6), (-0.5, 0.95), (0.5, 0.95), (0.6, -0.6)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, MouseWheelUnit, RawInput, ScrollArea, TouchPhase};

    /// Lăn chuột trên một hàng ngang nằm trong trang dọc, trả về (độ cuộn ngang, độ cuộn dọc).
    fn wheel_over_row(modifiers: Modifiers) -> (f32, f32) {
        let ctx = Context::default();
        install(&ctx);
        let mut offset = (0., 0.);
        for frame in 0..30 {
            let mut events =
                vec![Event::PointerMoved(pos2(100., 50.)), Event::ModifiersChanged(modifiers)];
            if frame == 3 {
                events.push(Event::MouseWheel {
                    unit: MouseWheelUnit::Line,
                    delta: vec2(0., -2.),
                    phase: TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers,
                });
            }
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300., 200.))),
                time: Some(f64::from(frame) / 60.),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let page = ScrollArea::vertical().show(ui, |ui| {
                    let row = ScrollArea::horizontal().show(ui, |ui| {
                        ui.allocate_exact_size(vec2(2000., 150.), Sense::hover());
                    });
                    ui.allocate_exact_size(vec2(100., 2000.), Sense::hover());
                    row.state.clamped_offset().x
                });
                offset = (page.inner, page.state.clamped_offset().y);
            });
            out.textures_delta.clear();
        }
        offset
    }

    #[test]
    fn rows_scroll_sideways_only_with_ctrl() {
        let (x, y) = wheel_over_row(Modifiers::NONE);
        assert!(x == 0. && y > 0., "{x} {y}");
        let (x, y) = wheel_over_row(Modifiers::CTRL | Modifiers::COMMAND);
        assert!(x > 0. && y == 0., "{x} {y}");
    }
}
