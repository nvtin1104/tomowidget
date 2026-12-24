//! Tai mèo gắn trên khung số. Tai và khung là một hình liền, nên nền trong, viền và phần đổ nền của
//! mẫu nào cũng chạy liền lên tai. Có thể thêm đôi mắt nhìn theo chuột.

use super::pen::{Pen, smooth};
use super::pet::Mood;
use crate::widget::Values;
use eframe::egui::{Color32, Id, Mesh, Painter, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};
use std::f32::consts::FRAC_PI_2;
use std::time::Duration;

/// Chỗ dành cho đôi mắt phía trên chữ số, chưa nhân tỉ lệ.
const EYES: f32 = 16.;
/// Nửa khoảng cách hai mắt.
const GAP: f32 = 20.;
/// Mức lệch tối đa của mắt.
const LOOK: Vec2 = vec2(5., 3.5);

/// Chiều cao tai và viền tai theo x tăng dần, gốc ở góc khung, x hướng vào giữa.
const EAR: f32 = 15.;
const OUTER: [(f32, f32); 6] =
    [(2., 13.), (6.2, -11.), (7.2, -13.4), (9.2, -14.2), (11.4, -13.2), (34., 8.)];
const INNER: [(f32, f32); 3] = [(7.5, 6.), (9.8, -8.6), (24., 6.)];

fn has_ears(v: &Values) -> bool {
    v.str("shape") == "cat"
}

fn has_eyes(v: &Values) -> bool {
    has_ears(v) && v.bool("shape_eyes")
}

pub fn face_height(v: &Values) -> f32 {
    if has_eyes(v) { EYES } else { 0. }
}

/// Phần tai nhô lên khỏi khung.
pub fn ears(v: &Values, scale: f32) -> f32 {
    if has_ears(v) { EAR * scale } else { 0. }
}

/// Vẽ nền khung có tai theo màu, độ mờ và viền của mẫu. Trả về `false` khi là khung thường.
pub fn body(p: &Painter, v: &Values, panel: Rect, k: f32, radius: f32) -> bool {
    let back = v.color("window.background").gamma_multiply(v.f32("window.opacity"));
    if !fill(p, v, panel, k, radius, back) {
        return false;
    }
    let shape = Outline::new(panel, k, radius);
    for right in [false, true] {
        let (top, bottom) = shape.inner_ear(right);
        region(p, &top, &bottom, v.color("accent").gamma_multiply(0.3));
    }
    if v.bool("window.border") {
        // Bề dày tròn pixel và nằm trọn trong khung để mép cửa sổ không cắt mất.
        let dpi = p.pixels_per_point();
        let width = dpi.round().max(1.) / dpi;
        let shape = Outline::new(panel.shrink(width / 2.), k, radius - width / 2.);
        let (mut line, bottom) = shape.sides();
        line.extend(bottom.into_iter().rev());
        let color = v.color("window.edge").gamma_multiply(0.32);
        p.add(Shape::closed_line(line, Stroke::new(width, color)));
    }
    true
}

/// Tô cả khung lẫn tai một màu. Trả về `false` khi là khung thường.
pub fn fill(p: &Painter, v: &Values, panel: Rect, k: f32, radius: f32, color: Color32) -> bool {
    if !has_ears(v) {
        return false;
    }
    let (top, bottom) = Outline::new(panel, k, radius).sides();
    region(p, &top, &bottom, color);
    true
}

/// Hình khung bo góc liền với hai tai.
struct Outline {
    panel: Rect,
    k: f32,
    radius: f32,
}

impl Outline {
    fn new(panel: Rect, k: f32, radius: f32) -> Self {
        let most = panel.width().min(panel.height()) / 2.;
        Self { panel, k, radius: radius.clamp(0., most.max(0.)) }
    }

    /// Độ lõm của góc bo tại `x`, tính từ mép trên hoặc mép dưới.
    fn corner(&self, x: f32) -> f32 {
        let inset = self.radius - (x - self.panel.left()).min(self.panel.right() - x);
        if inset <= 0. {
            return 0.;
        }
        self.radius - (self.radius * self.radius - inset * inset).max(0.).sqrt()
    }

    /// Đưa đường của tai ra tọa độ thật, luôn theo x tăng dần.
    fn ear(&self, points: &[(f32, f32)], right: bool) -> Vec<Pos2> {
        // Góc bo càng lớn thì tai càng lùi vào, để chân tai luôn nằm trong khung.
        let shift = self.radius * 0.3;
        let at = |&(x, y): &(f32, f32)| {
            let (x, y) = (shift + x * self.k, self.panel.top() + y * self.k);
            pos2(if right { self.panel.right() - x } else { self.panel.left() + x }, y)
        };
        if right { points.iter().rev().map(at).collect() } else { points.iter().map(at).collect() }
    }

    /// Mép trên (gồm tai) và mép dưới, cùng dãy x.
    fn sides(&self) -> (Vec<Pos2>, Vec<Pos2>) {
        const STEPS: usize = 14;
        let ears = [self.ear(&OUTER, false), self.ear(&OUTER, true)];
        let mut xs: Vec<f32> = ears.iter().flatten().map(|at| at.x).collect();
        for i in 0..=STEPS {
            let x = self.radius * (1. - (FRAC_PI_2 * i as f32 / STEPS as f32).cos());
            xs.extend([self.panel.left() + x, self.panel.right() - x]);
        }
        let panel_top = |x: f32| self.panel.top() + self.corner(x);
        // Thêm đúng chỗ tai gặp khung để chân tai không bị vát.
        for ear in &ears {
            xs.extend(crossings(ear, panel_top));
        }
        xs.sort_by(f32::total_cmp);
        xs.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        let top = |x: f32| ears.iter().filter_map(|e| height(e, x)).fold(panel_top(x), f32::min);
        let bottom = |x: f32| self.panel.bottom() - self.corner(x);
        (
            xs.iter().map(|&x| pos2(x, top(x))).collect(),
            xs.iter().map(|&x| pos2(x, bottom(x))).collect(),
        )
    }

