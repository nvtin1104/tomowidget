//! Khung chung cho mọi widget.
//!
//! Manifest và schema cài đặt là dữ liệu thuần (serde), nên sau này một widget cài từ ngoài
//! có thể khai báo chúng trong file và chỉ cần một kiểu mới cài đặt trait [`Widget`].

pub mod clock;
pub mod music;
pub mod usage;

use crate::i18n::t;
use crate::theme;
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{Color32, Context, FontId, Galley, Painter, Pos2, Rect, Stroke, Ui, Vec2, vec2};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum FieldKind {
    Toggle,
    Slider {
        min: f64,
        max: f64,
        step: f64,
        percent: bool,
    },
    /// Các cặp (giá trị lưu, nhãn hiển thị).
    Choice(Vec<(String, String)>),
    /// Các màu gợi ý dạng `#RRGGBB`; người dùng vẫn chọn được màu khác.
    Color(Vec<String>),
    Text,
    /// Âm có sẵn hoặc âm người dùng tải lên.
    Tone,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SettingField {
    pub key: String,
    pub label: String,
    pub kind: FieldKind,
    pub default: Value,
}

impl SettingField {
    pub fn new(key: &str, label: &str, kind: FieldKind, default: impl Into<Value>) -> Self {
        Self { key: key.into(), label: label.into(), kind, default: default.into() }
    }

    pub fn choice(key: &str, label: &str, options: &[(&str, &str)]) -> Self {
        let all = options.iter().map(|(v, l)| ((*v).into(), (*l).into())).collect();
        Self::new(key, label, FieldKind::Choice(all), options[0].0)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SettingGroup {
    pub title: String,
    pub fields: Vec<SettingField>,
}

impl SettingGroup {
    pub fn new(title: &str, fields: Vec<SettingField>) -> Self {
        Self { title: title.into(), fields }
    }
}

/// Bộ giá trị giao diện có sẵn, chọn một lần bấm rồi chỉnh tiếp từng mục.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Template {
    pub name: String,
    /// Những chỗ khác mặc định.
    pub values: BTreeMap<String, Value>,
}

/// Các mục mẫu không động tới: chúng nói về cách dùng chứ không phải hình thức.
const KEPT_BY_TEMPLATES: [&str; 11] = [
    "window.lock",
    "scale",
    "precision",
    "caption",
    "show_target",
    "tone",
    "volume",
    // Lệch bao nhiêu là do app phát nhạc và loa.
    "lyrics_shift",
    // Add-on chọn riêng, đi cùng giao diện nào cũng được.
    "shape",
    "shape_eyes",
    "shape_tail",
];

impl Template {
    pub fn new<'a>(name: &str, values: impl IntoIterator<Item = (&'a str, Value)>) -> Self {
        let values = values.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
        Self { name: name.into(), values }
    }

    /// Đưa mọi mục hình thức về mặc định rồi ghi giá trị của mẫu. `groups` là cài đặt riêng của
    /// widget, chưa gồm nhóm cửa sổ.
    pub fn apply(&self, groups: &[SettingGroup], stored: &mut BTreeMap<String, Value>) {
        let window = window_settings();
        for f in groups.iter().chain([&window]).flat_map(|g| &g.fields) {
            if !KEPT_BY_TEMPLATES.contains(&f.key.as_str()) {
                stored.remove(&f.key);
            }
        }
        stored.extend(self.values.clone());
    }
}

/// Nhóm cài đặt mà app cung cấp sẵn cho mọi widget.
pub fn window_settings() -> SettingGroup {
    SettingGroup::new(
        t("Hiển thị"),
        vec![
            SettingField::new(
                "window.opacity",
                t("Độ mờ nền"),
                FieldKind::Slider { min: 0.0, max: 1.0, step: 0.01, percent: true },
                0.72,
            ),
            SettingField::new(
                "window.background",
                t("Màu nền"),
                FieldKind::Color(vec!["#161616".into(), "#232323".into(), "#333333".into()]),
                "#161616",
            ),
            SettingField::new("window.border", t("Hiện viền"), FieldKind::Toggle, true),
            SettingField::new(
                "window.edge",
                t("Màu viền"),
                FieldKind::Color(vec!["#DADADA".into(), "#8F8F8F".into(), "#5C5C5C".into()]),
                "#DADADA",
            ),
            SettingField::new(
                "window.radius",
                t("Bo góc"),
                FieldKind::Slider { min: 0., max: 40., step: 1., percent: false },
                8.,
            ),
            SettingField::new("window.blur", t("Làm mờ hậu cảnh"), FieldKind::Toggle, true),
            SettingField::new("window.lock", t("Khóa vị trí"), FieldKind::Toggle, false),
        ],
    )
}

