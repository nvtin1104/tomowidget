//! Menu chuột phải: các mục dùng chung, và cửa sổ menu riêng cho widget trên desktop
//! (cửa sổ widget quá nhỏ để chứa menu).

use crate::app::Shared;
use crate::i18n::t;
use crate::platform::{self as win, Presses, PxRect, Window};
use crate::theme::{self, Icon, colors};
use eframe::egui::{
    self, Align2, Color32, Context, Response, Sense, StrokeKind, Ui, ViewportBuilder, ViewportId,
    vec2,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

const WIDTH: f32 = 176.;
const ROW: f32 = 32.;
const PAD: f32 = 5.;
const AWAY: Duration = Duration::from_millis(1500);

/// Màu của lần bấm xóa thứ hai.
fn danger() -> Color32 {
    if colors().light {
        Color32::from_rgb(0xB3, 0x26, 0x1E)
    } else {
        Color32::from_rgb(0xF0, 0x7A, 0x70)
    }
}

fn item(ui: &mut Ui, icon: Icon, label: &str, color: Color32) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let r = r.on_hover_cursor(theme::HAND);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, 5., theme::overlay(20));
    }
    theme::draw_icon(ui.painter(), rect.left_center() + vec2(16., 0.), 6., icon, color);
    let at = rect.left_center() + vec2(32., 0.);
    theme::text(ui.painter(), at, Align2::LEFT_CENTER, label, theme::body(12.5), color);
    r
}

/// Bấm lần đầu thì hỏi lại ngay tại chỗ, vì xóa rồi không lấy lại được. Bấm đúp không tính là
/// xác nhận.
fn delete(ui: &mut Ui, confirm: &mut bool) -> bool {
    let label = if *confirm { t("Xác nhận xóa") } else { t("Xóa") };
    let r = item(ui, Icon::Trash, label, if *confirm { danger() } else { colors().text });
    let sure = *confirm && r.clicked() && !r.double_clicked() && !r.triple_clicked();
    *confirm |= r.clicked();
    sure
}

/// Menu của một hàng trong danh sách. Trả về `true` khi đã xác nhận xóa.
pub fn row(r: &Response) -> bool {
    let id = r.id.with("confirm-delete");
    let mut confirm = r.ctx.data(|d| d.get_temp(id).unwrap_or(false));
    let shown = egui::Popup::context_menu(r)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(WIDTH - 2. * PAD);
            let sure = delete(ui, &mut confirm);
            if sure {
                ui.close();
            }
            sure
        });
    let sure = shown.as_ref().is_some_and(|s| s.inner);
    // Mở lại thì hỏi lại từ đầu.
    r.ctx.data_mut(|d| d.insert_temp(id, confirm && shown.is_some() && !sure));
    sure
}

/// Menu đang mở của một widget trên desktop.
pub struct Menu {
    id: String,
    source: String,
    /// Con trỏ lúc bấm, pixel vật lý.
    at: (i32, i32),
    window: Option<Window>,
    confirm: bool,
    presses: Presses,
    /// Lúc con trỏ rời khỏi menu.
    left: Option<Instant>,
}

impl Menu {
    pub fn open(id: &str, source: &str) -> Option<Self> {
        let at = win::cursor()?;
        Some(Self {
            id: id.into(),
            source: source.into(),
            at,
            window: None,
            confirm: false,
            presses: Presses::listen(),
            left: None,
        })
    }
}

/// Khai báo cửa sổ menu, gọi mỗi lần cửa sổ gốc vẽ.
pub fn show(shared: &Arc<Shared>, ctx: &Context) {
    let Some(key) = shared.menu().as_ref().map(|m| format!("{} · {}", m.id, m.source)) else {
        return;
    };
    let title = format!("{} · menu · {key}", crate::app::TITLE);
    let builder = ViewportBuilder::default()
        .with_title(title.clone())
        .with_inner_size([WIDTH, 2. * ROW + 2. * PAD])
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_active(false)
        // Trên X11, trình quản lý cửa sổ không được dời hay trang trí menu.
        .with_override_redirect(true);
    let shared = shared.clone();
    ctx.show_viewport_deferred(ViewportId::from_hash_of(("menu", key)), builder, move |ui, _| {
        window(&shared, ui, &title);
    });
}

enum Choice {
    Hide,
    Delete,
    Dismiss,
}

