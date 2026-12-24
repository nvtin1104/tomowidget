//! Khung số mang hình con vật: tai nhô lên trên, khuôn mặt ở nửa trên, mắt nhìn theo chuột.

use super::pen::{DARK, PINK, Pen, darker, lighter};
use super::pet::Mood;
use crate::widget::Values;
use eframe::egui::{Color32, Id, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use std::f32::consts::{PI, TAU};
use std::time::Duration;

/// Chiều cao khuôn mặt, chưa nhân tỉ lệ.
const FACE: f32 = 40.;
/// Nửa khoảng cách hai mắt.
const GAP: f32 = 27.;
/// Mức lệch tối đa của tròng mắt.
const LOOK: Vec2 = vec2(4.2, 3.8);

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

pub fn face_height(v: &Values) -> f32 {
    kind(v).map_or(0., |_| FACE)
}

/// Phần tai nhô lên khỏi khung.
pub fn ears(v: &Values, scale: f32) -> f32 {
    scale
        * match kind(v) {
            None => 0.,
            Some(Kind::Cat) => 21.,
            Some(Kind::Rabbit) => 37.,
            Some(Kind::Bear) => 14.,
        }
}

/// Góc bo của khung. Đầu con vật không thể vuông.
pub fn radius(v: &Values, scale: f32) -> f32 {
    let own = v.f32("window.radius");
    if kind(v).is_some() { own.max(20. * scale) } else { own }
}

fn pen(p: &Painter, at: Pos2, k: f32, flip: f32) -> Pen<'_> {
    Pen { p, origin: at, k, flip }
}

/// Vẽ tai và nền khung. Trả về `false` khi là khung thường.
pub fn body(p: &Painter, v: &Values, panel: Rect, k: f32, radius: f32) -> bool {
    let Some(kind) = kind(v) else { return false };
    let (fur, ink) = (v.color("window.background"), v.color("digits"));
    let line = Stroke::new(1.8 * k, ink);
    for flip in [1., -1.] {
        let corner = if flip > 0. { panel.left_top() } else { panel.right_top() };
        // Gốc ở góc khung, x hướng vào giữa. Chân tai chìm trong khung rồi bị nền phủ lên.
        let ear = pen(p, corner, k, flip);
        match kind {
            Kind::Cat => {
                // Đỉnh tai bo tròn nhẹ.
                let outer = [(5., 16.), (9.5, -16.), (11., -18.6), (13.6, -18.4), (44., 8.)];
                ear.fill(outer, fur, line);
                ear.fill([(12., 6.), (14., -11.5), (34., 6.)], PINK, Stroke::NONE);
            }
            Kind::Rabbit => {
                let turned = |c: (f32, f32), r: (f32, f32)| {
                    (0..36).map(move |i| {
                        let a = TAU * i as f32 / 36.;
                        let (x, y) = (r.0 * a.cos(), r.1 * a.sin());
                        let (sin, cos) = (-0.16f32).sin_cos();
                        (c.0 + x * cos - y * sin, c.1 + x * sin + y * cos)
                    })
                };
                ear.fill(turned((34., -10.), (10., 25.)), fur, line);
                ear.fill(turned((34., -9.), (5., 18.)), PINK, Stroke::NONE);
            }
            Kind::Bear => {
                ear.fill(circle((19., 1.), 13.5), fur, line);
                ear.fill(circle((19., 1.), 7.5), lighter(fur, 0.4), Stroke::NONE);
            }
        }
    }
    p.rect(panel, radius, fur, line, StrokeKind::Inside);
    true
}

