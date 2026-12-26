//! Hình của bài hát: ảnh bìa, đĩa than và cuộn băng; cùng kho texture dùng chung cho chúng.

use super::session::Cover;
use crate::theme;
use eframe::egui::{
    Align2, Color32, ColorImage, Context, CornerRadius, Id, Painter, Pos2, Rect, Shape, Stroke,
    StrokeKind, TextureHandle, TextureId, TextureOptions, Vec2, pos2, vec2,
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
        const SIDE: usize = 128;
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
        Arc::new(Cover { image: Arc::new(image), color: Color32::from_rgb(244, 124, 92) })
    };
    COVER.get_or_init(make).clone()
}

// ---------------------------------------------------------------- ảnh bìa

pub struct Picture<'a> {
    pub cover: Option<&'a Arc<Cover>>,
    /// "rounded", "square" hoặc "round".
    pub shape: &'a str,
    /// Góc xoay; `None` khi ảnh đứng yên.
    pub angle: Option<f32>,
    /// Màu của khung trống và viền.
    pub line: Color32,
    pub back: Color32,
    pub scale: f32,
}

pub fn picture(p: &Painter, rect: Rect, look: &Picture<'_>) {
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
    let id = texture(p.ctx(), Some(cover), 0, || ColorImage::clone(&cover.image));
    if round {
        p.add(disc(id, rect, look.angle.unwrap_or(0.)));
        // Viền che mép răng cưa của hình tròn ghép từ tam giác.
        p.circle_stroke(rect.center(), half, Stroke::new(1.5 * s, theme::tint(look.line, 0.5)));
        if look.angle.is_some() {
            p.circle_filled(rect.center(), (half * 0.08).max(4. * s), look.back);
        }
    } else {
        let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
        let shape = RectShape::filled(rect, CornerRadius::same(radius as u8), Color32::WHITE);
        p.add(shape.with_texture(id, uv));
    }
}

