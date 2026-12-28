//! Cài đặt và các mẫu của widget chia sẻ.

use crate::i18n::t;
use crate::theme::Role;
use crate::widget::clock::settings::{slider, toggle};
use crate::widget::{FieldKind, SettingField, SettingGroup, Template, Values};
use serde_json::Value;
use std::path::PathBuf;

/// Các mục dùng chung cho mọi widget chia sẻ, vì cả app chỉ mở một cổng và có một thư mục nhận.
pub const ON: &str = "on";
pub const ASK: &str = "ask";
pub const FOLDER: &str = "folder";
/// Chào các máy tính khác trong cùng mạng.
pub const FIND: &str = "find";
/// Tắt mục này thì mọi thứ nhảy thẳng tới chỗ mới.
pub const ANIMATE: &str = "animate";

pub fn schema() -> Vec<SettingGroup> {
    let common = SettingGroup::new(
        t("Chia sẻ file"),
        vec![
            toggle(ON, t("Bật chia sẻ"), false),
            toggle(ASK, t("Hỏi trước khi nhận"), false),
            toggle(FIND, t("Tìm máy tính khác trong mạng"), true),
            SettingField::new(FOLDER, t("Thư mục nhận"), FieldKind::Text, ""),
        ],
    );
    [vec![common], own()].concat()
}

/// Phần riêng của từng widget. Các mục dùng chung có chỗ riêng ở trang quản lý.
pub fn own() -> Vec<SettingGroup> {
    use SettingField as F;
    vec![
        SettingGroup::new(
            t("Nội dung"),
            vec![
                toggle("host", t("Hiện tên máy này"), true),
                toggle("names", t("Hiện tên thiết bị"), true),
                toggle("tray", t("Hiện hàng file đã nhận"), true),
                toggle("stars", t("Nền sao"), false),
                toggle(ANIMATE, t("Hiệu ứng chuyển động"), true),
            ],
        ),
        SettingGroup::new(
            t("Giao diện"),
            vec![
                slider("scale", t("Kích thước"), [0.7, 2., 0.05], 1.),
                F::color("digits", t("Màu chữ"), Role::Text),
                F::color("label_color", t("Màu chữ phụ"), Role::Muted),
                F::color("accent", t("Màu nhấn"), Role::Accent),
                F::color("second", t("Màu khi nhận file"), Role::Soft),
            ],
        ),
    ]
}

pub fn templates() -> Vec<Template> {
    let s = |text: &str| Value::from(text);
    vec![
        Template::new(t("Mặc định"), []),
        Template::new(
            t("Tối giản"),
            [("host", false.into()), ("tray", false.into()), ("names", false.into())],
        ),
        Template::new(
            t("Đêm sao"),
            [
                ("stars", true.into()),
                ("window.background", s("#0B1026")),
                ("window.opacity", 0.94.into()),
                ("window.radius", 22.into()),
                ("window.border", false.into()),
                ("digits", s("#EAF0FF")),
                ("label_color", s("#9AA6CC")),
                ("accent", s("#8FB8FF")),
                ("second", s("#FFC58A")),
            ],
        ),
    ]
}

/// Thư mục nhận file.
pub fn folder(v: &Values) -> PathBuf {
    let own = v.str(FOLDER).trim();
    if !own.is_empty() {
        return own.into();
    }
    let dirs = directories::UserDirs::new();
    let downloads = dirs.as_ref().and_then(|d| d.download_dir().map(PathBuf::from));
    let home = dirs.as_ref().map(|d| d.home_dir().join("Downloads"));
    downloads.or(home).unwrap_or_else(std::env::temp_dir).join("TomoWidget")
}
