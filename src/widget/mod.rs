//! Khung chung cho mọi widget.
//!
//! Manifest và schema cài đặt là dữ liệu thuần (serde), nên sau này một widget cài từ ngoài
//! có thể khai báo chúng trong file và chỉ cần một kiểu mới cài đặt trait [`Widget`].

pub mod clock;
pub mod music;
pub mod share;
pub mod usage;

use crate::i18n::t;
use crate::theme::{self, Palette, Role, Theme};
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{Color32, Context, FontId, Galley, Painter, Pos2, Rect, Stroke, Ui, Vec2, vec2};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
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
    /// Các màu gợi ý dạng `#RRGGBB`; người dùng vẫn chọn được màu khác. Mục có `role` để trống,
    /// vì màu gợi ý lấy từ theme.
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
    /// Màu mặc định lấy từ theme theo vai trò này. `default` khi đó là màu ở theme than chì.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
}

impl SettingField {
    pub fn new(key: &str, label: &str, kind: FieldKind, default: impl Into<Value>) -> Self {
        Self { key: key.into(), label: label.into(), kind, default: default.into(), role: None }
    }

    /// Màu mặc định theo theme.
    pub fn color(key: &str, label: &str, role: Role) -> Self {
        let default = hex(Theme::Graphite.palette().role(role));
        Self { role: Some(role), ..Self::new(key, label, FieldKind::Color(vec![]), default) }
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
const KEPT_BY_TEMPLATES: [&str; 19] = [
    "window.lock",
    "scale",
    "precision",
    "caption",
    "show_target",
    "tone",
    "volume",
    // Lệch bao nhiêu là do app phát nhạc và loa.
    "lyrics_shift",
    // Ai không thích hình động thì đổi mẫu cũng không bị bật lại.
    "beat",
    "beat_size",
    "drift",
    "change",
    share::settings::ANIMATE,
    share::settings::ON,
    share::settings::ASK,
    share::settings::FOLDER,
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
            SettingField::color("window.background", t("Màu nền"), Role::Background),
            SettingField::new("window.border", t("Hiện viền"), FieldKind::Toggle, true),
            SettingField::color("window.edge", t("Màu viền"), Role::Edge),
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
pub struct Values(BTreeMap<String, Value>, &'static Palette);

pub fn hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

/// Bộ màu cho các mục chưa tự chỉnh. Màu tự chọn không bao giờ đổi theo theme, nên khi theme không
/// hợp với chúng thì các mục còn lại dùng màu than chì, vốn đi cùng chúng từ trước.
fn palette_for(
    theme: Theme,
    groups: &[SettingGroup],
    stored: &BTreeMap<String, Value>,
) -> &'static Palette {
    let (wanted, graphite) = (theme.palette(), Theme::Graphite.palette());
    let own = |f: &SettingField| {
        let value = stored.get(&f.key).filter(|v| f.accepts(v))?;
        Some((f.role?, Color32::from_hex(value.as_str()?).ok()?))
    };
    let fields = || groups.iter().flat_map(|g| &g.fields);
    let back = fields().find(|f| f.key == "window.background").and_then(own);
    if let Some((_, back)) = back {
        let clearer = theme::ratio(wanted.text, back) > theme::ratio(graphite.text, back);
        return if wanted.light && clearer { wanted } else { graphite };
    }
    let suits = fields().filter_map(own).all(|(role, color)| wanted.suits(role, color));
    if wanted.light && !suits { graphite } else { wanted }
}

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
        Self::resolve_in(theme::current(), groups, stored)
    }

    /// Như [`Values::resolve`] nhưng với một theme khác theme đang dùng.
    pub fn resolve_in(
        theme: Theme,
        groups: &[SettingGroup],
        stored: &BTreeMap<String, Value>,
    ) -> Self {
        let palette = palette_for(theme, groups, stored);
        let value = |f: &SettingField| match (stored.get(&f.key), f.role) {
            (Some(own), _) if f.accepts(own) => own.clone(),
            (_, Some(role)) => hex(palette.role(role)).into(),
            _ => f.default.clone(),
        };
        let fields = groups.iter().flat_map(|g| &g.fields);
        Self(fields.map(|f| (f.key.clone(), value(f))).collect(), palette)
    }

    /// Màu cho những phần không có mục cài đặt riêng, ví dụ vạch của đồng hồ kim.
    pub fn palette(&self) -> &'static Palette {
        self.1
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
        Color32::from_hex(self.str(key)).unwrap_or(self.1.text)
    }
}

impl SettingField {
    /// Các ô màu gợi ý, hợp với những màu khác của widget.
    pub fn swatches(&self, values: &Values) -> Vec<Color32> {
        match (&self.kind, self.role) {
            (_, Some(role)) => values.palette().swatches(role),
            (FieldKind::Color(all), _) => {
                all.iter().filter_map(|s| Color32::from_hex(s).ok()).collect()
            }
            _ => vec![],
        }
    }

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
    /// Cho người dùng kéo các file này sang app khác. Hàm kèm theo chạy khi kéo xong.
    DragFiles(Arc<[PathBuf]>, fn()),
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
    if theme::icon_button(ui, rect, theme::Icon::Settings, t("Cài đặt"), theme::colors().muted)
        .clicked()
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
            Arc::new(share::Share::default()),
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

