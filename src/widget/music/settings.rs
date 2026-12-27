//! Cài đặt và các mẫu của trình phát nhạc.

use crate::i18n::t;
use crate::theme::{self, Role};
use crate::widget::clock::settings::{slider, toggle};
use crate::widget::{FieldKind, SettingField, SettingGroup, Template, Values};
use serde_json::Value;

/// Mặc định của mọi mục phải giữ đúng hình thức cũ của widget đã đặt. Chuyển động bật sẵn, vì khi
/// nhạc dừng thì hình vẫn như cũ.
pub fn schema() -> Vec<SettingGroup> {
    vec![content(), wave(), lyrics(), motion(), look()]
}

fn content() -> SettingGroup {
    use SettingField as F;
    SettingGroup::new(
        t("Nội dung"),
        vec![
            F::choice(
                "show",
                t("Kiểu hiển thị"),
                &[("all", t("Đầy đủ")), ("wave", t("Chỉ sóng")), ("lyrics", t("Chỉ lời"))],
            ),
            F::choice(
                "layout",
                t("Bố cục"),
                &[
                    ("row", t("Hàng ngang")),
                    ("cover", t("Bìa lớn")),
                    ("vinyl", t("Đĩa than")),
                    ("cassette", "Cassette"),
                    ("text", t("Tối giản")),
                    ("side", t("Lời bên cạnh")),
                ],
            ),
            slider("art_size", t("Cỡ hình"), [0.4, 1., 0.05], 0.7),
            F::choice(
                "text_align",
                t("Căn lề"),
                &[("center", t("Giữa")), ("left", t("Trái")), ("right", t("Phải"))],
            ),
            F::choice(
                "controls",
                t("Nút điều khiển"),
                &[("always", t("Luôn hiện")), ("hover", t("Khi di chuột vào"))],
            ),
            toggle("play_filled", t("Tô nền nút phát"), false),
            F::choice(
                "bar",
                t("Thanh tua"),
                &[
                    ("none", t("Ẩn")),
                    ("thin", t("Mảnh")),
                    ("thick", t("Dày")),
                    ("wavy", t("Gợn sóng")),
                ],
            ),
            toggle("cover", t("Hiện ảnh bìa"), true),
            F::choice(
                "cover_shape",
                t("Dáng ảnh bìa"),
                &[("rounded", t("Bo nhẹ")), ("square", t("Vuông")), ("round", t("Tròn"))],
            ),
            F::choice(
                "cover_motion",
                t("Ảnh bìa"),
                &[("still", t("Đứng yên")), ("spin", t("Xoay theo nhạc"))],
            ),
            toggle("times", t("Hiện thời gian"), true),
        ],
    )
}

fn wave() -> SettingGroup {
    use SettingField as F;
    let styles = [
        ("bars", t("Cột")),
        ("mirror", t("Cột đối xứng")),
        ("line", t("Đường sóng")),
        ("dots", t("Chấm")),
        ("flow", t("Đồi sóng")),
        ("string", t("Dây rung")),
        ("ring", t("Vòng quanh bìa")),
        ("glow", t("Phát sáng")),
        ("sparks", t("Hạt")),
    ];
    SettingGroup::new(
        t("Sóng nhạc"),
        vec![
            toggle("wave", t("Hiện sóng nhạc"), true),
            F::choice("wave_style", t("Kiểu"), &styles),
            F::choice(
                "wave_place",
                t("Vị trí"),
                &[("row", t("Hàng riêng")), ("back", t("Sau nội dung"))],
            ),
            slider("wave_bars", t("Số cột"), [12., 96., 1.], 48.),
            slider("wave_height", t("Chiều cao"), [16., 120., 1.], 36.),
            slider("wave_gain", t("Độ nhạy"), [0.3, 2., 0.05], 1.),
            slider("wave_smooth", t("Độ mượt"), [0., 1., 0.05], 0.5),
            slider("wave_opacity", t("Độ rõ"), [0.1, 1., 0.05], 1.),
            F::choice(
                "wave_tint",
                t("Màu sóng"),
                &[("own", t("Tự chọn")), ("two", t("Hai màu")), ("cover", t("Theo ảnh bìa"))],
            ),
            F::color("wave_color", t("Màu phần đã phát"), Role::Accent),
            F::color("wave_second", t("Màu thứ hai"), Role::Soft),
            F::color("wave_rest", t("Màu phần còn lại"), Role::Faint),
        ],
    )
}

