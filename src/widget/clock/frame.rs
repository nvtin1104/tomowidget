//! Khung động vật dùng chung cho đồng hồ, đếm giờ và đếm ngược.

mod motion;
mod tail;

use super::pen::{Pen, smooth};
use motion::{Animation, Hover, Part, Rest, Tap};

use crate::theme;
use crate::widget::{Cx, Values};
use eframe::egui::{
    Align2, Color32, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2,
    vec2,
};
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

#[derive(Clone, Copy, PartialEq)]
pub enum Mood {
    Idle,
    Running,
    Paused,
    Ringing,
    Waiting,
}

#[derive(Clone, Copy)]
struct Profile {
    height: f32,
    fold: f32,
    outer: &'static [(f32, f32)],
    inner: &'static [(f32, f32)],
}

fn profile(kind: &str) -> Option<Profile> {
    Some(match kind {
        "cat" => Profile { height: EAR, fold: 0.46, outer: &OUTER, inner: &INNER },
        "dog" => Profile {
            height: 12.,
            fold: 0.28,
            outer: &[
                (2., 14.),
                (3., -4.),
                (5., -8.),
                (9., -10.),
                (15., -11.),
                (21., -9.),
                (34., 6.),
            ],
            inner: &[(6., 6.), (7., -4.), (10., -7.), (15., -7.), (20., -4.), (26., 6.)],
        },
        "rabbit" => Profile {
            height: 32.,
            fold: 0.64,
            outer: &[
                (8., 8.),
                (9., -20.),
                (11., -27.),
                (14., -30.),
                (17., -31.),
                (20., -30.),
                (23., -27.),
                (25., -20.),
                (28., 8.),
            ],
            inner: &[
                (13., 5.),
                (14., -19.),
                (16., -24.),
                (18., -25.),
                (20., -23.),
                (21., -18.),
                (23., 5.),
            ],
        },
        "bear" => Profile {
            height: 17.,
            fold: 0.43,
            outer: &[
                (3., 9.),
                (4., -6.),
                (7., -11.),
                (12., -15.),
                (18., -16.),
                (24., -15.),
                (29., -11.),
                (32., -6.),
                (33., 9.),
            ],
            inner: &[
                (9., 5.),
                (10., -5.),
                (13., -9.),
                (18., -10.),
                (23., -9.),
                (26., -5.),
                (27., 5.),
            ],
        },
        _ => return None,
    })
}

pub fn has_ears(v: &Values) -> bool {
    profile(v.str("shape")).is_some()
}

fn has_eyes(v: &Values) -> bool {
    has_ears(v) && v.bool("shape_eyes")
}

pub fn face_height(v: &Values) -> f32 {
    if has_eyes(v) { EYES } else { 0. }
}

/// Phần tai nhô lên khỏi khung.
pub fn ears(v: &Values, scale: f32) -> f32 {
    profile(v.str("shape")).map_or(0., |a| a.height * scale)
}

pub fn extra(v: &Values, k: f32) -> Vec2 {
    let width = if v.bool("shape_tail") { tail::width(v.str("shape")) } else { 0. };
    vec2(width * k, 0.)
}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    ears: [f32; 2],
    wag: f32,
    tip: f32,
    /// Duỗi phần quặp của đuôi mèo, nảy đuôi thỏ hoặc rụt đuôi gấu.
    flex: f32,
}

