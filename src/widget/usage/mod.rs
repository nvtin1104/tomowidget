//! Theo dõi các công cụ lập trình bằng AI: widget token ở đây, widget hạn mức ở [`limits`].

mod antigravity;
mod claude;
mod cli;
mod codex;
pub mod limits;
mod logo;
pub mod setup;
mod source;

use super::clock::settings::{slider, toggle};
use super::{Cx, Manifest, SettingField, SettingGroup, Tick, Values, Widget};
use super::{settings_button, truncated};
use crate::i18n::{self, Lang, t, tf};
use crate::theme::{self, Role};
use eframe::egui::{Align2, Color32, Galley, Painter, Pos2, Rect, Ui, Vec2, pos2, vec2};
use jiff::civil::Date;
use jiff::{ToSpan, ZonedDateTime};
use serde_json::Value;
use source::{Entry, Snapshot, Status};
use std::sync::{Arc, Mutex, PoisonError};

pub use source::Tool;

const PAD: Vec2 = vec2(16., 14.);
/// Bề rộng phần nội dung ở tỉ lệ 1; số dài hơn thì khung nới ra.
const WIDTH: f32 = 248.;
/// Chiều cao cột cao nhất của biểu đồ ở tỉ lệ 1.
const CHART: f32 = 56.;

/// Những gì làm widget phải vẽ lại: công cụ, phiên bản dữ liệu, ngày.
type Seen = (Tool, u64, Date);

#[derive(Default)]
pub struct Usage {
    seen: Mutex<Option<Seen>>,
}

pub fn tools() -> [(&'static str, &'static str); 3] {
    Tool::ALL.map(|tool| (tool.id(), tool.name()))
}

impl Widget for Usage {
    fn spawn(&self) -> Arc<dyn Widget> {
        Arc::new(Self::default())
    }

    fn manifest(&self) -> Manifest {
        Manifest {
            id: "usage".into(),
            name: "Token AI".into(),
            version: "1.0.0".into(),
            description: "Token AI".into(),
        }
    }

    fn settings(&self) -> Vec<SettingGroup> {
        let periods = [("week", t("7 ngày")), ("month", t("30 ngày"))];
        vec![
            SettingGroup::new(
                t("Số liệu"),
                vec![
                    SettingField::choice("tool", t("Công cụ"), &tools()),
                    SettingField::choice("period", t("Khoảng thời gian"), &periods),
                    toggle("chart", t("Hiện biểu đồ theo ngày"), true),
                    toggle("details", t("Hiện chi tiết"), true),
                    toggle("cache", t("Tính cả token đọc từ cache"), false),
                ],
            ),
            SettingGroup::new(
                t("Giao diện"),
                vec![
                    slider("scale", t("Kích thước"), [0.7, 2.5, 0.05], 1.),
                    SettingField::choice("font", t("Phông chữ số"), theme::DIGIT_FONTS),
                    SettingField::color("digits", t("Màu chữ số"), Role::Text),
                    SettingField::color("label_color", t("Màu chữ"), Role::Muted),
                    SettingField::color("accent", t("Màu nhấn"), Role::Accent),
                ],
            ),
        ]
    }

    fn load_state(&self, _: &Value) {}

    fn save_state(&self) -> Value {
        Value::Null
    }

    fn tick(&self, values: &Values) -> Tick {
        let tool = Tool::from_id(values.str("tool"));
        let (_, version) = source::watch(tool);
        let new = Some((tool, version, ZonedDateTime::now().date()));
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        Tick { changed: std::mem::replace(&mut *seen, new) != new, sound: None }
    }

    fn natural_size(&self, ui: &Ui, values: &Values) -> Option<Vec2> {
        let mut values = values.clone();
        values.set("scale", 1.);
        Some(View::read(&values).lay_out(ui.painter(), &values, None))
    }

    fn ui(&self, ui: &mut Ui, cx: &mut Cx<'_>) -> Vec2 {
        let full = ui.max_rect();
        let size = View::read(cx.values).lay_out(ui.painter(), cx.values, Some(full.min));
        if !cx.preview && ui.rect_contains_pointer(full) {
            settings_button(ui, cx);
        }
        size
    }
}

// ---------------------------------------------------------------- số liệu

/// Các ngày của khoảng thời gian, cũ trước, ngày cuối là hôm nay.
fn days(period: &str, now: &ZonedDateTime) -> Vec<Date> {
    let count = if period == "month" { 30 } else { 7 };
    (0..count).rev().map(|back| now.date().saturating_sub(back.days())).collect()
}

