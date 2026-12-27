//! Danh sách widget và cài đặt cho từng mục.

use crate::app::{self, App, Shared, TITLE};
use crate::i18n::{self, Lang, t, tf};
use crate::platform;
use crate::theme::{self, Icon, Theme, colors};
use crate::widget::{Action, Cx, FieldKind, SettingField, Values, Widget, hex, window_settings};
use crate::widget::{music, share, usage};
use auto_launch::{AutoLaunch, AutoLaunchBuilder, WindowsEnableMode};
use eframe::egui::{
    self, Align, Align2, CentralPanel, Color32, CornerRadius, Frame, Id, Layout, Mesh, Panel, Rect,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, ViewportCommand, pos2,
    vec2,
};
use serde_json::Value;

#[derive(Clone, PartialEq)]
enum Page {
    Add,
    Alarms,
    Settings,
    /// Trang tùy chỉnh của một mục: (mã widget, mã mục).
    Item(String, String),
}

pub struct State {
    /// `None` là chưa chọn: mở mục đang hiện đầu tiên.
    page: Option<Page>,
    deleting: Option<(String, String)>,
    autostart: Option<AutoLaunch>,
    autostart_on: bool,
    autostart_error: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        let autostart = std::env::current_exe().ok().and_then(|exe| {
            AutoLaunchBuilder::new()
                .set_app_name(TITLE)
                .set_app_path(&exe.to_string_lossy())
                .set_args(&[crate::TRAY_ARG])
                .set_windows_enable_mode(WindowsEnableMode::CurrentUser)
                .build()
                .ok()
        });
        let autostart_on = autostart.as_ref().is_some_and(|a| a.is_enabled().unwrap_or(false));
        Self { page: None, deleting: None, autostart, autostart_on, autostart_error: None }
    }
}

/// Tên công tắc tự khởi động, chưa dịch.
#[cfg(windows)]
pub const AUTOSTART: &str = "Khởi động cùng Windows";
#[cfg(not(windows))]
pub const AUTOSTART: &str = "Khởi động cùng máy";

struct Entry {
    id: (String, String),
    name: String,
    kind: &'static str,
    icon: Icon,
    visible: bool,
    /// Còn phải thiết lập nên chưa bật được.
    blocked: bool,
}

/// Mọi mục đã tạo, đồng hồ đứng trước.
fn entries(shared: &Shared) -> Vec<Entry> {
    let mut out = Vec::new();
    for w in &shared.widgets {
        let id = w.manifest().id;
        for (key, item) in shared.widget_config(&id).copies {
            let (kind, icon) = match id.as_str() {
                "clock" => (t("Đồng hồ"), Icon::Clock),
                "countdown" => (t("Đếm ngược"), Icon::Countdown),
                "music" => (t("Trình phát nhạc"), Icon::Music),
                "share" => (t("Chia sẻ file"), Icon::Share),
                "usage" | "limits" => {
                    let tool = item.values.get("tool").and_then(Value::as_str).unwrap_or_default();
                    let icon = if id == "usage" { Icon::Usage } else { Icon::Limits };
                    let many = id == "limits" && tool == usage::limits::MANY;
                    (if many { t("Nhiều app") } else { usage::Tool::from_id(tool).name() }, icon)
                }
                _ => (t("Đếm giờ"), Icon::Timer),
            };
            let name =
                if item.name.trim().is_empty() { kind.to_owned() } else { i18n::name(&item.name) };
            let blocked = shared.blocked(&id, &key);
            let visible = item.visible && !blocked;
            out.push(Entry { id: (id.clone(), key), name, kind, icon, visible, blocked });
        }
    }
    out
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let shared = &*app.shared;
    let state = &mut app.manager;
    if let Some((id, key)) = shared.focus.lock().unwrap().take() {
        state.page = Some(Page::Item(id, key));
    }
    let full = ui.max_rect();
    // Cửa sổ phóng to phủ kín màn hình nên không bo góc.
    let radius = if maximized(ui) { CornerRadius::ZERO } else { theme::RADIUS };
    ui.painter().rect_filled(full, radius, colors().bg);
    if shared.welcoming() {
        welcome(shared, ui);
        ui.painter().rect_stroke(full, radius, theme::hairline(), StrokeKind::Inside);
        return;
    }

    let left = CornerRadius { nw: radius.nw, sw: radius.sw, ne: 0, se: 0 };
    Panel::left("widgets")
        .exact_size(232.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::NONE.fill(colors().sidebar).corner_radius(left).inner_margin(egui::Margin {
            left: 12,
            right: 12,
            top: 0,
            bottom: 12,
        }))
        .show(ui, |ui| {
            let edge = ui.max_rect().right() + 12.;
            ui.painter().vline(edge, full.y_range(), theme::hairline());
            sidebar(shared, state, ui);
        });
    Panel::top("title")
        .exact_size(44.0)
        .frame(Frame::NONE)
        .show_separator_line(false)
        .show(ui, title_bar);
    CentralPanel::default()
        .frame(Frame::NONE.inner_margin(egui::Margin { left: 20, right: 16, top: 0, bottom: 0 }))
        .show(ui, |ui| match current_page(shared, state) {
            Page::Add => add_page(shared, ui, state),
            Page::Alarms => alarms_page(shared, ui),
            Page::Settings => settings_page(shared, ui, state),
            Page::Item(id, key) => {
                let Some(w) = shared.widgets.iter().find(|w| w.manifest().id == id) else { return };
                ui.push_id((&id, &key), |ui| detail(shared, ui, &**w, &key, state));
            }
        });
    ui.painter().rect_stroke(full, radius, theme::hairline(), StrokeKind::Inside);
}

/// Trang đang mở. Mục không còn tồn tại thì chuyển sang mục đang hiện đầu tiên,
/// hoặc trang Thêm widget nếu danh sách trống.
fn current_page(shared: &Shared, state: &mut State) -> Page {
    let missing = match &state.page {
        None => true,
        Some(Page::Item(id, key)) => !shared.widget_config(id).copies.contains_key(key),
        Some(Page::Alarms) => !alarms_on(shared),
        Some(_) => false,
    };
    if missing {
        let all = entries(shared);
        let next = all.iter().find(|e| e.visible).or(all.first());
        state.page = Some(next.map_or(Page::Add, |e| Page::Item(e.id.0.clone(), e.id.1.clone())));
    }
    state.page.clone().unwrap_or(Page::Add)
}

/// Đồng hồ giữ báo thức chung, nên công tắc cũng nằm ở giá trị chung của nó.
fn clock(shared: &Shared) -> Option<&dyn Widget> {
    shared.widgets.iter().find(|w| w.manifest().id == "clock").map(|w| &**w)
}

