//! Hình sóng nhạc, cũng là thanh tua.

use crate::theme;
use eframe::egui::epaint::{Mesh, PathStroke};
use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};
use std::f32::consts::{PI, TAU};

pub struct Look<'a> {
    pub style: &'a str,
    pub played: Color32,
    pub rest: Color32,
    /// Màu ở đầu kia khi sóng chuyển màu từ trái sang phải; `rest` khi đó không dùng tới.
    pub second: Option<Color32>,
    pub scale: f32,
    /// Chỗ các ngọn sóng đã trôi tới, xem [`drift`].
    pub phase: f32,
    /// Góc bo của khung khi sóng nằm sát đáy khung.
    pub radius: f32,
}

/// Màu của một phần sóng: một màu, hoặc chuyển dần theo chiều ngang.
#[derive(Clone, Copy)]
struct Tone {
    from: Color32,
    to: Color32,
}

impl Tone {
    /// `part` từ 0 (trái) đến 1 (phải).
    fn at(self, part: f32) -> Color32 {
        self.from.lerp_to_gamma(self.to, part.clamp(0., 1.))
    }

    fn faded(self, share: f32) -> Self {
        Self { from: theme::tint(self.from, share), to: theme::tint(self.to, share) }
    }

    fn stroke(self, width: f32, area: Rect) -> PathStroke {
        if self.from == self.to {
            return PathStroke::new(width, self.from);
        }
        PathStroke::new_uv(width, move |_, at| self.at((at.x - area.left()) / area.width()))
    }
}

impl Look<'_> {
    fn tones(&self) -> [Tone; 2] {
        match self.second {
            Some(to) => {
                let tone = Tone { from: self.played, to };
                [tone, tone.faded(0.35)]
            }
            None => [self.played, self.rest].map(|c| Tone { from: c, to: c }),
        }
    }
}

/// Đưa các ngọn sóng trôi tiếp `dt` giây, nhạc càng lớn càng nhanh.
pub fn drift(phase: &mut f32, levels: &[f32], dt: f32) {
    // Quay vòng sau rất lâu để số không lớn tới mức mất độ chính xác.
    *phase = (*phase + dt * (0.12 + 0.8 * mean(levels))) % 1000.;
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
    for (side, tone) in [left, right].into_iter().zip(look.tones()) {
        if side.is_positive() {
            shape(&p.with_clip_rect(side), area, levels, tone, look);
        }
    }
    if progress.is_some() && look.style == "sparks" {
        // Lúc yên không còn hạt nào, nên cần một vạch để thấy chỗ tua.
        let y = area.bottom() - 1. * look.scale;
        for (from, to, tone) in [(area.left(), split, 0), (split, area.right(), 1)] {
            let ends = vec![pos2(from, y), pos2(to, y)];
            p.add(Shape::line(ends, look.tones()[tone].stroke(1.5 * look.scale, area)));
        }
    }
    if progress.is_some() && look.style == "line" {
        let r = 3. * look.scale;
        p.circle_filled(pos2(split, area.bottom() - r), r, look.played);
    }
}

fn shape(p: &Painter, area: Rect, levels: &[f32], tone: Tone, look: &Look<'_>) {
    let s = look.scale;
    let part = |x: f32| (x - area.left()) / area.width();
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
            for pair in points.windows(2) {
                let quad = vec![pair[0], pair[1], pos2(pair[1].x, base), pos2(pair[0].x, base)];
                let fill = theme::tint(tone.at(part(pair[0].x)), 0.22);
                // Từng lát lồi một; cả đường thì lõm nên egui không tô được.
                p.add(Shape::convex_polygon(quad, fill, Stroke::NONE));
            }
            let ends = vec![pos2(area.left(), base), pos2(area.right(), base)];
            p.add(Shape::line(ends, tone.stroke(1.5 * s, area)));
            p.add(Shape::line(points, tone.stroke(1.6 * s, area)));
        }
        "dots" => {
            let side = wide.min(area.height() / 3.);
            let rows = (area.height() / (side * 1.5)).floor().max(1.);
            for (i, level) in levels.iter().enumerate() {
                for row in 0..(level * rows).round().max(1.) as usize {
                    let y = area.bottom() - side / 2. - row as f32 * side * 1.5;
                    p.circle_filled(pos2(x(i), y), side / 2., tone.at(part(x(i))));
                }
            }
        }
        "flow" => hills(p, area, levels, tone, look),
        "string" => strings(p, area, levels, tone, look),
        "glow" => glow(p, area, levels, tone, look),
        "sparks" => sparks(p, area, levels, tone, look),
        style => {
            for (i, level) in levels.iter().enumerate() {
                let height = (area.height() * level).max(wide.min(3. * s));
                let y =
                    if style == "mirror" { area.center().y } else { area.bottom() - height / 2. };
                let bar = Rect::from_center_size(pos2(x(i), y), vec2(wide, height));
                p.rect_filled(bar, (wide / 2.).min(3. * s), tone.at(part(x(i))));
            }
        }
    }
}

