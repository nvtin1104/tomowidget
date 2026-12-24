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
        .with_icon(Icon::from_rgba(crate::logo::rgba(32), 32, 32)?)
        .build()?)
}
