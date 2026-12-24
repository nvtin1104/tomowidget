//! Nhân vật đi lại trên mép trên của đếm giờ và đếm ngược.
//!
//! [`Pet`] chỉ lo chuyển động, không biết gì về egui. Phần vẽ là hàm của tư thế và thời gian, tính
//! theo đơn vị riêng: gốc ở chỗ chân chạm mép khung, y âm là lên trên, mặt quay sang phải.

use crate::i18n::t as tr;
use crate::theme;
use crate::widget::Values;
use eframe::egui::{
    Color32, Id, Painter, Pos2, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
    pos2, vec2,
};
use std::f32::consts::{PI, TAU};
use std::time::Duration;

/// Chiều cao dải phía trên khung, đủ cho tai và cú nhảy.
const HEIGHT: f32 = 50.;
/// Nửa bề ngang của nhân vật.
const HALF: f32 = 15.;
const HAPPY: f32 = 1.5;
const SKIN: Color32 = Color32::from_rgb(0xFF, 0xE2, 0xCF);
const PINK: Color32 = Color32::from_rgb(0xF5, 0x9A, 0xA8);
const DARK: Color32 = Color32::from_rgb(0x3A, 0x2C, 0x35);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Cat,
    Girl,
    Boy,
    CatGirl,
}

