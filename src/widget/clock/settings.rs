use crate::i18n::t;
use crate::theme;
use crate::widget::{FieldKind, SettingField, SettingGroup, Template, Values};
use eframe::egui::Color32;
use serde_json::Value;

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

fn color(key: &str, label: &str, default: &str) -> SettingField {
    let swatches = ["#DADADA", "#8F8F8F", "#5C5C5C", "#161616"].map(String::from).to_vec();
    SettingField::new(key, label, FieldKind::Color(swatches), default)
}

fn paint(key: &str, label: &str, swatches: [&str; 5]) -> SettingField {
    let all = swatches.map(String::from).to_vec();
    SettingField::new(key, label, FieldKind::Color(all), swatches[0])
}

fn slider(key: &str, label: &str, range: [f64; 3], default: f64) -> SettingField {
    let [min, max, step] = range;
    // Khoảng nhỏ là tỉ lệ, khoảng lớn là điểm.
    let kind = FieldKind::Slider { min, max, step, percent: step < 1. };
    SettingField::new(key, label, kind, default)
}

fn toggle(key: &str, label: &str, default: bool) -> SettingField {
    SettingField::new(key, label, FieldKind::Toggle, default)
}

/// Đếm giờ và đếm ngược. Mặc định phải giữ đúng hình thức cũ của widget đã đặt.
fn counter(countdown: bool) -> Vec<SettingGroup> {
    use SettingField as F;
    let look = vec![
        F::choice(
            "display",
            t("Kiểu đếm"),
            &[("text", t("Chữ số")), ("reel", t("Số cuộn")), ("lcd", "LCD")],
        ),
        slider("scale", t("Kích thước"), [0.7, 2.5, 0.05], 1.),
        slider("pad", t("Lề trong"), [4., 40., 1.], 14.),
        color("accent", t("Màu nhấn"), "#DADADA"),
    ];
    let mut digits = vec![
        F::choice("font", t("Phông chữ số"), theme::DIGIT_FONTS),
        slider("weight", t("Độ đậm"), [300., 700., 20.], 340.),
        slider("digit_size", t("Cỡ chữ số"), [0.6, 2., 0.05], 1.),
        slider("spacing", t("Giãn chữ số"), [0., 0.3, 0.01], 0.),
        color("digits", t("Màu chữ số"), "#DADADA"),
        toggle("two_tone", t("Màu riêng cho phần cuối"), false),
        color("digits_alt", t("Màu phần cuối"), "#8F8F8F"),
        color("panel", t("Màu ô số"), "#161616"),
        color("panel_alt", t("Màu ô phần cuối"), "#161616"),
        slider("tail_size", t("Cỡ phần cuối"), [0.4, 1., 0.05], 1.),
        F::choice("format", t("Định dạng"), &[("full", "00:05:00"), ("short", "05:00")]),
        F::choice(
            "separator",
            t("Dấu ngăn"),
            &[("colon", "05:00"), ("dot", "05·00"), ("space", "05 00")],
        ),
    ];
    if !countdown {
        digits.push(toggle("precision", t("Hiện phần trăm giây"), true));
    }
    let mut caption = vec![
        toggle("caption", t("Hiện tên"), false),
        F::choice("caption_side", t("Vị trí"), &[("bottom", t("Dưới")), ("top", t("Trên"))]),
        slider("caption_size", t("Cỡ chữ"), [9., 24., 1.], 12.),
        color("caption_color", t("Màu chữ"), "#8F8F8F"),
    ];
    if countdown {
        caption.push(toggle("show_target", t("Kèm ngày đích"), true));
    }
    let label =
        if countdown { t("Hiện tiến trình") } else { t("Hiện tiến trình mỗi phút") };
    let mut progress = vec![
        toggle("progress", label, countdown),
        F::choice(
            "progress_style",
            t("Kiểu"),
            &[("line", t("Thanh")), ("segments", t("Từng đoạn")), ("fill", t("Đổ nền"))],
        ),
        slider("progress_size", t("Độ dày"), [1., 14., 1.], 2.),
    ];
    if countdown {
        progress.push(toggle("progress_grow", t("Đầy dần thay vì vơi dần"), false));
    }
    let pet = vec![
        F::choice(
            "pet",
            t("Kiểu"),
            &[
                ("none", t("Không có")),
                ("cat", t("Mèo")),
                ("girl", t("Cô gái")),
                ("boy", t("Cậu bé")),
                ("catgirl", t("Tai mèo")),
            ],
        ),
        slider("pet_size", t("Kích thước"), [0.6, 2., 0.05], 1.),
        paint(
            "pet_hair",
            t("Màu tóc, lông"),
            ["#E8A15C", "#F2D3A0", "#8A5A44", "#5B5F7A", "#F3A9C4"],
        ),
        paint(
            "pet_outfit",
            t("Màu trang phục"),
            ["#6C8EF2", "#EF6F7F", "#58B38C", "#9B7BE0", "#F0B647"],
        ),
    ];
    let mut all = vec![
        SettingGroup::new(t("Giao diện"), look),
        SettingGroup::new(t("Nhân vật"), pet),
        SettingGroup::new(t("Chữ số"), digits),
        SettingGroup::new(t("Tên"), caption),
        SettingGroup::new(t("Tiến trình"), progress),
    ];
    if countdown {
        all.push(sound());
    }
    all
}

