//! Băng cassette: vỏ nhựa, nhãn giấy, ô kính và hai lõi quay.
//!
//! Vỏ là một ảnh dựng sẵn có lỗ ở ô kính. Băng và lõi nằm dưới, nên bóng của vỏ đổ lên chúng.

use super::art;
use crate::theme;
use eframe::egui::{Align2, Color32, ColorImage, Painter, Rect, TextFormat, Vec2, vec2};
use std::f32::consts::TAU;
use std::hash::{DefaultHasher, Hash, Hasher};

pub struct Tape<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    /// Kiểu chữ đậm và thường ở cỡ cho trước.
    pub fonts: &'a dyn Fn(f32, bool, Color32) -> TextFormat,
    /// Độ rõ của tên bài khi đang chuyển bài.
    pub clear: f32,
    pub accent: Color32,
    /// Màu của bài trước và phần còn lại của nó.
    pub old: Option<(Color32, f32)>,
    pub shell: Color32,
    pub progress: f32,
    pub angle: f32,
    /// Cỡ so với lúc yên, khi phập phồng theo nhịp.
    pub swell: f32,
}

/// Tỉ lệ rộng trên cao của cuộn băng. Mọi số đo dưới đây lấy chiều cao làm một.
pub const TAPE: f32 = 1.56;
/// Hai lõi, theo tỉ lệ của băng thật.
const HUBS: [Vec2; 2] = [vec2(0.447, 0.45), vec2(1.113, 0.45)];
const HOLE: f32 = 0.088;
/// Bán kính cuộn băng khi hết và khi đầy.
const WOUND: [f32; 2] = [0.17, 0.35];
const PAPER: Color32 = Color32::from_rgb(0xF0, 0xE9, 0xDA);
const INK: Color32 = Color32::from_rgb(0x2A, 0x27, 0x2B);

/// Bán kính hai cuộn. Diện tích băng, chứ không phải bán kính, thay đổi đều theo thời gian.
fn wound(progress: f32) -> [f32; 2] {
    let gone = progress.clamp(0., 1.);
    let [empty, full] = WOUND.map(|r| r * r);
    [1. - gone, gone].map(|share| (empty + (full - empty) * share).sqrt())
}

pub fn cassette(p: &Painter, rect: Rect, tape: &Tape<'_>) {
    // Cỡ chữ giữ nguyên, vì mỗi cỡ mới phải dựng lại cả bộ chữ.
    let still = rect.height();
    let moving = tape.swell != 1.;
    let rect =
        if moving { Rect::from_center_size(rect.center(), rect.size() * tape.swell) } else { rect };
    let h = rect.height();
    let at = |v: Vec2| rect.min + v * h;
    let around = |c: Vec2, r: f32| Rect::from_center_size(at(c), Vec2::splat(2. * r * h));

    let inside = p.with_clip_rect(
        Rect::from_center_size(at(WINDOW.0), WINDOW.1 * 2. * h).intersect(p.clip_rect()),
    );
    p.rect_filled(
        Rect::from_center_size(at(SLOT.0), SLOT.1 * 2. * h),
        0.,
        Color32::from_rgb(0x14, 0x12, 0x13),
    );
    let pack = art::texture(p.ctx(), None, 3, pack);
    for (c, r) in HUBS.into_iter().zip(wound(tape.progress)) {
        art::image(&inside, pack, around(c, r), 0., moving);
    }
    let hub = art::texture(p.ctx(), None, 4, hub);
    for c in HUBS {
        p.add(art::disc(hub, around(c, HOLE), tape.angle, 1. / p.ctx().pixels_per_point()));
    }

    let face = |p: &Painter, accent: Color32| {
        let mut key = DefaultHasher::new();
        ("tape", tape.shell, accent).hash(&mut key);
        let front = art::texture(p.ctx(), None, key.finish(), || front(tape.shell, accent));
        art::image(p, front, rect, 0., moving);
    };
    face(p, tape.accent);
    if let Some((accent, left)) = tape.old.filter(|(accent, _)| *accent != tape.accent) {
        let mut p = p.clone();
        p.multiply_opacity(left);
        face(&p, accent);
    }

    let mut words = p.clone();
    words.multiply_opacity(tape.clear);
    let write = |x: f32, y: f32, text: &str, size: f32, strong: bool, color| {
        let width = (LABEL.0.x + LABEL.1.x - 0.05 - x) * h;
        let format = (tape.fonts)(still * size, strong, color);
        art::line(&words, at(vec2(x, y)), Align2::LEFT_CENTER, text, format, width);
    };
    let faint = theme::tint(INK, 0.75);
    write(0.265, 0.137, tape.title, 0.075, true, INK);
    write(0.265, 0.229, tape.artist, 0.056, false, faint);
    let side = theme::semibold(still * 0.11);
    let mark = theme::contrast(tape.accent);
    theme::text(p, at(SIDE_MARK), Align2::CENTER_CENTER, "A", side, mark);
}

