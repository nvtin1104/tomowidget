//! Hình thức của đếm giờ và đếm ngược: đọc cài đặt, tính cỡ và vẽ. Không giữ trạng thái, nên
//! widget thật, bản xem trước và ảnh của từng mẫu đều vẽ qua đây.

use super::dash::{Display, Ink, Row};
use super::frame;
use crate::theme;
use crate::widget::Values;
use eframe::egui::{Color32, Painter, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};

const DIGIT_SIZE: f32 = 34.;

#[derive(Clone, Copy, PartialEq)]
enum Progress {
    None,
    Line,
    Segments,
    Fill,
}

/// Cài đặt đã đọc sẵn. Mọi độ dài chưa nhân `scale`.
pub struct Skin<'a> {
    v: &'a Values,
    pub display: Display,
    pub scale: f32,
    /// Góc bo của cửa sổ, tính bằng điểm thật: `scale` không đổi nó, chỉ ảnh mẫu mới thu nhỏ.
    radius: f32,
    progress: Progress,
    thick: f32,
    pad: f32,
    digit: f32,
    caption: Option<f32>,
    /// Chỗ dành cho đôi mắt phía trên chữ số.
    face: f32,
    /// Cùng tư thế với khung khi tô tiến trình lên tai.
    pub ears: [f32; 2],
}

/// Điều cần hiện ở một thời điểm.
pub struct Reading<'a> {
    /// `HH:MM:SS`, có thể kèm `.cc`.
    pub text: &'a str,
    /// Phần của `text` là giây hoặc phần trăm giây, tính theo số ký tự cuối.
    pub tail: usize,
    pub caption: &'a str,
    pub fraction: Option<f32>,
    /// Dòng kế tiếp và mức đã lăn tới nó, cho số cuộn.
    pub next: Option<(String, f32)>,
    pub down: bool,
    /// Độ mờ của chữ khi các nút phủ lên.
    pub fade: f32,
    /// Độ mờ khi tạm dừng.
    pub dim: f32,
}

impl<'a> Skin<'a> {
    pub fn read(v: &'a Values) -> Self {
        let display = Display::read(v.str("display"));
        let progress = match v.str("progress_style") {
            _ if !v.bool("progress") => Progress::None,
            "segments" => Progress::Segments,
            "fill" => Progress::Fill,
            _ => Progress::Line,
        };
        Self {
            v,
            display,
            scale: v.f32("scale"),
            radius: v.f32("window.radius"),
            progress,
            thick: v.f32("progress_size"),
            pad: v.f32("pad"),
            digit: DIGIT_SIZE * v.f32("digit_size"),
            caption: v.bool("caption").then(|| v.f32("caption_size")),
            face: frame::face_height(v),
            ears: [0.; 2],
        }
    }

    /// Bỏ phần giờ khi chưa cần tới.
    pub fn short(&self) -> bool {
        self.v.str("format") == "short"
    }

    /// Cỡ cửa sổ cho chữ `text`, không nhỏ hơn `min` để các nút còn đủ chỗ.
    pub fn size(&self, p: &Painter, text: &str, min: f32) -> Vec2 {
        // Bề rộng dành sẵn cho mỗi ký tự; bộ chữ rộng hơn thì đo thật.
        let cell = |c: char| match c {
            '.' => 4.,
            ':' => 10.,
            _ => 19.,
        };
        let cells: f32 = text.chars().map(cell).sum();
        let base = cells * self.digit / DIGIT_SIZE + 10.;
        let measured = self.measure(p, text);
        let side = 2. * self.pad;
        let base = if self.display == Display::Text { base } else { 0. };
        let width = (base.max(measured) + side).max(min);
        let caption = self.caption.map_or(0., |size| size + 8.);
        let bar = match self.progress {
            Progress::Line | Progress::Segments => (self.thick - 2.).max(0.),
            _ => 0.,
        };
        let height = 66. + (self.digit - DIGIT_SIZE) + (self.pad - 14.) + bar;
        // Ô cuộn cao hơn chữ số.
        let height = if self.display == Display::Reel { height + self.digit * 0.2 } else { height };
        vec2(width, height.max(50.) + caption + self.face) * self.scale
    }

    /// Phần khung dành cho số và nút, bên dưới đôi mắt.
    pub fn content(&self, mut full: Rect) -> Rect {
        full.min.y += self.face * self.scale;
        full
    }