impl Kind {
    fn read(name: &str) -> Option<Self> {
        Some(match name {
            "cat" => Self::Cat,
            "girl" => Self::Girl,
            "boy" => Self::Boy,
            "catgirl" => Self::CatGirl,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mood {
    Idle,
    Running,
    Paused,
    /// Hết giờ và đang kêu.
    Ringing,
    /// Hết giờ đã lâu, chuông tự tắt.
    Waiting,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Walk,
    Stand,
    Sit,
    Sleep,
    Cheer,
    Wave,
}

#[derive(Clone, Copy, Debug)]
struct Pet {
    /// Tính từ mép trái của khung, theo điểm.
    x: f32,
    facing: f32,
    act: Act,
    /// Số giây còn lại của việc đang làm.
    left: f32,
    happy: f32,
    /// Đồng hồ của các cử động.
    time: f32,
    seed: u32,
}

impl Pet {
    fn new(seed: u32, width: f32) -> Self {
        let mut pet = Self {
            x: 0.,
            facing: 1.,
            act: Act::Sit,
            left: 0.,
            happy: 0.,
            time: 0.,
            seed: seed | 1,
        };
        pet.x = width * (0.3 + 0.4 * pet.random());
        pet
    }

    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed % 1000) as f32 / 1000.
    }

    /// `k` là số điểm của một đơn vị vẽ.
    fn step(&mut self, dt: f32, mood: Mood, width: f32, k: f32) {
        // Máy vừa ngủ dậy hoặc cửa sổ vừa hiện lại thì không nhảy cóc.
        let dt = dt.clamp(0., 0.12);
        let low = (HALF * k).min(width / 2.);
        let high = width - low;
        self.time += dt;
        self.left -= dt;
        self.x = self.x.clamp(low, high);
        if self.happy > 0. {
            self.happy -= dt;
            self.act = Act::Cheer;
            return;
        }
        match mood {
            Mood::Ringing | Mood::Waiting => {
                // Đứng lệch trái để bong bóng thoại đủ chỗ bên phải.
                let goal = low + (high - low) * 0.12;
                let gap = goal - self.x;
                let stride = 70. * k * dt;
                if gap.abs() > stride.max(0.5) {
                    self.facing = gap.signum();
                    self.x += self.facing * stride;
                    self.act = Act::Walk;
                } else {
                    self.x = goal;
                    self.facing = 1.;
                    self.act = if mood == Mood::Ringing { Act::Cheer } else { Act::Wave };
                }
            }
            Mood::Paused => self.act = Act::Sleep,
            Mood::Idle => {
                self.act = Act::Sit;
                if self.left <= 0. {
                    self.left = 4. + 5. * self.random();
                    self.facing = -self.facing;
                }
            }
            Mood::Running => {
                let known = matches!(self.act, Act::Walk | Act::Stand | Act::Sit);
                if !known || self.left <= 0. {
                    let pick = self.random();
                    self.act = match self.act {
                        Act::Walk if pick < 0.35 => Act::Stand,
                        Act::Walk if pick < 0.6 => Act::Sit,
                        _ => Act::Walk,
                    };
                    if pick > 0.8 {
                        self.facing = -self.facing;
                    }
                    self.left = 3. + 5. * self.random();
                }
                if self.act == Act::Walk {
                    self.x += self.facing * 15. * k * dt;
                    if self.x <= low || self.x >= high {
                        self.facing = if self.x <= low { 1. } else { -1. };
                        self.x = self.x.clamp(low, high);
                    }
                }
            }
        }
    }

    fn wait(&self) -> u64 {
        match self.act {
            Act::Walk | Act::Cheer => 33,
            Act::Wave => 50,
            _ => 100,
        }
    }
}

/// Chiều cao của dải, 0 khi không có nhân vật.
pub fn height(v: &Values, scale: f32) -> f32 {
    Kind::read(v.str("pet")).map_or(0., |_| HEIGHT * unit(v, scale))
}

fn unit(v: &Values, scale: f32) -> f32 {
    scale * v.f32("pet_size")
}

pub struct Shown {
    /// Vùng nhận chuột trong dải.
    pub area: Rect,
    pub clicked: bool,
}

/// Cho nhân vật sống thêm một khung hình rồi vẽ lên mép trên của `panel`.
pub fn show(ui: &Ui, v: &Values, panel: Rect, mood: Mood, preview: bool) -> Option<Shown> {
    let kind = Kind::read(v.str("pet"))?;
    let k = unit(v, v.f32("scale"));
    // Mỗi cửa sổ có nhân vật riêng.
    let id = Id::unique((ui.ctx().viewport_id(), "pet"));
    let now = ui.input(|i| i.time);
    let stored = ui.data(|d| d.get_temp::<(Pet, f64)>(id));
    let (mut pet, before) =
        stored.unwrap_or_else(|| (Pet::new(id.value() as u32, panel.width()), now));
    pet.step((now - before) as f32, mood, panel.width(), k);

    let feet = pos2(panel.left() + pet.x, panel.top());
    let body = Rect::from_min_max(feet - vec2(HALF, HEIGHT) * k, feet + vec2(HALF * k, 0.));
    let mut shown = Shown { area: body, clicked: false };
    figure(ui.painter(), feet, k, kind, &pet, &Paint::read(v));
    let calling = matches!(pet.act, Act::Cheer | Act::Wave) && pet.happy <= 0.;
    if calling {
        let left = body.right() + 3. * k;
        let room = Rect::from_min_max(pos2(left, body.top()), pos2(panel.right(), panel.top()));
        shown.area = shown.area.union(bubble(ui.painter(), room, k));
    }
    if matches!(mood, Mood::Ringing | Mood::Waiting) && !preview {
        let r =
            ui.interact(shown.area, id.with("touch"), Sense::click()).on_hover_cursor(theme::HAND);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tr("Tắt")));
        if r.clicked() {
            pet.happy = HAPPY;
            shown.clicked = true;
        }
    }
    ui.ctx().request_repaint_after(Duration::from_millis(pet.wait()));
    ui.data_mut(|d| d.insert_temp(id, (pet, now)));
    Some(shown)
}

/// Tư thế tĩnh cho ảnh mẫu.
pub fn sample(p: &Painter, v: &Values, panel: Rect, scale: f32) {
    let Some(kind) = Kind::read(v.str("pet")) else { return };
    let mut pet = Pet::new(1, panel.width());
    (pet.act, pet.time) = (Act::Sit, 1.);
    let feet = pos2(panel.left() + panel.width() * 0.3, panel.top());
    figure(p, feet, unit(v, scale), kind, &pet, &Paint::read(v));
}