fn window(shared: &Shared, ui: &mut Ui, title: &str) {
    let ctx = ui.ctx().clone();
    let mut slot = shared.menu();
    let Some(menu) = slot.as_mut() else { return };
    let choice = contents(menu, ui, title);
    // Bấm ra ngoài thì đóng. Cửa sổ không nhận tiêu điểm nên phải tự hỏi trạng thái chuột.
    ctx.request_repaint_after(Duration::from_millis(30));
    let Some(choice) = choice else { return };
    let Some(menu) = slot.take() else { return };
    drop(slot);
    match choice {
        Choice::Hide => shared.set_copy(&ctx, &menu.id, &menu.source, false),
        Choice::Delete => shared.remove_item(&ctx, &menu.id, &menu.source),
        Choice::Dismiss => shared.repaint(&ctx),
    }
}

fn contents(menu: &mut Menu, ui: &mut Ui, title: &str) -> Option<Choice> {
    let full = ui.max_rect();
    let first = menu.window.is_none();
    if first {
        // Chưa đúng chỗ thì khoan hiện.
        ui.multiply_opacity(0.);
        ui.ctx().request_repaint();
        menu.window = Window::find(title);
        if let Some(w) = menu.window {
            w.make_tool_window();
            w.remove_frame();
            w.set_corners(0.);
            let scale = ui.ctx().pixels_per_point();
            let px = |v: f32| (v * scale).ceil() as i32;
            let (x, y) = menu.at;
            let rect = PxRect { x, y, w: px(WIDTH), h: px(2. * ROW + 2. * PAD) };
            let monitors = win::monitors();
            let on = monitors.iter().find(|m| m.rect.contains(menu.at));
            w.set_rect(on.map_or(rect, |m| rect.clamped_into(m.work)));
        }
    }
    ui.painter().rect_filled(full, theme::RADIUS, theme::colors().card);
    ui.painter().rect_stroke(full, theme::RADIUS, theme::hairline(), StrokeKind::Inside);

    let mut choice = None;
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(full.shrink(PAD)));
    ui.spacing_mut().item_spacing.y = 0.;
    if item(&mut ui, Icon::Hide, t("Ẩn khỏi desktop"), colors().text).clicked() {
        choice = Some(Choice::Hide);
    }
    if delete(&mut ui, &mut menu.confirm) {
        choice = Some(Choice::Delete);
    }
    let outside = || {
        let inside = menu.window.and_then(Window::rect).zip(win::cursor());
        !inside.is_some_and(|(rect, at)| rect.contains(at))
    };
    // Có nơi không thấy được cú bấm vào app khác, nên con trỏ đi khỏi một lúc cũng là đóng.
    if win::sees_all_presses() || ui.input(|i| i.pointer.has_pointer()) {
        menu.left = None;
    } else if menu.left.get_or_insert_with(Instant::now).elapsed() > AWAY {
        return Some(Choice::Dismiss);
    }
    match menu.presses.take() {
        Some(win::Press::Escape) => Some(Choice::Dismiss),
        Some(win::Press::Mouse) if !first && outside() => Some(Choice::Dismiss),
        _ => choice,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2};

    /// Một hàng danh sách; mỗi bước là một lần bấm, trả về đã xóa hay chưa.
    struct List {
        ctx: Context,
        time: f64,
    }

    impl List {
        fn frame(&mut self, events: Vec<Event>, wait: f64) -> bool {
            self.time += wait;
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(400., 400.));
            let input = RawInput {
                screen_rect: Some(screen),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut deleted = false;
            let mut frame = self.ctx.run_ui(input, |ui| {
                let at = Rect::from_min_size(Pos2::ZERO, vec2(200., 46.));
                deleted |= row(&ui.interact(at, egui::Id::unique("row"), Sense::click()));
            });
            frame.textures_delta.clear();
            deleted
        }

        fn click(&mut self, pos: Pos2, button: PointerButton, wait: f64) -> bool {
            let press =
                |pressed| Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
            let mut deleted = self.frame(vec![Event::PointerMoved(pos)], wait);
            deleted |= self.frame(vec![press(true)], 0.02);
            deleted |= self.frame(vec![press(false)], 0.02);
            deleted | self.frame(vec![], 0.02)
        }
    }

    #[test]
    fn row_menu_deletes_only_after_confirming() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut list = List { ctx, time: 0. };
        list.frame(vec![], 0.1);
        let (row, inside, away) = (pos2(20., 20.), pos2(60., 45.), pos2(390., 390.));
        let (left, right) = (PointerButton::Primary, PointerButton::Secondary);

        assert!(!list.click(row, right, 1.));
        assert!(!list.click(inside, left, 1.), "lần đầu chỉ hỏi lại");
        assert!(!list.click(inside, left, 0.02), "bấm đúp không phải xác nhận");
        assert!(!list.click(away, left, 1.));
        assert!(!list.click(row, right, 1.));
        assert!(!list.click(inside, left, 1.), "mở lại thì hỏi lại từ đầu");
        assert!(list.click(inside, left, 1.));
    }
}