pub fn all_settings(widget: &dyn Widget) -> Vec<SettingGroup> {
    let mut groups = widget.settings();
    groups.insert(0, window_settings());
    groups
}

/// Giá trị cài đặt đã điền đủ mặc định.
#[derive(Clone, Debug, Default)]
pub struct Values(BTreeMap<String, Value>);

impl Values {
    pub fn limit_scale(&mut self, max: f32) {
        if self.f32("scale") > max {
            self.0.insert("scale".into(), max.into());
        }
    }
    /// Hai bộ trông giống hệt nhau. Số nguyên và số thực bằng nhau được coi là một.
    pub fn same(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self.0.iter().all(|(key, a)| {
                other.0.get(key).is_some_and(|b| match (a.as_f64(), b.as_f64()) {
                    (Some(a), Some(b)) => (a - b).abs() < 1e-6,
                    _ => a == b,
                })
            })
    }
    /// Thêm giá trị do app cấp, không nằm trong cài đặt.
    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        self.0.insert(key.into(), value.into());
    }
    pub fn resolve(groups: &[SettingGroup], stored: &BTreeMap<String, Value>) -> Self {
        Self(
            groups
                .iter()
                .flat_map(|g| &g.fields)
                .map(|f| {
                    let value = stored.get(&f.key).filter(|v| f.accepts(v)).unwrap_or(&f.default);
                    (f.key.clone(), value.clone())
                })
                .collect(),
        )
    }

    pub fn bool(&self, key: &str) -> bool {
        self.0.get(key).and_then(Value::as_bool).unwrap_or_default()
    }

    pub fn f64(&self, key: &str) -> f64 {
        self.0.get(key).and_then(Value::as_f64).unwrap_or_default()
    }

    pub fn f32(&self, key: &str) -> f32 {
        self.f64(key) as f32
    }

    pub fn str(&self, key: &str) -> &str {
        self.0.get(key).and_then(Value::as_str).unwrap_or_default()
    }

    pub fn color(&self, key: &str) -> Color32 {
        Color32::from_hex(self.str(key)).unwrap_or(crate::theme::TEXT)
    }
}

impl SettingField {
    /// File cấu hình có thể bị sửa tay hoặc đến từ phiên bản khác.
    fn accepts(&self, v: &Value) -> bool {
        match &self.kind {
            FieldKind::Toggle => v.is_boolean(),
            FieldKind::Slider { min, max, .. } => {
                v.as_f64().is_some_and(|x| (*min..=*max).contains(&x))
            }
            FieldKind::Choice(options) => {
                v.as_str().is_some_and(|s| options.iter().any(|(o, _)| o == s))
            }
            FieldKind::Color(_) => v.as_str().is_some_and(|s| Color32::from_hex(s).is_ok()),
            FieldKind::Text | FieldKind::Tone => v.is_string(),
        }
    }
}

/// Điều widget muốn app làm hộ sau khi vẽ xong.
#[derive(Clone, Debug)]
pub enum Action {
    OpenSettings,
    /// Dữ liệu riêng của widget đã đổi, cần lưu.
    StateChanged,
    /// Đổi giá trị cài đặt dùng chung cho mọi mục cùng loại.
    SetShared(&'static str, Value),
}

pub struct Cx<'a> {
    pub values: &'a Values,
    pub editing: bool,
    /// Bản xem trước có thể phản ứng với chuột nhưng không đổi trạng thái widget.
    pub preview: bool,
    /// Phần nhận chuột ngoài khung chính. Chỗ còn lại cho bấm xuyên qua.
    pub hit: Vec<Rect>,
    /// Con trỏ chuột theo tọa độ của `ui`, kể cả khi ở ngoài cửa sổ.
    pub pointer: Option<Pos2>,
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub tone: String,
    pub volume: f32,
}

#[derive(Default)]
pub struct Tick {
    pub changed: bool,
    /// Âm cần phát lặp cho tới khi trả về `None`.
    pub sound: Option<Sound>,
}