fn lyrics() -> SettingGroup {
    use SettingField as F;
    let shift = FieldKind::Slider { min: -5., max: 5., step: 0.1, percent: false };
    SettingGroup::new(
        t("Lời bài hát"),
        vec![
            toggle("lyrics", t("Hiện lời, tra trên lrclib.net"), true),
            slider("lyrics_lines", t("Số dòng"), [1., 9., 1.], 3.),
            slider("lyrics_size", t("Cỡ chữ"), [10., 32., 1.], 14.),
            F::choice("lyrics_align", t("Căn lề"), &[("center", t("Giữa")), ("left", t("Trái"))]),
            F::color("lyrics_color", t("Màu dòng đang hát"), Role::Text),
            F::color("lyrics_rest", t("Màu dòng khác"), Role::Muted),
            F::new("lyrics_shift", t("Hiện lời sớm hơn (giây)"), shift, 0.),
        ],
    )
}

fn motion() -> SettingGroup {
    SettingGroup::new(
        t("Chuyển động theo nhạc"),
        vec![
            toggle("beat", t("Phập phồng theo nhịp"), true),
            slider("beat_size", t("Độ mạnh của nhịp"), [0.2, 1.5, 0.05], 1.),
            toggle("drift", t("Nền chuyển động"), true),
            toggle("change", t("Chuyển bài mượt"), true),
        ],
    )
}

fn look() -> SettingGroup {
    use SettingField as F;
    let angle = FieldKind::Slider { min: 0., max: 355., step: 5., percent: false };
    SettingGroup::new(
        t("Giao diện"),
        vec![
            slider("scale", t("Kích thước"), [0.7, 2.5, 0.05], 1.),
            slider("width", t("Chiều rộng"), [220., 560., 10.], 300.),
            F::choice("font", t("Phông chữ"), theme::TEXT_FONTS),
            F::color("digits", t("Màu chữ"), Role::Text),
            F::color("label_color", t("Màu chữ phụ"), Role::Muted),
            F::choice(
                "accent_tint",
                t("Màu nhấn"),
                &[("own", t("Tự chọn")), ("cover", t("Theo ảnh bìa"))],
            ),
            F::color("accent", t("Màu nhấn tự chọn"), Role::Accent),
            F::choice(
                "backdrop",
                t("Kiểu nền"),
                &[
                    ("plain", t("Một màu")),
                    ("glow", t("Ánh sáng")),
                    ("gradient", t("Chuyển màu")),
                    ("cover", t("Ảnh bìa")),
                ],
            ),
            F::color("backdrop_color", t("Màu nền thứ hai"), Role::Backdrop),
            F::new("backdrop_angle", t("Hướng chuyển màu (độ)"), angle, 160.),
            slider("backdrop_blur", t("Làm mờ ảnh"), [0., 1., 0.05], 0.6),
            slider("backdrop_dim", t("Phủ màu nền"), [0., 0.95, 0.05], 0.55),
        ],
    )
}

/// Mục có tác dụng với các lựa chọn hiện tại không. Mục không có tác dụng thì ẩn cho gọn.
pub fn relevant(key: &str, v: &Values) -> bool {
    let all = v.str("show") == "all";
    let layout = v.str("layout");
    let picture = match layout {
        "row" => v.bool("cover"),
        layout => ["cover", "side"].contains(&layout),
    };
    let waving = v.bool("wave") || !all;
    let ring = all && v.str("wave_style") == "ring" && ["cover", "vinyl"].contains(&layout);
    let behind = all && v.str("wave_place") == "back";
    let tint = v.str("wave_tint");
    let shown = all && ["cover", "vinyl", "cassette", "side"].contains(&layout);
    let lit = v.str("backdrop") == "glow";
    match key {
        // Chọn chỉ hiện sóng hoặc chỉ hiện lời thì các mục này không còn tác dụng.
        "wave" | "lyrics" | "controls" | "times" | "layout" | "bar" => all,
        "cover" => all && layout == "row",
        "cover_motion" => all && picture,
        "cover_shape" => all && picture && v.str("cover_motion") != "spin",
        "art_size" => all && ["cover", "vinyl", "cassette"].contains(&layout),
        "text_align" => all && ["cover", "vinyl", "cassette", "text"].contains(&layout),
        "wave_place" => all && waving && !ring,
        "wave_height" => waving && !ring,
        "wave_bars" => waving && !["flow", "string", "sparks"].contains(&v.str("wave_style")),
        "wave_color" => waving && tint != "cover",
        "wave_second" => waving && tint == "two",
        "wave_rest" => waving && tint == "own" && !ring && !behind,
        _ if key.starts_with("wave_") => waving,
        _ if key.starts_with("lyrics_") => v.bool("lyrics") || v.str("show") == "lyrics",
        "beat" => shown || lit,
        "beat_size" => (shown || lit) && v.bool("beat"),
        "drift" => lit || v.str("backdrop") == "cover",
        "accent" => v.str("accent_tint") != "cover",
        "backdrop_color" | "backdrop_angle" => v.str("backdrop") == "gradient",
        "backdrop_blur" | "backdrop_dim" => v.str("backdrop") == "cover",
        _ => true,
    }
}