fn mean(levels: &[f32]) -> f32 {
    levels.iter().sum::<f32>() / levels.len().max(1) as f32
}

/// Trung bình của ba phần đều nhau: âm trầm, âm giữa, âm cao.
fn thirds(levels: &[f32]) -> [f32; 3] {
    let cut = |i: usize| levels.len() * i / 3;
    std::array::from_fn(|i| mean(&levels[cut(i)..cut(i + 1)]))
}

/// Góc bo ăn vào đáy khung bao nhiêu ở chỗ cách mép `aside`.
fn corner(radius: f32, aside: f32) -> f32 {
    let x = (radius - aside).clamp(0., radius);
    radius - (radius * radius - x * x).sqrt()
}

/// Ba lớp đồi trôi ngược chiều nhau: lớp đầu theo âm trầm, lớp cuối theo âm cao.
fn hills(p: &Painter, area: Rect, levels: &[f32], tone: Tone, look: &Look<'_>) {
    // Số ngọn, tốc độ trôi, độ lệch và độ đậm của từng lớp.
    const LAYERS: [(f32, f32, f32, f32); 3] =
        [(1.2, 0.16, 0., 0.3), (2.1, -0.21, 0.37, 0.38), (3.1, 0.29, 0.71, 0.46)];
    // Sát góc bo thì chia mịn hơn để cung tròn không gãy khúc.
    let mut columns = vec![area.left()];
    while let Some(x) = columns.last().copied().filter(|x| *x < area.right()) {
        let aside = (x - area.left()).min(area.right() - x);
        let step = if aside < look.radius + 4. * look.scale { 0.75 } else { 4. };
        columns.push((x + step * look.scale).min(area.right()));
    }
    let soft = 1. / p.ctx().pixels_per_point();
    for ((humps, speed, shift, share), loud) in LAYERS.into_iter().zip(thirds(levels)) {
        let tone = tone.faded(share);
        let mut mesh = Mesh::default();
        for (i, x) in columns.iter().copied().enumerate() {
            let part = (x - area.left()) / area.width();
            let wave = |humps: f32, speed: f32| {
                0.5 + 0.5 * (TAU * (part * humps + look.phase * speed + shift)).sin()
            };
            // Nhịp chậm chồng lên để các ngọn không cao bằng nhau.
            let hump = 0.25 + 0.55 * wave(humps, speed) + 0.2 * wave(humps * 0.4, -speed * 0.6);
            let aside = (x - area.left()).min(area.right() - x);
            let ground = area.bottom() - corner(look.radius, aside);
            let top = area.bottom() - area.height() * (0.04 + 0.96 * loud * hump);
            let top = top.min(ground);
            let color = tone.at(part);
            // Mép trên nhòe một điểm ảnh, vì lưới tam giác không được khử răng cưa.
            mesh.colored_vertex(pos2(x, top - soft), Color32::TRANSPARENT);
            mesh.colored_vertex(pos2(x, top), color);
            mesh.colored_vertex(pos2(x, ground), color);
            if i > 0 {
                let a = (i as u32 - 1) * 3;
                for k in [a, a + 1] {
                    mesh.add_triangle(k, k + 1, k + 3);
                    mesh.add_triangle(k + 1, k + 3, k + 4);
                }
            }
        }
        p.add(mesh);
    }
}

/// Một sợi dây rung giữa hai đầu cố định, và bóng mờ của nó.
fn strings(p: &Painter, area: Rect, levels: &[f32], tone: Tone, look: &Look<'_>) {
    // Mức trung bình của cả dải hiếm khi cao, nên phóng lên cho dây rung thấy rõ.
    let [low, middle, high] = thirds(levels).map(|l| (l * 1.7).min(1.));
    let steps = (area.width() / (2.5 * look.scale)).ceil().clamp(24., 240.) as usize;
    for (ghost, share) in [(1., 0.35), (0., 1.)] {
        let points = (0..=steps).map(|i| {
            let x = i as f32 / steps as f32;
            let swing = |turns: f32, speed: f32, shift: f32| {
                (TAU * (x * turns + look.phase * speed + ghost * shift)).sin()
            };
            let y = 0.6 * low * swing(1.5, 0.7, 0.2)
                + 0.42 * middle * swing(4.1, -1.1, 0.35)
                + 0.28 * high * swing(10.3, 1.7, 0.5);
            let y = (y * (PI * x).sin()).clamp(-1., 1.) * 0.46;
            pos2(area.left() + area.width() * x, area.center().y + area.height() * y)
        });
        let width = (area.height() / 26.).clamp(1.4 * look.scale, 3. * look.scale);
        p.add(Shape::line(points.collect(), tone.faded(share).stroke(width, area)));
    }
}