/// Bong bóng thoại, mũi nhọn chỉ về bên trái. Trả về khung của nó.
fn bubble(p: &Painter, room: Rect, k: f32) -> Rect {
    let pad = 6. * k;
    let width = (room.width() - 2. * pad).max(1.);
    let mut size = 10.5 * k;
    let text = |size| {
        super::truncated(p, tr("Hết giờ rồi!").into(), theme::semibold(size), DARK, f32::INFINITY)
    };
    let mut line = text(size);
    if line.size().x > width {
        size *= width / line.size().x * 0.98;
        line = text(size);
    }
    let rect = Rect::from_min_size(
        pos2(room.left(), room.bottom() - 36. * k),
        line.size() + vec2(2. * pad, 5. * k),
    );
    let edge = Stroke::new(0.9 * k, DARK);
    let mid = rect.center().y + 2. * k;
    let tip = [
        pos2(rect.left() + 1.5 * k, mid - 3. * k),
        pos2(rect.left() + 1.5 * k, mid + 3. * k),
        pos2(rect.left() - 5. * k, mid + 4. * k),
    ];
    p.add(Shape::convex_polygon(tip.to_vec(), Color32::WHITE, edge));
    p.rect(rect, 6. * k, Color32::WHITE, edge, StrokeKind::Inside);
    // Xóa đoạn viền nằm giữa bong bóng và mũi nhọn.
    let seam =
        [pos2(rect.left() + 0.4 * k, mid - 2.2 * k), pos2(rect.left() + 0.4 * k, mid + 2.2 * k)];
    p.line_segment(seam, Stroke::new(1.6 * k, Color32::WHITE));
    p.galley(rect.center() - line.size() / 2., line, DARK);
    rect
}

struct Paint {
    hair: Color32,
    outfit: Color32,
}

impl Paint {
    fn read(v: &Values) -> Self {
        Self { hair: v.color("pet_hair"), outfit: v.color("pet_outfit") }
    }
}

fn darker(c: Color32, amount: f32) -> Color32 {
    c.lerp_to_gamma(DARK, amount)
}

fn lighter(c: Color32, amount: f32) -> Color32 {
    c.lerp_to_gamma(Color32::WHITE, amount)
}

/// Bút vẽ theo đơn vị riêng. Mọi mảng tô đều lồi vì egui tô sai hình lõm.
#[derive(Clone, Copy)]
struct Pen<'a> {
    p: &'a Painter,
    origin: Pos2,
    k: f32,
    flip: f32,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x * self.flip, y) * self.k
    }

    fn moved(mut self, x: f32, y: f32) -> Self {
        self.origin = self.at(x, y);
        self
    }

    fn edge(&self) -> Stroke {
        Stroke::new(0.8 * self.k, DARK)
    }

    fn fill(&self, points: impl IntoIterator<Item = (f32, f32)>, color: Color32, edge: Stroke) {
        let points = points.into_iter().map(|(x, y)| self.at(x, y)).collect();
        self.p.add(Shape::convex_polygon(points, color, edge));
    }

    fn poly(&self, points: &[(f32, f32)], color: Color32) {
        self.fill(points.iter().copied(), color, self.edge());
    }

    /// Phần elip từ góc `from` tới `to`, dây cung khép lại.
    fn arc(
        &self,
        c: (f32, f32),
        r: (f32, f32),
        [from, to]: [f32; 2],
        color: Color32,
        edge: Stroke,
    ) {
        const N: usize = 32;
        let point = |i: usize| {
            let a = from + (to - from) * i as f32 / N as f32;
            (c.0 + r.0 * a.cos(), c.1 + r.1 * a.sin())
        };
        // Vòng kín thì bỏ điểm cuối vì trùng điểm đầu.
        let count = if to - from >= TAU { N } else { N + 1 };
        self.fill((0..count).map(point), color, edge);
    }

    fn blob(&self, c: (f32, f32), r: (f32, f32), color: Color32) {
        self.arc(c, r, [0., TAU], color, self.edge());
    }

    fn dot(&self, c: (f32, f32), r: (f32, f32), color: Color32) {
        self.arc(c, r, [0., TAU], color, Stroke::NONE);
    }

    fn line(&self, points: &[(f32, f32)], width: f32, color: Color32) {
        let points: Vec<_> = points.iter().map(|&(x, y)| self.at(x, y)).collect();
        for end in [points.first(), points.last()].into_iter().flatten() {
            self.p.circle_filled(*end, width / 2. * self.k, color);
        }
        self.p.add(Shape::line(points, Stroke::new(width * self.k, color)));
    }

    /// Tay, chân, đuôi: nét dày có viền, uốn mềm qua các điểm.
    fn rope(&self, points: &[(f32, f32)], width: f32, color: Color32) {
        let points = &smooth(points);
        self.line(points, width + 1.6, DARK);
        self.line(points, width, color);
    }
}

