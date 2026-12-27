//! Ngôn ngữ giao diện. Chuỗi tiếng Việt trong mã vừa là bản gốc vừa là khóa tra bảng dịch
//! ở `i18n/table.rs`, nên thiếu bản dịch thì app vẫn hiện tiếng Việt.

mod table;

use jiff::civil::DateTime;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;
use table::TABLE;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    Vi,
    En,
    Es,
    Zh,
    Ko,
    Ja,
}

impl Lang {
    pub const ALL: [Self; 6] = [Self::Vi, Self::En, Self::Es, Self::Zh, Self::Ko, Self::Ja];

    /// Mã lưu trong cấu hình.
    pub fn code(self) -> &'static str {
        ["vi", "en", "es", "zh", "ko", "ja"][self as usize]
    }

    /// Tên viết bằng chính ngôn ngữ đó, để ai cũng tìm được ngôn ngữ của mình.
    pub fn native_name(self) -> &'static str {
        ["Tiếng Việt", "English", "Español", "简体中文", "한국어", "日本語"][self as usize]
    }

    /// Mã lạ thì về tiếng Việt.
    pub fn from_code(code: &str) -> Self {
        Self::ALL.into_iter().find(|l| l.code() == code).unwrap_or_default()
    }
}

#[cfg(not(test))]
mod current {
    use super::Lang;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    static LANG: AtomicUsize = AtomicUsize::new(0);
    pub fn get() -> Lang {
        Lang::ALL[LANG.load(Relaxed)]
    }
    pub fn set(lang: Lang) {
        LANG.store(lang as usize, Relaxed);
    }
}

/// Test chạy song song nên mỗi luồng giữ ngôn ngữ riêng.
#[cfg(test)]
mod current {
    use super::Lang;
    use std::cell::Cell;
    thread_local!(static LANG: Cell<Lang> = const { Cell::new(Lang::Vi) });
    pub fn get() -> Lang {
        LANG.get()
    }
    pub fn set(lang: Lang) {
        LANG.set(lang);
    }
}

pub use current::{get as lang, set as set_lang};

