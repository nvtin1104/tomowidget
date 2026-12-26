//! Thanh tua: mảnh, dày hoặc gợn sóng.

use crate::theme;
use eframe::egui::{Color32, Painter, Rect, Shape, Stroke, pos2, vec2};
use std::f32::consts::TAU;

/// `progress` là phần đã phát, `None` nếu app không báo độ dài bài.
pub fn draw(
    p: &Painter,
    area: Rect,
    style: &str,
    progress: Option<f32>,
    (played, rest): (Color32, Color32),
    s: f32,
) {
    let y = area.center().y;
    let split = area.left() + area.width() * progress.unwrap_or(0.).clamp(0., 1.);
    let line = |from: f32, to: f32, thick: f32, color| {
        let rect = Rect::from_min_max(pos2(from, y - thick / 2.), pos2(to, y + thick / 2.));
        p.rect_filled(rect, thick / 2., color);
    };
    match style {
        "thick" => {
            let thick = 8. * s;
            line(area.left(), area.right(), thick, rest);
            if progress.is_some() {
                // Đầu bài vẫn thấy một chấm tròn thay vì một vệt méo.
                line(area.left(), split.max(area.left() + thick), thick, played);
            }
        }
        "wavy" => {
            line(split, area.right(), 2.5 * s, rest);
            let (swing, turn) = (2.4 * s, TAU / (13. * s));
            let steps = ((split - area.left()) / (1.5 * s)).ceil().max(1.) as usize;
            let points = (0..=steps).map(|i| {
                let x = (split - area.left()) * i as f32 / steps as f32;
                // Hạ dần về đường thẳng ở chỗ đang phát để nối liền với nút tròn.
                let calm = ((split - area.left() - x) / (6. * s)).min(1.);
                pos2(area.left() + x, y + swing * calm * (x * turn).sin())
            });
            p.add(Shape::line(points.collect(), Stroke::new(2.5 * s, played)));
        }
        _ => {
            line(area.left(), area.right(), 3. * s, rest);
            line(area.left(), split, 3. * s, played);
        }
    }
    if progress.is_some() && style != "thick" {
        let at = pos2(split, y);
        if style == "wavy" {
            p.rect_filled(Rect::from_center_size(at, vec2(3.5, 11.) * s), 1.75 * s, played);
        } else {
            p.circle_filled(at, 4.5 * s, played);
        }
    }
}

/// Màu phần chưa phát, nhạt dần từ màu chữ.
pub fn rest(text: Color32) -> Color32 {
    theme::tint(text, 0.22)
}