fn alarms_on(shared: &Shared) -> bool {
    clock(shared).is_some_and(|w| shared.values(w, "").bool("alarms"))
}

fn maximized(ui: &Ui) -> bool {
    ui.input(|i| i.viewport().maximized == Some(true))
}

/// Vùng kéo cửa sổ; bấm đúp để phóng to hoặc khôi phục.
fn drag_window(ui: &Ui, rect: Rect, id: &str) {
    let r = ui.interact(rect, Id::unique(id), Sense::CLICK | Sense::DRAG);
    if r.double_clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized(ui)));
    } else if r.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

fn title_bar(ui: &mut Ui) {
    let rect = ui.max_rect();
    drag_window(ui, rect, "title-drag");
    let button = |from_right: f32| {
        Rect::from_center_size(pos2(rect.right() - from_right, rect.center().y), vec2(30.0, 30.0))
    };
    let name = t("Thu nhỏ xuống thanh tác vụ");
    let r = theme::icon_button(ui, button(93.0), Icon::Minimize, name, colors().muted);
    if r.on_hover_text(name).clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    let full = maximized(ui);
    let (icon, name) = if full {
        (Icon::Restore, t("Khôi phục kích thước"))
    } else {
        (Icon::Maximize, t("Phóng to"))
    };
    let r = theme::icon_button(ui, button(59.0), icon, name, colors().muted);
    if r.on_hover_text(name).clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!full));
    }
    let r = theme::icon_button(ui, button(25.0), Icon::Close, t("Thu về khay"), colors().muted);
    if r.on_hover_text(t("Thu về khay, widget vẫn chạy")).clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
    }
}

fn sidebar(shared: &Shared, state: &mut State, ui: &mut Ui) {
    let page = current_page(shared, state);
    ui.spacing_mut().item_spacing.y = 4.;
    let (brand, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
    drag_window(ui, brand, "brand-drag");
    let c = pos2(brand.left() + 14., brand.center().y);
    theme::draw_logo(ui.painter(), c, 10.);
    let font = theme::semibold(13.5);
    theme::text(ui.painter(), c + vec2(19., 0.), Align2::LEFT_CENTER, TITLE, font, colors().text);

    if nav(ui, Icon::Plus, t("Thêm widget"), page == Page::Add, true) {
        state.page = Some(Page::Add);
    }
    if alarms_on(shared) && nav(ui, Icon::Alarm, t("Báo thức"), page == Page::Alarms, false) {
        state.page = Some(Page::Alarms);
    }
    let all = entries(shared);
    let height = (ui.available_height() - 52.).max(0.);
    ScrollArea::vertical().max_height(height).auto_shrink(false).show(ui, |ui| {
        if all.is_empty() {
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            let hint = t("Bấm Thêm widget để đặt đồng hồ hoặc bộ đếm lên desktop.");
            theme::empty(ui, rect, Icon::Clock, t("Chưa có widget"), hint);
        }
        for (title, state_of) in [
            (t("Đang hoạt động"), (true, false)),
            (t("Cần thiết lập"), (false, true)),
            (t("Đã ẩn"), (false, false)),
        ] {
            let mut group = all.iter().filter(|e| (e.visible, e.blocked) == state_of).peekable();
            if group.peek().is_none() {
                continue;
            }
            ui.add_space(12.);
            ui.label(RichText::new(title).size(11.5).color(colors().muted));
            for e in group {
                let selected = page == Page::Item(e.id.0.clone(), e.id.1.clone());
                ui.push_id(&e.id, |ui| entry_row(shared, state, ui, e, selected));
            }
        }
    });
    let y = ui.cursor().top() + 4.;
    ui.painter().hline(ui.max_rect().x_range(), y, theme::hairline());
    ui.add_space(10.);
    if nav(ui, Icon::Settings, t("Cài đặt"), page == Page::Settings, false) {
        state.page = Some(Page::Settings);
    }
}

/// Nền của một hàng bấm được trong sidebar.
fn row_fill(selected: bool, hovered: bool) -> Color32 {
    match (selected, hovered) {
        (true, _) => colors().selected,
        (false, true) => theme::overlay(12),
        (false, false) => Color32::TRANSPARENT,
    }
}

fn nav(ui: &mut Ui, icon: Icon, label: &str, selected: bool, outlined: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::click());
    let r = r.on_hover_cursor(theme::HAND);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let line = if outlined || r.has_focus() {
        Stroke::new(1., theme::overlay(if r.hovered() || r.has_focus() { 70 } else { 40 }))
    } else {
        Stroke::NONE
    };
    let p = ui.painter();
    p.rect(rect, 6., row_fill(selected, r.hovered()), line, StrokeKind::Inside);
    theme::draw_icon(p, rect.left_center() + vec2(18., 0.), 6.5, icon, colors().text);
    let at = rect.left_center() + vec2(36., 0.);
    theme::text(p, at, Align2::LEFT_CENTER, label, theme::semibold(13.), colors().text);
    r.clicked()
}

fn entry_row(shared: &Shared, state: &mut State, ui: &mut Ui, e: &Entry, selected: bool) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::click());
    let r = r.on_hover_cursor(theme::HAND);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &e.name));
    let line = if r.has_focus() { Stroke::new(1., theme::overlay(70)) } else { Stroke::NONE };
    let p = ui.painter();
    p.rect(rect, 6., row_fill(selected, r.hovered()), line, StrokeKind::Inside);
    let color = if e.visible { colors().text } else { colors().muted };
    theme::draw_icon(p, rect.left_center() + vec2(18., 0.), 7., e.icon, color);
    let mut job =
        egui::text::LayoutJob::simple_singleline(e.name.clone(), theme::semibold(13.), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 36. - 52.);
    let name = p.layout_job(job);
    p.galley(rect.left_top() + vec2(36., 6.), name, color);
    let at = rect.left_bottom() + vec2(36., -7.);
    theme::text(p, at, Align2::LEFT_BOTTOM, e.kind, theme::body(11.), colors().muted);

    let place = Rect::from_center_size(rect.right_center() - vec2(26., 0.), vec2(36., 20.));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(place));
    let mut on = e.visible;
    let hint = if on { t("Ẩn khỏi desktop") } else { t("Hiện trên desktop") };
    if e.blocked {
        child.disable();
    }
    if theme::toggle(&mut child, &mut on, &e.name, colors().accent).on_hover_text(hint).changed() {
        shared.set_copy(ui.ctx(), &e.id.0, &e.id.1, on);
    }
    if r.clicked() {
        state.page = Some(Page::Item(e.id.0.clone(), e.id.1.clone()));
    }
    if crate::menu::row(&r) {
        shared.remove_item(ui.ctx(), &e.id.0, &e.id.1);
    }
}

