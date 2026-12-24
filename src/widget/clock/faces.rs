//! Vẽ mặt đồng hồ. Chữ số nằm trong ô rộng bằng nhau để không nhảy khi đổi giây.

use super::settings::Look;
use crate::i18n::t as tr;
use crate::theme::{self, MUTED, TEXT};
use eframe::egui::{Color32, FontId, Painter, Pos2, Stroke, Vec2, pos2, vec2};
use jiff::civil::DateTime;
use std::f32::consts::TAU;

const TIME_SIZE: f32 = 46.0;
const DIAL_RADIUS: f32 = 58.0;

struct Digits<'a> {
    p: &'a Painter,
    font: FontId,
    cell: f32,
    cap_top: f32,
    cap_bottom: f32,
}

impl<'a> Digits<'a> {
    fn new(p: &'a Painter, name: &str, size: f32) -> Self {
        let font = theme::digits(name, size);
        let mut cell = 0.0_f32;
        for d in '0'..='9' {
            cell = cell.max(p.layout_no_wrap(d.into(), font.clone(), TEXT).size().x);
        }
        let zero = p.layout_no_wrap("0".into(), font.clone(), TEXT).mesh_bounds;
        Self { p, font, cell, cap_top: zero.top(), cap_bottom: zero.bottom() }
    }

    fn cap(&self) -> f32 {
        self.cap_bottom - self.cap_top
    }

    /// Vẽ từ `left` trên đường gốc `baseline`; `color` là `None` thì chỉ đo.
    fn run(&self, text: &str, left: f32, baseline: f32, color: Option<Color32>) -> f32 {
        let mut x = left;
        for c in text.chars() {
            let g = self.p.layout_no_wrap(c.into(), self.font.clone(), Color32::PLACEHOLDER);
            let w = if c.is_ascii_digit() { self.cell } else { g.size().x };
            if let Some(color) = color {
                let at = pos2(x + (w - g.size().x) / 2.0, baseline - self.cap_bottom);
                self.p.galley(at, g, color);
            }
            x += w;
        }
        x - left
    }
}

/// Giữ cố định độ rộng từng ô số khi đồng hồ đổi giây.
pub fn counter(
    p: &Painter,
    text: &str,
    font: &str,
    size: f32,
    rect: eframe::egui::Rect,
    color: Color32,
) {
    let mut digits = Digits::new(p, font, size);
    let mut width = digits.run(text, 0., 0., None);
    if width > rect.width() {
        digits = Digits::new(p, font, size * rect.width() / width * 0.97);
        width = digits.run(text, 0., 0., None);
    }
    digits.run(
        text,
        rect.center().x - width / 2.,
        rect.center().y + digits.cap() / 2.,
        Some(color),
    );
}
fn hour_minute(look: &Look<'_>, t: DateTime) -> String {
    if look.twelve_hour {
        format!("{}:{:02}", (t.hour() + 11) % 12 + 1, t.minute())
    } else {
        format!("{:02}:{:02}", t.hour(), t.minute())
    }
}

fn paint_digital(
    p: &Painter,
    look: &Look<'_>,
    t: DateTime,
    size: f32,
    center: Option<Pos2>,
) -> Vec2 {
    let big = Digits::new(p, look.font, size);
    let small = Digits::new(p, look.font, size * 0.42);
    let main = hour_minute(look, t);
    let seconds = format!("{:02}", t.second());
    let half = if t.hour() < 12 { tr("SA") } else { tr("CH") };
    let half_font = theme::semibold(size * 0.24);

    let main_w = big.run(&main, 0.0, 0.0, None);
    let mut side_w = 0.0_f32;
    if look.seconds {
        side_w = small.run(&seconds, 0.0, 0.0, None);
    }
    if look.twelve_hour {
        let g = p.layout_no_wrap(half.into(), half_font.clone(), TEXT);
        side_w = side_w.max(g.size().x);
    }
    let gap = if side_w > 0.0 { size * 0.14 } else { 0.0 };
    let total = vec2(main_w + gap + side_w, big.cap());

    if let Some(c) = center {
        let left = c.x - total.x / 2.0;
        let baseline = c.y + total.y / 2.0;
        let (hour, minute) = main.split_at(main.len() - 2);
        let offset = big.run(hour, left, baseline, Some(look.values.color("hour")));
        big.run(minute, left + offset, baseline, Some(look.values.color("minute")));
        let side = left + main_w + gap;
        if look.seconds {
            small.run(&seconds, side, baseline, Some(look.values.color("second")));
        }
        if look.twelve_hour {
            let g = p.layout_no_wrap(half.into(), half_font, MUTED);
            let top = baseline - total.y - g.mesh_bounds.top();
            p.galley(pos2(side, top), g, MUTED);
        }
    }
    total
}

/// Kích thước phần chính, chưa kể lề và dòng chân.
pub fn measure(p: &Painter, look: &Look<'_>, t: DateTime) -> Vec2 {
    if look.face == "analog" {
        Vec2::splat(DIAL_RADIUS * 2.0 * look.scale)
    } else {
        // 10 giờ sáng và tối: đủ hai chữ số, đủ cả hai nhãn buổi.
        let at = |hour| t.date().at(hour, 0, 0, 0);
        let [am, pm] =
            [10, 22].map(|h| paint_digital(p, look, at(h), TIME_SIZE * look.scale, None));
        am.max(pm)
    }
}

