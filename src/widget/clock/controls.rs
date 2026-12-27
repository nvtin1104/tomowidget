//! Lớp nút phủ lên chữ số khi di chuột, và các hiệu ứng dùng chung cho đếm giờ và đếm ngược.

use crate::i18n::t as tr;
use crate::theme::{self, Icon};
use eframe::egui::{
    Color32, Id, Painter, Pos2, Rect, Response, Role, Sense, Stroke, Ui, Vec2, WidgetInfo, pos2,
    vec2,
};
use std::f32::consts::TAU;

const FADE: f32 = 0.18;
const RIPPLE: f32 = 0.45;
const SPIN: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Reset,
    Toggle,
    Settings,
}

/// Bộ nhớ hiệu ứng của egui dùng chung cho mọi cửa sổ, nên mã phải gồm cả cửa sổ.
fn key(ui: &Ui, name: &str) -> Id {
    Id::unique((ui.ctx().viewport_id(), name))
}

fn smooth(t: f32) -> f32 {
    t * t * (3. - 2. * t)
}

/// Mức hiện của lớp nút: 0 khi chuột ở ngoài, 1 khi đã hiện hẳn.
pub fn reveal(ui: &Ui, full: Rect) -> f32 {
    let over = ui.rect_contains_pointer(full);
    smooth(ui.ctx().animate_bool_with_time(key(ui, "reveal"), over, FADE))
}

/// Tiến độ 0..1 kể từ lúc `start` được bật, `None` khi đã xong.
fn since(ui: &Ui, id: Id, start: bool, length: f32) -> Option<f32> {
    let now = ui.input(|i| i.time);
    if start {
        ui.data_mut(|d| d.insert_temp(id, now));
    }
    let at = ui.data(|d| d.get_temp::<f64>(id))?;
    let t = (now - at) as f32 / length;
    if t >= 1. {
        ui.data_mut(|d| d.remove_temp::<f64>(id));
        return None;
    }
    ui.ctx().request_repaint();
    Some(t)
}

/// Gợn sáng lan ra từ điểm nhấn trên thân widget.
pub fn ripple(ui: &Ui, full: Rect) {
    let id = key(ui, "ripple");
    let pressed = ui
        .input(|i| i.pointer.primary_pressed().then(|| i.pointer.interact_pos()).flatten())
        .filter(|at| full.contains(*at));
    if let Some(at) = pressed {
        ui.data_mut(|d| d.insert_temp(id.with("at"), at));
    }
    let Some(t) = since(ui, id, pressed.is_some(), RIPPLE) else { return };
    let at = ui.data(|d| d.get_temp::<Pos2>(id.with("at"))).unwrap_or(full.center());
    let grow = 1. - (1. - t) * (1. - t);
    let radius = 8. + grow * full.width().max(full.height());
    let color = Color32::WHITE.gamma_multiply(0.10 * (1. - t));
    ui.painter().with_clip_rect(full.intersect(ui.clip_rect())).circle_filled(at, radius, color);
}

/// Ba nút: đặt lại, chạy hoặc dừng, cài đặt. `t` là mức hiện từ [`reveal`].
pub fn overlay(
    ui: &mut Ui,
    area: Rect,
    scale: f32,
    t: f32,
    running: bool,
    accent: Color32,
) -> Option<Press> {
    if t <= 0. {
        return None;
    }
    let mut out = None;
    let slot = |i: f32| area.center() + vec2(i * 50. * scale, 0.);

    let small = 16. * scale;
    let id = key(ui, "reset");
    let r = button(ui, id, slot(-1.), small, t, None, tr("Đặt lại"));
    if r.clicked() {
        out = Some(Press::Reset);
    }
    let turn = since(ui, id.with("spin"), r.clicked(), SPIN).map_or(0., |t| -TAU * smooth(t));
    icon(ui, &r, t, |ui, c, size| {
        theme::draw_icon_turned(ui.painter(), c, small * 0.44 * size, Icon::Reset, accent, turn);
    });

    let id = key(ui, "toggle");
    let big = 21. * scale;
    let name = if running { tr("Tạm dừng") } else { tr("Bắt đầu") };
    let r = button(ui, id, slot(0.), big, t, Some(accent), name);
    if r.clicked() {
        out = Some(Press::Toggle);
    }
    // Hai hình thu phóng ngược nhau để nút chạy biến thành nút dừng.
    let morph = smooth(ui.ctx().animate_bool_with_time(id.with("morph"), running, 0.2));
    icon(ui, &r, t, |ui, c, size| {
        for (icon, m) in [(Icon::Play, 1. - morph), (Icon::Pause, morph)] {
            if m > 0.02 {
                let color = theme::contrast(accent).gamma_multiply(m);
                let radius = big * 0.4 * size * (0.4 + 0.6 * m);
                let nudge = if matches!(icon, Icon::Play) { 0.05 * big } else { 0. };
                theme::draw_icon(ui.painter(), c + vec2(nudge, 0.), radius, icon, color);
            }
        }
    });

    let id = key(ui, "settings");
    let r = button(ui, id, slot(1.), small, t, None, tr("Cài đặt"));
    if r.clicked() {
        out = Some(Press::Settings);
    }
    icon(ui, &r, t, |ui, c, size| {
        theme::draw_icon(ui.painter(), c, small * 0.44 * size, Icon::Settings, accent);
    });
    out
}