/// Vẽ nền khung có tai theo màu, độ mờ và viền của mẫu. Trả về `false` khi là khung thường.
pub fn body(
    p: &Painter,
    v: &Values,
    panel: Rect,
    k: f32,
    radius: f32,
    pose: Pose,
    hits: &mut Vec<Rect>,
) -> bool {
    let Some(animal) = profile(v.str("shape")) else { return false };
    if v.bool("shape_tail") {
        tail::paint(p, v, panel, k, pose, hits);
    }
    let back = v.color("window.background").gamma_multiply(v.f32("window.opacity"));
    let shape = Outline::new(panel, k, radius, animal, pose.ears);
    let (top, bottom) = shape.sides();
    region(p, &top, &bottom, back);
    for right in [false, true] {
        let (top, bottom) = shape.inner_ear(right);
        region(p, &top, &bottom, v.color("accent").gamma_multiply(0.3));
    }
    if v.str("shape") == "dog" {
        // Tai cụp xuống hai bên, chừa phần giữa cho mắt và chữ số.
        for (side, bend) in [-1., 1.].into_iter().zip(pose.ears) {
            let ear = Pen {
                p,
                k,
                flip: -side,
                origin: pos2(
                    panel.center().x + side * (panel.width() / 2. - shape.radius * 0.3),
                    panel.top(),
                ),
            };
            let edge = |inward: bool| {
                let points = if inward {
                    [(17., -7.), (16., -2.), (14., 6.), (12., 14.), (7., 17.)]
                } else {
                    [(17., -7.), (8., -6.), (3., 0.), (2., 12.), (7., 17.)]
                };
                smooth(&points)
                    .into_iter()
                    .map(|(x, y)| {
                        let swing = bend * ((y - 2.) / 15.).clamp(0., 1.);
                        ear.at(x + 8. * swing + bend, y - 9. * swing + bend)
                    })
                    .collect::<Vec<_>>()
            };
            let ink = v.color("accent");
            let dark = ink.lerp_to_gamma(v.color("window.background"), 0.32);
            ribbon(p, &edge(side < 0.), &edge(side > 0.), |_, lower| {
                if lower == (side > 0.) { dark } else { ink }
            });
        }
    }
    if v.bool("window.border") {
        // Bề dày tròn pixel và nằm trọn trong khung để mép cửa sổ không cắt mất.
        let dpi = p.pixels_per_point();
        let width = dpi.round().max(1.) / dpi;
        let shape =
            Outline::new(panel.shrink(width / 2.), k, radius - width / 2., animal, pose.ears);
        let (mut line, bottom) = shape.sides();
        line.extend(bottom.into_iter().rev());
        let color = v.color("window.edge").gamma_multiply(0.32);
        p.add(Shape::closed_line(line, Stroke::new(width, color)));
    }
    true
}

/// Tô cả khung lẫn tai một màu. Trả về `false` khi là khung thường.
pub fn fill(
    p: &Painter,
    v: &Values,
    panel: Rect,
    k: f32,
    radius: f32,
    bend: [f32; 2],
    color: Color32,
) -> bool {
    let Some(animal) = profile(v.str("shape")) else { return false };
    let (top, bottom) = Outline::new(panel, k, radius, animal, bend).sides();
    region(p, &top, &bottom, color);
    true
}

/// Hình khung bo góc liền với hai tai.
struct Outline {
    animal: Profile,
    bend: [f32; 2],
    panel: Rect,
    k: f32,
    radius: f32,
}

impl Outline {
    fn new(panel: Rect, k: f32, radius: f32, animal: Profile, bend: [f32; 2]) -> Self {
        let most = panel.width().min(panel.height()) / 2.;
        Self { animal, bend, panel, k, radius: radius.clamp(0., most.max(0.)) }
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
        let bend = self.bend[usize::from(right)];
        let at = |&(x, y): &(f32, f32)| {
            // Dịch nhẹ gốc, nghiêng và hạ chóp. Cả hai đường vẫn tăng theo x.
            let lift = (-y / self.animal.height).clamp(0., 1.);
            let x = x + bend * (2.5 + 2.2 * lift);
            let y = y + lift * bend.abs() * self.animal.height * self.animal.fold;
            let (x, y) = (shift + x * self.k, self.panel.top() + y * self.k);
            pos2(if right { self.panel.right() - x } else { self.panel.left() + x }, y)
        };
        if right { points.iter().rev().map(at).collect() } else { points.iter().map(at).collect() }
    }