pub fn paint(p: &Painter, look: &Look<'_>, t: DateTime, accent: Color32, center: Pos2, zoom: f32) {
    if look.face == "analog" {
        paint_analog(p, look, t, accent, center, DIAL_RADIUS * look.scale * zoom);
    } else {
        paint_digital(p, look, t, TIME_SIZE * look.scale * zoom, Some(center));
    }
}

fn paint_analog(p: &Painter, look: &Look<'_>, t: DateTime, accent: Color32, c: Pos2, r: f32) {
    let at = |turn: f32, dist: f32| {
        let a = (turn - 0.25) * TAU;
        c + vec2(a.cos(), a.sin()) * dist * r
    };
    let v = look.values;
    if v.str("dial") == "ring" {
        p.circle_stroke(c, r, Stroke::new(1.5, accent));
    }
    if v.bool("roman") {
        for (i, label) in ["XII", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI"]
            .iter()
            .enumerate()
        {
            theme::text(
                p,
                at(i as f32 / 12., 0.71),
                eframe::egui::Align2::CENTER_CENTER,
                label,
                theme::semibold(r * 0.16),
                TEXT,
            );
        }
    }
    for i in 0..60 {
        if v.str("ticks") == "none" || (v.str("ticks") == "hours" && i % 5 != 0) {
            continue;
        }
        let turn = i as f32 / 60.0;
        let (from, color, w) = match i {
            0 => (0.84, accent, 0.030),
            i if i % 15 == 0 => (0.86, TEXT, 0.026),
            i if i % 5 == 0 => (0.90, theme::white(130), 0.020),
            _ => (0.95, theme::white(46), 0.014),
        };
        if v.str("dial") == "dots" {
            p.circle_filled(at(turn, 0.94), (w * r * 1.2).max(0.7), color);
            continue;
        }
        p.line_segment([at(turn, from), at(turn, 0.99)], Stroke::new((w * r).max(1.0), color));
    }
    let fraction =
        if v.str("motion") == "smooth" { t.subsec_nanosecond() as f32 / 1e9 } else { 0. };
    let sec = (f32::from(t.second()) + fraction) / 60.0;
    let min = (f32::from(t.minute()) + sec) / 60.0;
    let hour = (f32::from(t.hour() % 12) + min) / 12.0;
    let hand = |turn: f32, len: f32, w: f32, color: Color32| {
        let (tail, tip) = (at(turn + 0.5, 0.0), at(turn, len));
        p.line_segment([tail, tip], Stroke::new(w * r, color));
        p.circle_filled(tip, w * r / 2.0, color);
    };
    hand(hour, 0.50, 0.075, v.color("hour"));
    hand(min, 0.76, 0.050, v.color("minute"));
    if look.seconds {
        p.line_segment(
            [at(sec + 0.5, 0.16), at(sec, 0.84)],
            Stroke::new((0.02 * r).max(1.0), v.color("second")),
        );
    }
    p.circle_filled(c, r * 0.065, if look.seconds { accent } else { TEXT });
    p.circle_filled(c, r * 0.025, theme::contrast(if look.seconds { accent } else { TEXT }));
}

pub fn foot(
    p: &Painter,
    center: Pos2,
    label: &str,
    value: &str,
    font: FontId,
    colors: [Color32; 2],
) {
    let size = font.size;
    let label = p.layout_no_wrap(label.into(), font, colors[0]);
    let value = p.layout_no_wrap(value.into(), theme::semibold(size), colors[1]);
    let gap = if value.size().x > 0.0 { size * 0.45 } else { 0.0 };
    let left = center.x - (label.size().x + gap + value.size().x) / 2.0;
    let top = center.y - label.size().y / 2.0;
    let after = left + label.size().x + gap;
    p.galley(pos2(left, top), label, colors[0]);
    p.galley(pos2(after, top), value, colors[1]);
}

pub fn foot_width(p: &Painter, label: &str, value: &str, font: &FontId) -> f32 {
    let size = font.size;
    p.layout_no_wrap(label.into(), font.clone(), MUTED).size().x
        + p.layout_no_wrap(value.into(), theme::semibold(size), MUTED).size().x
        + size * 0.45
}

/// Bề rộng của ngày dài nhất trong năm: mọi thứ của mọi tháng, với ngày hai chữ số.
pub fn date_width(p: &Painter, format: &str, t: DateTime, font: &FontId) -> f32 {
    let mut widest = 0_f32;
    for month in 1..=12 {
        for day in 20..=26 {
            let date = jiff::civil::date(t.year(), month, day).at(0, 0, 0, 0);
            widest = widest.max(foot_width(p, &crate::i18n::date(format, date), "", font));
        }
    }
    widest
}

/// Vạch thời gian còn lại ở mép dưới.
pub fn progress(p: &Painter, left: f32, right: f32, y: f32, fraction: f32, color: Color32) {
    p.line_segment([pos2(left, y), pos2(right, y)], Stroke::new(2.0, theme::white(20)));
    let x = left + (right - left) * fraction;
    p.line_segment([pos2(left, y), pos2(x, y)], Stroke::new(2.0, color));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counter_columns_keep_their_width() {
        let ctx = eframe::egui::Context::default();
        theme::install(&ctx);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            for &(name, _) in theme::DIGIT_FONTS {
                let d = Digits::new(ui.painter(), name, 32.);
                for (before, after) in [
                    ("00:00:09", "00:00:10"),
                    ("00:59:59", "01:00:00"),
                    ("11:11:11.11", "88:88:88.88"),
                ] {
                    assert_eq!(d.run(before, 0., 0., None), d.run(after, 0., 0., None));
                }
            }
        });
        output.textures_delta.clear();
    }
}
