//! Khung số mọc thêm tai: một mảng phẳng cùng màu nền, không viền. Có thể thêm đôi mắt nhìn theo
//! chuột.

use super::pen::{Pen, smooth};
use super::pet::Mood;
use crate::widget::Values;
use eframe::egui::{Color32, Id, Painter, Pos2, Rect, Stroke, Ui, Vec2, pos2, vec2};
use std::f32::consts::TAU;
use std::time::Duration;

/// Chỗ dành cho đôi mắt phía trên chữ số, chưa nhân tỉ lệ.
const EYES: f32 = 16.;
/// Nửa khoảng cách hai mắt.
const GAP: f32 = 20.;
/// Mức lệch tối đa của mắt.
const LOOK: Vec2 = vec2(5., 3.5);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Cat,
    Rabbit,
    Bear,
}

fn kind(v: &Values) -> Option<Kind> {
    Some(match v.str("shape") {
        "cat" => Kind::Cat,
        "rabbit" => Kind::Rabbit,
        "bear" => Kind::Bear,
        _ => return None,
    })
}

fn has_eyes(v: &Values) -> bool {
    kind(v).is_some() && v.bool("shape_eyes")
}

pub fn face_height(v: &Values) -> f32 {
    if has_eyes(v) { EYES } else { 0. }
}

/// Phần tai nhô lên khỏi khung.
pub fn ears(v: &Values, scale: f32) -> f32 {
    scale
        * match kind(v) {
            None => 0.,
            Some(Kind::Cat) => 15.,
            Some(Kind::Rabbit) => 27.,
            Some(Kind::Bear) => 10.,
        }
}

/// Vẽ tai và nền khung. Trả về `false` khi là khung thường.
pub fn body(p: &Painter, v: &Values, panel: Rect, k: f32, radius: f32) -> bool {
    let Some(kind) = kind(v) else { return false };
    let fill = v.color("window.background");
    let inside = fill.lerp_to_gamma(v.color("digits"), 0.14);
    // Góc bo càng lớn thì tai càng lùi vào, để chân tai luôn nằm trong khung.
    let shift = radius / k * 0.3;
    for flip in [1., -1.] {
        let corner = if flip > 0. { panel.left_top() } else { panel.right_top() };
        // Gốc ở góc khung, x hướng vào giữa. Chân tai chìm trong khung rồi bị nền phủ lên.
        let ear = Pen { p, origin: corner, k, flip }.moved(shift, 0.);
        let none = Stroke::NONE;
        match kind {
            Kind::Cat => {
                let tip = [(2., 13.), (6.2, -11.), (7.2, -13.4), (9.2, -14.2), (11.4, -13.2)];
                ear.fill(tip.into_iter().chain([(34., 8.)]), fill, none);
                ear.fill([(7.5, 6.), (9.8, -8.6), (24., 6.)], inside, none);
            }
            Kind::Rabbit => {
                ear.fill(oval((20., -5.), (7.5, 21.)), fill, none);
                ear.fill(oval((20., -5.), (3.6, 15.5)), inside, none);
            }
            Kind::Bear => {
                ear.fill(oval((13., 1.), (10.5, 10.5)), fill, none);
                ear.fill(oval((13., 1.), (5.8, 5.8)), inside, none);
            }
        }
    }
    p.rect_filled(panel, radius, fill);
    true
}

