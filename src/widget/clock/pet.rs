//! Cô gái anime đi lại trên mép trên của đếm giờ và đếm ngược.
//!
//! [`Pet`] chỉ lo chuyển động, không biết gì về egui. Phần vẽ là hàm của tư thế và thời gian, tính
//! theo đơn vị riêng: gốc ở chỗ chân chạm mép khung, y âm là lên trên, mặt quay sang phải.

use super::pen::{DARK, PINK, Pen, darker, lighter};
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

fn chosen(v: &Values) -> bool {
    v.str("pet") == "girl"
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
    if chosen(v) { HEIGHT * unit(v, scale) } else { 0. }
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
    if !chosen(v) {
        return None;
    }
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
    figure(ui.painter(), feet, k, &pet, &Paint::read(v));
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
    if !chosen(v) {
        return;
    }
    let mut pet = Pet::new(1, panel.width());
    (pet.act, pet.time) = (Act::Sit, 1.);
    let feet = pos2(panel.left() + panel.width() * 0.3, panel.top());
    figure(p, feet, unit(v, scale), &pet, &Paint::read(v));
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

#[derive(Clone, Copy, PartialEq)]
enum Eyes {
    Open,
    Closed,
    Happy,
}

fn figure(p: &Painter, feet: Pos2, k: f32, pet: &Pet, c: &Paint) {
    let t = pet.time;
    let hop = if pet.act == Act::Cheer { -4.5 * (t * 6.5).sin().abs() } else { 0. };
    let pen = Pen { p, origin: feet, k, flip: pet.facing }.moved(0., hop);
    let eyes = match pet.act {
        Act::Sleep => Eyes::Closed,
        Act::Cheer => Eyes::Happy,
        _ if t % 3.7 < 0.15 => Eyes::Closed,
        _ => Eyes::Open,
    };
    person(pen, pet.act, t, eyes, c);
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

fn person(pen: Pen<'_>, act: Act, t: f32, eyes: Eyes, c: &Paint) {
    let sitting = matches!(act, Act::Sit | Act::Sleep);
    let stride = if act == Act::Walk { (t * 9.).sin() } else { 0. };
    let breath = if act == Act::Walk { -stride.abs() } else { 0.4 * (t * 2.2).sin() };
    let pen = pen.moved(0., if sitting { 9. } else { 0. });
    let shade = darker(c.hair, 0.22);
    let top = pen.moved(0., breath);
    // Đầu gật gù khi ngủ.
    let nod = if act == Act::Sleep { 1.6 + 0.8 * (t * 1.7).sin() } else { 0. };
    let head = top.moved(nod * 0.7, -27. + nod);
    let sway = stride * 0.8;
    let back = [
        (-11., 0.),
        (11., 0.),
        (11.5 - sway, 14.),
        (8. - sway, 18.),
        (-8. - sway, 18.),
        (-11.5 - sway, 14.),
    ];
    head.poly(&back, shade);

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
        pen.rope(&[(x, -8.5), foot], 2.4, SKIN);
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
    top.poly(&[(-3.2, -18.), (3.2, -18.), (7., -6.5), (-7., -6.5)], c.outfit);
    top.line(&[(-5.6, -8.6), (5.6, -8.6)], 0.9, lighter(c.outfit, 0.6));
    arm(1);

    // Tóc nằm dưới mặt.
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
        let lock = [(side * 9.6, -4.), (side * 10.9, 5.), (side * 10., 12.)];
        head.rope(&lock, 2., c.hair);
    }

    // Tóc mái: chỏm tròn rồi các lọn nhọn rủ xuống.
    let none = Stroke::NONE;
    let locks = [
        [(-11., -4.), (-5., -5.), (-9.2, 3.5)],
        [(-7., -5.), (0., -5.), (-4.5, -0.8)],
        [(-2., -5.), (6., -5.), (2.4, -1.)],
        [(4., -5.), (11., -4.), (10., 3.5)],
    ];
    for lock in &locks {
        head.poly(lock, c.hair);
    }
    head.arc((0., -0.5), (11.2, 10.6), [PI + 0.3, TAU - 0.3], c.hair, none);
    head.line(&[(-5.5, -7.), (-2., -8.3), (2., -8.3)], 1., lighter(c.hair, 0.45));
    // Nơ cài tóc.
    for side in [-1., 1.] {
        let x = -7. + side * 5.2;
        head.poly(&[(-7., -9.), (x, -12.4), (x, -5.8)], c.outfit);
    }
    head.blob((-7., -9.), (1.5, 1.5), lighter(c.outfit, 0.4));
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Context;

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
        for act in ACTS {
            for step in 0..60 {
                let mut pet = Pet::new(1, 100.);
                (pet.act, pet.time) = (act, step as f32 * 0.09);
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    figure(ui.painter(), pos2(100., 100.), 1., &pet, &paint);
                });
                out.textures_delta.clear();
                let area = out
                    .shapes
                    .iter()
                    .fold(Rect::NOTHING, |all, s| all.union(s.shape.visual_bounding_rect()));
                assert!(area.top() >= 100. - HEIGHT, "{act:?} {area}");
                assert!(area.bottom() < 112., "{act:?} {area}");
            }
        }
    }
}
