//! Widget hạn mức: phần đã dùng của cửa sổ 5 giờ và tuần.

use super::super::clock::settings::{slider, toggle};
use super::super::{
    Cx, Manifest, SettingField, SettingGroup, Tick, Values, Widget, settings_button, truncated,
};
use super::cli::{self, Cli};
use super::source::{self, Limit, Tool};
use super::{PAD, logo, setup, tools};
use crate::i18n::{self, t, tf};
use crate::theme::{self, Role};
use eframe::egui::{Color32, Galley, Painter, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};
use jiff::{Timestamp, ZonedDateTime};
use serde_json::Value;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::{Arc, Mutex, PoisonError};

const WIDTH: f32 = 212.;

/// Những gì làm widget phải vẽ lại: công cụ, phiên bản dữ liệu, đã thiết lập xong chưa, số cửa sổ
/// đã đặt lại, và phút hiện tại không cần vì chỉ hiện giờ đặt lại.
type Seen = Vec<(Tool, u64, bool, usize)>;

/// Giá trị của mục `tool` khi một widget theo dõi nhiều app.
pub const MANY: &str = "many";

/// Giá trị của mục `style` khi chỉ hiện các cặp vòng xếp thành hàng ngang, không có chữ.
pub const DIALS: &str = "dials";
/// Mục cài đặt giữ việc có hiện hạn mức các mô hình không phải Gemini của Antigravity.
pub const OTHER_MODELS: &str = "antigravity_others";

#[derive(Default)]
pub struct Limits {
    seen: Mutex<Option<Seen>>,
}

pub fn choices() -> Vec<(&'static str, &'static str)> {
    tools().into_iter().chain([(MANY, t("Nhiều app"))]).collect()
}

pub fn is_many(v: &Values) -> bool {
    v.str("tool") == MANY
}

/// Mục cài đặt giữ việc có chọn `tool` trong chế độ nhiều app hay không.
pub fn app_key(tool: Tool) -> &'static str {
    ["app_claude", "app_codex", "app_antigravity"][tool as usize]
}

/// Các công cụ widget theo dõi. Trống khi chọn nhiều app mà bỏ hết.
pub fn chosen(v: &Values) -> Vec<Tool> {
    if is_many(v) {
        Tool::ALL.into_iter().filter(|&tool| v.bool(app_key(tool))).collect()
    } else {
        vec![Tool::from_id(v.str("tool"))]
    }
}

/// Những công cụ được vẽ: bỏ qua app chưa thiết lập xong, trừ khi chưa app nào xong.
fn shown(chosen: &[Tool], ready: impl Fn(Tool) -> bool) -> Vec<Tool> {
    let done: Vec<_> = chosen.iter().copied().filter(|&tool| ready(tool)).collect();
    if done.is_empty() { chosen.to_vec() } else { done }
}

/// Người dùng có muốn thấy hạn mức này không.
fn wanted(v: &Values, tool: Tool, limit: &Limit) -> bool {
    let group = limit.group.to_lowercase();
    let other = tool == Tool::Antigravity && (group.contains("claude") || group.contains("gpt"));
    !other || v.bool(OTHER_MODELS)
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
        let styles = [("rings", t("Vòng tròn")), ("lines", t("Hai vạch")), (DIALS, t("Tối giản"))];
        let mut data = vec![SettingField::choice("tool", t("Công cụ"), &choices())];
        data.extend(Tool::ALL.map(|tool| toggle(app_key(tool), tool.name(), true)));
        data.push(toggle(OTHER_MODELS, t("Hiện hạn mức Claude, GPT của Antigravity"), true));
        data.push(SettingField::choice("style", t("Kiểu hiển thị"), &styles));
        data.push(toggle("resets", t("Hiện giờ đặt lại"), true));
        vec![
            SettingGroup::new(t("Số liệu"), data),
            SettingGroup::new(
                t("Giao diện"),
                vec![
                    slider("scale", t("Kích thước"), [0.7, 2.5, 0.05], 1.),
                    SettingField::color("digits", t("Màu chữ số"), Role::Text),
                    SettingField::color("label_color", t("Màu chữ"), Role::Muted),
                    SettingField::color("short", t("Màu hạn mức 5 giờ"), Role::Accent),
                    SettingField::color("long", t("Màu hạn mức tuần"), Role::Soft),
                ],
            ),
        ]
    }

    fn load_state(&self, _: &Value) {}

    fn save_state(&self) -> Value {
        Value::Null
    }

    fn blocked(&self, values: &Values) -> bool {
        !chosen(values).into_iter().any(setup::ready)
    }

    fn tick(&self, values: &Values) -> Tick {
        let now = Timestamp::now().as_second();
        let seen = |tool| {
            let (limits, version, _) = watch(tool);
            let reset = limits.iter().filter(|l| l.resets_at <= now).count();
            (tool, version, setup::ready(tool), reset)
        };
        let new = Some(chosen(values).into_iter().map(seen).collect());
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let changed = *seen != new;
        *seen = new;
        Tick { changed, sound: None }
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

/// Hạn mức của một công cụ.
struct Section {
    tool: Tool,
    groups: Vec<Group>,
    /// Hiện khi không có số.
    message: &'static str,
}

impl Section {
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
        Self { tool, groups, message }
    }
}

