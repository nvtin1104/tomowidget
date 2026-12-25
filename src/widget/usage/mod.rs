//! Widget theo dõi token của các công cụ lập trình bằng AI.

mod claude;
mod codex;
mod databases;
mod source;

use super::clock::settings::{color, slider, toggle};
use super::{Cx, Manifest, SettingField, SettingGroup, Tick, Values, Widget};
use super::{settings_button, truncated};
use crate::i18n::{self, Lang, t, tf};
use crate::theme;
use eframe::egui::{Align2, Galley, Painter, Pos2, Rect, Ui, Vec2, pos2, vec2};
use jiff::civil::Date;
use jiff::{Timestamp, ToSpan, ZonedDateTime};
use serde_json::Value;
use source::{Entry, Limit, Snapshot, Status};
use std::sync::{Arc, Mutex, PoisonError};

pub use source::Tool;

const PAD: Vec2 = vec2(16., 14.);
/// Bề rộng phần nội dung ở tỉ lệ 1; số dài hơn thì khung nới ra.
const WIDTH: f32 = 212.;

/// Những gì làm widget phải vẽ lại: công cụ, phiên bản dữ liệu, ngày, số hạn mức đã đặt lại.
type Seen = (Tool, u64, Date, usize);

#[derive(Default)]
pub struct Usage {
    seen: Mutex<Option<Seen>>,
}

pub fn tools() -> [(&'static str, &'static str); 4] {
    Tool::ALL.map(|tool| (tool.id(), tool.name()))
}

