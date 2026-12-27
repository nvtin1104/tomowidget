//! Nền của khung: ánh sáng từ trên xuống, chuyển màu, hoặc ảnh bìa làm mờ.

use super::art;
use super::motion::Sway;
use super::session::Cover;
use crate::widget::{Values, border};
use eframe::egui::{
    Color32, ColorImage, CornerRadius, Painter, Rect, StrokeKind, Vec2, epaint::RectShape, pos2,
    vec2,
};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

/// Màu biến đổi chậm nên chỉ cần ảnh nhỏ rồi kéo giãn.
const SIDE: usize = 64;

/// Nền này cần tự vẽ, app không vẽ giúp được.
pub fn custom(v: &Values) -> bool {
    v.str("backdrop") != "plain"
}

/// Nền này có gì để trôi theo nhạc. Chuyển màu thì đứng yên.
pub fn drifts(v: &Values) -> bool {
    v.bool("drift") && ["glow", "cover"].contains(&v.str("backdrop"))
}

/// Thứ nền lấy màu theo.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub accent: Color32,
    pub cover: Option<&'a Arc<Cover>>,
}

/// Vẽ nền và viền kín `rect`. `old` là nền của bài trước và phần còn lại của nó, `opacity` là độ
/// đậm, `s` là tỉ lệ của góc bo.
pub fn draw(
    p: &Painter,
    rect: Rect,
    v: &Values,
    now: Source<'_>,
    old: Option<(Source<'_>, f32)>,
    sway: Sway,
    (opacity, s): (f32, f32),
) {
    let radius = v.f32("window.radius") * s;
    let old = old.filter(|_| ["glow", "cover"].contains(&v.str("backdrop")));
    let mut under = opacity;
    if let Some((_, left)) = old {
        // Lớp dưới chỉ bù phần còn thiếu, để cả hai lớp chồng lên vẫn đậm đúng `opacity`.
        let top = opacity * left;
        under = if top < 1. { (opacity - top) / (1. - top) } else { 0. };
    }
    fill(p, rect, v, now, sway, (under, radius));
    if let Some((old, left)) = old {
        fill(p, rect, v, old, sway, (opacity * left, radius));
    }
    p.rect_stroke(rect, radius, border(p.ctx(), v), StrokeKind::Inside);
}

fn fill(
    p: &Painter,
    rect: Rect,
    v: &Values,
    Source { accent, cover }: Source<'_>,
    sway: Sway,
    (opacity, radius): (f32, f32),
) {
    let back = v.color("window.background");
    let kind = v.str("backdrop");
    // Chưa có ảnh bìa thì tạm dùng ánh sáng.
    let cover = cover.filter(|_| kind == "cover");
    let full = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
    let (look, uv) = match kind {
        "plain" => (None, full),
        "cover" if cover.is_some() => {
            let (blur, mut dim) = (v.f32("backdrop_blur"), v.f32("backdrop_dim"));
            if v.palette().light {
                // Ảnh bìa thường tối hơn giấy nhiều, phủ thêm thì chữ tối mới đọc được.
                dim = 1. - (1. - dim) * 0.5;
            }
            let look = key((back, [blur, dim].map(f32::to_bits)));
            let make = || blurred(&cover.unwrap().image, blur, back, dim);
            // Ảnh vuông phủ kín khung mà không méo.
            let size = rect.size() / rect.size().max_elem();
            // Phóng to một chút rồi mới dịch, nên không bao giờ ra khỏi mép ảnh.
            let room = 0.16 * sway.amount;
            let uv =
                Rect::from_center_size(pos2(0.5, 0.5) + sway.way * room / 2., size * (1. - room));
            (Some(art::texture(p.ctx(), cover, look, make)), uv)
        }
        "gradient" => {
            let (to, angle) = (v.color("backdrop_color"), v.f32("backdrop_angle"));
            let make = || gradient(back, to, angle);
            (Some(art::texture(p.ctx(), None, key((back, to, angle.to_bits())), make)), full)
        }
        _ => {
            let make = || glow(back, accent);
            // Dịch ngang thì vệt sáng đi sang bên; lấy ít chiều cao hơn thì sáng xuống sâu hơn.
            let deep = 1. + 0.12 * (sway.amount + sway.way.y) + 0.14 * sway.beat;
            let side = 0.3 * sway.way.x;
            let uv = Rect::from_min_max(pos2(side, 0.), pos2(1. + side, 1. / deep));
            (Some(art::texture(p.ctx(), None, key((back, accent, "glow")), make)), uv)
        }
    };
    let corners = CornerRadius::same(radius.round().min(255.) as u8);
    match look {
        Some(id) => {
            let shape = RectShape::filled(rect, corners, Color32::WHITE.gamma_multiply(opacity));
            p.add(shape.with_texture(id, uv));
        }
        None => {
            p.rect_filled(rect, radius, back.gamma_multiply(opacity));
        }
    }
}

fn key(look: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    look.hash(&mut hasher);
    hasher.finish()
}

fn paint(color: impl Fn(Vec2) -> Color32) -> ColorImage {
    let last = (SIDE - 1) as f32;
    let pixels =
        (0..SIDE * SIDE).map(|i| color(vec2((i % SIDE) as f32 / last, (i / SIDE) as f32 / last)));
    ColorImage::new([SIDE, SIDE], pixels.collect())
}

/// Màu nhấn hắt từ mép trên, tắt dần khi xuống tới hai phần ba khung.
fn glow(back: Color32, accent: Color32) -> ColorImage {
    paint(|at| {
        let fade = (1. - at.y / 0.7).clamp(0., 1.);
        let near = 1. - 0.35 * (at.x - 0.5).abs() * 2.;
        back.lerp_to_gamma(accent, 0.34 * fade * fade * near)
    })
}

/// Từ `from` sang `to`. Góc theo chiều kim đồng hồ, 0 là hướng lên.
fn gradient(from: Color32, to: Color32, degrees: f32) -> ColorImage {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let way = vec2(sin, -cos);
    // Hai góc xa nhất theo hướng này mang đúng hai màu đầu và cuối.
    let reach = way.x.abs() + way.y.abs();
    paint(|at| from.lerp_to_gamma(to, (at - Vec2::splat(0.5)).dot(way) / reach + 0.5))
}

/// Ảnh thu nhỏ rồi làm nhòe ba lượt, gần bằng làm mờ Gauss; sau đó phủ `dim` phần màu `back`.
fn blurred(image: &ColorImage, blur: f32, back: Color32, dim: f32) -> ColorImage {
    // Mờ ít thì phải giữ đủ chi tiết.
    let side = if blur < 0.2 { SIDE * 4 } else { SIDE };
    let [width, height] = image.resolution();
    let source = image.pixels();
    if width == 0 || height == 0 {
        return ColorImage::filled([1, 1], back);
    }
    let mut pixels: Vec<[f32; 3]> = (0..side * side)
        .map(|i| {
            // Trung bình cả vùng ứng với điểm này.
            let span = |at: usize, size: usize| {
                let from = at * size / side;
                from..((at + 1) * size / side).max(from + 1)
            };
            let (columns, rows) = (span(i % side, width), span(i / side, height));
            let count = (columns.len() * rows.len()) as f32;
            let mut sum = [0.; 3];
            for y in rows {
                for x in columns.clone() {
                    let p = source[y * width + x];
                    for (sum, part) in sum.iter_mut().zip([p.r(), p.g(), p.b()]) {
                        *sum += f32::from(part) / count;
                    }
                }
            }
            sum
        })
        .collect();
    let reach = (blur * side as f32 * 0.14).round() as usize;
    for _ in 0..if reach > 0 { 3 } else { 0 } {
        for (stride, across) in [(1, side), (side, 1)] {
            let old = pixels.clone();
            for line in 0..side {
                for i in 0..side {
                    let start = line * across;
                    let near = i.saturating_sub(reach)..=(i + reach).min(side - 1);
                    let count = near.clone().count() as f32;
                    let mut sum = [0.; 3];
                    for k in near {
                        for (sum, part) in sum.iter_mut().zip(old[start + k * stride]) {
                            *sum += part / count;
                        }
                    }
                    pixels[start + i * stride] = sum;
                }
            }
        }
    }
    let pixels = pixels.into_iter().map(|c| {
        let [r, g, b] = c.map(|part| part.round() as u8);
        Color32::from_rgb(r, g, b).lerp_to_gamma(back, dim)
    });
    ColorImage::new([side, side], pixels.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradients_run_the_way_they_point() {
        let (a, b) = (Color32::BLACK, Color32::WHITE);
        let corner = |angle, x: usize, y: usize| gradient(a, b, angle).pixels()[y * SIDE + x];
        let last = SIDE - 1;
        assert_eq!((corner(180., 0, 0), corner(180., 0, last)), (a, b));
        assert_eq!((corner(90., 0, 0), corner(90., last, 0)), (a, b));
        assert_eq!((corner(135., 0, 0), corner(135., last, last)), (a, b));
    }

    #[test]
    fn blurring_keeps_the_average_and_softens_edges() {
        let half = |i: usize| if i % 256 < 128 { Color32::BLACK } else { Color32::WHITE };
        let image = ColorImage::new([256, 256], (0..256 * 256).map(half).collect());
        let step = |blur| {
            let out = blurred(&image, blur, Color32::RED, 0.);
            let side = out.width();
            out.pixels()[side / 2].r() - out.pixels()[side / 2 - 1].r()
        };
        assert_eq!(step(0.), 255);
        assert!(step(0.6) < 20, "{}", step(0.6));
        // Phủ kín thì chỉ còn màu nền, ảnh rỗng cũng không hỏng.
        assert!(blurred(&image, 0.5, Color32::RED, 1.).pixels().iter().all(|p| *p == Color32::RED));
        blurred(&ColorImage::default(), 0.5, Color32::RED, 0.5);
    }
}
