//! Hình của bài hát: ảnh bìa và đĩa than; cùng kho texture dùng chung cho chúng.

use super::session::Cover;
use crate::theme;
use eframe::egui::{
    Align2, Color32, ColorImage, Context, CornerRadius, Id, Painter, Pos2, Rect, Stroke,
    TextureHandle, TextureId, TextureOptions, Vec2, pos2, vec2,
};
use eframe::egui::{
    epaint::{Mesh, RectShape, Vertex},
    text::{LayoutJob, TextFormat, TextWrapping},
};
use std::f32::consts::{PI, TAU};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- texture

/// Texture không được vẽ lại trong chừng này thì bỏ. Lần sau cần thì tạo lại, chỉ mất một lúc.
const KEEP: Duration = Duration::from_secs(10);

struct Kept {
    /// Giữ ảnh gốc để so theo địa chỉ mà không lo địa chỉ bị dùng lại.
    cover: Option<Arc<Cover>>,
    look: u64,
    texture: TextureHandle,
    used: Instant,
}

type Shelf = Arc<Mutex<Vec<Kept>>>;

/// Texture dựng từ `cover` theo cách `look`, chỉ gọi `make` khi chưa có sẵn.
pub fn texture(
    ctx: &Context,
    cover: Option<&Arc<Cover>>,
    look: u64,
    make: impl FnOnce() -> ColorImage,
) -> TextureId {
    let shelf =
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Shelf>(Id::unique("music-textures")).clone());
    let mut shelf = shelf.lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    let same = |kept: &Kept| {
        kept.look == look && kept.cover.as_ref().map(Arc::as_ptr) == cover.map(Arc::as_ptr)
    };
    if let Some(kept) = shelf.iter_mut().find(|kept| same(kept)) {
        kept.used = now;
        return kept.texture.id();
    }
    shelf.retain(|kept| now.duration_since(kept.used) < KEEP);
    let options = TextureOptions {
        // Ảnh mẫu nhỏ hơn texture nhiều lần.
        mipmap_mode: Some(eframe::egui::TextureFilter::Linear),
        ..TextureOptions::LINEAR
    };
    let texture = ctx.load_texture("music", make(), options);
    let id = texture.id();
    shelf.push(Kept { cover: cover.cloned(), look, texture, used: now });
    id
}

/// Ảnh bìa giả cho ảnh mẫu: mặt trời trên biển.
pub fn demo_cover() -> Arc<Cover> {
    static COVER: OnceLock<Arc<Cover>> = OnceLock::new();
    let make = || {
        // Bản test không tối ưu nên vẽ cỡ lớn rất chậm.
        const SIDE: usize = if cfg!(test) { 64 } else { 400 };
        let mix = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] {
            std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t.clamp(0., 1.))
        };
        let pixels = (0..SIDE * SIDE).map(|i| {
            let (x, y) = ((i % SIDE) as f32 / SIDE as f32, (i / SIDE) as f32 / SIDE as f32);
            let sea = 0.64;
            let sun = (0.17 - (x - 0.5).hypot(y - 0.5)) * SIDE as f32;
            let [r, g, b] = if y < sea {
                let sky = mix([52., 38., 96.], [244., 124., 92.], y / sea);
                mix(sky, [255., 214., 140.], sun)
            } else {
                let deep = (y - sea) / (1. - sea);
                let gleam = (0.12 - (x - 0.5).abs()) * 6. * (0.5 + 0.5 * (y * 150.).sin());
                mix(mix([150., 70., 96.], [28., 26., 62.], deep), [255., 196., 130.], gleam)
            };
            Color32::from_rgb(r as u8, g as u8, b as u8)
        });
        let image = ColorImage::new([SIDE, SIDE], pixels.collect());
        Arc::new(Cover { image, large: None, color: Color32::from_rgb(244, 124, 92) })
    };
    COVER.get_or_init(make).clone()
}

// ---------------------------------------------------------------- ảnh bìa

/// Texture của ảnh bìa khi cạnh của nó dài `side`. Chỉ dùng bản phóng to khi thật sự cần, vì ở cỡ
/// nhỏ ảnh gốc nét hơn.
fn cover_texture(p: &Painter, cover: &Arc<Cover>, side: f32) -> TextureId {
    let needed = side * p.ctx().pixels_per_point();
    match &cover.large {
        Some(large) if needed > cover.image.width() as f32 * 1.1 => {
            texture(p.ctx(), Some(cover), 2, || large.clone())
        }
        _ => texture(p.ctx(), Some(cover), 0, || cover.image.clone()),
    }
}

/// Ảnh của bài trước (có thể trống) và phần còn lại của nó khi đang chuyển bài.
pub type Leaving<'a> = Option<(Option<&'a Arc<Cover>>, f32)>;

