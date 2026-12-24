use crate::theme;
use crate::widget::{FieldKind, SettingField, SettingGroup, Values};
use eframe::egui::Color32;

pub fn schema(id: &str) -> Vec<SettingGroup> {
    if id == "timer" {
        let mut fields = groups("timer");
        fields[0].fields.push(SettingField::new(
            "show_target",
            "Hiện ngày đích",
            FieldKind::Toggle,
            true,
        ));
        fields[0].fields.push(SettingField::choice(
            "mode",
            "Chế độ",
            &[("timer", "Đếm giờ"), ("countdown", "Đếm ngược")],
        ));
        return fields;
    }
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
        "Báo thức",
        vec![SettingField::new("alarms", "Bật báo thức", FieldKind::Toggle, true)],
    ));
    all.push(SettingGroup::new(
        "Mặt đồng hồ",
        vec![SettingField::choice(
            "face",
            "Kiểu",
            &[("date", "Kèm ngày"), ("minimal", "Tối giản"), ("analog", "Đồng hồ kim")],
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
            "Kích thước",
            FieldKind::Slider { min: 0.7, max: 2.5, step: 0.05, percent: true },
            1.0,
        ),
        color("accent", "Màu nhấn", "#DADADA"),
    ];
    let mut format = vec![];
    if matches!(face, "timer" | "countdown") {
        style.push(F::choice("font", "Phông chữ số", theme::DIGIT_FONTS));
        style.push(color("digits", "Màu chữ số", "#DADADA"));
        style.push(F::new("caption", "Hiện nhãn", FieldKind::Toggle, true));
        let option = match face {
            "timer" => F::new("precision", "Hiện phần trăm giây", FieldKind::Toggle, true),
            _ => F::new("show_target", "Hiện ngày đích", FieldKind::Toggle, true),
        };
        style.push(option);
        {
            style.push(F::new("progress", "Thanh tiến trình", FieldKind::Toggle, true));
        }
        return vec![SettingGroup::new("Giao diện", style), sound()];
    }
    if analog {
        style.push(F::choice(
            "dial",
            "Mặt đồng hồ",
            &[("classic", "Cổ điển"), ("dots", "Chấm tròn"), ("ring", "Vòng tròn")],
        ));
        format.push(F::choice(
            "ticks",
            "Vạch chia",
            &[("all", "60 vạch"), ("hours", "12 vạch"), ("none", "Ẩn")],
        ));
        format.push(F::new("roman", "Số La Mã", FieldKind::Toggle, false));
        format.push(F::choice(
            "motion",
            "Chuyển động",
            &[("step", "Từng nhịp"), ("smooth", "Mượt")],
        ));
    } else {
        style.push(F::choice("font", "Phông chữ số", theme::DIGIT_FONTS));
        format.push(F::choice("hours", "Định dạng giờ", &[("24", "24 giờ"), ("12", "12 giờ")]));
    }
    for (key, label, default) in
        [("hour", "giờ", "#DADADA"), ("minute", "phút", "#DADADA"), ("second", "giây", "#8F8F8F")]
    {
        let prefix = if analog { "Màu kim" } else { "Màu chữ" };
        style.push(color(key, &format!("{prefix} {label}"), default));
    }
    format.push(F::new(
        "seconds",
        if analog { "Hiện kim giây" } else { "Hiện giây" },
        FieldKind::Toggle,
        true,
    ));
    if face == "date" {
        style.push(F::choice("date_font", "Phông chữ ngày", theme::DIGIT_FONTS));
        style.push(color("date_color", "Màu ngày", "#8F8F8F"));
        format.push(F::choice(
            "date_format",
            "Ngày",
            &[("long", "Thứ Tư, 23 tháng 12"), ("short", "T4 23/12"), ("full", "23/12/2026")],
        ));
    }
    vec![SettingGroup::new("Giao diện", style), SettingGroup::new("Định dạng", format), sound()]
}
fn sound() -> SettingGroup {
    SettingGroup::new(
        "Âm báo",
        vec![
            SettingField::choice(
                "tone",
                "Kiểu",
                &[("chime", "Chuông"), ("pulse", "Nhịp"), ("off", "Im lặng")],
            ),
            SettingField::new(
                "volume",
                "Âm lượng",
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
