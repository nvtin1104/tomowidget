//! Trang web cho điện thoại và những máy chưa cài app. Mọi thứ nằm trong một file `page.html`; ở đây
//! điền ngôn ngữ, màu theo theme và khóa để trình duyệt chỉ chạy đúng đoạn mã của trang.

use super::hub::secret;
use super::server::{Reply, Response};
use crate::i18n::{self, Lang, translate};
use crate::theme::{self, Theme};
use crate::widget::hex;
use image::ImageEncoder;
use image::codecs::png::PngEncoder;
use serde_json::{Value, json};
use std::sync::OnceLock;

/// `languages` là header `Accept-Language` của trình duyệt.
pub fn show(languages: &str) -> Response {
    let nonce = secret(26);
    let text = fill(&nonce, language(languages), theme::current());
    let policy = format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; \
         img-src 'self' data:; connect-src 'self'; base-uri 'none'; form-action 'none'; \
         frame-ancestors 'none'"
    );
    Response { status: 200, headers: vec![], body: Reply::Bytes(text.into_bytes()) }
        .with("Content-Type", "text/html; charset=utf-8")
        .with("Cache-Control", "no-store")
        .with("Content-Security-Policy", policy)
}

/// Biểu tượng của trang, cũng dùng khi đưa trang ra màn hình chính.
pub fn icon() -> Response {
    const SIDE: u32 = 180;
    static PNG: OnceLock<Vec<u8>> = OnceLock::new();
    let png = PNG.get_or_init(|| {
        let mut png = Vec::new();
        let color = image::ExtendedColorType::Rgba8;
        let logo = crate::logo::rgba(SIDE);
        let _ = PngEncoder::new(&mut png).write_image(&logo, SIDE, SIDE, color);
        png
    });
    Response { status: 200, headers: vec![], body: Reply::Bytes(png.clone()) }
        .with("Content-Type", "image/png")
        .with("Cache-Control", "max-age=86400")
}

/// Ngôn ngữ đầu tiên trình duyệt muốn mà app có. Không có cái nào thì tiếng Anh dễ đoán nhất.
fn language(wanted: &str) -> Lang {
    if wanted.is_empty() {
        return i18n::lang();
    }
    let codes =
        wanted.split(',').map(|one| one.split([';', '-']).next().unwrap_or_default().trim());
    let mut known = codes.filter_map(|code| {
        Lang::ALL.into_iter().find(|lang| lang.code().eq_ignore_ascii_case(code))
    });
    known.next().unwrap_or(Lang::En)
}

fn fill(nonce: &str, lang: Lang, theme: Theme) -> String {
    let p = theme.palette();
    let colors = [
        ("bg", hex(p.bg)),
        ("card", hex(p.card)),
        ("selected", hex(p.selected)),
        ("text", hex(p.text)),
        ("muted", hex(p.muted)),
        ("faint", hex(p.faint)),
        ("accent", hex(p.accent)),
        ("on-accent", hex(theme::contrast(p.accent))),
        ("line", format!("rgba({}, {}, {}, .22)", p.edge.r(), p.edge.g(), p.edge.b())),
    ];
    let colors: String =
        colors.iter().map(|(name, color)| format!("--{name}: {color}; ")).collect();
    // Dấu `<` trong chuỗi không được phép đóng thẻ script.
    let strings = strings(lang).to_string().replace('<', "\\u003c");
    include_str!("page.html")
        .replace("{{nonce}}", nonce)
        .replace("{{lang}}", lang.code())
        .replace("{{scheme}}", if p.light { "light" } else { "dark" })
        .replace("{{bg}}", &hex(p.bg))
        .replace("{{colors}}", colors.trim())
        .replace("{{strings}}", &strings)
}