    fn rows<'p>(&self, p: &'p Painter, size: f32) -> [Row<'p>; 2] {
        let v = self.v;
        [1., v.f32("tail_size")].map(|k| {
            let (font, weight) = (v.str("font"), v.f32("weight"));
            Row::new(p, self.display, font, size * k, weight, v.f32("spacing"))
        })
    }

    /// Bề rộng ở tỉ lệ 1, coi như phần giây to bằng phần chính.
    fn measure(&self, p: &Painter, text: &str) -> f32 {
        let [row, _] = self.rows(p, self.digit);
        row.run(&self.separated(text), 0., 0., None)
    }

    fn separated(&self, text: &str) -> String {
        match self.v.str("separator") {
            "dot" => text.replace(':', "·"),
            "space" => text.replace(':', " "),
            _ => text.to_owned(),
        }
    }

    /// Vẽ vào `full`. Nền cửa sổ do app vẽ trước.
    pub fn paint(&self, p: &Painter, full: Rect, r: &Reading<'_>) {
        let (v, s) = (self.v, self.scale);
        let accent = v.color("accent").gamma_multiply(r.dim);
        let track = v.color("digits").gamma_multiply(0.09);
        let pad = self.pad * s;
        let inner = self.content(full);
        let mut body = inner.shrink2(vec2(pad, 0.));
        match (self.progress, r.fraction) {
            (Progress::Fill, Some(fraction)) => {
                let right = full.left() + full.width() * fraction;
                // Tai cũng đổ màu theo khung.
                let top = full.top() - frame::ears(v, s);
                let clip = Rect::from_min_max(pos2(full.left(), top), pos2(right, full.bottom()));
                let p = p.with_clip_rect(clip.intersect(p.clip_rect()));
                let color = accent.gamma_multiply(0.24);
                if !frame::fill(&p, v, full, s, self.radius, self.ears, color) {
                    p.rect_filled(full, self.radius, color);
                }
            }
            (Progress::Line | Progress::Segments, Some(fraction)) => {
                let thick = self.thick * s;
                let bottom = full.bottom() - 5. * s;
                let bar = Rect::from_min_max(
                    pos2(full.left() + pad, bottom - thick),
                    pos2(full.right() - pad, bottom),
                );
                if self.progress == Progress::Line {
                    line(p, bar, fraction, track, accent);
                } else {
                    segments(p, bar, fraction, 3. * s, track, accent);
                }
            }
            _ => {}
        }
        if let Some(size) = self.caption {
            self.caption(p, inner, &mut body, size * s, r);
        }
        self.digits(p, body, r);
    }

    fn caption(&self, p: &Painter, full: Rect, body: &mut Rect, size: f32, r: &Reading<'_>) {
        let (v, s) = (self.v, self.scale);
        let color = v.color("caption_color").gamma_multiply(r.fade);
        let font = theme::semibold(size);
        let width = full.width() - 24. * s;
        let text = super::truncated(p, r.caption.to_owned(), font, color, width);
        let top = v.str("caption_side") == "top";
        let y = if top {
            let y = full.top() + 8. * s + size / 2.;
            body.min.y = y + size / 2.;
            y
        } else {
            let y = full.bottom() - (12. + self.bar_height()) * s - size / 2.;
            body.max.y = y - size / 2.;
            y
        };
        p.galley(pos2(full.center().x - text.size().x / 2., y - text.size().y / 2.), text, color);
    }

    fn bar_height(&self) -> f32 {
        if matches!(self.progress, Progress::Line | Progress::Segments) { self.thick } else { 2. }
    }

    fn digits(&self, p: &Painter, rect: Rect, r: &Reading<'_>) {
        let v = self.v;
        let text = self.separated(r.text);
        let at = text.char_indices().rev().nth(r.tail.max(1) - 1).map_or(0, |(i, _)| i);
        let (head, tail) = text.split_at(at);
        // Chỉ lăn khi hai dòng dài bằng nhau, nếu không các ô sẽ lệch.
        let next = r.next.as_ref().map(|(text, roll)| (self.separated(text), *roll));
        let next = next.as_ref().filter(|(next, _)| next.len() == text.len());
        let mut size = self.digit * self.scale;
        let mut rows = self.rows(p, size);
        // Kiểu chữ thường đã có khoảng thở sẵn ở dấu ngăn, các kiểu khác thì chèn thêm.
        let join = |size: f32| match self.display {
            Display::Text => 0.,
            Display::Lcd => size * 0.14,
            _ => size * 0.07,
        };
        let width = |rows: &[Row<'_>; 2], size: f32| {
            rows[0].run(head, 0., 0., None) + join(size) + rows[1].run(tail, 0., 0., None)
        };
        let mut wide = width(&rows, size);
        if wide > rect.width() {
            size *= rect.width() / wide * 0.97;
            rows = self.rows(p, size);
            wide = width(&rows, size);
        }
        let two = v.bool("two_tone");
        let ink = |end: bool| {
            let (color, panel) =
                if end && two { ("digits_alt", "panel_alt") } else { ("digits", "panel") };
            let next = next.and_then(|(text, roll)| {
                let (head, tail) = text.split_at_checked(at)?;
                Some((if end { tail } else { head }, *roll))
            });
            Some(Ink {
                color: v.color(color).gamma_multiply(r.fade * r.dim),
                panel: v.color(panel).gamma_multiply(r.fade),
                next,
                down: r.down,
            })
        };
        let left = rect.center().x - wide / 2.;
        let baseline = rect.center().y + rows[0].cap() / 2.;
        let after = left + rows[0].run(head, left, baseline, ink(false)) + join(size);
        rows[1].run(tail, after, baseline, ink(true));
    }
}