// ---------------------------------------------------------------- hình khối

/// Hình chữ nhật cho bởi tâm và nửa kích thước.
type Block = (Vec2, Vec2);

const SHELL: Block = (vec2(TAPE / 2., 0.5), vec2(TAPE / 2., 0.5));
const LABEL: Block = (vec2(TAPE / 2., 0.392), vec2(0.71, 0.33));
/// Chỗ khoét của nhãn, bao cả hai lõi.
const SLOT: Block = (vec2(TAPE / 2., 0.45), vec2(0.475, 0.128));
const WINDOW: Block = (vec2(TAPE / 2., 0.45), vec2(0.2, 0.092));
const SIDE_MARK: Vec2 = vec2(0.163, 0.18);

/// Khoảng cách có dấu tới hình chữ nhật bo góc `r`, âm ở bên trong.
fn block(at: Vec2, (center, half): Block, r: f32) -> f32 {
    let q = (at - center).abs() - half + Vec2::splat(r);
    q.max(Vec2::ZERO).length() + q.max_elem().min(0.) - r
}

fn ball(at: Vec2, center: Vec2, r: f32) -> f32 {
    (at - center).length() - r
}

/// Phần dày ở đáy, nơi đầu đọc chạm vào băng: hình thang rộng dần xuống dưới.
fn foot(at: Vec2) -> f32 {
    let x = (at.x - TAPE / 2.).abs();
    let slope = vec2(0.97, -0.243);
    (vec2(x - 0.455, at.y - 0.79).dot(slope)).max(0.79 - at.y)
}

/// Nhiễu cố định từ 0 đến 1 cho mặt nhựa và giấy.
fn grain(x: usize, y: usize) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
    (n ^ (n >> 13)) as f32 / u32::MAX as f32
}

/// Một điểm đang vẽ: màu đã nhân độ đục.
struct Dot {
    at: Vec2,
    pixel: f32,
    color: [f32; 4],
}

impl Dot {
    /// Phần của điểm nằm trong hình có khoảng cách `d`.
    fn cover(&self, d: f32) -> f32 {
        (0.5 - d / self.pixel).clamp(0., 1.)
    }
    fn lay(&mut self, rgb: [f32; 3], alpha: f32) {
        for (i, part) in self.color.iter_mut().enumerate() {
            *part = *part * (1. - alpha) + if i < 3 { rgb[i] } else { 1. } * alpha;
        }
    }
    fn fill(&mut self, d: f32, rgb: [f32; 3]) {
        let alpha = self.cover(d);
        self.lay(rgb, alpha);
    }
    /// Sáng lên hoặc tối đi, giữ nguyên độ đục.
    fn light(&mut self, by: f32) {
        let to = if by > 0. { 1. } else { 0. };
        let alpha = self.color[3];
        for part in &mut self.color[..3] {
            *part += (to * alpha - *part) * by.abs().min(1.);
        }
    }
    /// Mép vát rộng `wide` của hình: cạnh hướng lên trái bắt sáng, cạnh kia tối. `lift` âm là lõm.
    fn bevel(&mut self, shape: impl Fn(Vec2) -> f32, wide: f32, lift: f32) {
        let d = shape(self.at);
        let near = (1. - (d / wide + 1.).abs()).max(0.);
        if near > 0. {
            let step = 0.002;
            let out =
                vec2(shape(self.at + vec2(step, 0.)) - d, shape(self.at + vec2(0., step)) - d)
                    / step;
            self.light(near * lift * out.dot(vec2(-0.45, -0.89)));
        }
    }
    fn cut(&mut self, d: f32) {
        let left = 1. - self.cover(d);
        for part in &mut self.color {
            *part *= left;
        }
    }
}

