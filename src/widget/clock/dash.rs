//! Các kiểu đếm phỏng theo mặt đồng hồ xe máy: số cuộn và màn LCD bảy đoạn.

use super::faces::Digits;
use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

/// Số cuộn chỉ lăn trong khoảng này trước khi đổi số.
pub const ROLL_MS: i64 = 260;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Display {
    Text,
    Reel,
    Lcd,
}

impl Display {
    pub fn read(value: &str) -> Self {
        match value {
            "reel" => Self::Reel,
            "lcd" => Self::Lcd,
            _ => Self::Text,
        }
    }
}

/// Mực để vẽ một dòng số.
#[derive(Clone, Copy)]
pub struct Ink<'a> {
    pub color: Color32,
    /// Nền của ô số cuộn.
    pub panel: Color32,
    /// Dòng sắp hiện, cùng độ dài với dòng đang vẽ, và mức đã lăn 0..1.
    pub next: Option<(&'a str, f32)>,
    /// Đếm ngược thì số lăn xuống.
    pub down: bool,
}

/// Một dòng số theo kiểu đã chọn, dùng để đo lẫn vẽ.
pub enum Row<'a> {
    Text(Digits<'a>),
    Reel(&'a Painter, Digits<'a>, f32),
    Lcd { p: &'a Painter, size: f32, thick: f32, gap: f32 },
}

impl<'a> Row<'a> {
    pub fn new(
        p: &'a Painter,
        display: Display,
        font: &str,
        size: f32,
        weight: f32,
        spacing: f32,
    ) -> Self {
        let digits = || Digits::styled(p, font, size, Some(weight), spacing);
        match display {
            Display::Text => Self::Text(digits()),
            Display::Reel => Self::Reel(p, digits(), size),
            Display::Lcd => {
                let thick = size * (0.075 + (weight - 300.) / 400. * 0.055);
                Self::Lcd { p, size, thick, gap: size * (0.14 + spacing) }
            }
        }
    }

    pub fn cap(&self) -> f32 {
        match self {
            Self::Text(d) | Self::Reel(_, d, _) => d.cap(),
            Self::Lcd { size, .. } => size * 0.8,
        }
    }

    /// Vẽ từ `left` trên đường gốc `baseline` và trả về bề rộng; `ink` là `None` thì chỉ đo.
    pub fn run(&self, text: &str, left: f32, baseline: f32, ink: Option<Ink<'_>>) -> f32 {
        match self {
            Self::Text(d) => d.run(text, left, baseline, ink.map(|i| i.color)),
            Self::Reel(p, d, size) => reel(p, d, *size, text, left, baseline, ink),
            Self::Lcd { p, size, thick, gap } => {
                let mut x = left;
                for c in text.chars() {
                    let wide = if c.is_ascii_digit() { 0.46 } else { 0.12 } * size;
                    if let Some(ink) = ink {
                        let cell = Rect::from_min_max(
                            pos2(x, baseline - self.cap()),
                            pos2(x + wide, baseline),
                        );
                        lcd(p, cell, *thick, c, ink.color);
                    }
                    x += wide + gap;
                }
                (x - left - gap).max(0.)
            }
        }
    }
}

fn reel(
    p: &Painter,
    d: &Digits<'_>,
    size: f32,
    text: &str,
    left: f32,
    baseline: f32,
    ink: Option<Ink<'_>>,
) -> f32 {
    let wide = d.cell() + size * 0.26;
    let tall = d.cap() + size * 0.56;
    let gap = size * 0.07 + d.gap();
    let mut x = left;
    for (i, c) in text.chars().enumerate() {
        if !c.is_ascii_digit() {
            let mark = d.glyph(c).size().x;
            if let Some(ink) = ink {
                d.draw(p, c, x + mark / 2., baseline, ink.color);
            }
            x += mark + gap;
            continue;
        }
        if let Some(ink) = ink {
            let center = pos2(x + wide / 2., baseline - d.cap() / 2.);
            let cell = Rect::from_center_size(center, vec2(wide, tall));
            let round = size * 0.06;
            p.rect_filled(cell, round, ink.panel);
            let inside = p.with_clip_rect(cell.intersect(p.clip_rect()));
            let coming = ink
                .next
                .and_then(|(text, roll)| Some((text.chars().nth(i)?, roll)))
                .filter(|(next, _)| *next != c);
            let way = if ink.down { 1. } else { -1. };
            let roll = coming.map_or(0., |(_, roll)| roll);
            d.draw(&inside, c, center.x, baseline + way * roll * tall, ink.color);
            if let Some((next, roll)) = coming {
                d.draw(&inside, next, center.x, baseline - way * (1. - roll) * tall, ink.color);
            }
            // Tối dần về hai mép để ô trông như mặt trống tròn.
            let dark = Color32::BLACK.gamma_multiply(0.6 * f32::from(ink.panel.a()) / 255.);
            let edge = tall * 0.36;
            let top = Rect::from_min_size(cell.min, vec2(cell.width(), edge));
            shade(p, top, dark, Color32::TRANSPARENT);
            let bottom = top.translate(vec2(0., tall - edge));
            shade(p, bottom, Color32::TRANSPARENT, dark);
        }
        x += wide + gap;
    }
    (x - left - gap).max(0.)
}

fn shade(p: &Painter, r: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(r.left_top(), top);
    mesh.colored_vertex(r.right_top(), top);
    mesh.colored_vertex(r.left_bottom(), bottom);
    mesh.colored_vertex(r.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    p.add(mesh);
}

/// Các đoạn sáng của mỗi số, theo thứ tự: trên, phải trên, phải dưới, dưới, trái dưới, trái
/// trên, giữa.
const LIT: [u8; 10] = [
    0b0111111, 0b0000110, 0b1011011, 0b1001111, 0b1100110, 0b1101101, 0b1111101, 0b0000111,
    0b1111111, 0b1101111,
];

fn lcd(p: &Painter, cell: Rect, thick: f32, c: char, color: Color32) {
    // Nghiêng nhẹ như màn xe.
    let lean = |at: Pos2| pos2(at.x + (cell.center().y - at.y) * 0.09, at.y);
    let dot = |y: f32| {
        let half = thick * 0.62;
        let at = pos2(cell.center().x, y);
        let corners = [vec2(-1., -1.), vec2(1., -1.), vec2(1., 1.), vec2(-1., 1.)];
        let shape = corners.map(|v| lean(at + v * half)).to_vec();
        p.add(Shape::convex_polygon(shape, color, Stroke::NONE));
    };
    let Some(digit) = c.to_digit(10) else {
        match c {
            ':' => {
                dot(cell.top() + cell.height() * 0.3);
                dot(cell.top() + cell.height() * 0.7);
            }
            '.' => dot(cell.bottom() - thick * 0.62),
            '·' => dot(cell.center().y),
            _ => {}
        }
        return;
    };
    let half = thick / 2.;
    let r = cell.shrink(half);
    let mid = r.center().y;
    let ends = [
        (r.left_top(), r.right_top()),
        (r.right_top(), pos2(r.right(), mid)),
        (pos2(r.right(), mid), r.right_bottom()),
        (r.left_bottom(), r.right_bottom()),
        (pos2(r.left(), mid), r.left_bottom()),
        (r.left_top(), pos2(r.left(), mid)),
        (pos2(r.left(), mid), pos2(r.right(), mid)),
    ];
    let ghost = color.gamma_multiply(0.09);
    for (i, (a, b)) in ends.into_iter().enumerate() {
        let on = LIT[digit as usize] >> i & 1 == 1;
        let along = (b - a).normalized();
        let side = vec2(-along.y, along.x) * half;
        let (a, b) = (a + along * thick * 0.12, b - along * thick * 0.12);
        let tip = along * half;
        let shape = [a, a + tip + side, b - tip + side, b, b - tip - side, a + tip - side];
        let shape = shape.map(lean).to_vec();
        p.add(Shape::convex_polygon(shape, if on { color } else { ghost }, Stroke::NONE));
    }
}

/// Mức đã lăn 0..1 khi còn `ms` mili giây nữa là đổi số.
pub fn rolled(ms: i64) -> Option<f32> {
    if !(1..=ROLL_MS).contains(&ms) {
        return None;
    }
    let t = 1. - ms as f32 / ROLL_MS as f32;
    Some(t * t * (3. - 2. * t))
}

/// Bao lâu nữa cần vẽ lại, khi còn `ms` mili giây nữa là đổi số.
pub fn next_frame(ms: i64) -> i64 {
    if ms > ROLL_MS { ms - ROLL_MS } else { 16 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reels_roll_only_right_before_the_change() {
        assert_eq!(rolled(1000), None);
        assert_eq!(rolled(0), None);
        let steps: Vec<_> = [260, 200, 130, 60, 1].map(|ms| rolled(ms).unwrap()).to_vec();
        assert!(steps.is_sorted() && steps[0] == 0. && steps[4] > 0.99, "{steps:?}");
        assert_eq!((next_frame(1000), next_frame(100)), (740, 16));
    }
}