fn line(p: &Painter, bar: Rect, fraction: f32, track: Color32, color: Color32) {
    let round = bar.height() / 2.;
    p.rect_filled(bar, round, track);
    let done = Rect::from_min_size(bar.min, vec2(bar.width() * fraction, bar.height()));
    p.rect_filled(done, round.min(done.width() / 2.), color);
}

/// 12 đoạn; đoạn đang chạy sáng một phần.
fn segments(p: &Painter, bar: Rect, fraction: f32, gap: f32, track: Color32, color: Color32) {
    const COUNT: usize = 12;
    let width = (bar.width() - gap * (COUNT - 1) as f32) / COUNT as f32;
    for i in 0..COUNT {
        let at = bar.min + vec2(i as f32 * (width + gap), 0.);
        let part = (fraction * COUNT as f32 - i as f32).clamp(0., 1.);
        line(p, Rect::from_min_size(at, vec2(width, bar.height())), part, track, color);
    }
}

/// Ảnh thu nhỏ của một bộ giá trị, có cả nền cửa sổ, vừa trong `rect`.
pub fn sample(p: &Painter, rect: Rect, id: &str, values: &Values, caption: &str) {
    let mut skin = Skin::read(values);
    let countdown = id == "countdown";
    let text = match (countdown, skin.short(), values.bool("precision")) {
        (true, true, _) => "04:59",
        (true, false, _) => "00:04:59",
        (_, true, true) => "00:12.48",
        (_, true, false) => "00:12",
        (_, false, true) => "00:00:12.48",
        _ => "00:00:12",
    };
    skin.scale = 1.;
    let head = vec2(0., frame::ears(values, 1.));
    let extra = frame::extra(values, 1.);
    let full = skin.size(p, text, 0.) + head + extra;
    skin.scale = (rect.width() / full.x).min(rect.height() / full.y).min(1.);
    let mut full = Rect::from_center_size(rect.center(), full * skin.scale);
    full.min.y += head.y * skin.scale;
    full.max -= extra * skin.scale;
    skin.radius *= skin.scale;
    let fill = values.color("window.background").gamma_multiply(values.f32("window.opacity"));
    let edge = if values.bool("window.border") { 0.32 } else { 0. };
    let edge = Stroke::new(1., values.color("window.edge").gamma_multiply(edge));
    if !frame::body(p, values, full, skin.scale, skin.radius, Default::default(), &mut vec![]) {
        p.rect(full, skin.radius, fill, edge, StrokeKind::Inside);
    }
    let fraction = if countdown { 0.7 } else { 0.21 };
    let reading = Reading {
        text,
        tail: 2,
        caption,
        fraction: Some(fraction),
        next: None,
        down: countdown,
        fade: 1.,
        dim: 1.,
    };
    skin.paint(p, full, &reading);
    frame::sample(p, values, full, skin.scale);
}