    fn stored(values: &[(&str, &str)]) -> BTreeMap<String, Value> {
        values.iter().map(|(k, v)| ((*k).to_owned(), Value::from(*v))).collect()
    }

    /// Mọi mục màu của mọi widget.
    fn color_fields() -> Vec<(Arc<dyn Widget>, SettingField)> {
        let fields = registry().into_iter().flat_map(|w| {
            let groups = all_settings(&*w);
            groups.into_iter().flat_map(|g| g.fields).map(move |f| (w.clone(), f))
        });
        fields.filter(|(_, f)| matches!(f.kind, FieldKind::Color(_))).collect()
    }

    #[test]
    fn graphite_widgets_look_as_before_themes() {
        let old = |key: &str| match key {
            "window.background" | "panel" | "panel_alt" => "#161616",
            "wave_rest" | "backdrop_color" => "#5C5C5C",
            "second" | "digits_alt" | "caption_color" | "date_color" | "label_color" | "long"
            | "wave_second" | "lyrics_rest" => "#8F8F8F",
            _ => "#DADADA",
        };
        let fields = color_fields();
        assert!(fields.len() > 30);
        for (w, f) in fields {
            let v = Values::resolve(&all_settings(&*w), &Default::default());
            assert_eq!(v.str(&f.key), old(&f.key), "{} {}", w.manifest().id, f.key);
            assert!(f.role.is_some(), "{}", f.key);
        }
    }

    #[test]
    fn themes_change_only_colors_that_were_not_chosen() {
        for theme in Theme::ALL {
            theme::set_current(theme);
            for (w, f) in color_fields() {
                let groups = all_settings(&*w);
                let plain = Values::resolve(&groups, &Default::default());
                assert_eq!(plain.color(&f.key), theme.palette().role(f.role.unwrap()));
                for own in ["#FF0000", "#FFFFFF", "#000000", "#123456"] {
                    let v = Values::resolve(&groups, &stored(&[(&f.key, own)]));
                    assert_eq!(v.str(&f.key), own, "{theme:?} {}", f.key);
                }
            }
        }
    }

    #[test]
    fn templates_with_colors_look_the_same_in_every_theme() {
        for w in registry() {
            let groups = all_settings(&*w);
            for template in w.templates() {
                let mut item = BTreeMap::new();
                template.apply(&w.settings(), &mut item);
                let graphite = Values::resolve_in(Theme::Graphite, &groups, &item);
                let colored = item.values().any(|v| v.as_str().is_some_and(|s| s.starts_with('#')));
                for theme in Theme::ALL {
                    let v = Values::resolve_in(theme, &groups, &item);
                    if !colored {
                        assert_eq!(v.palette(), theme.palette());
                        continue;
                    }
                    // Nền sáng của mẫu cũng hợp với màu của theme sáng.
                    if v.palette() == Theme::Paper.palette() {
                        assert!(!theme::is_dark(v.color("window.background")), "{}", template.name);
                        continue;
                    }
                    assert!(v.same(&graphite), "{theme:?} {}", template.name);
                }
            }
        }
    }

    #[test]
    fn text_stays_readable_next_to_chosen_colors() {
        let groups = all_settings(&music::Music::default());
        let clear = |v: &Values| {
            let back = v.color("window.background");
            for (text, least) in [("digits", 4.5), ("label_color", 3.)] {
                let got = theme::ratio(v.color(text), back);
                assert!(got >= least, "{text} {got} {v:?}");
            }
            assert!(theme::ratio(v.palette().text, back) >= 4.5);
        };
        for theme in Theme::ALL {
            theme::set_current(theme);
            // Nền tối tự chọn từ các bản trước, và nền sáng chọn khi đang dùng theme sáng.
            for back in ["#161616", "#0E0E0E", "#2A1C4D"] {
                clear(&Values::resolve(&groups, &stored(&[("window.background", back)])));
            }
            if theme.palette().light {
                clear(&Values::resolve(&groups, &stored(&[("window.background", "#FFFFFF")])));
            }
            // Chữ trắng tự chọn thì nền phải tối.
            clear(&Values::resolve(&groups, &stored(&[("digits", "#FFFFFF")])));
        }
        // Màu hợp với theme sáng thì không kéo cả widget về nền tối, kể cả mọi ô gợi ý.
        theme::set_current(Theme::Paper);
        let paper = Theme::Paper.palette();
        for color in paper.swatches(Role::Accent).into_iter().map(hex).chain(["#1F5FBF".into()]) {
            let v = Values::resolve(&groups, &stored(&[("accent", &color)]));
            assert_eq!(v.palette(), paper, "{color}");
        }
    }
}