/// Ảnh kín `rect`. Hình đang phập phồng thì không làm tròn theo điểm ảnh, nếu không nó giật từng nấc.
pub fn image(p: &Painter, id: TextureId, rect: Rect, radius: f32, moving: bool) {
    let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
    let mut shape = RectShape::filled(rect, CornerRadius::same(radius as u8), Color32::WHITE);
    if moving {
        shape = shape.with_round_to_pixels(false);
    }
    p.add(shape.with_texture(id, uv));
}

#[derive(Clone, Copy)]
pub struct Picture<'a> {
    pub cover: Option<&'a Arc<Cover>>,
    pub old: Leaving<'a>,
    /// "rounded", "square" hoặc "round".
    pub shape: &'a str,
    /// Góc xoay; `None` khi ảnh đứng yên.
    pub angle: Option<f32>,
    /// Màu của khung trống và viền.
    pub line: Color32,
    pub back: Color32,
    pub scale: f32,
    /// Đang phập phồng theo nhịp.
    pub moving: bool,
}

pub fn picture(p: &Painter, rect: Rect, look: &Picture<'_>) {
    still(p, rect, look);
    if let Some((cover, left)) = look.old {
        let mut p = p.clone();
        p.multiply_opacity(left);
        still(&p, rect, &Picture { cover, ..*look });
    }
}

fn still(p: &Painter, rect: Rect, look: &Picture<'_>) {
    let s = look.scale;
    let half = rect.height() / 2.;
    let round = look.angle.is_some() || look.shape == "round";
    let radius = if look.shape == "square" { 0. } else { (half * 0.09).max(6. * s) };
    let Some(cover) = look.cover else {
        let fill = theme::tint(look.line, 0.2);
        if round {
            p.circle_filled(rect.center(), half, fill);
        } else {
            p.rect_filled(rect, CornerRadius::same(radius as u8), fill);
        }
        theme::draw_icon(p, rect.center(), rect.height() * 0.22, theme::Icon::Music, look.line);
        return;
    };
    let id = cover_texture(p, cover, rect.width());
    if round {
        p.add(disc(id, rect, look.angle.unwrap_or(0.), 1. / p.ctx().pixels_per_point()));
        p.circle_stroke(rect.center(), half, Stroke::new(1.5 * s, theme::tint(look.line, 0.5)));
        if look.angle.is_some() {
            p.circle_filled(rect.center(), (half * 0.08).max(4. * s), look.back);
        }
    } else {
        image(p, id, rect, radius, look.moving);
    }
}

/// Hình tròn cắt từ giữa ảnh, xoay `angle` radian. `pixel` là cạnh một điểm ảnh trên màn hình: mép
/// mờ dần trong chừng đó để không răng cưa.
pub fn disc(texture: TextureId, rect: Rect, angle: f32, pixel: f32) -> Mesh {
    let sides = (rect.width() * 0.8).clamp(64., 256.) as u32;
    let half = rect.width() / 2.;
    let mut mesh = Mesh::with_texture(texture);
    let vertex = |pos, uv, color| Vertex { pos, uv, color };
    mesh.vertices.push(vertex(rect.center(), pos2(0.5, 0.5), Color32::WHITE));
    for i in 0..sides {
        let a = i as f32 / sides as f32 * TAU;
        let edge = [(half - pixel / 2., Color32::WHITE), (half + pixel / 2., Color32::TRANSPARENT)];
        for (r, color) in edge {
            let pos = rect.center() + Vec2::angled(a + angle) * r;
            let uv = pos2(0.5, 0.5) + Vec2::angled(a) * 0.5 * (r / half).min(1.);
            mesh.vertices.push(vertex(pos, uv, color));
        }
        let (at, next) = (2 * i + 1, 2 * ((i + 1) % sides) + 1);
        mesh.add_triangle(0, at, next);
        mesh.add_triangle(at, at + 1, next);
        mesh.add_triangle(at + 1, next + 1, next);
    }
    mesh
}

// ---------------------------------------------------------------- đĩa than

/// Phần đứng yên của đĩa: rãnh và vệt sáng. Đĩa xoay mà vệt sáng không xoay nên vẽ một lần là đủ.
fn vinyl() -> ColorImage {
    const SIDE: usize = 384;
    let half = SIDE as f32 / 2.;
    let pixels = (0..SIDE * SIDE).map(|i| {
        let at = vec2((i % SIDE) as f32 + 0.5 - half, (i / SIDE) as f32 + 0.5 - half) / half;
        let r = at.length();
        // Ba quãng trơn ngăn các bài, và quãng trơn sát mép.
        let smooth = r > 0.965 || [0.58, 0.7, 0.84].iter().any(|gap| (r - gap).abs() < 0.007);
        let groove = if smooth { 0. } else { ((r * half / 3.2).fract() - 0.5).abs() * 0.05 };
        // Hai vệt sáng đối nhau qua tâm.
        let light = (2. * (at.angle() + 0.8)).cos().max(0.).powi(7) * 0.17;
        let gray = 0.055 + groove + if smooth { light * 0.45 } else { light };
        let alpha = ((1. - r) * half + 0.5).clamp(0., 1.);
        let part = |v: f32| (v * alpha * 255.).round() as u8;
        Color32::from_rgba_premultiplied(part(gray), part(gray), part(gray * 1.05), part(1.))
    });
    ColorImage::new([SIDE, SIDE], pixels.collect())
}