/// `HH:MM:SS` thành `MM:SS` khi được phép và phần giờ bằng 0.
pub fn trim_hours(text: String, allowed: bool) -> String {
    match text.strip_prefix("00:") {
        Some(rest) if allowed => rest.to_owned(),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::{Widget, all_settings, clock::Clock};
    use eframe::egui::{Context, Shape};

    #[test]
    fn hours_disappear_only_when_zero_and_allowed() {
        for (text, allowed, expected) in [
            ("00:05:00", true, "05:00"),
            ("00:05:00", false, "00:05:00"),
            ("01:00:00", true, "01:00:00"),
            ("100:00:00", true, "100:00:00"),
        ] {
            assert_eq!(trim_hours(text.into(), allowed), expected);
        }
    }

    #[test]
    fn default_look_keeps_the_old_window_sizes() {
        let ctx = Context::default();
        theme::install(&ctx);
        let widget = Clock::new("timer", "");
        for (caption, text, expected) in [
            (false, "00:00:00", vec2(172., 66.)),
            (false, "00:00:00.00", vec2(214., 66.)),
            (true, "00:00:00", vec2(172., 86.)),
        ] {
            let stored = [("caption".to_owned(), caption.into())].into();
            let values = Values::resolve(&all_settings(&widget), &stored);
            let mut out = ctx.run_ui(Default::default(), |ui| {
                assert_eq!(Skin::read(&values).size(ui.painter(), text, 140.), expected);
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn templates_are_valid_distinct_and_keep_how_the_widget_is_used() {
        for id in ["timer", "countdown"] {
            let widget = Clock::new(id, "");
            let groups = all_settings(&widget);
            let mut seen: Vec<Values> = vec![];
            for template in widget.templates() {
                let mut stored: std::collections::BTreeMap<_, _> = [
                    ("scale".to_owned(), 1.5.into()),
                    ("caption".to_owned(), true.into()),
                    ("spacing".to_owned(), 0.2.into()),
                    ("shape_tail".to_owned(), true.into()),
                    ("shape_eyes".to_owned(), true.into()),
                    ("shape".to_owned(), "cat".into()),
                ]
                .into();
                template.apply(&widget.settings(), &mut stored);
                assert!(!stored.contains_key("spacing"));
                let values = Values::resolve(&groups, &stored);
                assert_eq!(values.str("shape"), "cat");
                assert!(values.bool("shape_tail") && values.bool("shape_eyes"));
                assert!(values.bool("caption") && values.f32("scale") == 1.5);
                // Giá trị sai khóa hoặc ngoài khoảng sẽ bị resolve bỏ qua.
                let mut expected = values.clone();
                for (key, value) in &template.values {
                    expected.set(key, value.clone());
                }
                assert!(values.same(&expected), "{}", template.name);
                assert!(seen.iter().all(|v| !v.same(&values)), "{}", template.name);
                seen.push(values);
            }
            assert_eq!(seen.len(), 5);
        }
    }

    /// Phần đổ nền phải trùng khít khung, kể cả góc bo, ở mọi cỡ ảnh mẫu.
    #[test]
    fn filled_sample_matches_its_frame() {
        let ctx = Context::default();
        theme::install(&ctx);
        let widget = Clock::new("countdown", "");
        let stored = [
            ("progress".to_owned(), true.into()),
            ("progress_style".to_owned(), "fill".into()),
            ("window.radius".to_owned(), 18.0.into()),
        ]
        .into();
        let values = Values::resolve(&all_settings(&widget), &stored);
        for width in [60., 120., 400.] {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                let area = Rect::from_min_size(pos2(0., 0.), vec2(width, 54.));
                sample(ui.painter(), area, "countdown", &values, "");
            });
            out.textures_delta.clear();
            let rects: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Rect(r) => Some((r.rect, r.corner_radius)),
                    _ => None,
                })
                .collect();
            assert_eq!(rects.len(), 2);
            assert_eq!(rects[0], rects[1], "{width}");
        }
    }

    /// Mẫu nào cũng phải đủ chỗ cho chữ số, không bị thu nhỏ âm thầm.
    #[test]
    fn every_template_fits_its_digits() {
        let ctx = Context::default();
        theme::install(&ctx);
        for id in ["timer", "countdown"] {
            let widget = Clock::new(id, "");
            for template in widget.templates() {
                let mut stored = Default::default();
                template.apply(&widget.settings(), &mut stored);
                let values = Values::resolve(&all_settings(&widget), &stored);
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    let skin = Skin::read(&values);
                    for text in ["88:88:88", "88:88"] {
                        let size = skin.size(ui.painter(), text, 0.);
                        let room = size.x - 2. * skin.pad;
                        assert!(skin.measure(ui.painter(), text) <= room, "{}", template.name);
                    }
                });
                out.textures_delta.clear();
            }
        }
    }
}