fn add_page(shared: &Shared, ui: &mut Ui, state: &mut State) {
    heading(ui, t("Thêm widget"));
    ui.label(
        RichText::new(t("Chọn loại bạn muốn đặt lên desktop.")).size(12.5).color(colors().muted),
    );
    ui.add_space(8.);
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        const GAP: f32 = 12.;
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        let width = ((ui.available_width() - 8. - GAP) / 2.).floor();
        let all = [
            ("clock", "Đồng hồ", t("Xem giờ, ngày và đặt báo thức.")),
            ("countdown", "Đếm ngược", t("Đếm tới một thời lượng hoặc ngày giờ.")),
            ("timer", "Đếm giờ", t("Bấm giờ để đo thời gian trôi qua.")),
            (
                "usage",
                "Token AI",
                t("Biểu đồ token theo ngày của Claude Code, Codex và Antigravity."),
            ),
            (
                "limits",
                "Hạn mức AI",
                t("Theo dõi hạn mức 5 giờ và tuần của Claude Code, Codex và Antigravity."),
            ),
            (
                "music",
                "Trình phát nhạc",
                t("Điều khiển bài đang phát, có sóng nhạc và lời bài hát."),
            ),
            (
                "share",
                "Chia sẻ file",
                t("Gửi và nhận file với điện thoại trong cùng Wi-Fi bằng cách quét mã QR."),
            ),
        ];
        for row in all.chunks(2) {
            ui.horizontal(|ui| {
                for &(id, label, about) in row {
                    if add_card(ui, width, id, t(label), about) {
                        add(shared, ui, state, id, label);
                    }
                }
            });
        }
    });
}

fn add_card(ui: &mut Ui, width: f32, id: &str, label: &str, about: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(width, 214.), Sense::click());
    let r = r.on_hover_cursor(theme::HAND);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let active = r.hovered() || r.has_focus();
    let (fill, line) = if active { (colors().selected, 90) } else { (colors().card, 24) };
    let line = Stroke::new(1., theme::overlay(line));
    ui.painter().rect(rect, 12., fill, line, StrokeKind::Inside);
    let art = Rect::from_min_size(rect.min + vec2(8., 8.), vec2(width - 16., 128.));
    ui.painter().rect_filled(art, 8., colors().bg);
    match id {
        "usage" => usage::thumbnail(ui, art),
        "limits" => usage::limits::thumbnail(ui, art),
        "music" => music::thumbnail(ui, art),
        "share" => share::thumbnail(ui, art),
        _ => crate::widget::clock::thumbnail(ui, id, art),
    }
    let p = ui.painter();
    let at = pos2(rect.left() + 16., art.bottom() + 12.);
    let title = theme::text(p, at, Align2::LEFT_TOP, label, theme::semibold(14.5), colors().text);
    let text = p.layout(about.to_owned(), theme::body(12.), colors().muted, width - 32.);
    p.galley(pos2(at.x, title.bottom() + 4.), text, colors().muted);
    r.clicked()
}

fn alarms_page(shared: &Shared, ui: &mut Ui) {
    let Some(w) = clock(shared) else { return };
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_width((ui.available_width() - 8.).max(300.));
        alarms(shared, ui, w, &shared.values(w, ""));
        ui.add_space(18.);
    });
}

fn settings_page(shared: &Shared, ui: &mut Ui, state: &mut State) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_width((ui.available_width() - 8.).max(300.));
        heading(ui, t("Cài đặt"));
        theme::card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            language(shared, ui);
            ui.separator();
            ui.label(RichText::new(t("Theme màu")).color(colors().text));
            let hint = t("Màu bạn đã tự chọn cho widget được giữ nguyên.");
            ui.label(RichText::new(hint).size(12.).color(colors().muted));
            ui.add_space(2.);
            themes(shared, ui);
            ui.add_space(6.);
            ui.separator();
            let mut on = alarms_on(shared);
            let hint = t("Hiện tab Báo thức và nút chuông trên đồng hồ. Khi tắt, lịch được giữ nhưng không reo.");
            if switch_row(ui, t("Bật báo thức"), hint, &mut on) {
                shared.edit(ui.ctx(), "clock", |c| {
                    c.shared.values.insert("alarms".into(), on.into());
                });
            }
            ui.separator();
            startup(ui, state);
        });
        ui.add_space(18.);
    });
}

fn language(shared: &Shared, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            ui.label(RichText::new(t("Ngôn ngữ")).color(colors().text));
            // Luôn bằng tiếng Anh, để tìm lại được khi lỡ chọn ngôn ngữ không đọc được.
            if i18n::lang() != Lang::En {
                ui.label(RichText::new("Language").size(12.).color(colors().muted));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let current = i18n::lang();
            egui::ComboBox::from_id_salt("language")
                .selected_text(current.native_name())
                .width(170.)
                .show_ui(ui, |ui| {
                    for lang in Lang::ALL {
                        let chosen = lang == current;
                        if ui.selectable_label(chosen, lang.native_name()).clicked() && !chosen {
                            shared.set_language(ui.ctx(), lang);
                        }
                    }
                })
                .response
                .on_hover_cursor(theme::HAND);
        });
    });
}

/// Sáu theme dưới dạng thẻ có hình, ba thẻ một hàng. Bấm là đổi ngay.
fn themes(shared: &Shared, ui: &mut Ui) {
    const COLUMNS: usize = 3;
    let gaps = CARD_GAP * (COLUMNS - 1) as f32;
    let width = ((ui.available_width() - gaps) / COLUMNS as f32).floor();
    let current = theme::current();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(CARD_GAP, CARD_GAP);
        for row in Theme::ALL.chunks(COLUMNS) {
            ui.horizontal(|ui| {
                for &theme in row {
                    let on = theme == current;
                    let size = vec2(width, 96. + CARD_TEXT);
                    if preview_card(ui, size, theme.name(), on, |ui, art, _| {
                        theme_sample(ui, art, theme);
                    }) && !on
                    {
                        shared.set_theme(ui.ctx(), theme);
                    }
                }
            });
        }
    });
}