/// Cộng các lượt gọi vào từng ngày theo giờ địa phương.
fn by_day(entries: &[Entry], days: &[Date], now: &ZonedDateTime) -> Vec<Entry> {
    let start = |day: &Date| {
        let at = day.to_zoned_datetime(now.time_zone().clone());
        at.map_or(i64::MAX, |z| z.timestamp().as_second())
    };
    let starts: Vec<_> = days.iter().map(start).collect();
    let mut all = vec![Entry::default(); days.len()];
    for e in entries {
        let Some(i) = starts.partition_point(|s| *s <= e.at).checked_sub(1) else { continue };
        all[i].input += e.input;
        all[i].output += e.output;
        all[i].cache_read += e.cache_read;
        all[i].cache_write += e.cache_write;
    }
    all
}

/// Số rút gọn: 950, 3,2K, 12,4M, 124M.
fn compact(n: u64) -> String {
    if n < 1000 {
        return n.to_string();
    }
    let mut value = n as f64 / 1000.;
    let mut unit = 0;
    // 999,96K làm tròn thành 1000K nên phải sang đơn vị sau từ trước đó.
    while value >= 999.5 && unit < 3 {
        value /= 1000.;
        unit += 1;
    }
    let text = if value < 99.95 { format!("{value:.1}") } else { format!("{value:.0}") };
    let text =
        if matches!(i18n::lang(), Lang::Vi | Lang::Es) { text.replace('.', ",") } else { text };
    text + ["K", "M", "B", "T"][unit]
}

/// Nội dung đã sẵn sàng để vẽ.
struct View {
    title: &'static str,
    /// Tổng và lời chú, hoặc lời báo khi chưa có số.
    main: Result<(String, String), &'static str>,
    details: Option<String>,
    /// Từng ngày trong biểu đồ và số token của ngày đó.
    chart: Vec<(Date, u64)>,
}

impl View {
    fn read(v: &Values) -> Self {
        let tool = Tool::from_id(v.str("tool"));
        Self::new(tool, &source::watch(tool).0, v, &ZonedDateTime::now())
    }

    fn new(tool: Tool, data: &Snapshot, v: &Values, now: &ZonedDateTime) -> Self {
        let mut view = Self { title: tool.name(), main: Err(""), details: None, chart: vec![] };
        view.main = match data.status {
            Status::Loading => Err(t("Đang đọc dữ liệu…")),
            Status::Missing => Err(t("Không tìm thấy dữ liệu trên máy này")),
            Status::Broken => Err(t("Không đọc được dữ liệu của phiên bản này")),
            Status::Ready => {
                let period = v.str("period");
                let days = days(period, now);
                let used = by_day(&data.entries, &days, now);
                let count = |e: &Entry| {
                    let read = if v.bool("cache") { e.cache_read } else { 0 };
                    e.input + e.cache_write + e.output + read
                };
                let caption = match period {
                    "month" => t("token trong 30 ngày"),
                    _ => t("token trong 7 ngày"),
                };
                let sum = |f: fn(&Entry) -> u64| compact(used.iter().map(f).sum());
                view.details = v.bool("details").then(|| {
                    // Ghi cache cũng là token gửi vào, chỉ khác cách tính tiền.
                    [
                        tf("Vào {}", sum(|e| e.input + e.cache_write)),
                        tf("Ra {}", sum(|e| e.output)),
                        tf("Cache {}", sum(|e| e.cache_read)),
                    ]
                    .join("  ·  ")
                });
                let total = used.iter().map(count).sum();
                if v.bool("chart") {
                    view.chart = days.into_iter().zip(used.iter().map(count)).collect();
                }
                Ok((compact(total), caption.into()))
            }
        };
        view
    }

