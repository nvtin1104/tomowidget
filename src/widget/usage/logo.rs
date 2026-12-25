//! Logo chính thức của từng công cụ. Nguồn và điều khoản ở `assets/logos/README.md`.

use super::source::Tool;
use crate::theme;
use eframe::egui::{
    Color32, ColorImage, Id, Painter, Pos2, Rect, TextureFilter, TextureHandle, TextureOptions,
    Vec2, pos2,
};

/// Hình dùng trên nền `back`. OpenAI có bản riêng cho nền sáng.
fn file(tool: Tool, back: Color32) -> (&'static str, &'static [u8]) {
    macro_rules! logo {
        ($name:literal) => {
            ($name, include_bytes!(concat!("../../../assets/logos/", $name)))
        };
    }
    match tool {
        Tool::Claude => logo!("claude-code.png"),
        Tool::Codex if theme::contrast(back) == theme::TEXT => logo!("codex-on-dark.png"),
        Tool::Codex => logo!("codex-on-light.png"),
        Tool::Antigravity => logo!("antigravity.png"),
    }
}

fn decode(png: &[u8]) -> ColorImage {
    let image = image::load_from_memory(png).expect("logo đi kèm app phải đọc được").to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, &image)
}

/// Vẽ logo lọt trong hình tròn bán kính `r`. `back` là màu nền phía sau.
pub fn draw(p: &Painter, tool: Tool, c: Pos2, r: f32, back: Color32) {
    let (name, png) = file(tool, back);
    let id = Id::unique(("logo", name));
    let texture = p.ctx().data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
        // Hình 256 px thường vẽ ở cỡ 20 đến 60 px, nên cần mipmap để không bị răng cưa.
        let options =
            TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR };
        let texture = p.ctx().load_texture(name, decode(png), options);
        p.ctx().data_mut(|d| d.insert_temp(id, texture.clone()));
        texture
    });
    // Phần có hình chiếm chỗ khác nhau trong từng tệp: ô bo góc có lề, cung có hai chân ở góc.
    let half = r * match tool {
        Tool::Claude => 0.72,
        Tool::Codex => 0.66,
        Tool::Antigravity => 0.6,
    };
    let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
    p.image(texture.id(), Rect::from_center_size(c, Vec2::splat(half * 2.)), uv, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_logo_is_a_square_picture() {
        for tool in Tool::ALL {
            for back in [Color32::BLACK, Color32::WHITE] {
                let image = decode(file(tool, back).1);
                assert_eq!(image.resolution(), [256, 256], "{tool:?}");
                assert!(image.pixels().iter().any(|p| p.a() == 255), "{tool:?}");
            }
        }
        let codex = |back| file(Tool::Codex, back).0;
        assert_ne!(codex(Color32::BLACK), codex(Color32::WHITE));
    }
}
