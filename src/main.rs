#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("TomoWidget hiện chỉ hỗ trợ Windows và Linux.");

mod app;
mod config;
mod i18n;
mod logo;
mod manager;
mod menu;
mod platform;
mod sound;
mod theme;
mod tray;
mod widget;

use eframe::egui::{IconData, ViewportBuilder};

/// Tham số dùng khi khởi động cùng máy: chạy thẳng xuống khay.
pub const TRAY_ARG: &str = "--tray";

fn main() -> eframe::Result {
    // Bản này do chính app gọi, sau khi người dùng đồng ý với Windows.
    #[cfg(windows)]
    if std::env::args().any(|a| a == widget::share::firewall::ALLOW_ARG) {
        if let Err(e) = widget::share::firewall::allow() {
            platform::report_config_error(&e.message());
        }
        return Ok(());
    }
    let Some(instance) = platform::Instance::acquire() else {
        return Ok(());
    };
    let start_hidden = std::env::args().any(|a| a == TRAY_ARG);
    let viewport = ViewportBuilder::default()
        .with_title(app::TITLE)
        .with_inner_size([860.0, 620.0])
        .with_min_inner_size([760.0, 480.0])
        .with_decorations(false)
        // glow chọn định dạng pixel theo cửa sổ gốc, nên cửa sổ gốc cũng phải trong suốt.
        .with_transparent(true)
        .with_visible(!start_hidden)
        .with_icon(IconData { rgba: logo::rgba(64), width: 64, height: 64 });
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        centered: true,
        event_loop_builder: platform::event_loop(),
        ..Default::default()
    };
    eframe::run_native(
        "TomoWidget",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, instance, start_hidden)?))),
    )
}
