//! Sáu theme màu. Theme đang dùng giữ trong biến toàn cục, giống ngôn ngữ ở `i18n`.

use crate::i18n::t;
use eframe::egui::Color32;
use serde::{Deserialize, Serialize};
use std::cell::Cell;

/// Màu của app và màu mặc định của widget.
#[derive(Debug, PartialEq)]
pub struct Palette {
    /// Nền sáng, chữ tối.
    pub light: bool,
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub selected: Color32,
    /// Chỗ đặt ảnh mẫu của widget, thay cho hình nền desktop.
    pub stage: Color32,
    pub text: Color32,
    /// Chữ phụ.
    pub muted: Color32,
    /// Nút chính và công tắc đang bật.
    pub accent: Color32,
    /// Màu nhấn của widget. Ở theme than chì nó sáng hơn `accent` một chút.
    pub highlight: Color32,
    /// Màu nhấn thứ hai, dịu hơn.
    pub soft: Color32,
    /// Phần chưa tới của sóng nhạc và các nét chìm.
    pub faint: Color32,
    /// Viền widget, được vẽ mờ đi.
    pub edge: Color32,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Không được đổi: widget đặt từ các bản trước dựa vào những mã màu này.
static GRAPHITE: Palette = Palette {
    light: false,
    bg: hex(0x161616),
    sidebar: hex(0x1E1E1E),
    card: hex(0x232323),
    selected: hex(0x333333),
    stage: hex(0x3A3A3A),
    text: hex(0xDADADA),
    muted: hex(0x8F8F8F),
    accent: hex(0xD0D0D0),
    highlight: hex(0xDADADA),
    soft: hex(0x8F8F8F),
    faint: hex(0x5C5C5C),
    edge: hex(0xDADADA),
};

static INDIGO: Palette = Palette {
    light: false,
    bg: hex(0x13141F),
    sidebar: hex(0x1A1C2B),
    card: hex(0x202336),
    selected: hex(0x313655),
    stage: hex(0x373C59),
    text: hex(0xDFE2F5),
    muted: hex(0x9297B8),
    accent: hex(0x9EA9FF),
    highlight: hex(0x9EA9FF),
    soft: hex(0x7FC4E8),
    faint: hex(0x545A80),
    edge: hex(0xC3CAF8),
};

static AMBER: Palette = Palette {
    light: false,
    bg: hex(0x18130D),
    sidebar: hex(0x201A12),
    card: hex(0x272017),
    selected: hex(0x3E3322),
    stage: hex(0x443927),
    text: hex(0xEFE4D2),
    muted: hex(0xA5967E),
    accent: hex(0xF0B153),
    highlight: hex(0xF0B153),
    soft: hex(0xD98A5B),
    faint: hex(0x6A5B43),
    edge: hex(0xEBD3A8),
};

static FOREST: Palette = Palette {
    light: false,
    bg: hex(0x0F1712),
    sidebar: hex(0x16201A),
    card: hex(0x1C2821),
    selected: hex(0x2B3E33),
    stage: hex(0x32443A),
    text: hex(0xDDEAE0),
    muted: hex(0x8AA294),
    accent: hex(0x7CCF9A),
    highlight: hex(0x7CCF9A),
    soft: hex(0xC9C77A),
    faint: hex(0x4B6555),
    edge: hex(0xBFE3CB),
};

static ROSE: Palette = Palette {
    light: false,
    bg: hex(0x1A1316),
    sidebar: hex(0x221A1E),
    card: hex(0x2A2025),
    selected: hex(0x413139),
    stage: hex(0x47373F),
    text: hex(0xF1E1E6),
    muted: hex(0xAC939C),
    accent: hex(0xF09DB1),
    highlight: hex(0xF09DB1),
    soft: hex(0xC3A2E0),
    faint: hex(0x6D5660),
    edge: hex(0xF0CDD7),
};

static PAPER: Palette = Palette {
    light: true,
    bg: hex(0xF5F1E8),
    sidebar: hex(0xEBE5D8),
    card: hex(0xFCF9F2),
    selected: hex(0xDFD6C5),
    stage: hex(0xD2C9B8),
    text: hex(0x2B2723),
    muted: hex(0x71685D),
    accent: hex(0x9C4029),
    highlight: hex(0x9C4029),
    soft: hex(0x3F6B78),
    faint: hex(0x9A8E7B),
    edge: hex(0x6B5F50),
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Graphite,
    Indigo,
    Amber,
    Forest,
    Rose,
    Paper,
}

impl Theme {
    pub const ALL: [Self; 6] =
        [Self::Graphite, Self::Indigo, Self::Amber, Self::Forest, Self::Rose, Self::Paper];

