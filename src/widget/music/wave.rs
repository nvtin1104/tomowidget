//! Hình sóng nhạc, cũng là thanh tua.

use crate::theme;
use eframe::egui::{Color32, Painter, Rect, Shape, Stroke, pos2, vec2};

pub struct Look<'a> {
    pub style: &'a str,
    pub played: Color32,
    pub rest: Color32,
    pub scale: f32,
}

/// Vẽ sóng trong `area`. `progress` là phần đã phát, `None` nếu không biết.
pub fn draw(p: &Painter, area: Rect, levels: &[f32], progress: Option<f32>, look: &Look<'_>) {
    if levels.is_empty() {
        return;
    }
    let split = area.left() + area.width() * progress.unwrap_or(1.).clamp(0., 1.);
    let clip = p.clip_rect();
    let mut left = clip;
    left.max.x = split.min(clip.right());
    let mut right = clip;
    right.min.x = split.max(clip.left());
    for (side, color) in [(left, look.played), (right, look.rest)] {
        if side.is_positive() {
            shape(&p.with_clip_rect(side), area, levels, color, look);
        }
    }
    if progress.is_some() && look.style == "line" {
        let r = 3. * look.scale;
        p.circle_filled(pos2(split, area.bottom() - r), r, look.played);
    }
}

fn shape(p: &Painter, area: Rect, levels: &[f32], color: Color32, look: &Look<'_>) {
    let s = look.scale;
    let step = area.width() / levels.len() as f32;
    let wide = (step * 0.62).max(1.);
    let x = |i: usize| area.left() + step * (i as f32 + 0.5);
    match look.style {
        "line" => {
            let base = area.bottom() - 3. * s;
            let room = area.height() - 5. * s;
            // Hai đầu hạ về đáy để đường sóng khép vào thanh tua.
            let mut points = vec![pos2(area.left(), base)];
            points.extend(levels.iter().enumerate().map(|(i, l)| pos2(x(i), base - room * l)));
            points.push(pos2(area.right(), base));
            let points = curve(&points);
            let fill = theme::tint(color, 0.22);
            for pair in points.windows(2) {
                let quad = vec![pair[0], pair[1], pos2(pair[1].x, base), pos2(pair[0].x, base)];
                // Từng lát lồi một; cả đường thì lõm nên egui không tô được.
                p.add(Shape::convex_polygon(quad, fill, Stroke::NONE));
            }
            p.hline(area.x_range(), base, Stroke::new(1.5 * s, color));
            p.add(Shape::line(points, Stroke::new(1.6 * s, color)));
        }
        "dots" => {
            let side = wide.min(area.height() / 3.);
            let rows = (area.height() / (side * 1.5)).floor().max(1.);
            for (i, level) in levels.iter().enumerate() {
                for row in 0..(level * rows).round().max(1.) as usize {
                    let y = area.bottom() - side / 2. - row as f32 * side * 1.5;
                    p.circle_filled(pos2(x(i), y), side / 2., color);
                }
            }
        }
        style => {
            for (i, level) in levels.iter().enumerate() {
                let height = (area.height() * level).max(wide.min(3. * s));
                let y =
                    if style == "mirror" { area.center().y } else { area.bottom() - height / 2. };
                let bar = Rect::from_center_size(pos2(x(i), y), vec2(wide, height));
                p.rect_filled(bar, (wide / 2.).min(3. * s), color);
            }
        }
    }
}

/// Đường cong Catmull-Rom qua các điểm, không vượt xuống dưới đáy.
fn curve(points: &[eframe::egui::Pos2]) -> Vec<eframe::egui::Pos2> {
    const STEPS: usize = 4;
    let last = points.len() - 1;
    let base = points[0].y;
    let mut out = Vec::with_capacity(last * STEPS + 1);
    for i in 0..last {
        let [a, b, c, d] =
            [i.saturating_sub(1), i, i + 1, (i + 2).min(last)].map(|k| points[k].to_vec2());
        for step in 0..STEPS {
            let t = step as f32 / STEPS as f32;
            let v = b + 0.5
                * t
                * ((c - a) + t * ((2. * a - 5. * b + 4. * c - d) + t * (3. * (b - c) + d - a)));
            out.push(pos2(v.x, v.y.min(base)));
        }
    }
    out.push(points[last]);
    out
}

/// Thời gian ứng với hoành độ `x` trên thanh.
pub fn time_at(area: Rect, x: f32, length: f64) -> f64 {
    f64::from(((x - area.left()) / area.width().max(1.)).clamp(0., 1.)) * length
}

/// Đưa sóng đang vẽ tiến tới `target` sau `dt` giây. Lên nhanh, xuống theo độ mượt.
pub fn ease(levels: &mut Vec<f32>, target: &[f32], smooth: f32, dt: f32) {
    levels.resize(target.len(), 0.);
    for (level, to) in levels.iter_mut().zip(target) {
        let slow = if to > level { 0.02 + smooth * 0.06 } else { 0.03 + smooth * 0.35 };
        *level += (to - *level) * (1. - (-dt / slow).exp());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_maps_to_time_within_the_song() {
        let area = Rect::from_min_size(pos2(20., 0.), vec2(200., 30.));
        assert_eq!(time_at(area, 120., 60.), 30.);
        assert_eq!((time_at(area, -50., 60.), time_at(area, 900., 60.)), (0., 60.));
    }

    #[test]
    fn waves_rise_faster_than_they_fall() {
        let mut levels = vec![];
        ease(&mut levels, &[1.], 0.6, 0.033);
        let up = levels[0];
        levels[0] = 1.;
        ease(&mut levels, &[0.], 0.6, 0.033);
        assert!(up > 1. - levels[0]);
        for _ in 0..200 {
            ease(&mut levels, &[0.], 1., 0.033);
        }
        assert!(levels[0] < 0.001);
    }
}