/// Nhãn lúc hết giờ, chừa chỗ bên phải cho nút theo `t`. Trả về vùng chữ.
pub fn finished_label(
    p: &Painter,
    area: Rect,
    scale: f32,
    t: f32,
    name: String,
    [accent, muted]: [Color32; 2],
) -> Rect {
    let mut text = area.shrink2(vec2(14. * scale, 0.));
    text.max.x -= t * 42. * scale;
    let small = theme::semibold(11. * scale);
    let title = super::truncated(p, tr("Đã hết giờ").to_owned(), small, muted, text.width());
    let name = super::truncated(p, name, theme::semibold(16. * scale), accent, text.width());
    let block = vec2(title.size().x.max(name.size().x), title.size().y + name.size().y);
    let block = Rect::from_center_size(text.center(), block);
    let left = |width: f32| block.center().x - width / 2.;
    let split = block.top() + title.size().y;
    p.galley(pos2(left(title.size().x), block.top()), title, muted);
    p.galley(pos2(left(name.size().x), split), name, accent);
    block
}

/// Màn hết giờ: nhãn là chính, bấm vào nhãn để tắt. Di chuột thì nhãn nhường chỗ cho nút chạy lại.
/// Đích cố định không chạy lại được nên nút đó là nút tắt.
pub fn finished(
    ui: &mut Ui,
    area: Rect,
    scale: f32,
    t: f32,
    fixed: bool,
    name: String,
    [accent, muted]: [Color32; 2],
) -> Option<Press> {
    let mut out = None;
    let radius = 17. * scale;
    let block = finished_label(ui.painter(), area, scale, t, name, [accent, muted]);
    let r = ui
        .interact(block, key(ui, "finished-label"), Sense::click())
        .on_hover_cursor(theme::HAND)
        .on_hover_text(tr("Tắt"));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tr("Tắt")));
    if r.clicked() {
        out = Some(Press::Reset);
    }
    if t > 0. {
        let (label, kind, press) = if fixed {
            (tr("Tắt"), Icon::Stop, Press::Reset)
        } else {
            (tr("Chạy lại"), Icon::Reset, Press::Toggle)
        };
        let at = pos2(area.right() - 14. * scale - radius, area.center().y);
        let r = button(ui, key(ui, "finished"), at, radius, t, Some(accent), label);
        if r.clicked() {
            out = Some(press);
        }
        icon(ui, &r, t, |ui, c, size| {
            theme::draw_icon(ui.painter(), c, radius * 0.44 * size, kind, theme::contrast(accent));
        });
    }
    out
}

/// Độ phóng theo di chuột và nhấn.
fn press_scale(ui: &Ui, r: &Response) -> f32 {
    let hover = ui.ctx().animate_bool_with_time(r.id.with("hover"), r.hovered(), 0.12);
    let down = r.is_pointer_button_down_on();
    let down = ui.ctx().animate_bool_with_time(r.id.with("down"), down, 0.08);
    1. + 0.1 * smooth(hover) - 0.18 * smooth(down)
}

fn lifted(r: &Response, t: f32) -> Pos2 {
    r.rect.center() + vec2(0., (1. - t) * r.rect.height() * 0.3)
}

fn icon(ui: &mut Ui, r: &Response, t: f32, draw: impl FnOnce(&Ui, Pos2, f32)) {
    let size = press_scale(ui, r) * (0.7 + 0.3 * t);
    ui.scope(|ui| {
        ui.multiply_opacity(t);
        draw(ui, lifted(r, t), size);
    });
}

/// Nền tròn của nút, kèm vòng lan ra sau khi bấm. `fill` là màu nền đặc của nút chính.
fn button(
    ui: &mut Ui,
    id: Id,
    center: Pos2,
    radius: f32,
    t: f32,
    fill: Option<Color32>,
    name: &str,
) -> Response {
    let rect = Rect::from_center_size(center, Vec2::splat(radius * 2.));
    let r = ui.interact(rect, id, Sense::click()).on_hover_cursor(theme::HAND);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let radius = radius * press_scale(ui, &r) * (0.7 + 0.3 * t);
    let c = lifted(&r, t);
    let hover = ui.ctx().animate_bool_with_time(id.with("hover"), r.hovered(), 0.12);
    let color = match fill {
        Some(fill) => fill.lerp_to_gamma(Color32::WHITE, 0.25 * hover),
        None => Color32::WHITE.gamma_multiply(0.08 + 0.12 * hover),
    };
    let ring = if r.has_focus() { Stroke::new(1., theme::overlay(150)) } else { Stroke::NONE };
    ui.painter().circle(c, radius, color.gamma_multiply(t), ring);
    if let Some(k) = since(ui, id.with("ring"), r.clicked(), RIPPLE) {
        let line = Stroke::new(2. * (1. - k), Color32::WHITE.gamma_multiply(0.6 * (1. - k) * t));
        ui.painter().circle_stroke(c, radius * (1. + 0.55 * smooth(k)), line);
    }
    r.on_hover_text(name)
}