/// App thu nhỏ và một đồng hồ, vẽ bằng màu của `theme`.
fn theme_sample(ui: &Ui, area: Rect, theme: Theme) {
    let c = theme.palette();
    theme::with(c, || {
        let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        p.rect_filled(area, 5., c.bg);
        let mut side = area;
        side.max.x = area.left() + (area.width() * 0.34).round();
        p.rect_filled(side, CornerRadius { nw: 5, sw: 5, ne: 0, se: 0 }, c.sidebar);
        let line = |x: f32, y: f32, width: f32, color| {
            let rect = Rect::from_min_size(pos2(x, y - 1.5), vec2(width, 3.));
            p.rect_filled(rect, 1.5, color);
        };
        let left = side.left() + 7.;
        let wide = side.width() - 14.;
        for i in 0..4 {
            let y = area.top() + 14. + i as f32 * 15.;
            if i == 1 {
                let row = Rect::from_center_size(pos2(side.center().x, y), vec2(wide + 6., 12.));
                p.rect_filled(row, 3., c.selected);
            }
            line(left, y, wide * [0.55, 0.8, 0.6, 0.7][i], if i < 2 { c.text } else { c.muted });
        }
        // Một thẻ có công tắc đang bật, rồi đồng hồ.
        let mut main = area.shrink(8.);
        main.min.x = side.right() + 8.;
        let card = Rect::from_min_size(main.min, vec2(main.width(), 20.));
        p.rect(card, 3., c.card, theme::hairline(), StrokeKind::Inside);
        line(card.left() + 6., card.center().y, card.width() * 0.35, c.text);
        let knob = Rect::from_center_size(card.right_center() - vec2(13., 0.), vec2(16., 9.));
        p.rect_filled(knob, 4.5, c.accent);
        p.circle_filled(knob.right_center() - vec2(4.5, 0.), 3., theme::contrast(c.accent));
        let mut rest = main;
        rest.min.y = card.bottom() + 6.;
        crate::widget::clock::theme_sample(&p, rest, theme);
    });
    ui.painter().rect_stroke(area, 5., theme::hairline(), StrokeKind::Inside);
}

/// Màn hình chào ở lần mở đầu tiên: chọn ngôn ngữ và theme, xem thấy ngay trên chính trang này.
fn welcome(shared: &Shared, ui: &mut Ui) {
    Panel::top("title")
        .exact_size(44.0)
        .frame(Frame::NONE)
        .show_separator_line(false)
        .show(ui, title_bar);
    // Nút luôn ở đáy cửa sổ, không phải cuộn mới thấy.
    Panel::bottom("start").exact_size(64.0).frame(Frame::NONE).show_separator_line(false).show(
        ui,
        |ui| {
            let size = vec2(180., 36.);
            let rect = Rect::from_center_size(ui.max_rect().center() - vec2(0., 4.), size);
            let accent = colors().accent;
            let label = RichText::new(t("Bắt đầu dùng")).font(theme::semibold(14.));
            let button = egui::Button::new(label.color(theme::contrast(accent)))
                .fill(accent)
                .stroke(Stroke::NONE)
                .min_size(size);
            // `put` đặt chữ vào giữa nút.
            if ui.put(rect, button).clicked() {
                shared.finish_welcome(ui.ctx());
            }
        },
    );
    CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let width = (ui.available_width() - 48.).min(640.);
            let side = ((ui.available_width() - width) / 2.).max(0.);
            let margin = egui::Margin::symmetric(side as i8, 0);
            Frame::NONE.inner_margin(margin).show(ui, |ui| {
                ui.set_width(width);
                let (logo, _) = ui.allocate_exact_size(vec2(width, 52.), Sense::hover());
                theme::draw_logo(ui.painter(), logo.center(), 24.);
                ui.vertical_centered(|ui| {
                    let title = RichText::new(t("Chào mừng đến với TomoWidget"));
                    ui.label(title.font(theme::semibold(20.)).color(colors().text));
                    let hint = t(
                        "Chọn ngôn ngữ và màu bạn thích. Đổi lại lúc nào cũng được trong Cài đặt.",
                    );
                    ui.label(RichText::new(hint).color(colors().muted));
                });
                ui.add_space(12.);
                languages(shared, ui, width);
                ui.add_space(14.);
                themes(shared, ui);
                ui.add_space(8.);
            });
        });
    });
}

/// Mọi ngôn ngữ trên một hàng ở giữa trang.
fn languages(shared: &Shared, ui: &mut Ui, width: f32) {
    let gap = 6.;
    let current = i18n::lang();
    let chip = ((width - gap * (Lang::ALL.len() - 1) as f32) / Lang::ALL.len() as f32).floor();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for lang in Lang::ALL {
            let on = lang == current;
            if theme::chip_sized(ui, lang.native_name(), on, chip).clicked() && !on {
                shared.set_language(ui.ctx(), lang);
            }
        }
    });
}

/// Một dòng cài đặt có mô tả và công tắc. Trả về `true` khi vừa đổi.
fn switch_row(ui: &mut Ui, label: &str, hint: &str, on: &mut bool) -> bool {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 60.).max(120.));
            ui.spacing_mut().item_spacing.y = 2.;
            ui.label(RichText::new(label).color(colors().text));
            ui.add(egui::Label::new(RichText::new(hint).size(12.).color(colors().muted)).wrap());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            theme::toggle(ui, on, label, colors().accent).changed()
        })
        .inner
    })
    .inner
}

/// Tạo mục mới trên màn hình chính rồi mở trang tùy chỉnh của nó.
fn add(shared: &Shared, ui: &Ui, state: &mut State, id: &str, label: &str) {
    let screen =
        shared.monitors().into_iter().find(|m| m.primary).map(|m| m.id).unwrap_or_default();
    let item = crate::config::CopyConfig { screen, visible: true, ..Default::default() };
    let mut key = String::new();
    shared.edit(ui.ctx(), id, |c| key = c.add(item, label));
    state.page = Some(Page::Item(id.into(), key));
}

fn alarms(shared: &Shared, ui: &mut Ui, w: &dyn Widget, values: &Values) {
    let mut cx = Cx {
        values,
        editing: false,
        preview: false,
        hit: Vec::new(),
        pointer: None,
        actions: Vec::new(),
    };
    if shared.instance(w, "").controls(ui, &mut cx) {
        shared.edit(ui.ctx(), "clock", |_| {});
    }
    for action in cx.actions {
        if let Action::SetShared(key, value) = action {
            shared.set_shared(ui.ctx(), "clock", key, value);
        }
    }
}

fn startup(ui: &mut Ui, s: &mut State) {
    if let Some(auto) = &s.autostart {
        let mut on = s.autostart_on;
        let hint = t("Mở TomoWidget ở khay hệ thống khi bật máy.");
        if switch_row(ui, t(AUTOSTART), hint, &mut on) {
            let done = if on { auto.enable() } else { auto.disable() };
            s.autostart_error = done.err().map(|e| tf("Không đổi được: {}", e));
            s.autostart_on = auto.is_enabled().unwrap_or(false);
        }
    }
    if let Some(e) = &s.autostart_error {
        ui.label(RichText::new(e).size(12.0).color(colors().text));
    }
}