    /// Mã lưu trong cấu hình.
    pub fn code(self) -> &'static str {
        ["graphite", "indigo", "amber", "forest", "rose", "paper"][self as usize]
    }

    /// Mã lạ thì về than chì.
    pub fn from_code(code: &str) -> Self {
        Self::ALL.into_iter().find(|x| x.code() == code).unwrap_or_default()
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Graphite => t("Than chì"),
            Self::Indigo => t("Tím xanh"),
            Self::Amber => t("Hổ phách"),
            Self::Forest => t("Rừng"),
            Self::Rose => t("Hồng khói"),
            Self::Paper => t("Giấy"),
        }
    }

    pub fn palette(self) -> &'static Palette {
        [&GRAPHITE, &INDIGO, &AMBER, &FOREST, &ROSE, &PAPER][self as usize]
    }
}

impl Default for &'static Palette {
    fn default() -> Self {
        &GRAPHITE
    }
}

/// Vai trò của một màu mặc định trong widget. Theme quyết định mã màu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Background,
    /// Màu nền thứ hai của nền chuyển màu.
    Backdrop,
    Text,
    Muted,
    Accent,
    Soft,
    Faint,
    Edge,
}

impl Palette {
    pub fn role(&self, role: Role) -> Color32 {
        match role {
            Role::Background => self.bg,
            Role::Backdrop | Role::Faint => self.faint,
            Role::Text => self.text,
            Role::Muted => self.muted,
            Role::Accent => self.highlight,
            Role::Soft => self.soft,
            Role::Edge => self.edge,
        }
    }

    /// Các ô màu gợi ý cho một vai trò, không lặp lại.
    pub fn swatches(&self, role: Role) -> Vec<Color32> {
        let all = match role {
            Role::Background => vec![self.bg, self.card, self.selected],
            Role::Edge => vec![self.edge, self.highlight, self.soft, self.faint],
            _ => vec![self.text, self.highlight, self.soft, self.muted, self.faint, self.bg],
        };
        let mut out = Vec::new();
        for color in all {
            if !out.contains(&color) {
                out.push(color);
            }
        }
        out
    }

    /// Màu `own` do người dùng chọn cho `role` còn nhìn rõ cạnh các màu khác của theme này không.
    pub fn suits(&self, role: Role, own: Color32) -> bool {
        const CLEAR: f32 = 3.;
        match role {
            Role::Faint | Role::Edge => true,
            _ if self.swatches(role).contains(&own) => true,
            Role::Background | Role::Backdrop => ratio(self.text, own) >= CLEAR,
            _ => ratio(own, self.bg) >= CLEAR,
        }
    }
}