/// Đường cong Catmull-Rom đi qua mọi điểm.
fn smooth(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    const STEPS: usize = 6;
    let last = points.len() - 1;
    if last < 2 {
        return points.to_vec();
    }
    let mut out = vec![points[0]];
    for i in 0..last {
        let [a, b, c, d] =
            [points[i.saturating_sub(1)], points[i], points[i + 1], points[(i + 2).min(last)]];
        for step in 1..=STEPS {
            let t = step as f32 / STEPS as f32;
            let mix = |a: f32, b: f32, c: f32, d: f32| {
                b + 0.5
                    * t
                    * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (3. * (b - c) + d - a)))
            };
            out.push((mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1)));
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Eyes {
    Open,
    Closed,
    Happy,
}

fn figure(p: &Painter, feet: Pos2, k: f32, kind: Kind, pet: &Pet, c: &Paint) {
    let t = pet.time;
    let hop = if pet.act == Act::Cheer { -4.5 * (t * 6.5).sin().abs() } else { 0. };
    let pen = Pen { p, origin: feet, k, flip: pet.facing }.moved(0., hop);
    let eyes = match pet.act {
        Act::Sleep => Eyes::Closed,
        Act::Cheer => Eyes::Happy,
        _ if t % 3.7 < 0.15 => Eyes::Closed,
        _ => Eyes::Open,
    };
    if kind == Kind::Cat {
        cat(Pen { k: k * 1.15, ..pen }, pet.act, t, eyes, c);
    } else {
        person(pen, kind, pet.act, t, eyes, c);
    }
    let pen = Pen { p, origin: feet, k, flip: 1. };
    if pet.act == Act::Sleep {
        for i in 0..2 {
            let s = (t * 0.35 + i as f32 * 0.5).fract();
            let at = pen.at(9. + 5. * s, -24. - 17. * s);
            let color = Color32::WHITE.gamma_multiply((s * PI).sin());
            let font = theme::semibold((6. + 4. * s) * k);
            theme::text(
                p,
                at + Vec2::splat(0.7 * k),
                eframe::egui::Align2::CENTER_CENTER,
                "z",
                font.clone(),
                DARK.gamma_multiply((s * PI).sin()),
            );
            theme::text(p, at, eframe::egui::Align2::CENTER_CENTER, "z", font, color);
        }
    }
    if pet.happy > 0. {
        let done = 1. - pet.happy / HAPPY;
        for (i, x) in [-13., 13., 11.].into_iter().enumerate() {
            let s = done * 1.4 - i as f32 * 0.2;
            if (0. ..1.).contains(&s) {
                heart(pen.moved(x, -20. - 22. * s), 1.7, PINK.gamma_multiply((s * PI).sin()));
            }
        }
    }
}

fn heart(pen: Pen<'_>, r: f32, color: Color32) {
    let none = Stroke::NONE;
    pen.dot((-r * 0.85, 0.), (r, r), color);
    pen.dot((r * 0.85, 0.), (r, r), color);
    pen.fill([(-r * 1.7, r * 0.5), (r * 1.7, r * 0.5), (0., r * 2.5)], color, none);
}