fn detail(shared: &Shared, ui: &mut Ui, w: &dyn Widget, source: &str, state: &mut State) {
    let m = w.manifest();
    let cfg = shared.widget_config(&m.id);
    let Some(item) = cfg.copies.get(source) else { return };
    let mut name = i18n::name(&item.name);
    let on = item.visible;
    let title = TextEdit::singleline(&mut name)
        .desired_width(f32::INFINITY)
        .font(theme::semibold(18.))
        .frame(Frame::NONE)
        .margin(egui::Margin { left: 0, right: 0, top: 4, bottom: 8 })
        .hint_text(t("Tên widget"))
        .char_limit(48);
    let r = ui.add(title);
    let line = Stroke::new(1., theme::overlay(if r.has_focus() { 130 } else { 40 }));
    ui.painter().hline(r.rect.x_range(), r.rect.bottom(), line);
    if r.changed() {
        shared.edit(ui.ctx(), &m.id, |c| c.copies.get_mut(source).unwrap().name = name);
    }
    ui.add_space(4.);

    let values = shared.values(w, source);
    let h = (ui.available_height() * 0.36).clamp(130., 240.);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    wallpaper(ui, area);
    let instance = shared.instance(w, source);
    // Chừa hai bên cho các nút ở góc.
    app::preview(ui, &values, &*instance, area.shrink2(vec2(112., 0.)));
    // Lưới màu có góc vuông; vòng màu nền này che bốn góc lại.
    let mask = Stroke::new(4., colors().bg);
    ui.painter().rect_stroke(area, theme::RADIUS, mask, StrokeKind::Outside);
    ui.painter().rect_stroke(area, theme::RADIUS, theme::hairline(), StrokeKind::Inside);
    let corners = area.shrink(10.);
    if instance.preview_controls(ui, corners, &values) {
        if instance.running() && !on {
            shared.set_copy(ui.ctx(), &m.id, source, true);
        }
        shared.state_changed(ui.ctx());
    }
    item_actions(shared, ui, &m.id, source, state, corners);
    if !shared.widget_config(&m.id).copies.contains_key(source) {
        return;
    }
    ui.add_space(6.);
    ScrollArea::vertical().id_salt(&m.id).auto_shrink(false).show(ui, |ui| {
        ui.set_width((ui.available_width() - 8.).max(300.));

        let values = shared.values(w, source);
        if m.id == "clock" {
            let faces = [("minimal", t("Tối giản")), ("date", t("Kèm ngày")), ("analog", t("Kim"))];
            picker(shared, ui, (&m.id, source), &values, ("face", t("Mặt đồng hồ")), &faces);
        } else if ["usage", "limits"].contains(&m.id.as_str()) {
            let id = (m.id.as_str(), source);
            let limits = m.id == "limits";
            let tools = if limits { usage::limits::choices() } else { usage::tools().to_vec() };
            picker(shared, ui, id, &values, ("tool", t("Công cụ")), &tools);
            if limits && usage::limits::is_many(&values) {
                apps(shared, ui, id, &values);
            }
            // Số liệu đọc ở luồng nền, và mục đang ẩn thì không ai báo vẽ lại.
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        } else if m.id == "countdown" {
            heading(ui, t("Thời gian"));
            let mut cx = Cx {
                values: &values,
                editing: false,
                preview: false,
                hit: Vec::new(),
                pointer: None,
                actions: Vec::new(),
            };
            if instance.controls(ui, &mut cx) {
                shared.state_changed(ui.ctx());
            }
        }
        let blocked = w.blocked(&values);
        if m.id == "limits" {
            let chosen = usage::limits::chosen(&values);
            for &tool in chosen.iter().filter(|&&tool| !usage::setup::ready(tool)) {
                let title = if usage::limits::is_many(&values) {
                    tf("Thiết lập {}", tool.name())
                } else {
                    t("Cần thiết lập").to_owned()
                };
                ui.push_id(tool.id(), |ui| setup(ui, tool, &title, blocked));
            }
        }
        if blocked {
            ui.disable();
        }
        templates(shared, ui, w, &cfg.copies[source], source, &values);
        // Add-on đứng ngay sau mẫu giao diện, còn nội dung cần xem thì đứng trước phần hình thức.
        let first = |key: &str| ["shape", "tool", "show", "wave", "lyrics", "beat"].contains(&key);
        let (extra, own): (Vec<_>, Vec<_>) = w
            .display_settings(&values)
            .into_iter()
            .partition(|g| g.fields.iter().any(|f| first(&f.key)));
        for group in extra.into_iter().chain([window_settings()]).chain(own) {
            if m.id == "clock" && group.fields.iter().any(|f| f.key == "tone") {
                continue;
            }
            heading(ui, &group.title);
            if let Some(shape) = group.fields.iter().find(|f| f.key == "shape")
                && let FieldKind::Choice(options) = &shape.kind
            {
                animal_cards(shared, ui, (&m.id, source), item, &values, options);
            }
            if !group.fields.iter().any(|f| relevant(&m.id, &f.key, &values)) {
                continue;
            }
            theme::card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                for f in &group.fields {
                    if !relevant(&m.id, &f.key, &values) {
                        continue;
                    }
                    ui.push_id((&m.id, source, &f.key), |ui| {
                        if let (Some(height), FieldKind::Choice(options)) =
                            (w.pictured(&f.key), &f.kind)
                        {
                            ui.add_space(6.);
                            ui.label(RichText::new(&f.label).color(colors().muted));
                            ui.add_space(2.);
                            if let Some(new) = pictures(ui, w, &f.key, height, options, &values) {
                                shared.edit(ui.ctx(), &m.id, |c| {
                                    let target = c.copies.get_mut(source).unwrap();
                                    target.values.insert(f.key.clone(), new);
                                });
                            }
                            ui.add_space(8.);
                            return;
                        }
                        ui.horizontal(|ui| {
                            ui.set_min_height(30.);
                            ui.label(RichText::new(&f.label).color(colors().muted));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if let Some(new) = field(ui, f, &values) {
                                    shared.edit(ui.ctx(), &m.id, |c| {
                                        let target = c.copies.get_mut(source).unwrap();
                                        target.values.insert(f.key.clone(), new);
                                    });
                                }
                            });
                        });
                    });
                }
            });
        }
        ui.add_space(18.);
    });
}

/// Lựa chọn chính của một widget, đứng đầu trang tùy chỉnh.
fn picker(
    shared: &Shared,
    ui: &mut Ui,
    (id, source): (&str, &str),
    values: &Values,
    (key, label): (&str, &str),
    options: &[(&str, &str)],
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(colors().text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for &(value, label) in options.iter().rev() {
                if theme::chip(ui, label, values.str(key) == value).clicked() {
                    shared.edit(ui.ctx(), id, |c| {
                        let item = c.copies.entry(source.to_owned()).or_default();
                        item.values.insert(key.into(), value.into());
                    });
                }
            }
        });
    });
}

