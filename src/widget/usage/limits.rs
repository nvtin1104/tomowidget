//! Widget hạn mức: phần đã dùng của cửa sổ 5 giờ và tuần.

use super::super::clock::settings::{color, slider, toggle};
use super::super::{
    Cx, Manifest, SettingField, SettingGroup, Tick, Values, Widget, settings_button, truncated,
};
use super::cli::{self, Cli};
use super::source::{self, Limit, Tool};
use super::{PAD, setup, tools};
use crate::i18n::{self, t, tf};
use crate::theme;
use eframe::egui::{Color32, Galley, Painter, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};
use jiff::{Timestamp, ZonedDateTime};
use serde_json::Value;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::{Arc, Mutex, PoisonError};

const WIDTH: f32 = 212.;

/// Những gì làm widget phải vẽ lại: công cụ, phiên bản dữ liệu, đã thiết lập xong chưa, số cửa sổ
/// đã đặt lại, và phút hiện tại không cần vì chỉ hiện giờ đặt lại.
type Seen = (Tool, u64, bool, usize);

#[derive(Default)]
pub struct Limits {
    seen: Mutex<Option<Seen>>,
}

fn tool(v: &Values) -> Tool {
    Tool::from_id(v.str("tool"))
}

/// Hạn mức hiện có, phiên bản của nó và lời báo khi không có số.
fn watch(tool: Tool) -> (Vec<Limit>, u64, &'static str) {
    if let Some(cli) = Cli::of(tool) {
        let (usage, version) = cli.watch();
        let message = match usage.status {
            _ if !setup::ready(tool) => t("Cần thiết lập trước khi dùng"),
            cli::Status::Failed => t("Không lấy được hạn mức"),
            _ => t("Đang đọc dữ liệu…"),
        };
        return (usage.limits, version, message);
    }
    let (data, version) = source::watch(tool);
    let message = match data.status {
        source::Status::Loading => t("Đang đọc dữ liệu…"),
        source::Status::Broken => t("Không đọc được dữ liệu của phiên bản này"),
        source::Status::Missing | source::Status::Ready => t("Cần thiết lập trước khi dùng"),
    };
    (data.limits.clone(), version, message)
}

impl Widget for Limits {
    fn spawn(&self) -> Arc<dyn Widget> {
        Arc::new(Self::default())
    }

    fn manifest(&self) -> Manifest {
        Manifest {
            id: "limits".into(),
            name: "Hạn mức AI".into(),
            version: "1.0.0".into(),
            description: "Hạn mức AI".into(),
        }
    }

    fn settings(&self) -> Vec<SettingGroup> {
        let styles = [("rings", t("Vòng tròn")), ("lines", t("Hai vạch"))];
        vec![
            SettingGroup::new(
                t("Số liệu"),
                vec![
                    SettingField::choice("tool", t("Công cụ"), &tools()),
                    SettingField::choice("style", t("Kiểu hiển thị"), &styles),
                    toggle("resets", t("Hiện giờ đặt lại"), true),
                ],
            ),
            SettingGroup::new(
                t("Giao diện"),
                vec![
                    slider("scale", t("Kích thước"), [0.7, 2.5, 0.05], 1.),
                    color("digits", t("Màu chữ số"), "#DADADA"),
                    color("label_color", t("Màu chữ"), "#8F8F8F"),
                    color("short", t("Màu hạn mức 5 giờ"), "#DADADA"),
                    color("long", t("Màu hạn mức tuần"), "#8F8F8F"),
                ],
            ),
        ]
    }

    fn load_state(&self, _: &Value) {}

    fn save_state(&self) -> Value {
        Value::Null
    }

    fn blocked(&self, values: &Values) -> bool {
        !setup::ready(tool(values))
    }