fn strings(lang: Lang) -> Value {
    let tr = |key| translate(lang, key);
    json!({
        "connecting": tr("Đang kết nối…"),
        "lost": tr("Mất kết nối với máy tính. Đang thử lại…"),
        "expired": tr("Mã QR đã hết hạn. Quét mã mới trên máy tính, hoặc bấm Kết nối."),
        "refused": tr("Máy tính đã từ chối kết nối."),
        "wait": tr("Thử lại sau một phút."),
        "crowded": tr("Đã có quá nhiều máy kết nối."),
        "connect": tr("Kết nối"),
        "again": tr("Thử lại"),
        "allow": tr("Bấm Cho phép trên máy tính"),
        "scan": tr("Quét mã QR trên widget Chia sẻ file, hoặc bấm Kết nối rồi bấm Cho phép trên máy tính."),
        "unlinked": tr("Đã ngắt kết nối"),
        "send": tr("Gửi file"),
        "tap": tr("Chạm để chọn ảnh hoặc file"),
        "drag": tr("Bấm để chọn, hoặc kéo file vào đây"),
        "keep": tr("Giữ trang này mở tới khi gửi xong"),
        "inbox": tr("Từ máy tính"),
        "empty": tr("File gửi từ máy tính sẽ hiện ở đây"),
        "download": tr("Tải về"),
        "all": tr("Tải cả {} mục (.zip)"),
        "got": tr("Đã tải"),
        "gone": tr("File không còn trên máy tính"),
        "outbox": tr("Gửi tới máy tính"),
        "count": tr("{} file"),
        "accept": tr("Chờ máy tính đồng ý"),
        "sent": tr("Đã gửi"),
        "stopped": tr("Đã dừng"),
        "many": tr("Quá nhiều file trong một lần gửi"),
        "full": tr("Máy tính hết chỗ trống"),
        "folder": tr("Máy tính không ghi được vào thư mục nhận"),
        "unreadable": tr("Không đọc được file này"),
        "cancel": tr("Hủy"),
        "leave": tr("Ngắt kết nối"),
        "rename": tr("Tên máy này"),
        "hold": tr("Nhấn giữ ảnh để lưu"),
        "close": tr("Đóng"),
        "browser": tr("Trình duyệt trong app này có thể không tải được file. Hãy mở trang bằng Safari hoặc Chrome."),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_follows_the_browser() {
        for (wanted, lang) in [
            ("vi-VN,vi;q=0.9,en-US;q=0.8", Lang::Vi),
            ("fr-FR, fr;q=0.9, es;q=0.5, en;q=0.4", Lang::Es),
            ("zh-Hant-TW", Lang::Zh),
            ("KO", Lang::Ko),
            ("de", Lang::En),
            ("*", Lang::En),
        ] {
            assert_eq!(language(wanted), lang, "{wanted}");
        }
        i18n::set_lang(Lang::Ja);
        assert_eq!(language(""), Lang::Ja);
    }

    #[test]
    fn every_blank_in_the_page_is_filled() {
        for theme in Theme::ALL {
            for lang in Lang::ALL {
                let page = fill("KHOA", lang, theme);
                assert!(!page.contains("{{") && !page.contains("}}"), "{theme:?} {lang:?}");
                assert_eq!(page.matches("nonce=\"KHOA\"").count(), 2);
            }
        }
        // Mỗi chuỗi trang dùng đều được điền, và không chuỗi nào thừa.
        let page = include_str!("page.html");
        let strings = strings(Lang::Vi);
        let known = strings.as_object().unwrap();
        let mut used = std::collections::BTreeSet::new();
        for (at, _) in page.match_indices("T.") {
            let before = page[..at].chars().next_back().unwrap();
            let name: String =
                page[at + 2..].chars().take_while(char::is_ascii_alphanumeric).collect();
            if !before.is_alphanumeric() && !name.is_empty() {
                assert!(known.contains_key(&name), "thiếu {name}");
                used.insert(name);
            }
        }
        for name in ["expired", "refused", "wait", "crowded"] {
            used.insert(name.to_owned());
        }
        assert_eq!(used.len(), known.len(), "chuỗi thừa: {known:?}");
    }
}