pub fn periods() -> [(&'static str, &'static str); 3] {
    [("today", t("Hôm nay")), ("week", t("7 ngày")), ("month", t("30 ngày"))]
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
        vec![
            SettingGroup::new(
                t("Số liệu"),
                vec![
                    SettingField::choice("tool", t("Công cụ"), &tools()),
                    SettingField::choice("period", t("Khoảng thời gian"), &periods()),
                    toggle("cache", t("Tính cả token đọc từ cache"), false),
                    toggle("details", t("Hiện chi tiết"), true),
                    toggle("limits", t("Hiện hạn mức"), true),
                ],
            ),
            SettingGroup::new(
                t("Giao diện"),
                vec![
                    slider("scale", t("Kích thước"), [0.7, 2.5, 0.05], 1.),
                    SettingField::choice("font", t("Phông chữ số"), theme::DIGIT_FONTS),
                    color("digits", t("Màu chữ số"), "#DADADA"),
                    color("label_color", t("Màu chữ"), "#8F8F8F"),
                    color("accent", t("Màu nhấn"), "#DADADA"),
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
        let (data, version) = source::watch(tool);
        let now = ZonedDateTime::now();
        let second = now.timestamp().as_second();
        let reset = data.limits.iter().filter(|l| l.resets_at <= second).count();
        let new = Some((tool, version, now.date(), reset));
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

/// Nửa đêm đầu tiên của khoảng thời gian, tính cả hôm nay.
fn start(period: &str, now: &ZonedDateTime) -> i64 {
    let back = match period {
        "week" => 6,
        "month" => 29,
        _ => 0,
    };
    let day = now.date().saturating_sub(back.days());
    day.to_zoned_datetime(now.time_zone().clone()).map_or(0, |z| z.timestamp().as_second())
}

fn sum(entries: &[Entry], from: i64) -> Entry {
    let mut all = Entry::default();
    for e in entries.iter().filter(|e| e.at >= from) {
        all.input += e.input;
        all.output += e.output;
        all.cache_read += e.cache_read;
        all.cache_write += e.cache_write;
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

struct Bar {
    label: String,
    note: String,
    used: f32,
}

fn bar(limit: &Limit, now: &ZonedDateTime) -> Bar {
    let label = match limit.minutes {
        10080 => t("Tuần").to_owned(),
        m if m % 1440 == 0 => tf("{} ngày", m / 1440),
        m if m % 60 == 0 => tf("{} giờ", m / 60),
        m => tf("{} phút", m),
    };
    // Số đã lưu là của cửa sổ trước, sang cửa sổ mới thì chưa dùng gì.
    if limit.resets_at <= now.timestamp().as_second() {
        return Bar { label, note: format!("0% · {}", t("đã đặt lại")), used: 0. };
    }
    let at = Timestamp::from_second(limit.resets_at)
        .unwrap_or_default()
        .to_zoned_datetime(now.time_zone().clone())
        .datetime();
    let when = if at.date() == now.date() {
        format!("{:02}:{:02}", at.hour(), at.minute())
    } else {
        i18n::date("short", at)
    };
    let note = format!("{:.0}% · {}", limit.used, tf("đặt lại {}", when));
    Bar { label, note, used: (limit.used / 100.).clamp(0., 1.) }
}

/// Nội dung đã sẵn sàng để vẽ.
struct View {
    title: &'static str,
    /// Số chính và lời chú, hoặc lời báo khi chưa có số.
    main: Result<(String, String), &'static str>,
    details: Option<String>,
    bars: Vec<Bar>,
}

impl View {
    fn read(v: &Values) -> Self {
        let tool = Tool::from_id(v.str("tool"));
        Self::new(tool, &source::snapshot(tool), v, &ZonedDateTime::now())
    }

    fn new(tool: Tool, data: &Snapshot, v: &Values, now: &ZonedDateTime) -> Self {
        let mut view = Self { title: tool.name(), main: Err(""), details: None, bars: vec![] };
        view.main = match data.status {
            Status::Loading => Err(t("Đang đọc dữ liệu…")),
            Status::Missing => Err(t("Không tìm thấy dữ liệu trên máy này")),
            Status::Broken => Err(t("Không đọc được dữ liệu của phiên bản này")),
            Status::Ready => {
                let period = v.str("period");
                let all = sum(&data.entries, start(period, now));
                let read = if v.bool("cache") { all.cache_read } else { 0 };
                let caption = match period {
                    "week" => t("token trong 7 ngày"),
                    "month" => t("token trong 30 ngày"),
                    _ => t("token hôm nay"),
                };
                view.details = v.bool("details").then(|| {
                    // Ghi cache cũng là token gửi vào, chỉ khác cách tính tiền.
                    [
                        tf("Vào {}", compact(all.input + all.cache_write)),
                        tf("Ra {}", compact(all.output)),
                        tf("Cache {}", compact(all.cache_read)),
                    ]
                    .join("  ·  ")
                });
                if v.bool("limits") {
                    view.bars = data.limits.iter().map(|l| bar(l, now)).collect();
                }
                Ok((compact(all.input + all.cache_write + all.output + read), caption.into()))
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
        let bars: Vec<_> = self
            .bars
            .iter()
            .map(|b| (line(&b.label, 11.5, digits), line(&b.note, 11.5, label), b.used))
            .collect();

        let gap = 7. * s;
        let mut width = WIDTH * s;
        if let Some((number, caption)) = &main {
            width = width.max(number.size().x + gap + caption.size().x);
        }
        width = width.max(details.as_ref().map_or(0., |d| d.size().x));
        for (left, right, _) in &bars {
            width = width.max(left.size().x + 2. * gap + right.size().x);
        }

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
        for (left, right, used) in bars {
            y += 9. * s;
            let height = left.size().y;
            let track = Rect::from_min_size(pos2(at.x, y + height + 4. * s), vec2(width, 4. * s));
            if draw {
                let end = at.x + width - right.size().x;
                p.galley(pos2(at.x, y), left, digits);
                p.galley(pos2(end, y), right, label);
                let round = track.height() / 2.;
                p.rect_filled(track, round, theme::tint(accent, 0.18));
                if used > 0. {
                    let mut fill = track;
                    fill.set_width((width * used).max(track.height()));
                    p.rect_filled(fill, round, accent);
                }
            }
            y = track.bottom();
        }
        vec2(width, y - at.y) + pad * 2.
    }
}

/// Hình minh họa tĩnh cho card ở trang Thêm widget.
pub fn thumbnail(ui: &Ui, area: Rect) {
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    let c = area.center();
    let font = theme::digits("bahnschrift", 34.);
    theme::text(
        &p,
        c - vec2(0., 12.),
        Align2::CENTER_CENTER,
        &compact(3_200_000),
        font,
        theme::TEXT,
    );
    for (i, used) in [0.35, 0.7].into_iter().enumerate() {
        let at = c + vec2(0., 18. + 11. * i as f32);
        let track = Rect::from_center_size(at, vec2(112., 4.));
        p.rect_filled(track, 2., theme::white(28));
        let fill = Rect::from_min_size(track.min, vec2(track.width() * used, 4.));
        p.rect_filled(fill, 2., theme::TEXT);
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
        assert_eq!(start("today", &now), midnight);
        assert_eq!(start("week", &now), midnight - 6 * 86400);
        assert_eq!(start("month", &now), midnight - 29 * 86400);
        let entry = |at, output| Entry { at, output, ..Default::default() };
        let entries = [entry(midnight - 1, 1), entry(midnight, 10)];
        assert_eq!(sum(&entries, start("today", &now)).output, 10);
        assert_eq!(sum(&entries, start("week", &now)).output, 11);
    }

    #[test]
    fn limits_drop_to_zero_after_reset() {
        let now = at("2026-12-25T10:00:00+07:00[Asia/Ho_Chi_Minh]");
        let second = now.timestamp().as_second();
        let limit = |minutes, after| Limit { minutes, used: 66., resets_at: second + after };
        let five = bar(&limit(300, 3600), &now);
        assert_eq!((five.label.as_str(), five.note.as_str()), ("5 giờ", "66% · đặt lại 11:00"));
        let week = bar(&limit(10080, 3 * 86400), &now);
        assert_eq!((week.label.as_str(), week.note.as_str()), ("Tuần", "66% · đặt lại T2 28/12"));
        let past = bar(&limit(300, 0), &now);
        assert_eq!((past.used, past.note.as_str()), (0., "0% · đã đặt lại"));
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
        let main = |data: &Snapshot, v: &Values| View::new(Tool::Codex, data, v, &now).main;
        assert_eq!(main(&data, &values(&[])).unwrap().0, "123");
        assert_eq!(main(&data, &values(&[("cache", true.into())])).unwrap().0, "823");
        // Không có số thì nói lý do, không hiện 0.
        for status in [Status::Loading, Status::Missing, Status::Broken] {
            data.status = status;
            assert!(!main(&data, &values(&[])).unwrap_err().is_empty());
        }
    }
}