    fn tick(&self, values: &Values) -> Tick {
        let tool = tool(values);
        let (limits, version, _) = watch(tool);
        let now = Timestamp::now().as_second();
        let reset = limits.iter().filter(|l| l.resets_at <= now).count();
        let new = Some((tool, version, setup::ready(tool), reset));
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

#[derive(Clone, Debug, PartialEq)]
struct Meter {
    label: String,
    percent: String,
    reset: String,
    used: f32,
}

fn meter(limit: &Limit, now: &ZonedDateTime) -> Meter {
    let label = match limit.minutes {
        10080 => t("Tuần").to_owned(),
        m if m % 1440 == 0 => tf("{} ngày", m / 1440),
        m if m % 60 == 0 => tf("{} giờ", m / 60),
        m => tf("{} phút", m),
    };
    let left = limit.resets_at - now.timestamp().as_second();
    let (used, reset) = if limit.resets_at == 0 {
        (limit.used, String::new())
    } else if left <= 0 {
        // Số đã lưu là của cửa sổ trước, sang cửa sổ mới thì chưa dùng gì.
        (0., t("đã đặt lại").to_owned())
    } else {
        let at = Timestamp::from_second(limit.resets_at)
            .unwrap_or_default()
            .to_zoned_datetime(now.time_zone().clone())
            .datetime();
        // Cửa sổ 5 giờ hay vắt qua nửa đêm, nên dưới một ngày thì hiện giờ.
        let when = if left < 86400 {
            format!("{:02}:{:02}", at.hour(), at.minute())
        } else {
            i18n::date("short", at)
        };
        (limit.used, tf("đặt lại {}", when))
    };
    Meter { label, percent: format!("{used:.0}%"), reset, used: (used / 100.).clamp(0., 1.) }
}

/// Các hạn mức dùng chung cho một nhóm mô hình, cửa sổ ngắn đứng trước.
struct Group {
    name: String,
    meters: Vec<Meter>,
}

struct View {
    title: &'static str,
    groups: Vec<Group>,
    /// Hiện khi không có số.
    message: &'static str,
}

impl View {
    fn read(v: &Values) -> Self {
        let tool = tool(v);
        let (limits, _, message) = watch(tool);
        Self::new(tool, limits, message, &ZonedDateTime::now())
    }

    fn new(tool: Tool, mut limits: Vec<Limit>, message: &'static str, now: &ZonedDateTime) -> Self {
        limits.sort_by_key(|l| l.minutes);
        let mut groups: Vec<Group> = Vec::new();
        for limit in &limits {
            let meter = meter(limit, now);
            match groups.iter_mut().find(|g| g.name == limit.group) {
                Some(group) => group.meters.push(meter),
                None => groups.push(Group { name: limit.group.clone(), meters: vec![meter] }),
            }
        }
        Self { title: tool.name(), groups, message }
    }

    /// Đo, và vẽ nếu có `origin`. Trả về cỡ khung gồm cả lề.
    fn lay_out(&self, p: &Painter, v: &Values, origin: Option<Pos2>) -> Vec2 {
        let s = v.f32("scale");
        let (digits, label) = (v.color("digits"), v.color("label_color"));
        let pad = PAD * s;
        let at = origin.unwrap_or_default() + pad;
        let draw = origin.is_some();
        let put = |x: f32, y: f32, g: Arc<Galley>, c: Color32| {
            if draw {
                p.galley(pos2(x, y), g, c);
            }
        };
        let line = |text: &str, size: f32, color| {
            p.layout_no_wrap(text.to_owned(), theme::body(size * s), color)
        };

        let mut width = WIDTH * s;
        let rings = v.str("style") != "lines";
        let ring = 68. * s;
        let beside = ring + 14. * s;
        // Đo trước để khung nới ra khi bản dịch dài hơn.
        for m in self.groups.iter().flat_map(|g| &g.meters) {
            let percent = line(&m.percent, 13., digits).size().x;
            let reset = if v.bool("resets") { line(&m.reset, 10.5, label).size().x } else { 0. };
            let name = line(&m.label, 11.5, digits).size().x;
            width = width.max(if rings {
                beside + (12. * s + name + 12. * s + percent).max(12. * s + reset)
            } else {
                name + 12. * s + reset + 10. * s + percent
            });
        }

        let title =
            truncated(p, self.title.into(), theme::semibold(13. * s), digits, width - 20. * s);
        let mut y = at.y + title.size().y;
        put(at.x, at.y, title, digits);
        if self.groups.is_empty() {
            let text = p.layout(self.message.to_owned(), theme::body(12. * s), label, width);
            y += 6. * s;
            let height = text.size().y;
            put(at.x, y, text, label);
            return vec2(width, y + height - at.y) + pad * 2.;
        }
        for (i, group) in self.groups.iter().enumerate() {
            y += if i == 0 { 8. } else { 14. } * s;
            if !group.name.is_empty() {
                let name = line(&group.name, 11.5, label);
                let height = name.size().y;
                put(at.x, y, name, label);
                y += height + 6. * s;
            }
            if !rings {
                for (j, m) in group.meters.iter().enumerate() {
                    y += if j == 0 { 0. } else { 11. * s };
                    let name = line(&m.label, 11.5, digits);
                    let percent = line(&m.percent, 13., digits);
                    let height = percent.size().y;
                    let low = |g: &Galley| y + (height - g.size().y) - 0.5 * s;
                    let end = at.x + width - percent.size().x;
                    if v.bool("resets") {
                        let reset = line(&m.reset, 10.5, label);
                        put(end - 10. * s - reset.size().x, low(&reset), reset, label);
                    }
                    let top = low(&name);
                    put(at.x, top, name, digits);
                    put(end, y, percent, digits);
                    let size = vec2(width, 6. * s);
                    let track = Rect::from_min_size(pos2(at.x, y + height + 3. * s), size);
                    if draw {
                        let round = track.height() / 2.;
                        let c = shade(v, j);
                        p.rect_filled(track, round, theme::tint(c, 0.18));
                        if m.used > 0. {
                            let mut fill = track;
                            fill.set_width((width * m.used).max(track.height()));
                            p.rect_filled(fill, round, c);
                        }
                    }
                    y = track.bottom();
                }
                continue;
            }

            // Vòng trong là cửa sổ ngắn, vòng ngoài là cửa sổ dài.
            let rows: Vec<_> = group
                .meters
                .iter()
                .map(|m| {
                    let reset = (v.bool("resets") && !m.reset.is_empty())
                        .then(|| line(&m.reset, 10.5, label));
                    (line(&m.label, 11.5, digits), line(&m.percent, 13., digits), reset)
                })
                .collect();
            let heights = rows.iter().map(|(_, percent, reset)| {
                percent.size().y + reset.as_ref().map_or(0., |r| r.size().y)
            });
            let text = heights.sum::<f32>() + 7. * s * (rows.len() - 1) as f32;
            let height = ring.max(text);
            if draw {
                let c = pos2(at.x + ring / 2., y + height / 2.);
                let stroke = 7. * s;
                for (j, m) in group.meters.iter().enumerate() {
                    let out = (group.meters.len() - 1 - j) as f32;
                    let radius = ring / 2. - stroke / 2. - out * (stroke + 3. * s);
                    if radius > stroke {
                        arc(p, c, radius, stroke, m.used, shade(v, j));
                    }
                }
            }
            let mut row = y + (height - text) / 2.;
            for (j, (name, percent, reset)) in rows.into_iter().enumerate() {
                let x = at.x + beside;
                let h = percent.size().y;
                if draw {
                    p.circle_filled(pos2(x + 3. * s, row + h / 2.), 3. * s, shade(v, j));
                }
                let end = at.x + width - percent.size().x;
                put(x + 12. * s, row + (h - name.size().y) / 2., name, digits);
                put(end, row, percent, digits);
                row += h;
                if let Some(reset) = reset {
                    let h = reset.size().y;
                    put(x + 12. * s, row, reset, label);
                    row += h;
                }
                row += 7. * s;
            }
            y += height;
        }
        vec2(width, y - at.y) + pad * 2.
    }
}

fn shade(v: &Values, i: usize) -> Color32 {
    v.color(if i == 0 { "short" } else { "long" })
}

/// Một vòng tiến độ bắt đầu từ đỉnh, đi theo chiều kim đồng hồ, hai đầu bo tròn.
fn arc(p: &Painter, c: Pos2, radius: f32, width: f32, used: f32, color: Color32) {
    p.circle_stroke(c, radius, Stroke::new(width, theme::tint(color, 0.18)));
    if used <= 0. {
        return;
    }
    let at = |turn: f32| c + radius * Vec2::angled(turn * TAU - FRAC_PI_2);
    if used < 1. {
        let steps = (used * 72.).ceil().max(2.) as usize;
        let points = (0..=steps).map(|i| at(used * i as f32 / steps as f32)).collect();
        p.add(Shape::line(points, Stroke::new(width, color)));
        for end in [0., used] {
            p.circle_filled(at(end), width / 2., color);
        }
    } else {
        p.circle_stroke(c, radius, Stroke::new(width, color));
    }
}

/// Hình minh họa tĩnh cho card ở trang Thêm widget.
pub fn thumbnail(ui: &Ui, area: Rect) {
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    arc(&p, area.center(), 40., 9., 0.7, theme::MUTED);
    arc(&p, area.center(), 27., 9., 0.4, theme::TEXT);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(group: &str, minutes: u64, used: f32, resets_at: i64) -> Limit {
        Limit { group: group.into(), minutes, used, resets_at }
    }

    #[test]
    fn limits_drop_to_zero_after_reset() {
        let now: ZonedDateTime = "2026-12-25T10:00:00+07:00[Asia/Ho_Chi_Minh]".parse().unwrap();
        let second = now.timestamp().as_second();
        let read = |minutes, resets_at| {
            let m = meter(&limit("", minutes, 66., resets_at), &now);
            (m.label, m.percent, m.reset, m.used)
        };
        let row = |a: &str, b: &str, c: &str, used| (a.into(), b.into(), c.into(), used);
        assert_eq!(read(300, second + 3600), row("5 giờ", "66%", "đặt lại 11:00", 0.66));
        assert_eq!(read(300, second + 15 * 3600), row("5 giờ", "66%", "đặt lại 01:00", 0.66));
        assert_eq!(read(10080, second + 3 * 86400), row("Tuần", "66%", "đặt lại T2 28/12", 0.66));
        assert_eq!(read(300, second), row("5 giờ", "0%", "đã đặt lại", 0.));
        // Cửa sổ chưa bắt đầu thì chưa có giờ đặt lại.
        assert_eq!(read(300, 0), row("5 giờ", "66%", "", 0.66));
    }

    #[test]
    fn groups_keep_the_short_window_first() {
        let all = vec![
            limit("Gemini", 10080, 1., 0),
            limit("Gemini", 300, 2., 0),
            limit("Claude, GPT", 300, 3., 0),
        ];
        let view = View::new(Tool::Antigravity, all, "", &ZonedDateTime::now());
        let read: Vec<_> = view
            .groups
            .iter()
            .map(|g| (g.name.as_str(), g.meters.iter().map(|m| m.percent.as_str()).collect()))
            .collect();
        let wanted: Vec<(&str, Vec<&str>)> =
            vec![("Gemini", vec!["2%", "1%"]), ("Claude, GPT", vec!["3%"])];
        assert_eq!(read, wanted);
    }
}