/// Mắt, má và miệng quanh gốc của `pen`; `gap` là nửa khoảng cách hai mắt.
fn face(pen: Pen<'_>, gap: f32, eyes: Eyes, iris: Color32) {
    for side in [-1., 1.] {
        let x = side * gap;
        match eyes {
            Eyes::Open => {
                pen.dot((x, 0.), (1.75, 2.5), DARK);
                pen.dot((x, 0.9), (1.25, 1.3), iris);
                pen.dot((x + 0.5, -1.), (0.7, 0.8), Color32::WHITE);
            }
            Eyes::Closed => pen.line(&[(x - 1.7, 0.4), (x, 1.2), (x + 1.7, 0.4)], 0.8, DARK),
            Eyes::Happy => pen.line(&[(x - 1.8, 0.9), (x, -1.), (x + 1.8, 0.9)], 0.9, DARK),
        }
        pen.dot((x + side * 1.6, 3.3), (1.4, 0.8), PINK.gamma_multiply(0.7));
    }
}

fn person(pen: Pen<'_>, kind: Kind, act: Act, t: f32, eyes: Eyes, c: &Paint) {
    let sitting = matches!(act, Act::Sit | Act::Sleep);
    let stride = if act == Act::Walk { (t * 9.).sin() } else { 0. };
    let breath = if act == Act::Walk { -stride.abs() } else { 0.4 * (t * 2.2).sin() };
    let pen = pen.moved(0., if sitting { 9. } else { 0. });
    let shade = darker(c.hair, 0.22);
    let boy = kind == Kind::Boy;

    if kind == Kind::CatGirl {
        let w = 2. * (t * 2.6).sin();
        let tail = [(-3., -9.), (-8., -7.5), (-12., -10. + w * 0.4), (-13. + w * 0.5, -16. + w)];
        pen.rope(&tail, 2.2, c.hair);
    }
    let top = pen.moved(0., breath);
    // Đầu gật gù khi ngủ.
    let nod = if act == Act::Sleep { 1.6 + 0.8 * (t * 1.7).sin() } else { 0. };
    let head = top.moved(nod * 0.7, -27. + nod);
    if kind == Kind::Girl {
        let sway = stride * 0.8;
        head.poly(
            &[
                (-11., 0.),
                (11., 0.),
                (11.5 - sway, 14.),
                (8. - sway, 18.),
                (-8. - sway, 18.),
                (-11.5 - sway, 14.),
            ],
            shade,
        );
    }

    let cloth = if boy { Color32::from_rgb(0x44, 0x4C, 0x66) } else { SKIN };
    let shoe = darker(c.outfit, 0.45);
    for side in [-1., 1.] {
        let x = side * 2.7;
        let foot = if sitting {
            // Đung đưa so le, mũi chân hơi chụm ra ngoài.
            let swing = if act == Act::Sit { (t * 2.4 + side).sin() } else { 0. };
            (x * 1.35 + swing, -2. + 0.6 * side * swing)
        } else {
            (x + side * stride * 3.4, -1.4 - (side * stride).max(0.) * 1.2)
        };
        pen.rope(&[(x, -8.5), foot], 2.4, cloth);
        pen.blob((foot.0 + 0.7, foot.1 + 0.2), (2.4, 1.5), shoe);
    }

    // Tay xa vẽ trước thân, tay gần vẽ sau.
    let hands = match act {
        Act::Walk => [(-6.5 + 3. * stride, -11.), (6.5 - 3. * stride, -11.)],
        Act::Cheer => {
            let w = 1.6 * (t * 13.).sin();
            [(-13.5 + w, -24.), (13.5 + w, -24.)]
        }
        Act::Wave => [(-6.5, -10.5), (13.5 + 1.6 * (t * 4.).sin(), -23.)],
        // Chống tay lên mép khung.
        Act::Sit | Act::Sleep => [(-9.8, -9.8), (9.8, -9.8)],
        Act::Stand => [(-6.8, -10.5), (6.8, -10.5)],
    };
    let arm = |i: usize| {
        let side = if i == 0 { -1. } else { 1. };
        top.rope(&[(side * 3.6, -16.), hands[i]], 2.3, c.outfit);
        top.blob(hands[i], (1.7, 1.7), SKIN);
    };
    arm(0);
    if boy {
        top.poly(&[(-3.8, -18.), (3.8, -18.), (5., -7.), (-5., -7.)], c.outfit);
        top.line(&[(0., -16.), (0., -8.)], 0.7, darker(c.outfit, 0.35));
    } else {
        top.poly(&[(-3.2, -18.), (3.2, -18.), (7., -6.5), (-7., -6.5)], c.outfit);
        top.line(&[(-5.6, -8.6), (5.6, -8.6)], 0.9, lighter(c.outfit, 0.6));
    }
    arm(1);

    // Tóc sau, tai và đỉnh tóc nằm dưới mặt.
    if boy {
        for (x, y, tip) in [
            (-8., -5., (-14., -9.)),
            (-5., -9., (-8., -15.5)),
            (0., -10., (1., -17.)),
            (5., -9., (9., -14.5)),
            (8., -4., (13.5, -7.)),
        ] {
            // Đáy của chỏm vuông góc với hướng chĩa ra.
            let d = vec2(tip.0 - x, tip.1 - y).normalized() * 4.;
            head.poly(&[(x - d.y, y + d.x), (x + d.y, y - d.x), tip], c.hair);
        }
    }
    if kind == Kind::CatGirl {
        for side in [-1., 1.] {
            let twitch = if t % 5.3 < 0.2 { side * 0.8 } else { 0. };
            let tip = side * 9. + twitch;
            head.poly(&[(side * 2.5, -10.), (side * 10.8, -5.), (tip, -17.)], c.hair);
            head.fill(
                [(side * 4.8, -10.), (side * 9.3, -7.), (tip * 0.95, -14.5)],
                PINK,
                Stroke::NONE,
            );
        }
    }
    head.blob((0., -0.5), (11.6, 11.), c.hair);
    head.blob((0.6, 1.8), (9.7, 8.3), SKIN);

    // Mặt lệch về hướng đang quay để thấy rõ chiều đi.
    face(head.moved(1.6, 2.6), 4.1, eyes, darker(c.outfit, 0.1));
    let mouth = head.moved(1.6, 6.6);
    if matches!(act, Act::Cheer | Act::Wave) {
        mouth.arc(
            (0., -0.6),
            (1.7, 2.1),
            [0., PI],
            Color32::from_rgb(0xC9, 0x4F, 0x5C),
            Stroke::NONE,
        );
    } else if act != Act::Sleep {
        mouth.line(&[(-1.1, -0.3), (0., 0.3), (1.1, -0.3)], 0.6, DARK);
    }

    // Tóc mai, đầu trên giấu dưới tóc mái.
    for side in [-1., 1.] {
        match kind {
            Kind::Girl => {
                let lock = [(side * 9.6, -4.), (side * 10.9, 5.), (side * 10., 12.)];
                head.rope(&lock, 2., c.hair);
            }
            Kind::CatGirl => {
                let lock = [(side * 9.6, -4.), (side * 10.7, 2.), (side * 9.6, 7.)];
                head.rope(&lock, 2.4, c.hair);
            }
            _ => {}
        }
    }

    // Tóc mái: chỏm tròn rồi các lọn nhọn rủ xuống.
    let none = Stroke::NONE;
    let locks: &[[(f32, f32); 3]] = if boy {
        &[
            [(-10.8, -4.), (-4., -5.), (-8.5, 2.5)],
            [(-6., -5.), (1.5, -5.), (-1.5, 0.5)],
            [(0., -5.), (7., -5.), (5.5, 0.)],
            [(5., -5.), (10.9, -4.), (9.8, 2.5)],
        ]
    } else {
        &[
            [(-11., -4.), (-5., -5.), (-9.2, 3.5)],
            [(-7., -5.), (0., -5.), (-4.5, -0.8)],
            [(-2., -5.), (6., -5.), (2.4, -1.)],
            [(4., -5.), (11., -4.), (10., 3.5)],
        ]
    };
    for lock in locks {
        head.poly(lock, c.hair);
    }
    head.arc((0., -0.5), (11.2, 10.6), [PI + 0.3, TAU - 0.3], c.hair, none);
    head.line(&[(-5.5, -7.), (-2., -8.3), (2., -8.3)], 1., lighter(c.hair, 0.45));
    match kind {
        Kind::Girl => {
            for side in [-1., 1.] {
                head.poly(
                    &[(-7., -9.), (-7. + side * 5.2, -12.4), (-7. + side * 5.2, -5.8)],
                    c.outfit,
                );
            }
            head.blob((-7., -9.), (1.5, 1.5), lighter(c.outfit, 0.4));
        }
        Kind::CatGirl => {
            top.blob((0.8, -16.6), (1.5, 1.5), Color32::from_rgb(0xFF, 0xCF, 0x4A));
        }
        _ => {}
    }
}