    /// Đo, và vẽ nếu có `origin`. Trả về cỡ khung gồm cả lề.
    fn lay_out(&self, p: &Painter, v: &Values, origin: Option<Pos2>) -> Vec2 {
        let s = v.f32("scale");
        let (digits, label, accent) =
            (v.color("digits"), v.color("label_color"), v.color("accent"));
        let line = |text: &str, size: f32, color| {
            p.layout_no_wrap(text.to_owned(), theme::body(size * s), color)
        };
        let main = self.main.as_ref().ok().map(|(number, caption)| {
            let font = theme::digits(v.str("font"), 32. * s);
            (p.layout_no_wrap(number.clone(), font, digits), line(caption, 12., label))
        });
        let details = self.details.as_ref().map(|d| line(d, 11.5, label));

        let gap = 7. * s;
        let mut width = WIDTH * s;
        if let Some((number, caption)) = &main {
            width = width.max(number.size().x + gap + caption.size().x);
        }
        width = width.max(details.as_ref().map_or(0., |d| d.size().x));

        let pad = PAD * s;
        let at = origin.unwrap_or_default() + pad;
        let draw = origin.is_some();
        let mut y = at.y;
        // Chừa chỗ cho nút cài đặt ở góc.
        let title =
            truncated(p, self.title.into(), theme::semibold(13. * s), digits, width - 20. * s);
        let height = title.size().y;
        if draw {
            p.galley(pos2(at.x, y), title, digits);
        }
        y += height + 3. * s;

        match (&self.main, main) {
            (_, Some((number, caption))) => {
                let size = number.size();
                if draw {
                    // Hai cỡ chữ đứng trên cùng một đường chân chữ.
                    let foot = |g: &Galley| g.rows[0].glyphs.first().map_or(0., |c| c.pos.y);
                    let beside = pos2(at.x + size.x + gap, y + foot(&number) - foot(&caption));
                    p.galley(pos2(at.x, y), number, digits);
                    p.galley(beside, caption, label);
                }
                y += size.y;
            }
            (Err(message), None) => {
                let text = p.layout((*message).to_owned(), theme::body(12. * s), label, width);
                y += 3. * s;
                let height = text.size().y;
                if draw {
                    p.galley(pos2(at.x, y), text, label);
                }
                y += height;
            }
            (Ok(_), None) => {}
        }
        if let Some(details) = details {
            y += 2. * s;
            let height = details.size().y;
            if draw {
                p.galley(pos2(at.x, y), details, label);
            }
            y += height;
        }
        if !self.chart.is_empty() {
            y += 10. * s;
            let area = Rect::from_min_size(pos2(at.x, y), vec2(width, (CHART + 32.) * s));
            if draw {
                self.draw_chart(p, area, s, [digits, label, accent]);
            }
            y = area.bottom();
        }
        vec2(width, y - at.y) + pad * 2.
    }

    /// Mỗi ngày một cột, hôm nay đậm nhất. Đủ chỗ thì ghi số trên từng cột.
    fn draw_chart(&self, p: &Painter, area: Rect, s: f32, colors: [Color32; 3]) {
        let [digits, label, accent] = colors;
        let week = self.chart.len() <= 7;
        let most = self.chart.iter().map(|(_, n)| *n).max().unwrap_or(0).max(1);
        let step = area.width() / self.chart.len() as f32;
        let wide = step * if week { 0.62 } else { 0.7 };
        let base = area.bottom() - 16. * s;
        let last = self.chart.len() - 1;
        for (i, (day, n)) in self.chart.iter().enumerate() {
            let x = area.left() + step * (i as f32 + 0.5);
            let height = (CHART * s * (*n as f64 / most as f64) as f32).max(2. * s);
            let bar =
                Rect::from_min_max(pos2(x - wide / 2., base - height), pos2(x + wide / 2., base));
            let strength = match (i == last, *n) {
                (_, 0) => 0.18,
                (true, _) => 1.,
                (false, _) => 0.45,
            };
            p.rect_filled(bar, (wide * 0.25).min(3. * s), theme::tint(accent, strength));
            if week {
                let color = if i == last { digits } else { label };
                let font = theme::body(9.5 * s);
                if *n > 0 {
                    let top = pos2(x, bar.top() - 2. * s);
                    theme::text(p, top, Align2::CENTER_BOTTOM, &compact(*n), font.clone(), color);
                }
                let name = t(super::clock::DAYS[day.weekday().to_monday_zero_offset() as usize]);
                theme::text(p, pos2(x, area.bottom()), Align2::CENTER_BOTTOM, name, font, color);
            }
        }
        if !week {
            let font = theme::body(10. * s);
            let first = i18n::date("short", self.chart[0].0.at(0, 0, 0, 0));
            theme::text(p, area.left_bottom(), Align2::LEFT_BOTTOM, &first, font.clone(), label);
            let today = tf("Hôm nay {}", compact(self.chart[last].1));
            theme::text(p, area.right_bottom(), Align2::RIGHT_BOTTOM, &today, font, digits);
        }
    }
}