    /// Lòng tai, phần nằm trên mép khung.
    fn inner_ear(&self, right: bool) -> (Vec<Pos2>, Vec<Pos2>) {
        let ear = self.ear(&INNER, right);
        let edge = |x: f32| self.panel.top() + self.corner(x);
        let mut xs: Vec<f32> = ear.iter().map(|at| at.x).collect();
        xs.extend(crossings(&ear, edge));
        xs.retain(|&x| height(&ear, x).is_some_and(|y| y <= edge(x) + 0.01));
        xs.sort_by(f32::total_cmp);
        (
            xs.iter().map(|&x| pos2(x, height(&ear, x).unwrap_or(edge(x)))).collect(),
            xs.iter().map(|&x| pos2(x, edge(x))).collect(),
        )
    }
}

/// Độ cao của đường gấp khúc tại `x`, `None` nếu ở ngoài đường.
fn height(line: &[Pos2], x: f32) -> Option<f32> {
    line.windows(2).find(|s| (s[0].x..=s[1].x).contains(&x)).map(|s| {
        let t = (x - s[0].x) / (s[1].x - s[0].x).max(1e-6);
        s[0].y + (s[1].y - s[0].y) * t
    })
}

/// Các x mà đường gấp khúc cắt `edge`.
fn crossings(line: &[Pos2], edge: impl Fn(f32) -> f32) -> Vec<f32> {
    let above = |at: Pos2| at.y < edge(at.x);
    line.windows(2)
        .filter(|s| above(s[0]) != above(s[1]))
        .map(|s| {
            let (mut a, mut b) = (s[0], s[1]);
            for _ in 0..16 {
                let mid = a + (b - a) / 2.;
                if above(mid) == above(a) { a = mid } else { b = mid }
            }
            a.x
        })
        .collect()
}

/// Tô vùng giữa hai đường có cùng số điểm. egui chỉ tô đúng hình lồi, còn ghép nhiều hình thì nền
/// trong bị đậm lên ở chỗ chồng nhau, nên tự dựng lưới và làm mịn mép.
fn region(p: &Painter, top: &[Pos2], bottom: &[Pos2], color: Color32) {
    let n = top.len();
    if n < 2 || color == Color32::TRANSPARENT {
        return;
    }
    let mut ring: Vec<Pos2> = top.to_vec();
    ring.extend(bottom.iter().rev());
    let half = 0.5 / p.pixels_per_point();
    let count = ring.len();
    let mut mesh = Mesh::default();
    for i in 0..count {
        // Hai điểm trùng nhau ở đầu mút thì lấy điểm kế tiếp.
        let near = |step: usize| {
            (1..count)
                .map(|j| ring[(i + j * step) % count])
                .find(|q| (*q - ring[i]).length() > 1e-3)
                .unwrap_or(ring[i])
        };
        let (before, after) = ((ring[i] - near(count - 1)), (near(1) - ring[i]));
        let normal = |d: Vec2| vec2(d.y, -d.x).normalized();
        let (a, b) = (normal(before), normal(after));
        let sum = a + b;
        // Kéo dài ở góc nhọn để mép dày đều, có giới hạn.
        let out = sum * (2. / sum.length_sq().max(0.8)).min(2.) * half;
        mesh.colored_vertex(ring[i] - out, color);
        mesh.colored_vertex(ring[i] + out, Color32::TRANSPARENT);
    }
    let id = |i: usize| (i % count) as u32 * 2;
    for i in 0..count {
        mesh.add_triangle(id(i), id(i) + 1, id(i + 1));
        mesh.add_triangle(id(i) + 1, id(i + 1) + 1, id(i + 1));
    }
    for i in 0..n - 1 {
        let (a, b) = (id(i), id(i + 1));
        let (c, d) = (id(count - 2 - i), id(count - 1 - i));
        mesh.add_triangle(a, b, c);
        mesh.add_triangle(a, c, d);
    }
    p.add(mesh);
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
    if !has_ears(v) {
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

    /// Chân tai nằm trong khung và hình không tràn ra ngoài ở mọi góc bo.
    #[test]
    fn ears_grow_out_of_the_frame_at_every_radius() {
        let panel = Rect::from_min_size(pos2(10., 40.), vec2(172., 66.));
        for radius in [0., 4., 8., 14., 24., 40.] {
            for k in [0.5, 1., 1.5] {
                let (top, bottom) = Outline::new(panel, k, radius).sides();
                assert_eq!(top.len(), bottom.len());
                assert!(top.windows(2).all(|s| s[0].x < s[1].x));
                let tip = top.iter().map(|at| at.y).fold(f32::INFINITY, f32::min);
                assert!(tip < panel.top() - 13. * k && tip >= panel.top() - EAR * k);
                for (a, b) in top.iter().zip(&bottom) {
                    assert!(a.x >= panel.left() - 0.01 && a.x <= panel.right() + 0.01);
                    assert!(a.y <= b.y + 0.01 && b.y <= panel.bottom() + 0.01, "{radius} {k}");
                }
                // Đối xứng và phẳng ở giữa.
                assert!((top[0].y - top[top.len() - 1].y).abs() < 0.01);
                assert!(top.iter().any(|at| at.y == panel.top()));
            }
        }
    }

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