fn cat(pen: Pen<'_>, act: Act, t: f32, eyes: Eyes, c: &Paint) {
    let belly = lighter(c.hair, 0.55);
    let stripe = darker(c.hair, 0.3);
    let slow = (t * 2.4).sin();
    match act {
        Act::Walk => {
            let s = (t * 9.).sin();
            let up = pen.moved(0., -0.6 * s.abs());
            up.rope(&[(-9., -10.), (-13., -12.), (-14.5, -17.), (-12.5 + slow, -22.)], 2.4, c.hair);
            for (x, phase) in [(-6., -1.), (4.5, 1.)] {
                pen.rope(&[(x, -7.), (x - 3. * s * phase, -1.5)], 2.6, stripe);
            }
            up.blob((-1.5, -9.5), (9.5, 5.6), c.hair);
            for x in [-5., -1.5] {
                up.line(&[(x, -14.2), (x - 0.4, -11.)], 1., stripe);
            }
            for (x, phase) in [(-7.5, 1.), (3., -1.)] {
                pen.rope(&[(x, -7.), (x - 3. * s * phase, -1.5)], 2.6, c.hair);
            }
            cat_head(up.moved(7., -15.), 1.5, eyes, false, t, c);
        }
        Act::Sleep => {
            let breath = 0.4 * (t * 1.7).sin();
            pen.blob((0., -6.2 - breath * 0.5), (12.5, 6.4 + breath * 0.5), c.hair);
            for x in [-4., 0., 4.] {
                pen.line(&[(x - 3., -11.6), (x - 3.6, -8.6)], 1., stripe);
            }
            cat_head(pen.moved(5.5, -7.6), 0., eyes, false, t, c);
            pen.rope(&[(-11., -4.), (-8., -1.4), (-2., -1.2), (4., -1.4)], 2.4, c.hair);
        }
        _ => {
            // Ngồi nhìn thẳng, đuôi thả xuống mép khung.
            let tail =
                [(-6., -2.5), (-10.5, -1.5), (-12.5, 2. + slow * 0.6), (-11. + 1.5 * slow, 6.)];
            pen.rope(&tail, 2.4, c.hair);
            pen.blob((0., -8.), (7.6, 8.2), c.hair);
            pen.dot((0.6, -7.), (4., 5.6), belly);
            let raised = match act {
                Act::Cheer => Some(1.5 * (t * 13.).sin()),
                Act::Wave => Some(1.5 * (t * 4.).sin()),
                _ => None,
            };
            pen.rope(&[(-2.8, -6.), (-2.8, -1.4)], 2.8, c.hair);
            if raised.is_none() {
                pen.rope(&[(2.8, -6.), (2.8, -1.4)], 2.8, c.hair);
            }
            let look = if act == Act::Sit { 1. + 0.5 * slow } else { 0.4 };
            let talk = raised.is_some();
            cat_head(pen.moved(0., -20. + 0.3 * slow), look, eyes, talk, t, c);
            if let Some(w) = raised {
                pen.rope(&[(5., -9.), (10., -13.), (11. + w, -20.)], 2.8, c.hair);
                pen.dot((11. + w, -20.3), (1., 1.), PINK);
            }
        }
    }
}