/// Các app cùng hiện trong một widget hạn mức, bấm để thêm hoặc bỏ.
fn apps(shared: &Shared, ui: &mut Ui, (id, source): (&str, &str), values: &Values) {
    let none = usage::limits::chosen(values).is_empty();
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("App hiển thị")).color(colors().text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for tool in usage::Tool::ALL.into_iter().rev() {
                let key = usage::limits::app_key(tool);
                let on = values.bool(key);
                let hint = if on {
                    t("Bấm để bỏ khỏi widget")
                } else {
                    t("Bấm để thêm vào widget")
                };
                if theme::chip(ui, tool.name(), on).on_hover_text(hint).clicked() {
                    shared.edit(ui.ctx(), id, |c| {
                        let item = c.copies.entry(source.to_owned()).or_default();
                        item.values.insert(key.into(), (!on).into());
                    });
                }
            }
        });
    });
    if none {
        let hint = t("Chọn ít nhất một app để widget hiện trên desktop.");
        ui.label(RichText::new(hint).size(12.).color(colors().muted));
    }
}

/// Đang bật add-on. Dải trong suốt của chúng không làm mờ được.
fn chosen(v: &Values, key: &str) -> bool {
    !matches!(v.str(key), "" | "none")
}

/// Những bước phải làm trước khi bật được widget, mỗi bước một lệnh chạy bằng một lần bấm.
/// `blocked` là cả widget đang chờ, không chỉ app này.
fn setup(ui: &mut Ui, tool: usage::Tool, title: &str, blocked: bool) {
    heading(ui, title);
    theme::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        #[cfg(windows)]
        let about = if blocked {
            t("Làm xong các bước dưới đây thì widget tự hiện. Lệnh chạy trong cửa sổ PowerShell riêng.")
        } else {
            t("Làm xong các bước dưới đây thì app này tự hiện trong widget. Lệnh chạy trong cửa sổ PowerShell riêng.")
        };
        #[cfg(not(windows))]
        let about = if blocked {
            t("Làm xong các bước dưới đây thì widget tự hiện. Lệnh chạy trong cửa sổ terminal riêng.")
        } else {
            t("Làm xong các bước dưới đây thì app này tự hiện trong widget. Lệnh chạy trong cửa sổ terminal riêng.")
        };
        ui.add(egui::Label::new(RichText::new(about).size(12.).color(colors().muted)).wrap());
        let mut waiting = false;
        for (i, step) in usage::setup::steps(tool).iter().enumerate() {
            ui.add_space(8.);
            ui.horizontal(|ui| {
                let (mark, _) = ui.allocate_exact_size(vec2(22., 22.), Sense::hover());
                let p = ui.painter();
                let (fill, color) =
                    if step.done { (colors().accent, theme::contrast(colors().accent)) } else { (colors().selected, colors().text) };
                p.circle(mark.center(), 10., fill, theme::hairline());
                if step.done {
                    theme::draw_icon(p, mark.center(), 5., Icon::Check, color);
                } else {
                    let (at, font) = (mark.center(), theme::semibold(11.5));
                    let number = (i + 1).to_string();
                    theme::text(p, at, Align2::CENTER_CENTER, &number, font, color);
                }
                let color = if step.done { colors().muted } else { colors().text };
                ui.label(RichText::new(step.title).font(theme::semibold(13.)).color(color));
            });
            if step.done {
                continue;
            }
            // Bước sau chỉ làm được khi bước trước đã xong.
            ui.add_enabled_ui(!waiting, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(30.);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::primary(ui, t("Chạy"), colors().accent).clicked()
                            && let Err(e) = usage::setup::run(tool, step)
                        {
                            eprintln!("không mở được cửa sổ lệnh: {e}");
                        }
                        if ui.add(theme::solid_button(t("Sao chép"))).clicked() {
                            ui.ctx().copy_text(step.command.to_owned());
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let text = RichText::new(step.command).monospace().size(12.);
                            ui.add(egui::Label::new(text.color(colors().text)).truncate());
                        });
                    });
                });
            });
            waiting = true;
        }
        ui.add_space(8.);
        if ui.add(theme::solid_button(t("Kiểm tra lại"))).clicked() {
            usage::setup::recheck(tool);
        }
    });
}

/// Mục chỉ có tác dụng khi mục khác đang bật thì ẩn đi cho gọn.
fn relevant(id: &str, key: &str, v: &Values) -> bool {
    match key {
        _ if id == "music" && !key.starts_with("window.") => music::relevant(key, v),
        _ if id == "share" && !key.starts_with("window.") => true,
        // Đã có ở đầu trang.
        "shape" | "tool" | "app_claude" | "app_codex" | "app_antigravity" => false,
        usage::limits::OTHER_MODELS => usage::limits::chosen(v).contains(&usage::Tool::Antigravity),
        // Kiểu chỉ có vòng thì không có chữ nào.
        "resets" | "digits" | "label_color" if v.str("style") == usage::limits::DIALS => false,
        // Windows không cắt được lớp làm mờ theo góc bo lớn hơn.
        "window.blur" => {
            let round = v.f32("window.radius") > platform::MAX_BLUR_RADIUS;
            platform::CAN_BLUR && !(round || chosen(v, "shape"))
        }
        "shape_tail" | "shape_eyes" => chosen(v, "shape"),
        "window.edge" => v.bool("window.border"),
        "second" | "motion" => v.bool("seconds"),
        "show_target" | "caption_side" | "caption_size" | "caption_color" => v.bool("caption"),
        "digits_alt" => v.bool("two_tone"),
        "panel" => v.str("display") == "reel",
        "panel_alt" => v.bool("two_tone") && v.str("display") == "reel",
        // Màn LCD tự vẽ chữ số. Đồng hồ thường không có mục "display".
        "font" => v.str("display") != "lcd",
        "progress_style" | "progress_grow" => v.bool("progress"),
        "progress_size" => v.bool("progress") && v.str("progress_style") != "fill",
        _ => true,
    }
}

const CARD_GAP: f32 = 10.;
/// Số ô mẫu thấy được. Lẻ để ô cuối bị cắt dở, cho thấy còn cuộn được.
const CARDS_SHOWN: f32 = 4.35;

fn card_width(room: f32) -> f32 {
    ((room - CARD_GAP * CARDS_SHOWN.floor()) / CARDS_SHOWN).floor()
}