/// Một khối trong widget nhiều app. Công cụ có hai nhóm mô hình thì thành hai khối.
struct Block<'a> {
    tool: Tool,
    name: String,
    meters: &'a [Meter],
    message: &'static str,
}

/// Cỡ của cặp vòng, tính ở tỉ lệ 1.
#[derive(Clone, Copy)]
struct Dial {
    size: f32,
    stroke: f32,
    gap: f32,
}

const DIAL: Dial = Dial { size: 76., stroke: 6., gap: 2.5 };
const SMALL_DIAL: Dial = Dial { size: 62., stroke: 5., gap: 2. };

struct View {
    sections: Vec<Section>,
    many: bool,
}

impl View {
    fn read(v: &Values) -> Self {
        let chosen = chosen(v);
        // Hỏi cả app chưa xong thiết lập, để biết lúc nào nó xong.
        let all: Vec<_> = chosen.iter().map(|&tool| (tool, watch(tool))).collect();
        let shown = shown(&chosen, setup::ready);
        let now = ZonedDateTime::now();
        let sections = all
            .into_iter()
            .filter(|(tool, _)| shown.contains(tool))
            .map(|(tool, (mut limits, _, message))| {
                limits.retain(|limit| wanted(v, tool, limit));
                Section::new(tool, limits, message, &now)
            })
            .collect();
        Self { sections, many: is_many(v) }
    }

    /// Đo, và vẽ nếu có `origin`. Trả về cỡ khung gồm cả lề.
    fn lay_out(&self, p: &Painter, v: &Values, origin: Option<Pos2>) -> Vec2 {
        match self.sections.as_slice() {
            [_, ..] if v.str("style") == DIALS => self.lay_out_dials(p, v, origin),
            [one] if !self.many => one.lay_out(p, v, origin),
            _ => self.lay_out_many(p, v, origin),
        }
    }