fn cat_head(pen: Pen<'_>, look: f32, eyes: Eyes, talk: bool, t: f32, c: &Paint) {
    let twitch = if t % 4.9 < 0.2 { 0.8 } else { 0. };
    for side in [-1., 1.] {
        let tip = side * 7.4 + twitch;
        pen.poly(&[(side * 1.6, -5.5), (side * 8.4, -2.), (tip, -12.)], c.hair);
        pen.fill([(side * 3.5, -5.8), (side * 7.4, -3.8), (tip * 0.95, -9.8)], PINK, Stroke::NONE);
    }
    // Vòng cổ lộ ra dưới cằm.
    pen.blob((0., 6.4), (5., 1.9), c.outfit);
    pen.blob((0., 0.), (9., 7.4), c.hair);
    for x in [-2.2, 0., 2.2] {
        pen.line(&[(x, -6.4), (x * 0.9, -4.)], 0.9, darker(c.hair, 0.3));
    }
    let face_pen = pen.moved(look, 0.);
    face_pen.dot((0., 3.4), (3.6, 2.6), lighter(c.hair, 0.55));
    face(face_pen, 4.1, eyes, Color32::from_rgb(0x7B, 0xB8, 0x6A));
    face_pen.dot((0., 2.3), (0.9, 0.6), PINK);
    if talk {
        let red = Color32::from_rgb(0xC9, 0x4F, 0x5C);
        face_pen.arc((0., 3.3), (1.5, 2.), [0., PI], red, Stroke::NONE);
    } else {
        face_pen.line(&[(-1.8, 3.6), (-0.9, 4.2), (0., 3.4), (0.9, 4.2), (1.8, 3.6)], 0.5, DARK);
    }
    pen.blob((1.2, 7.7), (1.3, 1.3), Color32::from_rgb(0xFF, 0xCF, 0x4A));
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Context;

    const KINDS: [Kind; 4] = [Kind::Cat, Kind::Girl, Kind::Boy, Kind::CatGirl];
    const ACTS: [Act; 6] = [Act::Walk, Act::Stand, Act::Sit, Act::Sleep, Act::Cheer, Act::Wave];

    #[test]
    fn walks_within_the_panel_and_follows_the_mood() {
        for seed in 1..20 {
            let mut pet = Pet::new(seed, 172.);
            let mut acts = vec![];
            for _ in 0..20_000 {
                pet.step(0.033, Mood::Running, 172., 1.);
                assert!((HALF..=172. - HALF).contains(&pet.x), "{pet:?}");
                if !acts.contains(&pet.act) {
                    acts.push(pet.act);
                }
            }
            assert_eq!(acts.len(), 3, "{acts:?}");
            for (mood, act) in [
                (Mood::Paused, Act::Sleep),
                (Mood::Idle, Act::Sit),
                (Mood::Ringing, Act::Cheer),
                (Mood::Waiting, Act::Wave),
            ] {
                for _ in 0..200 {
                    pet.step(0.033, mood, 172., 1.);
                }
                assert_eq!(pet.act, act);
            }
        }
    }

    #[test]
    fn long_gaps_and_narrow_panels_do_not_make_it_jump() {
        let mut pet = Pet::new(3, 300.);
        for _ in 0..500 {
            let before = pet.x;
            pet.step(3600., Mood::Running, 300., 1.);
            assert!((pet.x - before).abs() < 3.);
        }
        // Khung hẹp hơn cả nhân vật cũng không lỗi.
        pet.step(0.1, Mood::Ringing, 10., 2.);
        assert_eq!(pet.x, 5.);
    }

    /// Hình không được bị mép trên cửa sổ cắt mất, kể cả lúc nhảy.
    #[test]
    fn every_pose_stays_inside_the_strip() {
        let ctx = Context::default();
        theme::install(&ctx);
        let paint = Paint { hair: SKIN, outfit: PINK };
        for kind in KINDS {
            for act in ACTS {
                for step in 0..60 {
                    let mut pet = Pet::new(1, 100.);
                    (pet.act, pet.time) = (act, step as f32 * 0.09);
                    let mut out = ctx.run_ui(Default::default(), |ui| {
                        figure(ui.painter(), pos2(100., 100.), 1., kind, &pet, &paint);
                    });
                    out.textures_delta.clear();
                    let area = out
                        .shapes
                        .iter()
                        .fold(Rect::NOTHING, |all, s| all.union(s.shape.visual_bounding_rect()));
                    assert!(area.top() >= 100. - HEIGHT, "{kind:?} {act:?} {area}");
                    assert!(area.bottom() < 112., "{kind:?} {act:?} {area}");
                }
            }
        }
    }
}