/// Đường sáng có quầng, cùng ánh phản chiếu mờ bên dưới.
fn glow(p: &Painter, area: Rect, levels: &[f32], tone: Tone, look: &Look<'_>) {
    let s = look.scale;
    let part = |x: f32| (x - area.left()) / area.width();
    let halo = (area.height() * 0.2).min(14. * s);
    let base = area.top() + area.height() * 0.64;
    let last = levels.len() - 1;
    // Độ cao để âm, vì `curve` giữ cho đường không vượt xuống dưới đáy.
    let mut points = vec![pos2(area.left(), 0.)];
    points.extend((0..=last).map(|i| {
        let near = levels[i.saturating_sub(1)] + 2. * levels[i] + levels[(i + 1).min(last)];
        pos2(area.left() + area.width() * (i as f32 + 0.5) / levels.len() as f32, -near / 4.)
    }));
    points.push(pos2(area.right(), 0.));
    let points = curve(&points);
    let (up, down) = (base - area.top() - halo, area.bottom() - base - halo);
    for (room, share) in [(-down, 0.3), (up, 1.)] {
        let tone = tone.faded(share);
        let line: Vec<_> =
            points.iter().map(|at| pos2(at.x, base + room * at.y.max(-1.))).collect();
        // Hai quầng chồng nhau: rộng và mờ, rồi hẹp và rõ.
        for (reach, light) in [(halo, 0.22), (halo * 0.4, 0.4)] {
            let mut mesh = Mesh::default();
            for (i, at) in line.iter().enumerate() {
                // Mờ dần ở hai đầu, không thì lúc im tiếng quầng bị cắt thẳng như một dải băng.
                let end = (at.x - area.left()).min(area.right() - at.x) / halo.max(1.);
                let color = theme::tint(tone.at(part(at.x)), light * end.clamp(0., 1.));
                mesh.colored_vertex(pos2(at.x, at.y - reach), Color32::TRANSPARENT);
                mesh.colored_vertex(*at, color);
                mesh.colored_vertex(pos2(at.x, at.y + reach), Color32::TRANSPARENT);
                if i > 0 {
                    let a = (i as u32 - 1) * 3;
                    for k in [a, a + 1] {
                        mesh.add_triangle(k, k + 1, k + 3);
                        mesh.add_triangle(k + 1, k + 3, k + 4);
                    }
                }
            }
            p.add(mesh);
        }
        p.add(Shape::line(line, tone.stroke(1.8 * s, area)));
    }
}

/// Số hạt nhiều nhất, để khung rộng cũng không tốn máy.
const SPARKS: f32 = 90.;

/// Các hạt sáng bay lên rồi tắt dần. Âm ở quãng nào lớn thì quãng đó có nhiều hạt.
fn sparks(p: &Painter, area: Rect, levels: &[f32], tone: Tone, look: &Look<'_>) {
    let s = look.scale;
    const HALO: f32 = 2.4;
    let big = (2.6 * s).min(area.height() / 9.);
    let room = area.shrink2(vec2((big * HALO).min(area.width() / 2.), big * HALO));
    let count = (area.width() / (4. * s)).clamp(12., SPARKS) as usize;
    let average = mean(levels);
    let clip = p.clip_rect().x_range();
    for i in 0..count {
        // Mỗi hạt có bộ số riêng không đổi, nên không phải nhớ gì giữa các khung hình.
        let [aside, speed, start, shy, reach, size] =
            std::array::from_fn(|k| scatter(i as u32 * 8 + k as u32));
        let life = (look.phase * (0.7 + 0.9 * speed) + start).fract();
        let across = (i as f32 + aside) / count as f32;
        let loud = 0.6 * levels[(across * levels.len() as f32) as usize % levels.len()];
        let shown = ((loud + 0.4 * average - 0.45 * shy) / 0.18).clamp(0., 1.);
        let light = shown * (life / 0.12).min(1.) * (1. - life).sqrt();
        let sway = (TAU * (life + aside)).sin() * 3. * s;
        let x = (room.left() + room.width() * across + sway).clamp(room.left(), room.right());
        let y = room.bottom() - room.height() * (0.5 + 0.5 * reach) * life;
        let r = big * (0.5 + 0.5 * size) * (1. - 0.4 * life);
        if light < 0.01 || x + r * HALO < clip.min || x - r * HALO > clip.max {
            continue;
        }
        let color = theme::tint(tone.at((x - area.left()) / area.width()), light);
        p.circle_filled(pos2(x, y), r * HALO, theme::tint(color, 0.22));
        p.circle_filled(pos2(x, y), r, color);
    }
}