/// Độ tương phản theo WCAG, từ 1 (như nhau) đến 21 (đen trên trắng).
pub fn ratio(a: Color32, b: Color32) -> f32 {
    let light = |c: Color32| {
        let [r, g, b, _] = c.to_array().map(|v| {
            let v = f32::from(v) / 255.;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    };
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

#[cfg(not(test))]
mod current {
    use super::Theme;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    static THEME: AtomicUsize = AtomicUsize::new(0);
    pub fn get() -> Theme {
        Theme::ALL[THEME.load(Relaxed)]
    }
    pub fn set(theme: Theme) {
        THEME.store(theme as usize, Relaxed);
    }
}

/// Test chạy song song nên mỗi luồng giữ theme riêng.
#[cfg(test)]
mod current {
    use super::Theme;
    use std::cell::Cell;
    thread_local!(static THEME: Cell<Theme> = const { Cell::new(Theme::Graphite) });
    pub fn get() -> Theme {
        THEME.get()
    }
    pub fn set(theme: Theme) {
        THEME.set(theme);
    }
}

pub use current::{get as current, set as set_current};

thread_local!(static INK: Cell<Option<&'static Palette>> = const { Cell::new(None) });

/// Màu đang dùng để vẽ: của theme, hoặc của widget nếu đang ở trong [`with`].
pub fn colors() -> &'static Palette {
    INK.get().unwrap_or_else(|| current().palette())
}

/// Vẽ bằng `palette` thay cho theme. Widget có nền riêng cần chữ hợp với nền đó.
pub fn with<R>(palette: &'static Palette, draw: impl FnOnce() -> R) -> R {
    struct Restore(Option<&'static Palette>);
    impl Drop for Restore {
        fn drop(&mut self) {
            INK.set(self.0);
        }
    }
    let _restore = Restore(INK.replace(Some(palette)));
    draw()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::contrast;

    #[test]
    fn graphite_keeps_the_original_colors() {
        let p = Theme::Graphite.palette();
        let gray = Color32::from_gray;
        assert_eq!(
            [p.bg, p.sidebar, p.card, p.selected, p.stage, p.text, p.muted, p.accent],
            [0x16, 0x1E, 0x23, 0x33, 0x3A, 0xDA, 0x8F, 0xD0].map(gray)
        );
        assert_eq!([p.highlight, p.soft, p.faint, p.edge], [0xDA, 0x8F, 0x5C, 0xDA].map(gray));
        // Ô màu gợi ý cũng như cũ.
        assert_eq!(p.swatches(Role::Text), [0xDA, 0x8F, 0x5C, 0x16].map(gray));
        assert_eq!(p.swatches(Role::Edge), [0xDA, 0x8F, 0x5C].map(gray));
        assert_eq!(p.swatches(Role::Background), [0x16, 0x23, 0x33].map(gray));
        assert_eq!((Theme::default(), current()), (Theme::Graphite, Theme::Graphite));
    }

    #[test]
    fn every_theme_is_readable() {
        for theme in Theme::ALL {
            let p = theme.palette();
            let check = |what: &str, a, b, least: f32| {
                let got = ratio(a, b);
                assert!(got >= least, "{theme:?} {what}: {got:.2}");
            };
            for (name, back) in
                [("nền", p.bg), ("thanh bên", p.sidebar), ("thẻ", p.card), ("mục chọn", p.selected)]
            {
                check(&format!("chữ trên {name}"), p.text, back, 4.5);
                check(&format!("chữ phụ trên {name}"), p.muted, back, 3.);
            }
            check("chữ trên nút", contrast(p.accent), p.accent, 4.5);
            for (name, color) in [("nhấn", p.accent), ("nhấn", p.highlight), ("nhấn hai", p.soft)]
            {
                check(name, color, p.bg, 3.);
            }
            assert_eq!(p.light, ratio(p.bg, Color32::WHITE) < ratio(p.bg, Color32::BLACK));
            assert_eq!(Theme::from_code(theme.code()), theme);
        }
        assert_eq!(Theme::from_code("lạ"), Theme::Graphite);
    }

    #[test]
    fn widget_colors_apply_only_while_drawing_it() {
        set_current(Theme::Paper);
        let dark = Theme::Graphite.palette();
        assert_eq!(with(dark, || colors().text), dark.text);
        assert_eq!(colors(), Theme::Paper.palette());
    }
}