pub trait Widget: Send + Sync {
    fn spawn(&self) -> Arc<dyn Widget>;
    fn manifest(&self) -> Manifest;
    fn settings(&self) -> Vec<SettingGroup>;
    fn load_state(&self, state: &Value);
    fn save_state(&self) -> Value;
    /// Chạy ở luồng nền vài lần mỗi giây, kể cả khi không có gì được vẽ.
    fn tick(&self, values: &Values) -> Tick;
    fn display_settings(&self, _values: &Values) -> Vec<SettingGroup> {
        self.settings()
    }
    /// Các mẫu giao diện có sẵn, mẫu đầu là mặc định. Rỗng thì trang tùy chỉnh không hiện mục mẫu.
    fn templates(&self) -> Vec<Template> {
        vec![]
    }
    /// Ảnh thu nhỏ của widget với bộ giá trị `values`.
    fn sample(&self, _ui: &Ui, _area: Rect, _values: &Values) {}
    /// Lựa chọn này nhìn hình dễ chọn hơn đọc tên. Trả về chiều cao của hình.
    fn pictured(&self, _key: &str) -> Option<f32> {
        None
    }
    /// Hình cho lựa chọn `key`, với `values` đã đặt sẵn giá trị cần xem.
    fn choice_sample(&self, _ui: &Ui, _area: Rect, _key: &str, _values: &Values) {}
    /// Cỡ tự nhiên ở tỉ lệ 1, để bản xem trước thu vừa khung. `None` thì app tự ước lượng.
    fn natural_size(&self, _ui: &Ui, _values: &Values) -> Option<Vec2> {
        None
    }
    /// Widget tự vẽ nền trong `ui` để đồng bộ với hiệu ứng tương tác.
    fn custom_backdrop(&self, _values: &Values) -> bool {
        false
    }
    /// Dải trong suốt phía trên khung mà widget được vẽ vào.
    fn headroom(&self, _values: &Values) -> f32 {
        0.
    }
    /// Khoảng trống ngoài khung, ví dụ bên phải cho đuôi.
    fn extra_space(&self, _values: &Values) -> Vec2 {
        Vec2::ZERO
    }
    /// Còn việc phải thiết lập nên chưa hiện lên desktop được.
    fn blocked(&self, _values: &Values) -> bool {
        false
    }
    /// Đang chạy, tạm dừng hoặc đã hết giờ.
    fn running(&self) -> bool {
        false
    }
    fn controls(&self, _ui: &mut Ui, _cx: &mut Cx<'_>) -> bool {
        false
    }
    /// Nút điều khiển đặt ở hai góc dưới khung xem trước. Trả về `true` nếu trạng thái đổi.
    fn preview_controls(&self, _ui: &mut Ui, _area: Rect, _values: &Values) -> bool {
        false
    }
    /// Vẽ vào toàn bộ `ui` và trả về kích thước khung mong muốn (điểm logic), chưa gồm
    /// [`Widget::headroom`].
    fn ui(&self, ui: &mut Ui, cx: &mut Cx<'_>) -> Vec2;
}

/// Viền của khung theo cài đặt chung.
pub fn border(ctx: &Context, v: &Values) -> Stroke {
    if !v.bool("window.border") {
        return Stroke::NONE;
    }
    // Bề dày tròn pixel, nếu không viền bị đẩy vào và hở một khe ở mép.
    let scale = ctx.pixels_per_point();
    Stroke::new(scale.round().max(1.) / scale, v.color("window.edge").gamma_multiply(0.32))
}

/// Một dòng chữ, quá dài thì cắt bằng dấu ba chấm.
fn truncated(p: &Painter, text: String, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text, font, color);
    job.wrap = TextWrapping::truncate_at_width(width);
    p.layout_job(job)
}

fn settings_button(ui: &mut Ui, cx: &mut Cx<'_>) {
    let full = ui.max_rect();
    let side = (cx.values.f32("scale") * 23.).clamp(18., 32.);
    let rect = Rect::from_center_size(
        full.right_top() + vec2(-side * 0.78, side * 0.78),
        Vec2::splat(side),
    );
    if theme::icon_button(ui, rect, theme::Icon::Settings, t("Cài đặt"), theme::MUTED).clicked()
    {
        cx.actions.push(Action::OpenSettings);
    }
}

/// Danh sách widget đi kèm app.
pub fn registry() -> Vec<Arc<dyn Widget>> {
    [("clock", "Đồng hồ"), ("countdown", "Đếm ngược"), ("timer", "Đếm giờ")]
        .into_iter()
        .map(|(id, name)| Arc::new(clock::Clock::new(id, name)) as Arc<dyn Widget>)
        .chain([
            Arc::new(usage::Usage::default()) as Arc<dyn Widget>,
            Arc::new(usage::limits::Limits::default()),
            Arc::new(music::Music::default()),
        ])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_stored_values_fall_back_to_defaults() {
        let stored = BTreeMap::from([
            ("window.opacity".to_owned(), Value::from(5.0)),
            ("window.blur".to_owned(), Value::from("có")),
            ("window.lock".to_owned(), Value::from(true)),
        ]);
        let v = Values::resolve(&[window_settings()], &stored);
        assert!((v.f32("window.opacity") - 0.72).abs() < 1e-6);
        assert!(v.bool("window.blur"));
        assert!(v.bool("window.lock"));
    }
}