fn render(size: [usize; 2], paint: impl Fn(&mut Dot, usize, usize)) -> ColorImage {
    let pixel = 1. / size[1] as f32;
    let dots = (0..size[0] * size[1]).map(|i| {
        let (x, y) = (i % size[0], i / size[0]);
        let mut dot =
            Dot { at: vec2(x as f32 + 0.5, y as f32 + 0.5) * pixel, pixel, color: [0.; 4] };
        paint(&mut dot, x, y);
        let [r, g, b, a] = dot.color.map(|part| (part.clamp(0., 1.) * 255.).round() as u8);
        Color32::from_rgba_premultiplied(r.min(a), g.min(a), b.min(a), a)
    });
    ColorImage::new(size, dots.collect())
}

fn rgb(color: Color32) -> [f32; 3] {
    [color.r(), color.g(), color.b()].map(|part| f32::from(part) / 255.)
}

/// Mặt trước của vỏ, trong suốt ở ô kính và hai lỗ của lõi.
fn front(shell: Color32, accent: Color32) -> ColorImage {
    // Bản test không tối ưu nên vẽ cỡ này rất chậm.
    const HIGH: usize = if cfg!(test) { 110 } else { 440 };
    let body = |at| block(at, SHELL, 0.045);
    let label = |at| block(at, LABEL, 0.03);
    let slot = |at| block(at, SLOT, 0.128);
    let window = |at| block(at, WINDOW, 0.02);
    let (plastic, paper, accent) = (rgb(shell), rgb(PAPER), rgb(accent));
    let ink = rgb(INK);
    // Khối nhỏ trên nền rộng: nửa kia đối xứng qua giữa.
    let mirrored = |at: Vec2| vec2(TAPE / 2. - (at.x - TAPE / 2.).abs(), at.y);
    render([(HIGH as f32 * TAPE) as usize, HIGH], |dot, x, y| {
        let (at, side) = (dot.at, mirrored(dot.at));
        let noise = grain(x, y) - 0.5;
        dot.fill(body(at), plastic);
        dot.light(0.1 - 0.24 * at.y + noise * 0.05);
        dot.bevel(body, 0.014, 0.55);

        // Rãnh chống trượt ở hai bên phần đáy.
        let ribs = block(side, (vec2(0.15, 0.87), vec2(0.085, 0.045)), 0.);
        if ribs < 0. {
            dot.light(((at.x * TAU / 0.021).sin()) * 0.13);
        }

        // Phần đáy nhô lên, đổ bóng nhẹ ra xung quanh.
        let rise = foot(at);
        dot.light(-0.3 * (1. - rise / 0.03).clamp(0., 1.) * f32::from(rise > 0.));
        if rise < 0. {
            dot.light(0.05);
        }
        dot.bevel(foot, 0.012, 0.6);
        for (hole, square) in [(vec2(0.47, 0.905), false), (vec2(0.625, 0.925), true)] {
            let shape = |at| {
                if square {
                    block(at, (hole, Vec2::splat(0.021)), 0.004)
                } else {
                    ball(at, hole, 0.031)
                }
            };
            dot.fill(shape(side), [0.05; 3]);
            dot.bevel(|p| -shape(mirrored(p)), 0.01, 0.5);
        }

        // Năm con vít bốn cạnh.
        for screw in [vec2(0.045, 0.05), vec2(0.045, 0.95), vec2(TAPE / 2., 0.875)] {
            let head = |at| ball(at, screw, 0.024);
            if head(side) > 0.02 {
                continue;
            }
            dot.light(-0.45 * (1. - head(side) / 0.01).clamp(0., 1.));
            dot.fill(head(side), [0.62 - (at.y - screw.y) * 5.; 3]);
            let turned = (side - screw).rot90() * 0.5 + (side - screw) * 0.866;
            let cross = (turned.x.abs().min(turned.y.abs()) - 0.0045)
                .max(turned.x.abs().max(turned.y.abs()) - 0.015);
            dot.fill(cross, [0.16; 3]);
        }

        // Nhãn giấy: dải màu chạy ngang sau ô khoét, dòng kẻ để ghi tên, ô vuông ghi mặt băng.
        let paper_at = dot.cover(label(at));
        if paper_at > 0. {
            let shade = 1. - 0.05 * at.y + noise * 0.035;
            let mut print = Dot { at, pixel: dot.pixel, color: [0.; 4] };
            print.lay(paper.map(|part| part * shade), 1.);
            for (low, high, deep) in [(0.315, 0.43, 0.), (0.442, 0.505, 0.28), (0.517, 0.553, 0.5)]
            {
                let band = accent.map(|part| part * (1. - deep) * shade);
                print.fill((low - at.y).max(at.y - high), band);
            }
            print.fill(block(at, (SIDE_MARK, Vec2::splat(0.062)), 0.012), accent);
            let line = |y: f32| block(at, (vec2(0.855, y), vec2(0.59, 0.0018)), 0.);
            print.lay(ink, 0.32 * print.cover(line(0.183).min(line(0.268))));
            // Vạch in nhỏ ở mép dưới, như dòng thông số của băng thật.
            for (from, to) in [(0.13, 0.34), (0.37, 0.43), (1.2, 1.29), (1.32, 1.43)] {
                let bar = (vec2((from + to) / 2., 0.655), vec2((to - from) / 2., 0.008));
                print.lay(ink, 0.5 * print.cover(block(at, bar, 0.002)));
            }
            let [r, g, b, _] = print.color;
            dot.lay([r, g, b], paper_at);
        } else {
            // Mép giấy hắt một vệt tối mảnh lên vỏ.
            dot.light(-0.25 * (1. - label(at) / 0.008).clamp(0., 1.));
        }

        // Ô khoét của nhãn để lộ mặt nhựa lõm xuống.
        let sunk = slot(at);
        if sunk < dot.pixel {
            dot.fill(sunk, plastic.map(|part| part * 0.3));
            dot.light(0.07 * (at.y - SLOT.0.y) / SLOT.1.y);
            dot.light(-0.5 * (1. + sunk / 0.02).clamp(0., 1.) * f32::from(at.y < SLOT.0.y));
            dot.bevel(slot, 0.008, -0.4);
            // Vành nhựa quanh mỗi lỗ.
            let hub = HUBS[0];
            let rim = |at| ball(at, hub, HOLE + 0.016);
            dot.fill(rim(side), plastic.map(|part| part * 0.62));
            dot.bevel(|p| rim(mirrored(p)), 0.01, 0.5);
        }

        // Lỗ của lõi, rồi ô kính. Bóng của mép vỏ đổ vào trong.
        let hole = ball(side, HUBS[0], HOLE);
        dot.cut(hole);
        dot.cut(window(at));
        let depth = hole.min(window(at));
        if depth < 0. {
            let above = if hole < 0. {
                ball(side + vec2(0.008, 0.014), HUBS[0], HOLE)
            } else {
                window(at - vec2(0.004, 0.014))
            };
            dot.lay([0.; 3], 0.6 * (1. + above / 0.02).clamp(0., 1.));
        }
        if window(at) < 0. {
            // Vạch đo lượng băng còn lại, và ánh phản chiếu chéo trên kính.
            let tick = (at.x - TAPE / 2. + 0.15)
                .rem_euclid(0.05)
                .min(0.05 - (at.x - TAPE / 2. + 0.15).rem_euclid(0.05));
            let mark = (tick - 0.0016).max((at.x - TAPE / 2.).abs() - 0.155).max(at.y - 0.39);
            dot.lay([0.95; 3], 0.55 * dot.cover(mark));
            let along = at.x - WINDOW.0.x + (at.y - WINDOW.0.y) * 0.6;
            let glare =
                |from: f32, wide: f32| ((wide - (along - from).abs()) / 0.006).clamp(0., 1.);
            dot.lay([1.; 3], 0.1 * glare(-0.07, 0.045) + 0.06 * glare(0.015, 0.014));
        }
        dot.bevel(window, 0.006, -0.35);
    })
}