/// Số ngẫu nhiên cố định từ 0 đến 1 của hạt giống `seed`.
fn scatter(seed: u32) -> f32 {
    let mut n = seed.wrapping_add(1).wrapping_mul(0x9E37_79B1);
    n = (n ^ (n >> 15)).wrapping_mul(0x85EB_CA77);
    n = (n ^ (n >> 13)).wrapping_mul(0xC2B2_AE3D);
    (n ^ (n >> 16)) as f32 / u32::MAX as f32
}

/// Các cột đứng quanh một hình tròn, từ bán kính `inner` ra tối đa `outer`. Âm trầm ở dưới, âm cao
/// ở trên, hai nửa giống nhau.
pub fn ring(
    p: &Painter,
    center: Pos2,
    (inner, outer): (f32, f32),
    levels: &[f32],
    look: &Look<'_>,
) {
    let [tone, _] = look.tones();
    let room = (PI * inner / (4.5 * look.scale)).max(8.) as usize;
    let half = levels.len().min(room);
    let step = PI / half.max(1) as f32;
    let stroke = (step * inner * 0.55).max(1.);
    for i in 0..half {
        let level = levels[i * levels.len() / half];
        let up = i as f32 / half as f32;
        let long = (outer - inner) * (0.07 + 0.93 * level);
        for side in [-1., 1.] {
            let way = Vec2::angled(PI / 2. + side * (i as f32 + 0.5) * step);
            let ends = [center + way * inner, center + way * (inner + long)];
            p.line_segment(ends, Stroke::new(stroke, tone.at(up)));
        }
    }
}

/// Đường cong Catmull-Rom qua các điểm, không vượt xuống dưới đáy.
fn curve(points: &[Pos2]) -> Vec<Pos2> {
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
    fn corners_are_only_cut_near_the_edge() {
        assert_eq!((corner(20., 0.), corner(20., 20.), corner(20., 300.)), (20., 0., 0.));
        assert_eq!(corner(0., 0.), 0.);
        assert!(corner(20., 3.) > corner(20., 10.));
    }

    #[test]
    fn every_group_of_tones_counts_even_with_few_bands() {
        assert_eq!(thirds(&[0.25, 0.25, 0.5, 0.5, 1., 1.]), [0.25, 0.5, 1.]);
        assert_eq!(thirds(&[]), [0.; 3]);
    }

    #[test]
    fn glowing_waves_and_sparks_stay_inside() {
        use eframe::egui::Context;
        let ctx = Context::default();
        let shapes = |style, area: Rect, levels: &[f32], phase| {
            let look = Look {
                style,
                played: Color32::WHITE,
                rest: Color32::GRAY,
                second: None,
                scale: 1.,
                phase,
                radius: 0.,
            };
            let mut frame = ctx.run_ui(Default::default(), |ui| {
                let p = ui.painter().with_clip_rect(Rect::EVERYTHING);
                draw(&p, area, levels, Some(0.4), &look);
            });
            frame.textures_delta.clear();
            frame.shapes.into_iter().map(|s| s.shape).collect::<Vec<_>>()
        };
        for (style, count) in ["glow", "sparks"].into_iter().zip([12, SPARKS as usize * 4 + 2]) {
            for (wide, high) in [(268., 36.), (120., 16.), (520., 120.)] {
                let area = Rect::from_min_size(pos2(40., 60.), vec2(wide, high));
                for loud in [vec![0.; 48], vec![1.; 48], vec![0., 1., 0., 1., 1., 0.], vec![1.]] {
                    for phase in [0., 1.3, 999.9] {
                        let all = shapes(style, area, &loud, phase);
                        assert!(!all.is_empty() && all.len() <= count, "{style} {}", all.len());
                        for shape in all {
                            let rect = shape.visual_bounding_rect();
                            assert!(area.expand(1.).contains_rect(rect), "{style} {rect} {area}");
                        }
                    }
                }
            }
        }
        // Yên lặng thì chỉ còn vạch tua, nhạc lớn thì nhiều hạt hơn nhạc nhỏ.
        let area = Rect::from_min_size(Pos2::ZERO, vec2(268., 60.));
        let count = |loud| shapes("sparks", area, &[loud; 48], 1.3).len();
        assert_eq!(count(0.), 2);
        assert!(count(0.8) > count(0.2) && count(0.2) > 2);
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