    fn blocks(&self) -> Vec<Block<'_>> {
        let mut all = Vec::new();
        for Section { tool, groups, message } in &self.sections {
            let name = tool.name().to_owned();
            if groups.is_empty() {
                all.push(Block { tool: *tool, name, meters: &[], message });
                continue;
            }
            all.extend(groups.iter().map(|g| Block {
                tool: *tool,
                name: if g.name.is_empty() {
                    name.clone()
                } else {
                    format!("{name} · {}", g.name)
                },
                meters: &g.meters,
                message,
            }));
        }
        all
    }

    /// Chỉ các cặp vòng, xếp thành một hàng ngang.
    fn lay_out_dials(&self, p: &Painter, v: &Values, origin: Option<Pos2>) -> Vec2 {
        let s = v.f32("scale");
        let (dial, gap, pad) = (SMALL_DIAL.size * s, 12. * s, Vec2::splat(12. * s));
        let blocks = self.blocks();
        if let Some(origin) = origin {
            let first = origin + pad + Vec2::splat(dial / 2.);
            for (i, b) in blocks.iter().enumerate() {
                let c = first + vec2(i as f32 * (dial + gap), 0.);
                draw_dial(p, v, c, SMALL_DIAL, b.meters, b.tool);
            }
        }
        let count = blocks.len() as f32;
        vec2(count * dial + (count - 1.) * gap, dial) + pad * 2.
    }

    /// Mỗi khối gồm tên app và mỗi cửa sổ một dòng; các cột thẳng hàng giữa mọi khối.
    fn lay_out_many(&self, p: &Painter, v: &Values, origin: Option<Pos2>) -> Vec2 {
        let s = v.f32("scale");
        let (digits, label) = (v.color("digits"), v.color("label_color"));
        let back = v.color("window.background");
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
        let blocks = self.blocks();
        if blocks.is_empty() {
            let text = p.layout(
                t("Chọn ít nhất một app").to_owned(),
                theme::body(12. * s),
                label,
                WIDTH * s,
            );
            let height = text.size().y;
            put(at.x, at.y, text, label);
            return vec2(WIDTH * s, height) + pad * 2.;
        }

        let rings = v.str("style") != "lines";
        let title = |b: &Block| p.layout_no_wrap(b.name.clone(), theme::semibold(12. * s), digits);
        // Bề rộng từng cột: tên cửa sổ, giờ đặt lại, phần trăm.
        let mut columns = [0_f32; 3];
        for m in blocks.iter().flat_map(|b| b.meters) {
            let reset = if v.bool("resets") { line(&m.reset, 10.5, label).size().x } else { 0. };
            let wide = [
                line(&m.label, 11.5, digits).size().x,
                reset,
                line(&m.percent, 13., digits).size().x,
            ];
            for (column, w) in columns.iter_mut().zip(wide) {
                *column = column.max(w);
            }
        }
        let gap = 10. * s;
        let reset = if columns[1] > 0. { columns[1] + gap } else { 0. };
        let dial = SMALL_DIAL.size * s;
        // Phần đứng trước chữ: vòng ở kiểu vòng, logo cạnh tên ở kiểu vạch.
        let beside = if rings { dial + 14. * s } else { 0. };
        let icon = 18. * s;
        let before = if rings { 0. } else { icon + 7. * s };
        let dot = if rings { 12. * s } else { 0. };
        let bar = 72. * s;
        let row = dot + columns[0] + gap + reset + columns[2] + if rings { 0. } else { bar + gap };
        let names = blocks.iter().map(|b| before + title(b).size().x).fold(0., f32::max);
        let inner = row.max(names).max(WIDTH * s - beside);
        let width = beside + inner;
        let (left, right) = (at.x + beside, at.x + width);

        let mut y = at.y;
        for (i, b) in blocks.iter().enumerate() {
            y += if i == 0 { 0. } else { 14. * s };
            let name = title(b);
            let head = if rings { name.size().y } else { name.size().y.max(icon) };
            let rows: Vec<_> = b
                .meters
                .iter()
                .map(|m| {
                    let reset = v.bool("resets").then(|| line(&m.reset, 10.5, label));
                    (line(&m.label, 11.5, digits), reset, line(&m.percent, 13., digits))
                })
                .collect();
            let message = rows
                .is_empty()
                .then(|| p.layout(b.message.to_owned(), theme::body(11.5 * s), label, inner));
            let text = head
                + rows.iter().map(|r| 3. * s + r.2.size().y).sum::<f32>()
                + message.as_ref().map_or(0., |m| 3. * s + m.size().y);
            let height = if rings { text.max(dial) } else { text };
            let mut top = y + (height - text) / 2.;
            if draw && rings {
                let c = pos2(at.x + dial / 2., y + height / 2.);
                draw_dial(p, v, c, SMALL_DIAL, b.meters, b.tool);
            } else if draw {
                let c = pos2(at.x + icon / 2., top + head / 2.);
                logo::draw(p, b.tool, c, icon * 0.72, back);
            }
            put(left + before, top + (head - name.size().y) / 2., name, digits);
            top += head;
            if let Some(message) = message {
                put(left, top + 3. * s, message, label);
            }
            for (j, (name, reset_text, percent)) in rows.into_iter().enumerate() {
                top += 3. * s;
                let h = percent.size().y;
                let middle = top + h / 2.;
                let end = right - columns[2] - gap;
                if draw && rings {
                    p.circle_filled(pos2(left + 3. * s, middle), 3. * s, shade(v, j));
                } else if draw {
                    let start = left + columns[0] + gap;
                    let size = vec2(end - reset - start, 6. * s);
                    let track = Rect::from_min_size(pos2(start, middle - size.y / 2.), size);
                    draw_bar(p, track, b.meters[j].used, shade(v, j));
                }
                put(left + dot, middle - name.size().y / 2., name, digits);
                if let Some(g) = reset_text {
                    put(end - g.size().x, middle - g.size().y / 2., g, label);
                }
                put(right - percent.size().x, top, percent, digits);
                top += h;
            }
            y += height;
        }
        vec2(width, y - at.y) + pad * 2.
    }
}