fn circle(c: (f32, f32), r: f32) -> impl Iterator<Item = (f32, f32)> {
    (0..32).map(move |i| {
        let a = TAU * i as f32 / 32.;
        (c.0 + r * a.cos(), c.1 + r * a.sin())
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Eyes {
    /// Mức mở, 1 là mở hẳn.
    Open(f32),
    Closed,
    Happy,
}

/// Hướng nhìn của một mắt, mỗi trục trong khoảng -1..1. Càng xa càng liếc nhiều.
fn gaze(eye: Pos2, target: Pos2, k: f32) -> Vec2 {
    let to = (target - eye) / k;
    to / (to.length() + 45.)
}

fn eye_at(panel: Rect, k: f32, side: f32) -> Pos2 {
    pos2(panel.center().x + side * GAP * k, panel.top() + 23. * k)
}

/// Vẽ khuôn mặt và trả về các vùng tai nhận chuột.
pub fn show(ui: &Ui, v: &Values, panel: Rect, mood: Mood, pointer: Option<Pos2>) -> Vec<Rect> {
    let Some(kind) = kind(v) else { return vec![] };
    let k = v.f32("scale");
    let id = Id::unique((ui.ctx().viewport_id(), "gaze"));
    let time = ui.input(|i| i.time);
    let (mut looks, before): ([Vec2; 2], f64) =
        ui.data(|d| d.get_temp(id)).unwrap_or(([Vec2::ZERO; 2], time));
    // Mắt đuổi theo chuột chứ không nhảy tới ngay.
    let ease = 1. - (-(time - before).clamp(0., 0.12) as f32 * 14.).exp();
    let mut moving = false;
    for (look, side) in looks.iter_mut().zip([-1., 1.]) {
        let goal = pointer.map_or(Vec2::ZERO, |at| gaze(eye_at(panel, k, side), at, k));
        moving |= (goal - *look).length() > 0.01;
        *look += (goal - *look) * ease;
    }
    ui.data_mut(|d| d.insert_temp(id, (looks, time)));

    let blink = (time % 4.3) as f32;
    let eyes = match mood {
        Mood::Paused => Eyes::Closed,
        Mood::Ringing => Eyes::Happy,
        // Khép rồi mở trong 0,2 giây.
        _ if blink < 0.2 => Eyes::Open((blink / 0.1 - 1.).abs()),
        _ => Eyes::Open(1.),
    };
    let ringing = mood == Mood::Ringing;
    face(ui.painter(), v, kind, panel, k, eyes, looks, ringing);
    let wait = if moving || blink < 0.25 {
        33
    } else {
        // Dậy đúng lúc chớp mắt; giữa chừng chỉ cần xem chuột có di không.
        ((4.3 - blink) * 1000.).clamp(16., 100.) as u64
    };
    ui.ctx().request_repaint_after(Duration::from_millis(wait));

    let size = vec2(46. * k, ears(v, k));
    let left = Rect::from_min_size(panel.left_top() - vec2(0., size.y), size);
    vec![left, left.translate(vec2(panel.width() - size.x, 0.))]
}

/// Khuôn mặt nhìn thẳng cho ảnh mẫu.
pub fn sample(p: &Painter, v: &Values, panel: Rect, k: f32) {
    if let Some(kind) = kind(v) {
        face(p, v, kind, panel, k, Eyes::Open(1.), [Vec2::ZERO; 2], false);
    }
}

#[allow(clippy::too_many_arguments)]
fn face(
    p: &Painter,
    v: &Values,
    kind: Kind,
    panel: Rect,
    k: f32,
    eyes: Eyes,
    looks: [Vec2; 2],
    talk: bool,
) {
    let (fur, ink, iris) = (v.color("window.background"), v.color("digits"), v.color("accent"));
    let mid = pen(p, pos2(panel.center().x, panel.top()), k, 1.);
    match kind {
        Kind::Cat => {
            let stripe = darker(fur, 0.3);
            for (x, y) in [(-8., 9.), (0., 11.5), (8., 9.)] {
                mid.line(&[(x, 4.6), (x * 0.85, y)], 2.6, stripe);
            }
        }
        Kind::Bear => mid.dot((0., 32.5), (13., 8.5), lighter(fur, 0.45)),
        Kind::Rabbit => {}
    }
    for (side, look) in [-1., 1.].into_iter().zip(looks) {
        let at = pen(p, eye_at(panel, k, side), k, 1.);
        eye(at, eyes, look, ink, iris);
        mid.dot((side * (GAP + 14.), 33.), (5., 3.), PINK.gamma_multiply(0.75));
        if kind != Kind::Bear {
            // Ria mép.
            let x = side * (GAP + 22.);
            for tilt in [-1.5, 1.5] {
                mid.line(&[(x, 28. + tilt * 1.6), (x + side * 13., 27.5 + tilt * 3.4)], 1., ink);
            }
        }
    }
    let nose = if kind == Kind::Bear { ink } else { darker(PINK, 0.12) };
    mid.fill([(-3., 27.2), (3., 27.2), (0., 30.4)], nose, Stroke::new(1.4 * k, nose));
    if talk {
        let red = Color32::from_rgb(0xC9, 0x4F, 0x5C);
        mid.arc((0., 32.), (4.2, 6.), [0., PI], red, Stroke::new(1.2 * k, ink));
    } else {
        let mouth = [(-6., 32.2), (-3., 34.6), (0., 31.6), (3., 34.6), (6., 32.2)];
        mid.line(&super::pen::smooth(&mouth), 1.3, ink);
    }
}

fn eye(at: Pen<'_>, eyes: Eyes, look: Vec2, ink: Color32, iris: Color32) {
    const R: (f32, f32) = (9.4, 10.);
    match eyes {
        Eyes::Open(open) if open > 0.15 => {
            at.arc(
                (0., 0.),
                (R.0, R.1 * open),
                [0., TAU],
                Color32::WHITE,
                Stroke::new(1.5 * at.k, ink),
            );
            let c = (look.x * LOOK.x, look.y * LOOK.y * open);
            at.dot(c, (5.2, 5.6 * open), iris);
            at.dot(c, (3.3, 3.9 * open), DARK);
            at.dot((c.0 + 1.6, c.1 - 2.1 * open), (1.5, 1.6 * open), Color32::WHITE);
        }
        Eyes::Happy => {
            at.line(&super::pen::smooth(&[(-7.5, 3.), (0., -4.5), (7.5, 3.)]), 2.2, ink);
        }
        _ => at.line(&super::pen::smooth(&[(-7.5, 0.5), (0., 4.), (7.5, 0.5)]), 2., ink),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eyes_turn_towards_the_pointer_and_stay_inside() {
        let eye = pos2(50., 20.);
        for (dx, dy) in [(900., 0.), (-900., 0.), (0., 700.), (-300., -400.), (4., 3.)] {
            let to = vec2(dx, dy);
            let look = gaze(eye, eye + to, 1.5);
            assert!(look.length() < 1. && look.dot(to) > 0.);
            assert!(look.normalized().dot(to.normalized()) > 0.999);
        }
        assert_eq!(gaze(eye, eye, 1.), Vec2::ZERO);
        // Tròng mắt lệch hết cỡ vẫn nằm trong lòng trắng.
        const { assert!(LOOK.x + 5.2 <= 9.4 + 1e-3 && LOOK.y + 5.6 <= 10.) };
    }
}