/// Mẫu có sẵn. Mỗi mẫu chỉ ghi những chỗ khác mặc định.
pub fn templates(id: &str) -> Vec<Template> {
    if id == "clock" {
        return vec![];
    }
    let on = Value::from(true);
    let off = Value::from(false);
    let s = |text: &str| Value::from(text);
    let n = |x: f64| Value::from(x);
    // Nhân vật, màu tóc, màu trang phục, nền, chữ số, màu nhấn.
    let pet = |name: &str, colors: [&str; 5]| {
        let [hair, outfit, background, digits, accent] = colors;
        [
            ("pet", s(name)),
            ("pet_hair", s(hair)),
            ("pet_outfit", s(outfit)),
            ("window.background", s(background)),
            ("window.opacity", n(1.)),
            ("window.radius", n(16.)),
            ("weight", n(600.)),
            ("digits", s(digits)),
            ("caption_color", s(digits)),
            ("accent", s(accent)),
            ("progress", on.clone()),
            ("progress_size", n(4.)),
        ]
    };
    let plain = [("window.border", off.clone()), ("window.blur", off.clone())];
    vec![
        Template::new(t("Mặc định"), []),
        Template::new(
            t("Công tơ mét"),
            [
                ("display", s("reel")),
                ("weight", n(600.)),
                ("digits", s("#F2F2F2")),
                ("panel", s("#0A0A0A")),
                ("two_tone", on.clone()),
                ("digits_alt", s("#FFFFFF")),
                ("panel_alt", s("#B3261E")),
                ("window.background", s("#2A2A2A")),
                ("window.opacity", n(0.95)),
                ("progress", off.clone()),
            ],
        ),
        Template::new(
            t("LCD xe"),
            plain.clone().into_iter().chain([
                ("display", s("lcd")),
                ("weight", n(500.)),
                ("digits", s("#1C2419")),
                ("accent", s("#1C2419")),
                ("caption_color", s("#46523F")),
                ("window.background", s("#AEBB9F")),
                ("window.opacity", n(1.)),
                ("window.radius", n(12.)),
                ("progress", on.clone()),
                ("progress_style", s("segments")),
                ("progress_size", n(4.)),
            ]),
        ),
        Template::new(
            t("Đổ nền"),
            plain.clone().into_iter().chain([
                ("window.radius", n(18.)),
                ("window.background", s("#232323")),
                ("window.opacity", n(0.9)),
                ("weight", n(500.)),
                ("progress", on.clone()),
                ("progress_style", s("fill")),
            ]),
        ),
        Template::new(
            t("Giấy"),
            plain.clone().into_iter().chain([
                ("weight", n(600.)),
                ("digits", s("#2B2622")),
                ("accent", s("#C4472F")),
                ("window.background", s("#F4EFE6")),
                ("window.opacity", n(1.)),
                ("window.radius", n(12.)),
                ("caption_color", s("#7A7067")),
                ("progress", on.clone()),
                ("progress_size", n(3.)),
            ]),
        ),
        Template::new(
            t("Mèo"),
            plain
                .clone()
                .into_iter()
                .chain(pet("cat", ["#E8A15C", "#EF6F7F", "#FFF3E0", "#5A4034", "#E58A3C"])),
        ),
        Template::new(
            t("Cô gái"),
            plain
                .clone()
                .into_iter()
                .chain(pet("girl", ["#8A5A44", "#EF6F7F", "#FFE4EA", "#7A3B4E", "#EF6F7F"])),
        ),
        Template::new(
            t("Cậu bé"),
            plain
                .clone()
                .into_iter()
                .chain(pet("boy", ["#5B5F7A", "#6C8EF2", "#E1ECFF", "#2F4470", "#6C8EF2"])),
        ),
        Template::new(
            t("Tai mèo"),
            plain
                .into_iter()
                .chain(pet("catgirl", ["#F3A9C4", "#9B7BE0", "#2C2540", "#F1E9FF", "#C3A6FF"])),
        ),
    ]
}

pub fn groups(face: &str) -> Vec<SettingGroup> {
    use SettingField as F;
    if matches!(face, "timer" | "countdown") {
        return counter(face == "countdown");
    }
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