/// Cuộn băng từ: các lớp băng mảnh, bóng dịu theo hai hướng sáng.
fn pack() -> ColorImage {
    const SIDE: usize = 320;
    render([SIDE, SIDE], |dot, _, _| {
        let from = dot.at - Vec2::splat(0.5);
        let r = from.length() * 2.;
        let layer = grain((r * 150.) as usize, 7) - 0.5;
        let shine = (2. * (from.angle() + 0.9)).cos().max(0.).powi(5);
        let tone = 1. + layer * 0.22 + shine * 0.75;
        dot.fill((r - 1.) / 2., [0.235, 0.16, 0.125].map(|part| part * tone));
        // Lớp ngoài cùng bắt sáng.
        dot.light(0.12 * (1. - ((r - 0.985) / 0.012).abs()).max(0.));
    })
}

/// Lõi nhựa trắng có sáu răng. Hình xoay theo băng nên không tô sáng theo một hướng.
fn hub() -> ColorImage {
    const SIDE: usize = 160;
    render([SIDE, SIDE], |dot, _, _| {
        let from = dot.at - Vec2::splat(0.5);
        let r = from.length() * 2.;
        dot.fill((r - 1.) / 2., [0.07; 3]);
        let ring = ((r - 0.83).abs() - 0.15) / 2.;
        // Đưa mọi răng về cùng một hướng.
        let turn = (from.angle() + TAU / 12.).rem_euclid(TAU / 6.) - TAU / 12.;
        let tooth = Vec2::angled(turn) * r;
        let tooth = block(tooth, (vec2(0.6, 0.), vec2(0.17, 0.075)), 0.03) / 2.;
        let shape = ring.min(tooth);
        let tone = 0.93 - 0.16 * (1. + shape / 0.03).clamp(0., 1.);
        dot.fill(shape, [tone, tone * 0.985, tone * 0.955]);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(image: &ColorImage, at: Vec2) -> u8 {
        let high = image.height() as f32;
        image.pixels()[(at.y * high) as usize * image.width() + (at.x * high) as usize].a()
    }

    #[test]
    fn the_reels_show_through_the_shell() {
        let shell = front(Color32::from_gray(0xD0), Color32::RED);
        assert!(alpha(&shell, WINDOW.0) < 90);
        assert!(HUBS.iter().all(|hub| alpha(&shell, *hub) < 90));
        assert_eq!(alpha(&shell, vec2(0.2, 0.6)), 255);
        // Góc bo thì trong suốt.
        assert_eq!(alpha(&shell, vec2(0.002, 0.002)), 0);
    }

    #[test]
    fn tape_moves_from_left_to_right() {
        let [left, right] = wound(0.);
        assert!((left - WOUND[1]).abs() < 1e-5 && (right - WOUND[0]).abs() < 1e-5);
        let area = |p| wound(p).iter().map(|r| r * r).sum::<f32>();
        assert!((area(0.1) - area(0.7)).abs() < 1e-5);
        // Hai cuộn không bao giờ chạm nhau.
        assert!(
            (0..=10).all(|i| wound(i as f32 / 10.).iter().sum::<f32>() < HUBS[1].x - HUBS[0].x)
        );
    }
}