impl Section {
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
        let ring = DIAL.size * s;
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

        // Kiểu vòng đã có logo ở giữa vòng, trừ khi chưa có số để vẽ vòng.
        let icon = if rings && !self.groups.is_empty() { 0. } else { 18. * s };
        let before = if icon > 0. { icon + 7. * s } else { 0. };
        let name = self.tool.name().to_owned();
        let title = truncated(p, name, theme::semibold(13. * s), digits, width - 20. * s - before);
        let head = title.size().y.max(icon);
        let mut y = at.y + head;
        if draw && icon > 0. {
            let c = pos2(at.x + icon / 2., at.y + head / 2.);
            logo::draw(p, self.tool, c, icon * 0.72, v.color("window.background"));
        }
        put(at.x + before, at.y + (head - title.size().y) / 2., title, digits);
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
                        draw_bar(p, track, m.used, shade(v, j));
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
                draw_dial(p, v, c, DIAL, &group.meters, self.tool);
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

/// Các vòng lồng nhau, vòng trong là cửa sổ ngắn, và logo ở giữa. Chưa có số thì vẽ vòng trống.
fn draw_dial(p: &Painter, v: &Values, c: Pos2, dial: Dial, meters: &[Meter], tool: Tool) {
    let s = v.f32("scale");
    let Dial { size, stroke, gap } = dial;
    let count = meters.len().max(1);
    let radius = |j: usize| size / 2. - stroke / 2. - (count - 1 - j) as f32 * (stroke + gap);
    for j in 0..count {
        if radius(j) > stroke {
            let used = meters.get(j).map_or(0., |m| m.used);
            arc(p, c, radius(j) * s, stroke * s, used, shade(v, j));
        }
    }
    // Một vòng hay hai vòng thì logo vẫn cùng cỡ.
    let room = size / 2. - count.max(2) as f32 * (stroke + gap) + gap;
    if room > stroke {
        logo::draw(p, tool, c, room * s, v.color("window.background"));
    }
}

fn draw_bar(p: &Painter, track: Rect, used: f32, color: Color32) {
    let round = track.height() / 2.;
    p.rect_filled(track, round, theme::tint(color, 0.18));
    if used > 0. {
        let mut fill = track;
        fill.set_width((track.width() * used).max(track.height()));
        p.rect_filled(fill, round, color);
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
    arc(&p, area.center(), 40., 9., 0.7, theme::colors().muted);
    arc(&p, area.center(), 27., 9., 0.4, theme::colors().text);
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
        let section = Section::new(Tool::Antigravity, all, "", &ZonedDateTime::now());
        let read: Vec<_> = section
            .groups
            .iter()
            .map(|g| (g.name.as_str(), g.meters.iter().map(|m| m.percent.as_str()).collect()))
            .collect();
        let wanted: Vec<(&str, Vec<&str>)> =
            vec![("Gemini", vec!["2%", "1%"]), ("Claude, GPT", vec!["3%"])];
        assert_eq!(read, wanted);
    }

    fn values(stored: &[(&str, Value)]) -> Values {
        let stored = stored.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();
        Values::resolve(&crate::widget::all_settings(&Limits::default()), &stored)
    }

    #[test]
    fn one_tool_or_a_chosen_few() {
        use Tool::{Antigravity, Claude, Codex};
        // Cấu hình cũ chỉ có `tool`, hoặc không có gì.
        assert_eq!(chosen(&values(&[])), [Claude]);
        assert_eq!(chosen(&values(&[("tool", "codex".into())])), [Codex]);
        assert_eq!(chosen(&values(&[("tool", "lạ".into())])), [Claude]);

        let many = ("tool", Value::from(MANY));
        assert_eq!(chosen(&values(std::slice::from_ref(&many))), Tool::ALL);
        let two = [many.clone(), ("app_codex", false.into())];
        assert_eq!(chosen(&values(&two)), [Claude, Antigravity]);
        let none = [
            many,
            ("app_claude", false.into()),
            ("app_codex", false.into()),
            ("app_antigravity", false.into()),
        ];
        assert_eq!(chosen(&values(&none)), []);
        assert!(Limits::default().blocked(&values(&none)));
        // Lựa chọn app không ảnh hưởng tới widget một công cụ.
        assert_eq!(chosen(&values(&none[1..])), [Claude]);
    }

    #[test]
    fn apps_that_are_not_set_up_do_not_hide_the_others() {
        use Tool::{Antigravity, Claude, Codex};
        assert_eq!(shown(&Tool::ALL, |tool| tool != Claude), [Codex, Antigravity]);
        assert_eq!(shown(&[Claude, Codex], |_| false), [Claude, Codex]);
        // Trong test chỉ Codex được coi là sẵn sàng, vì không CLI nào được tìm thấy.
        let many = ("tool", Value::from(MANY));
        assert!(!Limits::default().blocked(&values(std::slice::from_ref(&many))));
        assert!(Limits::default().blocked(&values(&[many, ("app_codex", false.into())])));
    }

    #[test]
    fn other_models_of_antigravity_can_be_hidden() {
        let all = [limit("Gemini", 300, 2., 0), limit("Claude, GPT", 300, 3., 0)];
        let kept = |v: &Values, tool| {
            let kept = all.iter().filter(|l| wanted(v, tool, l));
            kept.map(|l| l.group.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(kept(&values(&[]), Tool::Antigravity), ["Gemini", "Claude, GPT"]);
        let hidden = values(&[(OTHER_MODELS, false.into())]);
        assert_eq!(kept(&hidden, Tool::Antigravity), ["Gemini"]);
        assert_eq!(kept(&hidden, Tool::Claude), ["Gemini", "Claude, GPT"]);
        // Hạn mức của chính Claude Code không có tên nhóm.
        assert!(wanted(&hidden, Tool::Claude, &limit("", 300, 1., 0)));
    }

    #[test]
    fn minimal_style_is_one_row_of_dials() {
        use eframe::egui::{Context, RawInput};
        let now = ZonedDateTime::now();
        let sections = |tools: &[Tool]| {
            let new = |&tool| Section::new(tool, vec![limit("", 300, 40., 0)], "", &now);
            tools.iter().map(new).collect()
        };
        let one = View { sections: sections(&[Tool::Codex]), many: false };
        let three = View { sections: sections(&Tool::ALL), many: true };
        let v = values(&[("style", DIALS.into())]);
        let ctx = Context::default();
        let mut sizes = Vec::new();
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            sizes = [&one, &three].map(|view| view.lay_out(ui.painter(), &v, None)).to_vec();
            assert_eq!(three.lay_out(ui.painter(), &v, Some(Pos2::ZERO)), sizes[1]);
        });
        output.textures_delta.clear();
        assert_eq!(sizes[0], Vec2::splat(86.));
        assert_eq!(sizes[1], vec2(86. + 2. * 74., 86.));
        assert!(!output.shapes.iter().any(|s| matches!(s.shape, Shape::Text(_))));
    }

    #[test]
    fn every_model_group_gets_its_own_block() {
        let now = ZonedDateTime::now();
        let both = vec![limit("Gemini", 300, 2., 0), limit("Claude, GPT", 300, 3., 0)];
        let view = View {
            sections: vec![
                Section::new(Tool::Codex, vec![limit("", 300, 1., 0)], "", &now),
                Section::new(Tool::Antigravity, both, "", &now),
                Section::new(Tool::Claude, vec![], "chờ", &now),
            ],
            many: true,
        };
        let blocks = view.blocks();
        let names: Vec<_> = blocks.iter().map(|b| (b.name.as_str(), b.meters.len())).collect();
        let wanted = [
            ("Codex", 1),
            ("Antigravity · Gemini", 1),
            ("Antigravity · Claude, GPT", 1),
            ("Claude Code", 0),
        ];
        assert_eq!(names, wanted);
    }
}
