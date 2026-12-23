use crate::theme;
use crate::widget::{FieldKind, SettingField, SettingGroup, Values};
use eframe::egui::Color32;

pub fn groups() -> Vec<SettingGroup> {
    vec![
        SettingGroup::new(
            "Mặt đồng hồ",
            vec![
                SettingField::choice(
                    "face",
                    "Kiểu",
                    &[("minimal", "Tối giản"), ("date", "Kèm ngày"), ("analog", "Kim")],
                ),
                SettingField::choice("font", "Font chữ số", theme::DIGIT_FONTS),
                SettingField::new(
                    "scale",
                    "Kích thước",
                    FieldKind::Slider { min: 0.7, max: 2.5, step: 0.05, percent: true },
                    1.0,
                ),
                SettingField::new(
                    "accent",
                    "Màu nhấn",
                    FieldKind::Color(
                        ["#5EEAD4", "#F59E0B", "#93C5FD", "#F9A8D4", "#BEF264"]
                            .map(String::from)
                            .to_vec(),
                    ),
                    "#5EEAD4",
                ),
            ],
        ),
        SettingGroup::new(
            "Định dạng",
            vec![
                SettingField::choice("hours", "Giờ", &[("24", "24 giờ"), ("12", "12 giờ")]),
                SettingField::new("seconds", "Hiện giây", FieldKind::Toggle, true),
                SettingField::choice(
                    "date_format",
                    "Ngày",
                    &[
                        ("long", "Thứ Tư, 23 tháng 12"),
                        ("short", "T4 23/12"),
                        ("full", "23/12/2026"),
                    ],
                ),
            ],
        ),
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
        ),
    ]
}

/// Các giá trị trên ở dạng đã đọc sẵn.
pub struct Look<'a> {
    pub face: &'a str,
    pub font: &'a str,
    pub date_format: &'a str,
    pub scale: f32,
    pub accent: Color32,
    pub twelve_hour: bool,
    pub seconds: bool,
}

impl<'a> Look<'a> {
    pub fn read(v: &'a Values) -> Self {
        Self {
            face: v.str("face"),
            font: v.str("font"),
            date_format: v.str("date_format"),
            scale: v.f32("scale"),
            accent: v.color("accent"),
            twelve_hour: v.str("hours") == "12",
            seconds: v.bool("seconds"),
        }
    }
}