/// Hiện cả năm lựa chọn trên một hàng, kể cả ở cỡ cửa sổ nhỏ nhất.
fn animal_cards(
    shared: &Shared,
    ui: &mut Ui,
    (id, source): (&str, &str),
    item: &crate::config::CopyConfig,
    values: &Values,
    options: &[(String, String)],
) {
    // Chỉ bật sẵn mắt và đuôi khi mới gắn lần đầu. Ảnh trên thẻ dùng đúng các công tắc sẽ áp dụng.
    let mut look = values.clone();
    let defaults = ["shape_eyes", "shape_tail"]
        .into_iter()
        .filter(|key| !item.values.contains_key("shape") && !item.values.contains_key(*key));
    for key in defaults.clone() {
        look.set(key, true);
    }
    let width = ((ui.available_width() + CARD_GAP) / options.len() as f32 - CARD_GAP).floor();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = CARD_GAP;
        for (animal, label) in options {
            let on = animal == values.str("shape");
            look.set("shape", animal.clone());
            if preview_card(ui, vec2(width, CARD_HEIGHT), label, on, |ui, art, hover| {
                theme::with(look.palette(), || {
                    crate::widget::clock::animal_sample(ui, art, &look, hover);
                });
            }) && !on
            {
                shared.edit(ui.ctx(), id, |c| {
                    let Some(item) = c.copies.get_mut(source) else { return };
                    for key in defaults.clone() {
                        item.values.insert(key.into(), true.into());
                    }
                    item.values.insert("shape".into(), animal.clone().into());
                });
            }
        }
    });
}

/// Hàng mẫu có sẵn cuộn ngang, mỗi ô là ảnh thật của widget với mẫu đó.
fn templates(
    shared: &Shared,
    ui: &mut Ui,
    w: &dyn Widget,
    item: &crate::config::CopyConfig,
    source: &str,
    values: &Values,
) {
    let all = w.templates();
    if all.is_empty() {
        return;
    }
    let id = w.manifest().id;
    let own = w.settings();
    let groups = crate::widget::all_settings(w);
    let common = shared.widget_config(&id).shared.values;
    let options: Vec<_> = all
        .iter()
        .map(|template| {
            let mut stored = item.values.clone();
            template.apply(&own, &mut stored);
            // Mục dùng chung đè lên mục riêng, như ở `Shared::values`.
            stored.extend(common.clone());
            let mut look = Values::resolve(&groups, &stored);
            look.set("item.name", item.name.clone());
            (template, look.same(values), look)
        })
        .collect();
    ui.add_space(12.);
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("Mẫu có sẵn")).font(theme::semibold(14.)).color(colors().text));
        if !options.iter().any(|(_, same, _)| *same) {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(t("Đã tùy chỉnh")).size(12.).color(colors().muted));
            });
        }
    });
    ui.add_space(2.);
    let room = ui.available_width();
    let width = card_width(room);
    let mut area = ScrollArea::horizontal()
        .id_salt(("templates", &id, source))
        .auto_shrink([false, true])
        .scroll_source(egui::scroll_area::ScrollSource::ALL)
        // Chừa chỗ cho thanh cuộn để nó không đè lên tên mẫu.
        .content_margin(egui::Margin { bottom: 10, ..Default::default() });
    // Lần đầu mở trang thì đưa mẫu đang dùng vào giữa.
    let opened = egui::Id::unique(("templates-opened", &id, source));
    if !ui.data(|d| d.get_temp(opened).unwrap_or(false)) {
        ui.data_mut(|d| d.insert_temp(opened, true));
        let at = options.iter().position(|(_, same, _)| *same).unwrap_or(0) as f32;
        area =
            area.horizontal_scroll_offset((at * (width + CARD_GAP) - (room - width) / 2.).max(0.));
    }
    // Lăn chuột thường cuộn trang; giữ Ctrl mới cuộn ngang, xem `theme::install`.
    area.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = CARD_GAP;
            for (template, selected, look) in &options {
                if preview_card(
                    ui,
                    vec2(width, CARD_HEIGHT),
                    &template.name,
                    *selected,
                    |ui, art, _| {
                        theme::with(look.palette(), || w.sample(ui, art, look));
                    },
                ) {
                    shared.edit(ui.ctx(), &id, |c| {
                        if let Some(item) = c.copies.get_mut(source) {
                            template.apply(&own, &mut item.values);
                        }
                    });
                }
            }
        });
    });
}

/// Các lựa chọn dưới dạng thẻ có hình, bốn thẻ một hàng.
fn pictures(
    ui: &mut Ui,
    w: &dyn Widget,
    key: &str,
    height: f32,
    options: &[(String, String)],
    values: &Values,
) -> Option<Value> {
    const COLUMNS: usize = 4;
    let current = values.str(key);
    let gaps = CARD_GAP * (COLUMNS - 1) as f32;
    let width = ((ui.available_width() - gaps) / COLUMNS as f32).floor();
    let shown: Vec<_> = options
        .iter()
        .filter(|(value, _)| value == current || music::offered(key, value, values))
        .collect();
    let mut picked = None;
    ui.spacing_mut().item_spacing = vec2(CARD_GAP, CARD_GAP);
    for row in shown.chunks(COLUMNS) {
        ui.horizontal(|ui| {
            for (value, label) in row {
                let on = value == current;
                let size = vec2(width, height + CARD_TEXT);
                if preview_card(ui, size, label, on, |ui, art, _| {
                    let mut look = values.clone();
                    look.set(key, value.clone());
                    theme::with(look.palette(), || w.choice_sample(ui, art, key, &look));
                }) && !on
                {
                    picked = Some(value.clone().into());
                }
            }
        });
    }
    picked
}

/// Phần của thẻ nằm ngoài hình: lề và tên.
const CARD_TEXT: f32 = 44.;
/// Cỡ thẻ của mẫu có sẵn và add-on.
const CARD_HEIGHT: f32 = 100.;

fn preview_card(
    ui: &mut Ui,
    size: Vec2,
    name: &str,
    selected: bool,
    paint: impl FnOnce(&Ui, Rect, bool),
) -> bool {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let r = r.on_hover_cursor(theme::HAND);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name));
    if !ui.is_rect_visible(rect) {
        return r.clicked();
    }
    let active = r.hovered() || r.has_focus();
    let line = match (selected, active) {
        (true, _) => Stroke::new(1.5, colors().text),
        (_, true) => Stroke::new(1., theme::overlay(90)),
        _ => theme::hairline(),
    };
    ui.painter().rect(rect, theme::RADIUS, colors().card, line, StrokeKind::Inside);
    let art = Rect::from_min_size(rect.min + vec2(4., 4.), size - vec2(8., 32.));
    ui.painter().rect_filled(art, 5., colors().stage);
    paint(ui, art.shrink(6.), active);
    let at = pos2(rect.center().x, (art.bottom() + rect.bottom()) / 2.);
    let color = if selected { colors().text } else { colors().muted };
    theme::text(ui.painter(), at, Align2::CENTER_CENTER, name, theme::semibold(12.), color);
    r.clicked()
}