    /// Mép trên (gồm tai) và mép dưới, cùng dãy x.
    fn sides(&self) -> (Vec<Pos2>, Vec<Pos2>) {
        const STEPS: usize = 14;
        let ears = [self.ear(self.animal.outer, false), self.ear(self.animal.outer, true)];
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
        let ear = self.ear(self.animal.inner, right);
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
    if color != Color32::TRANSPARENT {
        ribbon(p, top, bottom, |_, _| color);
    }
}

/// Hai mép của một dải cong, cho phép đổi sắc theo chiều dài và bề dày.
fn ribbon(p: &Painter, top: &[Pos2], bottom: &[Pos2], color: impl Fn(usize, bool) -> Color32) {
    let n = top.len();
    if n < 2 {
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
        mesh.colored_vertex(ring[i] - out, color(i.min(count - 1 - i), i >= n));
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

#[derive(Clone, Copy, Debug, PartialEq)]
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

#[derive(Default, Clone, Copy)]
struct Motion {
    last: f64,
    clicked: Option<(Part, f64)>,
    look: Vec2,
    hover: Hover,
    pointer: Option<Pos2>,
    rest: Rest,
}

/// Vẽ cả khung một lần, trả lại độ nghiêng hai tai cho lớp tiến trình và thao tác bấm tai.
pub fn show(ui: &Ui, cx: &mut Cx<'_>, mood: Mood) -> ([f32; 2], bool) {
    let v = cx.values;
    if !has_ears(v) {
        return ([0.; 2], false);
    }
    let kind = v.str("shape");
    let panel = ui.max_rect();
    let k = v.f32("scale");
    let id = ui.scope_id().with((ui.ctx().viewport_id(), "animal", kind));
    let now = ui.input(|i| i.time);
    let mut motion = ui
        .data(|d| d.get_temp::<Motion>(id))
        .unwrap_or_else(|| Motion { rest: Rest::new(now), ..Default::default() });
    if mood == Mood::Ringing {
        motion.rest = Rest::new(now);
    }
    let ease = 1. - (-(now - motion.last).clamp(0., 0.12) as f32 * 14.).exp();
    motion.last = now;
    let pointer = cx.pointer.or_else(|| ui.input(|i| i.pointer.latest_pos()));
    let goal = pointer.map_or(Vec2::ZERO, |at| gaze(between(panel, k), at, k));
    motion.look += (goal - motion.look) * ease;

    let face = ui.interact(panel, id.with("face"), Sense::click());
    if cx.preview && face.hovered() {
        ui.ctx().set_cursor_icon(theme::HAND);
    }
    let mut over = ui.rect_contains_pointer(panel).then_some(Part::Face);
    let mut clicked = face.clicked().then_some(Part::Face);
    let mut interact = |rect, key, part| {
        let response = ui.interact(rect, id.with(key), Sense::click()).on_hover_cursor(theme::HAND);
        if response.hovered() {
            over = Some(part);
        }
        if response.clicked() {
            clicked = Some(part);
        }
    };

    let size = vec2(40. * k, ears(v, k));
    let left = Rect::from_min_size(panel.left_top() - vec2(0., size.y), size);
    let right = left.translate(vec2(panel.width() - size.x, 0.));
    cx.hit.extend([left, right]);
    for (i, ear) in [left, right].into_iter().enumerate() {
        interact(ear, ("ear", i), Part::Ear(i));
        // Phần rủ xuống của tai chó cũng nhận vuốt, không lấn vào phần chữ số.
        if kind == "dog" {
            let shift = v.f32("window.radius").min(panel.height() / 2.) * 0.3;
            let x = if i == 0 { panel.left() + shift } else { panel.right() - shift - 20. * k };
            let flap = Rect::from_min_size(pos2(x, panel.top()), vec2(20., 18.) * k);
            interact(flap, ("flap", i), Part::Ear(i));
        }
    }

    // Đuôi di chuyển, nên dùng chính các đoạn vừa vẽ để nhận chuột.
    let tap = motion.clicked.and_then(|(part, at)| Tap::at(kind, part, (now - at) as f32));
    let time = now as f32;
    let mut anim = Animation::at(kind, time, mood, motion.hover, motion.look);
    let sleep = motion.rest.apply(kind, now, &mut anim);
    if let Some(tap) = tap {
        anim.react(kind, tap);
    }
    let start = cx.hit.len();
    body(ui.painter(), v, panel, k, v.f32("window.radius"), anim.pose, &mut cx.hit);
    for (i, hit) in cx.hit[start..].iter().enumerate() {
        interact(*hit, ("tail", i), Part::Tail);
    }
    // Mắt có thể nhìn theo chuột ngoài cửa sổ. Chỉ cử động ngay trên con vật mới
    // đánh thức nó, kể cả khi đuôi tự vẫy qua vị trí chuột đang đứng yên.
    let (local, pressed) = ui.input(|i| (i.pointer.hover_pos(), i.pointer.any_pressed()));
    if clicked.is_some() || (over.is_some() && (local != motion.pointer || pressed)) {
        motion.rest.touch(now, local.is_some_and(|p| p.x > panel.center().x));
        if sleep > 0. {
            ui.ctx().request_repaint();
        }
    }
    motion.pointer = local;
    if let Some(part) = clicked {
        motion.clicked = Some((part, now));
        ui.ctx().request_repaint();
    }
    let focus = if motion.rest.attentive(now) { over } else { None };
    motion.hover.follow(focus, ease);
    ui.data_mut(|d| d.insert_temp(id, motion));

    if has_eyes(v) {
        expression(ui.painter(), v, panel, k, time, &anim);
    }
    if sleep > 0. {
        snooze(ui.painter(), panel, k, time, sleep, v.color("accent"));
    }
    if let Some(tap) = tap {
        feedback(ui.painter(), panel, k, kind, tap, v.color("accent"));
    }
    let moving = sleep < 1.
        && (anim.moving
            || focus.is_some()
            || v.bool("shape_tail")
            || (has_eyes(v) && (goal - motion.look).length() > 0.01));
    ui.ctx().request_repaint_after(Duration::from_millis(if moving { 33 } else { 100 }));
    (anim.pose.ears, matches!(clicked, Some(Part::Ear(_))))
}

fn eye_color(v: &Values) -> Color32 {
    v.color(if v.str("face").is_empty() { "digits" } else { "hour" })
}

/// Hai chữ Z bay lần lượt giữa hai tai, kể cả khi ẩn mắt.
fn snooze(p: &Painter, panel: Rect, k: f32, time: f32, sleep: f32, color: Color32) {
    for offset in [0., 0.5] {
        let t = (time / 2.8 + offset).fract();
        let origin = panel.center_top() + vec2(21. * t - 10.5, -3.5 - 4. * t) * k;
        let pen = Pen { p, origin, k: k * (0.7 + 0.5 * t), flip: 1. };
        let fade = (t.min(1. - t) * 5.).min(1.);
        pen.line(
            &[(-3., -3.), (3., -3.), (-3., 3.), (3., 3.)],
            1.6,
            color.gamma_multiply(sleep * fade),
        );
    }
}

/// Biểu cảm lúc nghỉ, vuốt hoặc chạm, nằm trong cùng dải với mắt.
fn expression(p: &Painter, v: &Values, panel: Rect, k: f32, time: f32, anim: &Animation) {
    let ink = eye_color(v);
    eyes(p, panel, k, anim.eyes, anim.look, ink);
    let amount = anim.expression;
    if amount < 0.02 {
        return;
    }
    let mid = Pen { p, origin: between(panel, k) + anim.look * (k * 2.), k, flip: 1. };
    let color = ink.gamma_multiply(amount);
    let rose = Color32::from_rgb(243, 148, 153).gamma_multiply(amount);
    match v.str("shape") {
        "cat" => {
            let flick = (time * 10.).sin() * 1.2;
            for flip in [-1., 1.] {
                let cheek = Pen { flip, ..mid };
                for y in [-1., 1.] {
                    cheek.line(&[(29., 2. + y * 1.6), (37., 2. + y * 3. + flick)], 1.1, color);
                }
            }
        }
        "dog" => {
            let pant = (time * 13.).sin();
            mid.dot((0., 0.), (3.6, 2.3), color);
            mid.dot((0.8 * pant, 4.), (2.8, (3.7 + pant) * amount), rose);
            mid.line(&[(-4., 2.), (0., 3.), (4., 2.)], 1.2, color);
        }
        "rabbit" => {
            let nose = mid.moved(0., (time * 18.).sin() * 1.4);
            nose.dot((0., 0.), (3., 2.), rose);
            nose.line(&[(-3., 4.), (0., 2.), (3., 4.)], 1.2, color);
        }
        _ => {
            let breath = (time * 3.).sin();
            for x in [-29., 29.] {
                mid.dot((x, 4.), (4.6, 2. + 0.7 * breath), rose.gamma_multiply(0.75));
            }
            mid.dot((0., 1. + breath - 3. * anim.yawn), (4.2, 2.8), color);
            if anim.yawn > 0.02 {
                mid.dot((0., 5.), (2.8 * anim.yawn, 3.6 * anim.yawn), color);
            }
        }
    }
}

fn feedback(p: &Painter, panel: Rect, k: f32, kind: &str, tap: Tap, color: Color32) {
    let t = tap.t;
    if t <= 0. {
        return;
    }
    let side = match tap.part {
        Part::Face => return heart(p, panel, k, t, color),
        Part::Ear(0) => -1.,
        _ => 1.,
    };
    // Nằm phía trong tai vừa bấm, kể cả khi tắt mắt.
    let x = (panel.width() * 0.5 - 52. * k).max(0.) * side;
    let at = panel.center_top() + vec2(x, -(1. + 5. * t) * k);
    let pen = Pen { p, origin: at, k: k * (8. * t).min(1.), flip: 1. };
    let ink = color.gamma_multiply(((1. - t) * 3.).min(1.));
    match (kind, tap.part) {
        ("cat", Part::Ear(_)) => {
            let r = 4.6 + (t * 14.).sin();
            let edge = |side| {
                [-1_f32, -0.45, -0.22, 0., 0.22, 0.45, 1.]
                    .map(|u| pen.at(u * r, side * r * (1. - u.abs()).powi(4)))
            };
            region(p, &edge(-1.), &edge(1.), ink);
        }
        ("dog", _) => {
            heart(p, panel.translate(vec2(x, 0.)), k, t, color);
            if tap.part == Part::Tail && t > 0.18 {
                heart(
                    p,
                    panel.translate(vec2(x - 11. * k, 0.)),
                    k * 0.75,
                    (t - 0.18) / 0.82,
                    color,
                );
            }
        }
        ("rabbit", _) => {
            for dx in [-1., 0., 1.] {
                let r = 4. + (t * 14.).sin();
                pen.line(&[(dx * 2., 1.), (dx * (2. + r), -r)], 1.4, ink);
            }
        }
        ("bear", Part::Ear(_)) => pen.line(&[(-3., -3.), (3., -3.), (-3., 3.), (3., 3.)], 1.5, ink),
        _ => {
            pen.line(&[(0., -4.), (0., 0.)], 2., ink);
            pen.dot((0., 3.5), (1.2, 1.2), ink);
        }
    }
}

fn heart(p: &Painter, panel: Rect, k: f32, tap: f32, color: Color32) {
    let size = k * (tap * 7.).min(1.);
    let center = panel.center_top() - vec2(0., (1. + 5. * tap) * k);
    let curve = [(-5., -1.), (-4., -3.), (-2., -3.5), (0., -2.), (2., -3.5), (4., -3.), (5., -1.)];
    let top = smooth(&curve);
    let bottom: Vec<_> = top.iter().map(|&(x, _)| center + vec2(x, 4. - x.abs()) * size).collect();
    let top: Vec<_> = top.iter().map(|&(x, y)| center + vec2(x, y) * size).collect();
    region(p, &top, &bottom, color.gamma_multiply(((1. - tap) * 3.).min(1.)));
}

/// Ảnh thu nhỏ tập trung vào dáng con vật, chỉ chuyển động khi trỏ vào ô.
pub fn animal_sample(ui: &Ui, art: Rect, v: &Values, hover: bool) {
    let p = &ui.painter().with_clip_rect(art.intersect(ui.clip_rect()));
    let head = vec2(0., ears(v, 1.));
    let tail = extra(v, 1.);
    let size = vec2(108., 52. + face_height(v));
    // Chừa chỗ cho đuôi để ô khung thường không to vượt các ô bên cạnh.
    let k = (art.width() / (size.x + tail::width("dog")))
        .min(art.height() / (52. + EYES + head.y.max(EAR)));
    let panel = Rect::from_center_size(art.center() + (head - tail) * (0.5 * k), size * k);
    let radius = v.f32("window.radius") * k;
    let active = hover && has_ears(v);
    let time = ui.input(|i| i.time) as f32;
    let mut over = Hover::default();
    over.follow(active.then_some(Part::Face), 1.);
    let anim = Animation::at(v.str("shape"), time, Mood::Idle, over, Vec2::ZERO);
    let pose = if active {
        ui.ctx().request_repaint_after(Duration::from_millis(33));
        anim.pose
    } else {
        Pose::default()
    };
    if !body(p, v, panel, k, radius, pose, &mut vec![]) {
        let bg = v.color("window.background").gamma_multiply(v.f32("window.opacity"));
        let line = if v.bool("window.border") {
            Stroke::new(1., v.color("window.edge").gamma_multiply(0.32))
        } else {
            Stroke::NONE
        };
        p.rect(panel, radius, bg, line, StrokeKind::Inside);
    }
    if active && has_eyes(v) {
        expression(p, v, panel, k, time, &anim);
    } else {
        sample(p, v, panel, k);
    }
    let at = panel.center() + vec2(0., face_height(v) * k * 0.5);
    theme::text(
        p,
        at,
        Align2::CENTER_CENTER,
        "10:09",
        theme::digits(v.str("font"), 29. * k),
        eye_color(v),
    );
}

/// Mắt nhìn thẳng cho ảnh mẫu.
pub fn sample(p: &Painter, v: &Values, panel: Rect, k: f32) {
    if has_eyes(v) {
        eyes(p, panel, k, [Eyes::Open(1.); 2], Vec2::ZERO, eye_color(v));
    }
}

fn eyes(p: &Painter, panel: Rect, k: f32, states: [Eyes; 2], look: Vec2, ink: Color32) {
    let mid = Pen { p, origin: between(panel, k), k, flip: 1. };
    for (x, state) in [-GAP, GAP].into_iter().zip(states) {
        let eye = mid.moved(x + look.x * LOOK.x, look.y * LOOK.y);
        match state {
            Eyes::Open(open) => {
                eye.dot((0., 0.), (3., (4. * open).max(0.7)), ink);
            }
            Eyes::Closed => eye.line(&smooth(&[(-4., -0.5), (0., 1.6), (4., -0.5)]), 1.6, ink),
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
                let (top, bottom) =
                    Outline::new(panel, k, radius, profile("cat").unwrap(), [0.; 2]).sides();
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
    fn animals_share_independent_options_on_every_clock() {
        use crate::widget::{Widget, all_settings, clock::Clock};
        let ctx = eframe::egui::Context::default();
        for id in ["clock", "timer", "countdown"] {
            let widget = Clock::new(id, "");
            let groups = all_settings(&widget);
            for kind in ["none", "cat", "dog", "rabbit", "bear"] {
                for tail in [false, true] {
                    let stored = [
                        ("shape".to_owned(), kind.into()),
                        ("shape_tail".to_owned(), tail.into()),
                        ("shape_eyes".to_owned(), true.into()),
                    ]
                    .into();
                    let v = Values::resolve(&groups, &stored);
                    assert_eq!(v.str("shape"), kind);
                    let on = kind != "none";
                    let extra = widget.extra_space(&v);
                    let head = widget.headroom(&v);
                    assert_eq!(head > 0., on);
                    assert_eq!(face_height(&v) > 0., on);
                    assert_eq!(extra.x > 0., on && tail);
                    assert_eq!(extra.y, 0.);
                    let panel = Rect::from_min_size(pos2(10., 40.), vec2(172., 66.));
                    let bounds = Rect::from_min_max(panel.min - vec2(0., head), panel.max + extra);
                    let mut out = ctx.run_ui(Default::default(), |ui| {
                        assert_eq!(widget.custom_backdrop(&v), on);
                        let child = ui.new_child(eframe::egui::UiBuilder::new().max_rect(panel));
                        let mut cx = Cx {
                            values: &v,
                            editing: false,
                            preview: false,
                            hit: vec![],
                            pointer: None,
                            actions: vec![],
                        };
                        show(&child, &mut cx, Mood::Idle);
                        assert_eq!(cx.hit.len() > 2, on && tail);
                        assert!(cx.hit.iter().all(|hit| bounds.contains_rect(*hit)));
                    });
                    out.textures_delta.clear();
                    for item in out.shapes {
                        let r = item.shape.visual_bounding_rect();
                        assert!(bounds.expand(1.).contains_rect(r), "{id} {kind} {r:?} {bounds:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn motion_fits_the_smallest_panel_even_at_full_swing() {
        use crate::widget::{all_settings, clock::Clock};
        let groups = all_settings(&Clock::new("timer", ""));
        let ctx = eframe::egui::Context::default();
        let mut v = Values::resolve(&groups, &Default::default());
        v.set("shape_tail", true);
        for kind in ["cat", "dog", "rabbit", "bear"] {
            v.set("shape", kind);
            let animal = profile(kind).unwrap();
            for k in [0.7, 1., 2.5] {
                let panel = Rect::from_min_size(pos2(20., 100.), vec2(140., 50.) * k);
                let bounds =
                    Rect::from_min_max(panel.min - vec2(0., ears(&v, k)), panel.max + extra(&v, k));
                for bend in [-0.3, 0., 0.5, 1.] {
                    let shape = Outline::new(panel, k, 40., animal, [bend; 2]);
                    for points in [animal.outer, animal.inner] {
                        let ear = shape.ear(points, false);
                        assert!(ear.windows(2).all(|w| w[0].x < w[1].x), "{kind} {bend}");
                    }
                }
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    for i in -10..=10 {
                        let swing = i as f32 / 10.;
                        let pose =
                            Pose { ears: [1., -0.3], wag: swing, tip: swing, flex: swing.abs() };
                        let mut hits = vec![];
                        body(ui.painter(), &v, panel, k, 40., pose, &mut hits);
                        assert!(hits.iter().all(|r| r.is_positive() && bounds.contains_rect(*r)));
                    }
                });
                out.textures_delta.clear();
                for item in out.shapes {
                    let r = item.shape.visual_bounding_rect();
                    assert!(bounds.expand(1.).contains_rect(r), "{kind} {k} {r:?} {bounds:?}");
                }
            }
        }
    }

    #[test]
    fn preview_and_desktop_distinguish_face_ears_and_moving_tail_even_without_eyes() {
        use crate::widget::{all_settings, clock::Clock};
        use eframe::egui::{Context, Event, PointerButton, RawInput, UiBuilder};
        let ctx = Context::default();
        let groups = all_settings(&Clock::new("clock", ""));
        let mut values = Values::resolve(&groups, &Default::default());
        values.set("shape_tail", true);
        values.set("shape_eyes", false);
        let panel = Rect::from_min_size(pos2(20., 40.), vec2(172., 66.));
        let draw = |values: &Values, preview, time, events| {
            let input = RawInput { time: Some(time), events, ..Default::default() };
            let mut cx =
                Cx { values, editing: false, preview, hit: vec![], pointer: None, actions: vec![] };
            let mut ear = false;
            let mut out = ctx.run_ui(input, |ui| {
                if !preview {
                    ui.interact(ui.max_rect(), ui.scope_id().with("widget-drag"), Sense::DRAG);
                }
                let child = ui.new_child(UiBuilder::new().max_rect(panel));
                ear = show(&child, &mut cx, Mood::Idle).1;
            });
            out.textures_delta.clear();
            assert!(cx.actions.is_empty());
            let mark = out.shapes.iter().find_map(|item| {
                let r = item.shape.visual_bounding_rect();
                (r.width() < 16.
                    && r.center().y <= panel.top() + 3.
                    && (r.center().x - panel.center().x).abs() < 48.)
                    .then_some(r.center().x)
            });
            (ear, mark)
        };
        let mut at = 0.;
        for (kind, preview) in ["cat", "dog", "rabbit", "bear"]
            .into_iter()
            .flat_map(|kind| [(kind, true), (kind, false)])
        {
            values.set("shape", kind);
            draw(&values, preview, at, vec![]);
            let ear_y = if kind == "dog" { 8. } else { -6. };
            let y = if matches!(kind, "cat" | "dog") { 7. } else { 0. };
            for (pos, part, side) in [
                (panel.center(), Part::Face, 0.),
                (panel.left_top() + vec2(14., ear_y), Part::Ear(0), -1.),
                (panel.right_top() + vec2(-14., ear_y), Part::Ear(1), 1.),
                (panel.right_center() + vec2(4., y), Part::Tail, 1.),
            ] {
                at += 0.25;
                for pressed in [true, false] {
                    let click = Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    };
                    at += 0.03;
                    let (ear, _) =
                        draw(&values, preview, at, vec![Event::PointerMoved(pos), click]);
                    assert_eq!(ear, !pressed && matches!(part, Part::Ear(_)), "{kind} {part:?}");
                }
                let (_, mark) = draw(&values, preview, at + 0.16, vec![]);
                let expected = panel.center().x + side * 34.;
                assert!(
                    mark.is_some_and(|x| (x - expected).abs() < 6.),
                    "{kind} {part:?} {mark:?}"
                );
            }
            at += 1.4;
            assert!(draw(&values, preview, at, vec![Event::PointerGone]).1.is_none());
        }
    }

    #[test]
    fn only_the_animal_under_a_moving_pointer_wakes_up() {
        use crate::widget::{all_settings, clock::Clock};
        use eframe::egui::{Context, Event, RawInput, UiBuilder};
        let ctx = Context::default();
        let groups = all_settings(&Clock::new("clock", ""));
        let mut values = Values::resolve(&groups, &Default::default());
        values.set("shape", "cat");
        values.set("shape_tail", true);
        values.set("shape_eyes", false);
        let panel = Rect::from_min_size(pos2(20., 40.), vec2(172., 66.));
        let panels = [panel, panel.translate(vec2(260., 0.))];
        let sleeping = |now, pointer, mood| {
            let input = RawInput {
                time: Some(now),
                events: vec![Event::PointerMoved(pointer)],
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                for (i, rect) in panels.into_iter().enumerate() {
                    let child = ui.new_child(UiBuilder::new().id_salt(i).max_rect(rect));
                    let mut cx = Cx {
                        values: &values,
                        editing: false,
                        preview: i == 1,
                        hit: vec![],
                        pointer: Some(pointer),
                        actions: vec![],
                    };
                    show(&child, &mut cx, if i == 0 { mood } else { Mood::Idle });
                    assert!(cx.actions.is_empty());
                }
            });
            out.textures_delta.clear();
            // Chữ Z nằm giữa hai tai, độc lập với tùy chọn hiện mắt.
            panels.map(|rect| {
                out.shapes.iter().any(|s| {
                    let pos = s.shape.visual_bounding_rect().center();
                    pos.y < rect.top() && (pos.x - rect.center().x).abs() < 16.
                })
            })
        };
        let parked = panel.center();
        let outside = pos2(250., 210.);
        assert_eq!(sleeping(80., parked, Mood::Idle), [false; 2]);
        assert_eq!(sleeping(112., parked, Mood::Idle), [true; 2]);
        assert_eq!(sleeping(113., parked, Mood::Idle), [true; 2]);
        assert_eq!(sleeping(114., outside, Mood::Idle), [true; 2]);
        assert_eq!(sleeping(115., outside + Vec2::X, Mood::Idle), [true; 2]);
        for (i, pos) in
            [parked, panel.left_top() + vec2(14., -5.), panel.right_center() + vec2(4., 7.)]
                .into_iter()
                .enumerate()
        {
            let now = 116. + 35. * i as f64;
            sleeping(now, pos, Mood::Idle);
            assert_eq!(sleeping(now + 0.4, pos, Mood::Idle), [false, true]);
            assert_eq!(sleeping(now + 33., outside, Mood::Idle), [true; 2]);
        }
        let preview = panels[1].center();
        sleeping(220., preview, Mood::Idle);
        assert_eq!(sleeping(221., preview, Mood::Idle), [true, false]);
        assert_eq!(sleeping(260., outside, Mood::Ringing), [false, true]);
        assert_eq!(sleeping(261., outside, Mood::Idle), [false, true]);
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