fn row(key: &str) -> Option<&'static [&'static str; 6]> {
    static INDEX: OnceLock<HashMap<&'static str, &'static [&'static str; 6]>> = OnceLock::new();
    INDEX.get_or_init(|| TABLE.iter().map(|row| (row[0], row)).collect()).get(key).copied()
}

/// Dịch một chuỗi.
pub fn t(key: &'static str) -> &'static str {
    translate(lang(), key)
}

/// Dịch sang một ngôn ngữ khác ngôn ngữ của app, ví dụ cho trang web mở ở điện thoại.
pub fn translate(lang: Lang, key: &'static str) -> &'static str {
    match lang {
        Lang::Vi => key,
        lang => row(key).map_or(key, |row| row[lang as usize]),
    }
}

/// Dịch một mẫu có một chỗ trống `{}`.
pub fn tf(key: &'static str, value: impl Display) -> String {
    t(key).replacen("{}", &value.to_string(), 1)
}

/// Tên do app tự đặt luôn được lưu bằng tiếng Việt ("Đồng hồ 1", "Báo thức") và dịch khi hiện.
/// Tên người dùng đặt giữ nguyên.
pub fn name(stored: &str) -> String {
    const DEFAULTS: [&str; 8] = [
        "Đồng hồ",
        "Đếm ngược",
        "Đếm giờ",
        "Hẹn giờ",
        "Báo thức",
        "Token AI",
        "Hạn mức AI",
        "Chia sẻ file",
    ];
    let base = stored.trim_end_matches(|c: char| c.is_ascii_digit());
    let number = &stored[base.len()..];
    match DEFAULTS.into_iter().find(|key| *key == base.trim_end()) {
        Some(key) if lang() != Lang::Vi => format!("{} {number}", t(key)).trim_end().to_owned(),
        _ => stored.to_owned(),
    }
}

/// Ngày theo cách viết quen thuộc của từng ngôn ngữ: `short`, `full` hoặc `long`.
pub fn date(format: &str, at: DateTime) -> String {
    const SHORT: [&str; 7] = crate::widget::clock::DAYS;
    const LONG: [&str; 7] =
        ["Thứ Hai", "Thứ Ba", "Thứ Tư", "Thứ Năm", "Thứ Sáu", "Thứ Bảy", "Chủ Nhật"];
    const EN: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const ES: [&str; 12] = [
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ];
    let i = at.weekday().to_monday_zero_offset() as usize;
    let (short, long) = (t(SHORT[i]), t(LONG[i]));
    let (d, m, y) = (at.day(), at.month(), at.year());
    let month = m as usize - 1;
    match (lang(), format) {
        (Lang::Vi | Lang::Es, "short") => format!("{short} {d}/{m}"),
        (Lang::Vi | Lang::Es, "full") => format!("{d:02}/{m:02}/{y}"),
        (Lang::Vi, _) => format!("{long}, {d} tháng {m}"),
        (Lang::Es, _) => format!("{long}, {d} de {}", ES[month]),
        // Viết tên tháng vì 1/2 có thể hiểu theo hai cách.
        (Lang::En, "short") => format!("{short} {d} {}", &EN[month][..3]),
        (Lang::En, "full") => format!("{d} {} {y}", &EN[month][..3]),
        (Lang::En, _) => format!("{long}, {d} {}", EN[month]),
        (Lang::Zh | Lang::Ko | Lang::Ja, "short") => format!("{short} {m}/{d}"),
        (Lang::Ko, "full") => format!("{y}. {m}. {d}."),
        (Lang::Zh | Lang::Ja, "full") => format!("{y}/{m:02}/{d:02}"),
        (Lang::Ko, _) => format!("{m}월 {d}일 {long}"),
        (Lang::Zh | Lang::Ja, _) => format!("{m}月{d}日 {long}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_complete() {
        assert_eq!(
            TABLE.len(),
            TABLE.iter().map(|r| r[0]).collect::<std::collections::HashSet<_>>().len()
        );
        for row in TABLE {
            let holes = row[0].matches("{}").count();
            for text in row {
                assert!(!text.trim().is_empty(), "{row:?}");
                assert_eq!(text.matches("{}").count(), holes, "{row:?}");
            }
        }
    }

    /// Mọi chuỗi gọi qua `t("…")` hoặc `tf("…")` trong mã phải có trong bảng.
    #[test]
    fn every_string_in_the_code_is_translated() {
        fn visit(dir: &std::path::Path, seen: &mut usize) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    visit(&path, seen);
                } else if !path.ends_with("i18n.rs") {
                    let source = std::fs::read_to_string(&path).unwrap();
                    for call in ["t(\"", "tr(\"", "tf(\""] {
                        for (at, _) in source.match_indices(call) {
                            let before = source[..at].chars().next_back();
                            if before.is_some_and(|c| c.is_alphanumeric() || "_.".contains(c)) {
                                continue;
                            }
                            let key = source[at + call.len()..].split('"').next().unwrap();
                            assert!(
                                row(key).is_some(),
                                "{}: thiếu bản dịch {key:?}",
                                path.display()
                            );
                            *seen += 1;
                        }
                    }
                }
            }
        }
        let mut seen = 0;
        visit(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut seen);
        assert!(seen > 100, "chỉ thấy {seen} chuỗi");
    }

    #[test]
    fn default_names_follow_the_language_but_custom_names_do_not() {
        assert_eq!(name("Timer"), "Timer");
        assert_eq!(name("Đồng hồ "), "Đồng hồ ");
        set_lang(Lang::Ja);
        assert_eq!(name("Đồng hồ 12"), "時計 12");
        assert_eq!(name("Báo thức"), "アラーム");
        for own in ["Đồng hồ phòng khách", "Pha trà 2", "7", ""] {
            assert_eq!(name(own), own);
        }
        assert_eq!(tf("Reo sau {}", "5 分"), "5 分後に鳴ります");
        assert_eq!(Lang::from_code("xx"), Lang::Vi);
    }

    #[test]
    fn dates_follow_local_conventions() {
        let at = jiff::civil::date(2026, 12, 3).at(0, 0, 0, 0);
        for (lang, long, full) in [
            (Lang::Vi, "Thứ Năm, 3 tháng 12", "03/12/2026"),
            (Lang::En, "Thursday, 3 December", "3 Dec 2026"),
            (Lang::Es, "jueves, 3 de diciembre", "03/12/2026"),
            (Lang::Zh, "12月3日 星期四", "2026/12/03"),
            (Lang::Ko, "12월 3일 목요일", "2026. 12. 3."),
            (Lang::Ja, "12月3日 木曜日", "2026/12/03"),
        ] {
            set_lang(lang);
            assert_eq!((date("long", at).as_str(), date("full", at).as_str()), (long, full));
        }
    }
}