/// Hình minh họa tĩnh cho card ở trang Thêm widget.
pub fn thumbnail(ui: &Ui, area: Rect) {
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    let c = area.center();
    let at = c - vec2(0., 28.);
    let font = theme::digits("bahnschrift", 30.);
    theme::text(&p, at, Align2::CENTER_CENTER, &compact(3_200_000), font, theme::colors().text);
    for (i, height) in [16., 27., 11., 34., 22., 40., 30.].into_iter().enumerate() {
        let x = c.x + (i as f32 - 3.) * 17.;
        let bar = Rect::from_min_max(pos2(x - 5., c.y + 46. - height), pos2(x + 5., c.y + 46.));
        p.rect_filled(bar, 2., if i == 6 { theme::colors().text } else { theme::overlay(70) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::all_settings;

    fn at(text: &str) -> ZonedDateTime {
        text.parse().unwrap()
    }

    fn values(changes: &[(&str, Value)]) -> Values {
        let stored = changes.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();
        Values::resolve(&all_settings(&Usage::default()), &stored)
    }

    #[test]
    fn numbers_stay_short() {
        for (n, text) in [
            (0, "0"),
            (999, "999"),
            (1000, "1,0K"),
            (12_449, "12,4K"),
            (99_960, "100K"),
            (999_499, "999K"),
            (999_960, "1,0M"),
            (12_400_000, "12,4M"),
            (3_000_000_000, "3,0B"),
        ] {
            assert_eq!(compact(n), text);
        }
        i18n::set_lang(Lang::En);
        assert_eq!(compact(3_200_000), "3.2M");
    }

    #[test]
    fn days_start_at_local_midnight() {
        let now = at("2026-12-25T06:30:00+07:00[Asia/Ho_Chi_Minh]");
        let midnight = at("2026-12-25T00:00:00+07:00[Asia/Ho_Chi_Minh]").timestamp().as_second();
        let entry = |at, output| Entry { at, output, ..Default::default() };
        let entries = [
            entry(midnight - 6 * 86400 - 1, 1),
            entry(midnight - 6 * 86400, 2),
            entry(midnight - 1, 4),
            entry(midnight, 8),
            entry(midnight + 3600, 16),
        ];
        let read = |period| {
            let days = days(period, &now);
            by_day(&entries, &days, &now).iter().map(|e| e.output).collect::<Vec<_>>()
        };
        assert_eq!(read("week"), [2, 0, 0, 0, 0, 4, 24]);
        let month = read("month");
        assert_eq!((month.len(), month[22], month.iter().sum::<u64>()), (30, 1, 31));
        // Ngày đổi giờ mùa chỉ dài 23 tiếng vẫn chia đúng.
        let now = at("2026-03-09T12:00:00-04:00[America/New_York]");
        let late = at("2026-03-08T23:30:00-04:00[America/New_York]").timestamp().as_second();
        let used = by_day(&[entry(late, 5)], &days("week", &now), &now);
        assert_eq!(used[5].output, 5);
    }

    #[test]
    fn cache_reads_count_only_when_asked() {
        let now = at("2026-12-25T10:00:00+07:00[Asia/Ho_Chi_Minh]");
        let entry = Entry {
            at: now.timestamp().as_second(),
            input: 100,
            output: 20,
            cache_read: 700,
            cache_write: 3,
        };
        let mut data = Snapshot { status: Status::Ready, entries: vec![entry], limits: Vec::new() };
        let view = |data: &Snapshot, v: &Values| View::new(Tool::Codex, data, v, &now);
        let main = |data: &Snapshot, v: &Values| view(data, v).main;
        assert_eq!(main(&data, &values(&[])).unwrap().0, "123");
        assert_eq!(main(&data, &values(&[("cache", true.into())])).unwrap().0, "823");
        // Biểu đồ và tổng luôn khớp nhau.
        let chart = view(&data, &values(&[("cache", true.into())])).chart;
        assert_eq!((chart.len(), chart[6].1), (7, 823));
        assert!(view(&data, &values(&[("chart", false.into())])).chart.is_empty());
        // Không có số thì nói lý do, không hiện 0.
        for status in [Status::Loading, Status::Missing, Status::Broken] {
            data.status = status;
            assert!(!main(&data, &values(&[])).unwrap_err().is_empty());
        }
    }
}