/// Lựa chọn này dùng được với các mục khác không.
pub fn offered(key: &str, value: &str, v: &Values) -> bool {
    // Vòng sóng cần hình lớn để chạy quanh, nếu không nó hiện thành đồi sóng.
    (key, value) != ("wave_style", "ring")
        || v.str("show") == "all" && ["cover", "vinyl"].contains(&v.str("layout"))
}

pub fn templates() -> Vec<Template> {
    let s = |text: &str| Value::from(text);
    let n = |x: f64| Value::from(x);
    let (on, off) = (Value::from(true), Value::from(false));
    // Phần chung của các mẫu có nền đặc, dựng theo giao diện của Otoha Music.
    let solid = |back: &str, radius: f64| {
        vec![
            ("window.background", s(back)),
            ("window.opacity", n(1.)),
            ("window.radius", n(radius)),
            ("window.border", off.clone()),
            ("window.blur", off.clone()),
            ("digits", s("#F2F2F2")),
            ("label_color", s("#A9A9B0")),
            ("lyrics_color", s("#FFFFFF")),
            ("play_filled", on.clone()),
            ("bar", s("thin")),
            ("lyrics", off.clone()),
        ]
    };
    let make = |name: &str, base: Vec<(&'static str, Value)>, own: Vec<(&'static str, Value)>| {
        Template::new(name, base.into_iter().chain(own))
    };
    let wave_of = |style: &str, height: f64, clear: f64| {
        vec![
            ("wave_style", s(style)),
            ("wave_place", s("back")),
            ("wave_height", n(height)),
            ("wave_opacity", n(clear)),
        ]
    };
    let with = |mut a: Vec<(&'static str, Value)>, b: Vec<(&'static str, Value)>| {
        a.extend(b);
        a
    };
    vec![
        Template::new(t("Mặc định"), []),
        Template::new(
            t("Gọn"),
            [
                ("lyrics_lines", n(2.)),
                ("times", false.into()),
                ("wave_height", n(20.)),
                ("width", n(240.)),
            ],
        ),
        Template::new(
            "Karaoke",
            [
                ("width", n(520.)),
                // Đủ cho câu đang hát cùng câu trước và sau, kể cả khi hai câu đó dài hai hàng.
                ("lyrics_lines", n(5.)),
                ("lyrics_size", n(22.)),
                ("lyrics_color", s("#FFFFFF")),
                ("wave_style", s("line")),
                ("wave_height", n(28.)),
                ("wave_bars", n(32.)),
                ("window.background", s("#0E0E0E")),
                ("window.opacity", n(0.85)),
            ],
        ),
        Template::new(
            t("Sóng lớn"),
            [
                ("lyrics", false.into()),
                ("width", n(420.)),
                ("wave_style", s("mirror")),
                ("wave_height", n(96.)),
                ("wave_bars", n(64.)),
            ],
        ),
        make(
            t("Bìa lớn"),
            solid("#121214", 12.),
            vec![
                ("layout", s("cover")),
                ("art_size", n(0.85)),
                ("wave", off.clone()),
                ("accent_tint", s("cover")),
                ("accent", s("#FF4D5E")),
                ("backdrop", s("glow")),
            ],
        ),
        make(
            t("Sóng"),
            solid("#121214", 16.),
            with(
                wave_of("flow", 60., 0.75),
                vec![
                    ("layout", s("cover")),
                    ("wave_tint", s("cover")),
                    ("bar", s("wavy")),
                    ("accent_tint", s("cover")),
                    ("backdrop", s("cover")),
                    ("backdrop_blur", n(0.7)),
                    ("backdrop_dim", n(0.6)),
                ],
            ),
        ),
        make(
            t("Cực quang"),
            solid("#0B1220", 14.),
            with(
                wave_of("mirror", 80., 1.),
                vec![
                    ("layout", s("cover")),
                    ("wave_tint", s("two")),
                    ("wave_color", s("#5EEAD4")),
                    ("wave_second", s("#A78BFA")),
                    ("wave_bars", n(32.)),
                    ("accent", s("#5EEAD4")),
                    ("backdrop", s("gradient")),
                    ("backdrop_color", s("#2A1C4D")),
                ],
            ),
        ),
        make(
            t("Hào quang"),
            solid("#0A0A0C", 20.),
            vec![
                ("layout", s("cover")),
                ("art_size", n(0.9)),
                ("cover_shape", s("round")),
                ("wave_style", s("ring")),
                ("wave_tint", s("two")),
                ("wave_color", s("#FF4D5E")),
                ("wave_second", s("#FFC46B")),
                ("wave_opacity", n(0.9)),
                ("accent", s("#FF4D5E")),
                ("backdrop", s("glow")),
            ],
        ),
        make(
            t("Đĩa than"),
            solid("#1C1512", 6.),
            vec![
                ("layout", s("vinyl")),
                ("art_size", n(0.85)),
                ("wave", off.clone()),
                ("font", s("serif")),
                ("digits", s("#F3E9DC")),
                ("label_color", s("#B5A595")),
                ("accent", s("#E0A458")),
                ("backdrop", s("glow")),
            ],
        ),
        make(
            "Cassette",
            solid("#20262E", 4.),
            vec![
                ("layout", s("cassette")),
                ("art_size", n(1.)),
                ("text_align", s("left")),
                ("wave", off.clone()),
                ("font", s("mono")),
                ("accent", s("#FF6B4A")),
            ],
        ),
        make(
            t("Tối giản"),
            solid("#0E0E10", 0.),
            vec![
                ("layout", s("text")),
                ("wave", off.clone()),
                ("accent", s("#F2F2F2")),
                ("play_filled", off.clone()),
            ],
        ),
        make(
            t("Lời bài hát"),
            solid("#121214", 12.),
            vec![
                ("layout", s("side")),
                ("width", n(460.)),
                ("wave", off.clone()),
                ("lyrics", on.clone()),
                ("lyrics_lines", n(7.)),
                ("lyrics_size", n(15.)),
                ("lyrics_align", s("left")),
                ("accent_tint", s("cover")),
                ("accent", s("#FF4D5E")),
                ("backdrop", s("glow")),
            ],
        ),
        make(
            "Neon",
            solid("#17102B", 20.),
            vec![
                ("layout", s("cover")),
                ("art_size", n(0.85)),
                ("wave_style", s("string")),
                ("wave_tint", s("two")),
                ("wave_color", s("#FF5FD2")),
                ("wave_second", s("#6FD3FF")),
                ("bar", s("none")),
                ("accent", s("#FF5FD2")),
                ("backdrop", s("glow")),
            ],
        ),
        make(
            t("Đêm"),
            solid("#10131F", 20.),
            vec![
                ("layout", s("vinyl")),
                ("art_size", n(0.85)),
                ("wave", off.clone()),
                ("accent", s("#8FA8FF")),
                ("backdrop", s("glow")),
            ],
        ),
        make(
            t("Hoàng hôn"),
            solid("#1D1024", 16.),
            vec![
                ("layout", s("cover")),
                ("art_size", n(0.8)),
                ("wave_style", s("glow")),
                ("wave_height", n(56.)),
                ("wave_bars", n(28.)),
                ("wave_tint", s("two")),
                ("wave_color", s("#FF9A6B")),
                ("wave_second", s("#FF5F8F")),
                ("bar", s("none")),
                ("accent", s("#FF9A6B")),
                ("backdrop", s("glow")),
            ],
        ),
        make(
            t("Đom đóm"),
            solid("#0C1612", 18.),
            with(
                wave_of("sparks", 100., 1.),
                vec![
                    ("layout", s("cover")),
                    ("art_size", n(0.75)),
                    ("cover_shape", s("round")),
                    ("wave_tint", s("two")),
                    ("wave_color", s("#F7D774")),
                    ("wave_second", s("#8FE3A8")),
                    ("accent", s("#F7D774")),
                    ("backdrop", s("glow")),
                ],
            ),
        ),
    ]
}
