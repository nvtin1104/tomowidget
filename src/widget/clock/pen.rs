//! Bút vẽ vector chung cho nhân vật và khung hình con vật.

use eframe::egui::{Color32, Painter, Pos2, Shape, Stroke, vec2};
use std::f32::consts::TAU;

pub const PINK: Color32 = Color32::from_rgb(0xF5, 0x9A, 0xA8);
pub const DARK: Color32 = Color32::from_rgb(0x3A, 0x2C, 0x35);

pub fn darker(c: Color32, amount: f32) -> Color32 {
    c.lerp_to_gamma(DARK, amount)
}

pub fn lighter(c: Color32, amount: f32) -> Color32 {
    c.lerp_to_gamma(Color32::WHITE, amount)
}

/// Bút vẽ theo đơn vị riêng. Mọi mảng tô đều lồi vì egui tô sai hình lõm.
#[derive(Clone, Copy)]
pub struct Pen<'a> {
    pub p: &'a Painter,
    pub origin: Pos2,
    pub k: f32,
    pub flip: f32,
}

impl Pen<'_> {
    pub fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x * self.flip, y) * self.k
    }

    pub fn moved(mut self, x: f32, y: f32) -> Self {
        self.origin = self.at(x, y);
        self
    }

    pub fn edge(&self) -> Stroke {
        Stroke::new(0.8 * self.k, DARK)
    }

    pub fn fill(&self, points: impl IntoIterator<Item = (f32, f32)>, color: Color32, edge: Stroke) {
        let points = points.into_iter().map(|(x, y)| self.at(x, y)).collect();
        self.p.add(Shape::convex_polygon(points, color, edge));
    }

    pub fn poly(&self, points: &[(f32, f32)], color: Color32) {
        self.fill(points.iter().copied(), color, self.edge());
    }

    /// Phần elip từ góc `from` tới `to`, dây cung khép lại.
    pub fn arc(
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

    pub fn blob(&self, c: (f32, f32), r: (f32, f32), color: Color32) {
        self.arc(c, r, [0., TAU], color, self.edge());
    }

    pub fn dot(&self, c: (f32, f32), r: (f32, f32), color: Color32) {
        self.arc(c, r, [0., TAU], color, Stroke::NONE);
    }

    pub fn line(&self, points: &[(f32, f32)], width: f32, color: Color32) {
        let points: Vec<_> = points.iter().map(|&(x, y)| self.at(x, y)).collect();
        for end in [points.first(), points.last()].into_iter().flatten() {
            self.p.circle_filled(*end, width / 2. * self.k, color);
        }
        self.p.add(Shape::line(points, Stroke::new(width * self.k, color)));
    }

    /// Tay, chân, đuôi: nét dày có viền, uốn mềm qua các điểm.
    pub fn rope(&self, points: &[(f32, f32)], width: f32, color: Color32) {
        let points = &smooth(points);
        self.line(points, width + 1.6, DARK);
        self.line(points, width, color);
    }
}

/// Đường cong Catmull-Rom đi qua mọi điểm.
pub fn smooth(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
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