/// Hình tròn cắt từ giữa ảnh, xoay `angle` radian.
fn disc(texture: TextureId, rect: Rect, angle: f32) -> Mesh {
    let sides = (rect.width() * 0.8).clamp(64., 256.) as u32;
    let mut mesh = Mesh::with_texture(texture);
    let vertex = |pos, uv| Vertex { pos, uv, color: Color32::WHITE };
    mesh.vertices.push(vertex(rect.center(), pos2(0.5, 0.5)));
    for i in 0..sides {
        let a = i as f32 / sides as f32 * TAU;
        let pos = rect.center() + Vec2::angled(a + angle) * rect.width() / 2.;
        mesh.vertices.push(vertex(pos, pos2(0.5, 0.5) + Vec2::angled(a) * 0.5));
        mesh.add_triangle(0, i + 1, (i + 1) % sides + 1);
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

/// Đĩa đang xoay với nhãn là ảnh bìa. `arm` từ 0 (cần để bên ngoài) đến 1 (kim trên đĩa).
pub fn record(
    p: &Painter,
    rect: Rect,
    cover: Option<&Arc<Cover>>,
    accent: Color32,
    angle: f32,
    (arm, progress): (f32, f32),
) {
    let side = rect.width();
    let id = texture(p.ctx(), None, 1, vinyl);
    let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
    p.image(id, rect, uv, Color32::WHITE);

    let label = Rect::from_center_size(rect.center(), Vec2::splat(side * 0.42));
    let half = label.width() / 2.;
    match cover {
        Some(cover) => {
            let id = texture(p.ctx(), Some(cover), 0, || ColorImage::clone(&cover.image));
            p.add(disc(id, label, angle));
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
    p.circle_filled(rect.center(), side * 0.016, Color32::from_gray(0xD0));

    // Cần đĩa: để bên cạnh khi dừng, khi phát thì dịch dần vào trong theo bài.
    let pivot = rect.left_top() + vec2(0.95, 0.07) * side;
    let play = 99. + 15. * progress.clamp(0., 1.);
    let way = Vec2::angled((84. + (play - 84.) * arm).to_radians());
    let head = pivot + way * side * 0.62;
    let (metal, dark) = (Color32::from_gray(0xC8), Color32::from_gray(0x30));
    p.circle_filled(pivot, side * 0.055, dark);
    p.line_segment([pivot - way * side * 0.07, head], Stroke::new((side * 0.016).max(1.), metal));
    p.line_segment([head - way * side * 0.09, head], Stroke::new(side * 0.036, metal));
    p.circle_filled(pivot, side * 0.03, metal);
}

// ---------------------------------------------------------------- băng cassette

pub struct Tape<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    /// Kiểu chữ đậm và thường ở cỡ cho trước.
    pub fonts: &'a dyn Fn(f32, bool, Color32) -> TextFormat,
    pub accent: Color32,
    pub shell: Color32,
    pub progress: f32,
    pub angle: f32,
}

/// Tỉ lệ rộng trên cao của cuộn băng.
pub const TAPE: f32 = 1.56;

pub fn cassette(p: &Painter, rect: Rect, tape: &Tape<'_>) {
    const PAPER: Color32 = Color32::from_rgb(0xF1, 0xE8, 0xD6);
    const INK: Color32 = Color32::from_rgb(0x2A, 0x25, 0x22);
    let h = rect.height();
    let at = |x: f32, y: f32| rect.left_top() + vec2(rect.width() * x, h * y);
    let block = |x: [f32; 2], y: [f32; 2]| Rect::from_min_max(at(x[0], y[0]), at(x[1], y[1]));
    let dark = tape.shell.lerp_to_gamma(Color32::BLACK, 0.35);
    let edge = Stroke::new((h * 0.006).max(0.5), dark);
    p.rect(rect, h * 0.06, tape.shell, edge, StrokeKind::Inside);
    for (x, y) in [(0.03, 0.045), (0.97, 0.045), (0.03, 0.955), (0.97, 0.955)] {
        p.circle_filled(at(x, y), h * 0.016, dark);
    }

    // Phần dày ở đáy, nơi đầu đọc chạm vào băng.
    let foot = [at(0.21, 0.8), at(0.79, 0.8), at(0.83, 1.), at(0.17, 1.)].to_vec();
    p.add(Shape::convex_polygon(foot, tape.shell.lerp_to_gamma(Color32::BLACK, 0.18), edge));
    for x in [0.27, 0.38, 0.62, 0.73] {
        p.circle_filled(at(x, 0.91), h * 0.022, dark);
    }

    let paper = block([0.065, 0.935], [0.085, 0.745]);
    p.rect_filled(paper, h * 0.03, PAPER);
    for y in [[0.235, 0.27], [0.285, 0.298]] {
        p.rect_filled(block([0.065, 0.935], y), 0., tape.accent);
    }
    let pad = h * 0.04;
    let write = |y: f32, text: &str, size: f32, strong: bool, color| {
        let mut job =
            LayoutJob::single_section(text.to_owned(), (tape.fonts)(h * size, strong, color));
        job.wrap = TextWrapping::truncate_at_width(paper.width() - pad * 2.);
        let galley = p.layout_job(job);
        let y = rect.top() + h * y - galley.size().y / 2.;
        p.galley(pos2(paper.left() + pad, y), galley, color);
    };
    write(0.162, tape.title, 0.078, true, INK);
    write(0.69, tape.artist, 0.056, false, INK.lerp_to_gamma(PAPER, 0.25));

    // Ô kính với hai lõi: băng chạy từ lõi trái sang lõi phải.
    let window = block([0.2, 0.8], [0.345, 0.62]);
    p.rect_filled(window, h * 0.04, Color32::from_rgb(0x17, 0x13, 0x11));
    let inside = p.with_clip_rect(window.intersect(p.clip_rect()));
    let gone = tape.progress.clamp(0., 1.);
    for (x, share) in [(0.3, 1. - gone), (0.7, gone)] {
        let c = at(x, 0.4825);
        let hub = h * 0.085;
        // Diện tích băng, chứ không phải bán kính, thay đổi đều theo thời gian.
        let wound = (hub * hub * (1.35 + 2.1 * share)).sqrt();
        inside.circle_filled(c, wound, Color32::from_rgb(0x4A, 0x35, 0x2A));
        p.circle_filled(c, hub, PAPER);
        p.circle_filled(c, hub * 0.66, Color32::from_rgb(0x17, 0x13, 0x11));
        for tooth in 0..6 {
            let way = Vec2::angled(tape.angle + tooth as f32 * TAU / 6.);
            let ends = [c + way * hub * 0.4, c + way * hub * 0.72];
            p.line_segment(ends, Stroke::new(hub * 0.17, PAPER));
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
        let new = || Arc::new(Cover { image: Arc::new(make()), color: Color32::RED });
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
