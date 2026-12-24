use crate::i18n::t;
use crate::theme;
use crate::widget::{FieldKind, SettingField, SettingGroup, Values};
use eframe::egui::Color32;

pub fn schema(id: &str) -> Vec<SettingGroup> {
    if id != "clock" {
        return groups(id);
    }
    let mut all = groups("date");
    for mut group in groups("analog") {
        group.fields.retain(|field| {
            !all.iter().flat_map(|g| &g.fields).any(|existing| existing.key == field.key)
        });
        all.push(group);
    }
    // Dùng chung cho mọi đồng hồ, chỉnh ở trang Cài đặt.
    all.push(SettingGroup::new(
        t("Báo thức"),
        vec![SettingField::new("alarms", t("Bật báo thức"), FieldKind::Toggle, true)],
    ));
    all.push(SettingGroup::new(
        t("Mặt đồng hồ"),
        vec![SettingField::choice(
            "face",
            t("Kiểu"),
            &[("date", t("Kèm ngày")), ("minimal", t("Tối giản")), ("analog", t("Đồng hồ kim"))],
        )],
    ));
    all
}

pub fn groups(face: &str) -> Vec<SettingGroup> {
    use SettingField as F;
    let color = |key: &str, label: &str, default: &str| {
        F::new(
            key,
            label,
            FieldKind::Color(
                ["#DADADA", "#8F8F8F", "#5C5C5C", "#161616"].map(String::from).to_vec(),
            ),
            default.to_owned(),
        )
    };
    let analog = face == "analog";
    let mut style = vec![
        F::new(
            "scale",
            t("Kích thước"),
            FieldKind::Slider { min: 0.7, max: 2.5, step: 0.05, percent: true },
            1.0,
        ),
        color("accent", t("Màu nhấn"), "#DADADA"),
    ];
    let mut format = vec![];
    if matches!(face, "timer" | "countdown") {
        style.push(F::choice("font", t("Phông chữ số"), theme::DIGIT_FONTS));
        style.push(color("digits", t("Màu chữ số"), "#DADADA"));
        let option = match face {
            "timer" => F::new("precision", t("Hiện phần trăm giây"), FieldKind::Toggle, true),
            _ => F::new("show_target", t("Kèm ngày đích"), FieldKind::Toggle, true),
        };
        style.push(option);
        if face == "timer" {
            return vec![SettingGroup::new(t("Giao diện"), style)];
        }
        style.push(F::new("caption", t("Hiện tên"), FieldKind::Toggle, false));
        style.push(F::new("progress", t("Thanh tiến trình"), FieldKind::Toggle, true));
        return vec![SettingGroup::new(t("Giao diện"), style), sound()];
    }
    if analog {
        style.push(F::choice(
            "dial",
            t("Mặt đồng hồ"),
            &[("classic", t("Cổ điển")), ("dots", t("Chấm tròn")), ("ring", t("Vòng tròn"))],
        ));
        format.push(F::choice(
            "ticks",
            t("Vạch chia"),
            &[("all", t("60 vạch")), ("hours", t("12 vạch")), ("none", t("Ẩn"))],
        ));
        format.push(F::new("roman", t("Số La Mã"), FieldKind::Toggle, false));
        format.push(F::choice(
            "motion",
            t("Chuyển động"),
            &[("step", t("Từng nhịp")), ("smooth", t("Mượt"))],
        ));
    } else {
        style.push(F::choice("font", t("Phông chữ số"), theme::DIGIT_FONTS));
        format.push(F::choice(
            "hours",
            t("Định dạng giờ"),
            &[("24", t("24 giờ")), ("12", t("12 giờ"))],
        ));
    }
    let labels = if analog {
        [t("Màu kim giờ"), t("Màu kim phút"), t("Màu kim giây")]
    } else {
        [t("Màu chữ giờ"), t("Màu chữ phút"), t("Màu chữ giây")]
    };
    let parts = [("hour", "#DADADA"), ("minute", "#DADADA"), ("second", "#8F8F8F")];
    for ((key, default), label) in parts.into_iter().zip(labels) {
        style.push(color(key, label, default));
    }
    format.push(F::new(
        "seconds",
        if analog { t("Hiện kim giây") } else { t("Hiện giây") },
        FieldKind::Toggle,
        true,
    ));
    if face == "date" {
        style.push(F::choice("date_font", t("Phông chữ ngày"), theme::DIGIT_FONTS));
        style.push(color("date_color", t("Màu ngày"), "#8F8F8F"));
        let sample = jiff::civil::date(2026, 12, 23).at(0, 0, 0, 0);
        let [long, short, full] = ["long", "short", "full"].map(|f| crate::i18n::date(f, sample));
        format.push(F::choice(
            "date_format",
            t("Ngày"),
            &[("long", &long), ("short", &short), ("full", &full)],
        ));
    }
    vec![
        SettingGroup::new(t("Giao diện"), style),
        SettingGroup::new(t("Định dạng"), format),
        sound(),
    ]
}
fn sound() -> SettingGroup {
    SettingGroup::new(
        t("Âm báo"),
        vec![
            SettingField::new("tone", t("Kiểu"), FieldKind::Tone, crate::sound::DEFAULT),
            SettingField::new(
                "volume",
                t("Âm lượng"),
                FieldKind::Slider { min: 0.0, max: 1.0, step: 0.05, percent: true },
                0.6,
            ),
        ],
    )
}

/// Các giá trị trên ở dạng đã đọc sẵn.
pub struct Look<'a> {
    pub values: &'a Values,
    pub face: &'a str,
    pub font: &'a str,
    pub date_format: &'a str,
    pub scale: f32,
    pub accent: Color32,
    pub twelve_hour: bool,
    pub seconds: bool,
}

impl<'a> Look<'a> {
    pub fn read(face: &'a str, v: &'a Values) -> Self {
        Self {
            face,
            values: v,
            font: v.str("font"),
            date_format: v.str("date_format"),
            scale: v.f32("scale"),
            accent: v.color("accent"),
            twelve_hour: v.str("hours") == "12",
            seconds: v.bool("seconds"),
        }
    }
}