/// Xóa và đặt lại vị trí, xếp dọc ở góc trên phải của khung xem trước.
fn item_actions(
    shared: &Shared,
    ui: &mut Ui,
    id: &str,
    source: &str,
    state: &mut State,
    area: Rect,
) {
    let key = (id.to_owned(), source.to_owned());
    let layout = Layout::top_down(Align::Max);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(layout));
    ui.spacing_mut().item_spacing.y = 6.;
    if state.deleting.as_ref() == Some(&key) {
        if theme::primary(&mut ui, t("Xác nhận xóa"), colors().accent).clicked() {
            shared.remove_item(ui.ctx(), id, source);
            state.deleting = None;
        }
        if ui.add(theme::solid_button(t("Hủy"))).clicked() {
            state.deleting = None;
        }
        return;
    }
    if ui.add(theme::solid_button(t("Xóa"))).clicked() {
        state.deleting = Some(key);
    }
    let hint = t("Đưa widget về góc màn hình chính. Bạn cũng có thể kéo widget trên desktop.");
    if ui.add(theme::solid_button(t("Đặt lại vị trí"))).on_hover_text(hint).clicked() {
        let main = shared.monitors().into_iter().find(|m| m.primary);
        shared.edit(ui.ctx(), id, |c| {
            let item = c.copies.get_mut(source).unwrap();
            item.position = None;
            if let Some(m) = main {
                item.screen = m.id;
            }
        });
    }
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(text).font(theme::semibold(14.0)).color(colors().text));
    ui.add_space(2.0);
}

/// Dựng control cho một mục cài đặt chỉ từ khai báo của nó.
fn field(ui: &mut Ui, f: &SettingField, values: &Values) -> Option<Value> {
    match &f.kind {
        FieldKind::Toggle => {
            let mut on = values.bool(&f.key);
            theme::toggle(ui, &mut on, &f.label, colors().accent).changed().then(|| on.into())
        }
        FieldKind::Slider { min, max, step, percent } => {
            let mut x = values.f64(&f.key);
            theme::slider(ui, &mut x, *min..=*max, *step, *percent).then(|| x.into())
        }
        FieldKind::Tone => {
            let current = values.str(&f.key);
            dropdown(ui, &f.key, current, &crate::sound::label(current), || {
                let own = crate::sound::files();
                let all = crate::sound::TONES.iter().map(|(v, l)| ((*v).into(), t(l).into()));
                all.chain(own).collect()
            })
        }
        // Nhiều lựa chọn thì các ô xếp ngang không đủ chỗ.
        FieldKind::Choice(options) if options.len() > 5 => {
            let current = values.str(&f.key);
            let label = options.iter().find(|(v, _)| v == current).map_or("", |(_, l)| l);
            dropdown(ui, &f.key, current, label, || options.clone())
        }
        FieldKind::Choice(options) => {
            theme::segmented(ui, values.str(&f.key), options).map(Value::from)
        }
        FieldKind::Color(_) => color(ui, &f.swatches(values), values.color(&f.key)),
        FieldKind::Text => {
            let mut s = values.str(&f.key).to_owned();
            let edit = TextEdit::singleline(&mut s).desired_width(220.0);
            ui.add(edit).changed().then(|| s.into())
        }
    }
}

/// Danh sách thả xuống. `options` là các cặp (giá trị, nhãn), chỉ lấy khi danh sách mở ra.
fn dropdown(
    ui: &mut Ui,
    key: &str,
    current: &str,
    label: &str,
    options: impl FnOnce() -> Vec<(String, String)>,
) -> Option<Value> {
    let mut picked = None;
    egui::ComboBox::from_id_salt(key)
        .selected_text(label)
        .width(190.)
        .show_ui(ui, |ui| {
            for (value, label) in options() {
                if ui.selectable_label(value == current, label).clicked() {
                    picked = Some(value);
                }
            }
        })
        .response
        .on_hover_cursor(theme::HAND);
    picked.map(Value::from)
}

fn color(ui: &mut Ui, swatches: &[Color32], current: Color32) -> Option<Value> {
    let mut picked = None;
    for &c in swatches {
        let hex = hex(c);
        let (rect, r) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
        let r = r.on_hover_cursor(theme::HAND);
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, c == current, &hex)
        });
        ui.painter().circle(rect.center(), 8.5, c, theme::hairline());
        if c == current || r.hovered() || r.has_focus() {
            let ring = if c == current { colors().text } else { theme::overlay(90) };
            ui.painter().circle_stroke(rect.center(), 11.5, Stroke::new(1.5, ring));
        }
        if r.clicked() {
            picked = Some(hex);
        }
    }
    let mut rgb = [current.r(), current.g(), current.b()];
    if ui
        .color_edit_button_srgb(&mut rgb)
        .on_hover_cursor(theme::HAND)
        .on_hover_text(t("Màu khác"))
        .changed()
    {
        picked = Some(hex(Color32::from_rgb(rgb[0], rgb[1], rgb[2])));
    }
    picked.map(Value::from)
}

/// Hình nền trừu tượng để thấy độ trong của kính.
fn wallpaper(ui: &Ui, area: Rect) {
    const COLS: u32 = 24;
    const ROWS: u32 = 10;
    let mut mesh = Mesh::default();
    for row in 0..=ROWS {
        for col in 0..=COLS {
            let (u, v) = (col as f32 / COLS as f32, row as f32 / ROWS as f32);
            let blob = |cx: f32, cy: f32, r: f32| {
                (-((u - cx).powi(2) * 6.0 + (v - cy).powi(2)) / (r * r)).exp()
            };
            let (a, b, c) = (blob(0.30, 0.15, 0.55), blob(0.62, 0.85, 0.50), blob(0.95, 0.1, 0.45));
            let mix =
                |base: f32, x: f32, y: f32, z: f32| (base + a * x + b * y + c * z).min(255.0) as u8;
            // Theme sáng nằm trên hình nền sáng, để khung này không thành mảng tối giữa trang.
            let color = Color32::from_gray(if colors().light {
                mix(150.0, 60.0, 45.0, 75.0)
            } else {
                mix(24.0, 70.0, 50.0, 90.0)
            });
            mesh.colored_vertex(area.min + vec2(u * area.width(), v * area.height()), color);
            if row < ROWS && col < COLS {
                let i = row * (COLS + 1) + col;
                mesh.add_triangle(i, i + 1, i + COLS + 1);
                mesh.add_triangle(i + 1, i + COLS + 1, i + COLS + 2);
            }
        }
    }
    ui.painter().add(mesh);
}