/// Elip hơi nghiêng ra ngoài.
fn oval(c: (f32, f32), r: (f32, f32)) -> impl Iterator<Item = (f32, f32)> {
    let (sin, cos) = (-0.14f32).sin_cos();
    (0..36).map(move |i| {
        let a = TAU * i as f32 / 36.;
        let (x, y) = (r.0 * a.cos(), r.1 * a.sin());
        (c.0 + x * cos - y * sin, c.1 + x * sin + y * cos)
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Eyes {
    /// Mức mở, 1 là mở hẳn.
    Open(f32),
    Closed,
    Happy,
}

/// Hướng nhìn từ `eye`, độ dài luôn dưới 1. Càng xa càng liếc nhiều.
fn gaze(eye: Pos2, target: Pos2, k: f32) -> Vec2 {
    let to = (target - eye) / k;
    to / (to.length() + 45.)
}

fn between(panel: Rect, k: f32) -> Pos2 {
    pos2(panel.center().x, panel.top() + 16. * k)
}

/// Vẽ mắt nếu có và trả về các vùng tai nhận chuột.
pub fn show(ui: &Ui, v: &Values, panel: Rect, mood: Mood, pointer: Option<Pos2>) -> Vec<Rect> {
    if kind(v).is_none() {
        return vec![];
    }
    let k = v.f32("scale");
    if has_eyes(v) {
        live_eyes(ui, v, panel, k, mood, pointer);
    }
    let size = vec2(40. * k, ears(v, k));
    let left = Rect::from_min_size(panel.left_top() - vec2(0., size.y), size);
    vec![left, left.translate(vec2(panel.width() - size.x, 0.))]
}

fn live_eyes(ui: &Ui, v: &Values, panel: Rect, k: f32, mood: Mood, pointer: Option<Pos2>) {
    let id = Id::unique((ui.ctx().viewport_id(), "gaze"));
    let time = ui.input(|i| i.time);
    let (mut look, before): (Vec2, f64) = ui.data(|d| d.get_temp(id)).unwrap_or((Vec2::ZERO, time));
    // Mắt đuổi theo chuột chứ không nhảy tới ngay.
    let ease = 1. - (-(time - before).clamp(0., 0.12) as f32 * 14.).exp();
    let goal = pointer.map_or(Vec2::ZERO, |at| gaze(between(panel, k), at, k));
    let moving = (goal - look).length() > 0.01;
    look += (goal - look) * ease;
    ui.data_mut(|d| d.insert_temp(id, (look, time)));

    let blink = (time % 4.3) as f32;
    let state = match mood {
        Mood::Paused => Eyes::Closed,
        Mood::Ringing => Eyes::Happy,
        // Khép rồi mở trong 0,2 giây.
        _ if blink < 0.2 => Eyes::Open((blink / 0.1 - 1.).abs()),
        _ => Eyes::Open(1.),
    };
    eyes(ui.painter(), panel, k, state, look, v.color("digits"));
    let wait = if moving || blink < 0.25 {
        33
    } else {
        // Dậy đúng lúc chớp mắt; giữa chừng chỉ cần xem chuột có di không.
        ((4.3 - blink) * 1000.).clamp(16., 100.) as u64
    };
    ui.ctx().request_repaint_after(Duration::from_millis(wait));
}

/// Mắt nhìn thẳng cho ảnh mẫu.
pub fn sample(p: &Painter, v: &Values, panel: Rect, k: f32) {
    if has_eyes(v) {
        eyes(p, panel, k, Eyes::Open(1.), Vec2::ZERO, v.color("digits"));
    }
}

fn eyes(p: &Painter, panel: Rect, k: f32, state: Eyes, look: Vec2, ink: Color32) {
    let mid = Pen { p, origin: between(panel, k), k, flip: 1. };
    for x in [-GAP, GAP] {
        match state {
            Eyes::Open(open) => {
                let eye = mid.moved(x + look.x * LOOK.x, look.y * LOOK.y);
                eye.dot((0., 0.), (3., (4. * open).max(0.7)), ink);
            }
            Eyes::Closed => {
                mid.line(&smooth(&[(x - 4., -0.5), (x, 1.6), (x + 4., -0.5)]), 1.6, ink)
            }
            Eyes::Happy => mid.line(&smooth(&[(x - 4., 1.5), (x, -2.), (x + 4., 1.5)]), 1.8, ink),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eyes_turn_towards_the_pointer() {
        let eye = pos2(50., 20.);
        for (dx, dy) in [(900., 0.), (-900., 0.), (0., 700.), (-300., -400.), (4., 3.)] {
            let to = vec2(dx, dy);
            let look = gaze(eye, eye + to, 1.5);
            assert!(look.length() < 1.);
            assert!(look.normalized().dot(to.normalized()) > 0.999);
        }
        assert_eq!(gaze(eye, eye, 1.), Vec2::ZERO);
    }
}
