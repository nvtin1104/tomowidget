use crate::theme::{IVORY, MINT};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy)]
pub enum Command {
    Open,
    Quit,
}

pub fn create(
    on: impl Fn(Command) + Clone + Send + Sync + 'static,
) -> Result<TrayIcon, Box<dyn std::error::Error>> {
    let menu = Menu::new();
    menu.append(&MenuItem::with_id("open", "Mở TomoWidget", true, None))?;
    menu.append(&MenuItem::with_id("quit", "Thoát", true, None))?;
    let handler = on.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        handler(if e.id == "quit" { Command::Quit } else { Command::Open });
    })));
    TrayIconEvent::set_event_handler(Some(move |e| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = e
        {
            on(Command::Open);
        }
    }));
    Ok(TrayIconBuilder::new()
        .with_tooltip("TomoWidget")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_icon(Icon::from_rgba(logo(32), 32, 32)?)
        .build()?)
}

/// Mặt đồng hồ tối giản: vòng xanh băng và hai kim, có khử răng cưa.
pub fn logo(size: u32) -> Vec<u8> {
    let half = size as f32 / 2.0;
    let segment = |x: f32, y: f32, bx: f32, by: f32| {
        let k = ((x * bx + y * by) / (bx * bx + by * by)).clamp(0.0, 1.0);
        (x - k * bx).hypot(y - k * by)
    };
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for row in 0..size {
        for col in 0..size {
            let (x, y) = ((col as f32 + 0.5 - half) / half, (row as f32 + 0.5 - half) / half);
            let cover = |dist: f32| (0.5 - dist * half).clamp(0.0, 1.0);
            let ring = cover((x.hypot(y) - 0.80).abs() - 0.09);
            let hands = cover(segment(x, y, 0.0, -0.48).min(segment(x, y, 0.34, 0.20)) - 0.075);
            let (color, a) = if hands > ring { (IVORY, hands) } else { (MINT, ring) };
            out.extend([color.r(), color.g(), color.b(), (a * 255.0) as u8]);
        }
    }
    out
}