/// Đĩa than với nhãn là ảnh bìa.
pub struct Record<'a> {
    pub cover: Option<&'a Arc<Cover>>,
    pub old: Leaving<'a>,
    pub accent: Color32,
    pub angle: f32,
    /// Từ 0 (cần để bên ngoài) đến 1 (kim trên đĩa).
    pub arm: f32,
    pub progress: f32,
    /// Đang phập phồng theo nhịp.
    pub moving: bool,
}

pub fn record(p: &Painter, rect: Rect, look: &Record<'_>) {
    let side = rect.width();
    let id = texture(p.ctx(), None, 1, vinyl);
    image(p, id, rect, 0., look.moving);

    let label = Rect::from_center_size(rect.center(), Vec2::splat(side * 0.42));
    sticker(p, label, look.cover, look);
    if let Some((cover, left)) = look.old {
        let mut p = p.clone();
        p.multiply_opacity(left);
        sticker(&p, label, cover, look);
    }
    p.circle_filled(rect.center(), side * 0.016, Color32::from_gray(0xD0));

    // Cần đĩa: để bên cạnh khi dừng, khi phát thì dịch dần vào trong theo bài.
    let pivot = rect.left_top() + vec2(0.95, 0.07) * side;
    let play = 99. + 15. * look.progress.clamp(0., 1.);
    let way = Vec2::angled((84. + (play - 84.) * look.arm).to_radians());
    let head = pivot + way * side * 0.62;
    let (metal, dark) = (Color32::from_gray(0xC8), Color32::from_gray(0x30));
    p.circle_filled(pivot, side * 0.055, dark);
    p.line_segment([pivot - way * side * 0.07, head], Stroke::new((side * 0.016).max(1.), metal));
    p.line_segment([head - way * side * 0.09, head], Stroke::new(side * 0.036, metal));
    p.circle_filled(pivot, side * 0.03, metal);
}

/// Nhãn ở giữa đĩa.
fn sticker(p: &Painter, label: Rect, cover: Option<&Arc<Cover>>, look: &Record<'_>) {
    let (accent, angle) = (look.accent, look.angle);
    let half = label.width() / 2.;
    let side = label.width() / 0.42;
    match cover {
        Some(cover) => {
            let id = cover_texture(p, cover, label.width());
            p.add(disc(id, label, angle, 1. / p.ctx().pixels_per_point()));
            p.circle_stroke(
                label.center(),
                half,
                Stroke::new(side * 0.008, Color32::from_gray(20)),
            );
        }
        None => {
            p.circle_filled(label.center(), half, accent);
            // Vạch lệch tâm để thấy đĩa đang xoay.
            let ink = theme::tint(theme::contrast(accent), 0.7);
            for (turn, long) in [(0., 0.5), (PI, 0.34)] {
                let way = Vec2::angled(angle + turn);
                let mid = label.center() + way * half * 0.55;
                let along = way.rot90() * half * long;
                p.line_segment([mid - along, mid + along], Stroke::new(side * 0.012, ink));
            }
        }
    }
}

/// Chữ nhỏ không xuống hàng, căn theo `align`.
pub fn line(
    p: &Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    format: TextFormat,
    width: f32,
) -> Rect {
    let color = format.color;
    let mut job = LayoutJob::single_section(text.to_owned(), format);
    job.wrap = TextWrapping::truncate_at_width(width);
    let galley = p.layout_job(job);
    let rect = align.anchor_size(pos, galley.size());
    p.galley(rect.min, galley, color);
    rect
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textures_are_shared_until_the_picture_changes() {
        let ctx = Context::default();
        let make = || ColorImage::filled([2, 2], Color32::RED);
        let new = || Arc::new(Cover::new(make()));
        let (a, b) = (new(), new());
        let first = texture(&ctx, Some(&a), 0, make);
        assert_eq!(texture(&ctx, Some(&a), 0, || panic!("đã có sẵn")), first);
        assert_ne!(texture(&ctx, Some(&b), 0, make), first);
        assert_ne!(texture(&ctx, Some(&a), 7, make), first);
        assert_ne!(texture(&ctx, None, 0, make), first);
    }

    #[test]
    fn the_record_is_round() {
        let image = vinyl();
        let side = image.width();
        assert_eq!(image.pixels()[0].a(), 0);
        assert_eq!(image.pixels()[side * side / 2 + side / 2].a(), 255);
    }
}
