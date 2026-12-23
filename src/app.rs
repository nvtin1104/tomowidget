//! Vòng đời app: cửa sổ quản lý (gốc), mỗi widget trên mỗi màn hình là một viewport con,
//! và một luồng nền lo báo giờ, âm thanh, màn hình, lưu cấu hình.

use crate::config::{self, Config, WidgetConfig};
use crate::platform::windows::{self as win, Instance, Monitor, PxRect, Window};
use crate::sound::Speaker;
use crate::theme;
use crate::tray::{self, Command};
use crate::widget::{self, Action, Cx, Values, Widget};
use eframe::egui::{
    Context, Id, Sense, StrokeKind, Ui, Vec2, ViewportBuilder, ViewportCommand, ViewportId, vec2,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub const TITLE: &str = "TomoWidget";
/// Vị trí mặc định: góc trên phải, chừa chỗ cho nút đóng của cửa sổ phóng to.
const DEFAULT_MARGIN: Vec2 = vec2(24.0, 56.0);
const SNAP: f32 = 14.0;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Shared {
    config: Mutex<Config>,
    monitors: Mutex<Vec<Monitor>>,
    pub widgets: Vec<Arc<dyn Widget>>,
    path: PathBuf,
    dirty: AtomicBool,
    /// Danh sách viewport cần dựng lại, kể cả khi cửa sổ gốc đang ẩn.
    relayout: AtomicBool,
    open: AtomicBool,
    quit: AtomicBool,
}

impl Shared {
    pub fn monitors(&self) -> Vec<Monitor> {
        lock(&self.monitors).clone()
    }

    pub fn widget_config(&self, id: &str) -> WidgetConfig {
        lock(&self.config).widgets.get(id).cloned().unwrap_or_default()
    }

    pub fn values(&self, w: &dyn Widget) -> Values {
        let stored = self.widget_config(&w.manifest().id).values;
        Values::resolve(&widget::all_settings(w), &stored)
    }

    /// Sửa cấu hình của một widget, hẹn lưu và vẽ lại mọi cửa sổ.
    pub fn edit(&self, ctx: &Context, id: &str, f: impl FnOnce(&mut WidgetConfig)) {
        f(lock(&self.config).widgets.entry(id.to_owned()).or_default());
        self.dirty.store(true, Relaxed);
        self.relayout.store(true, Relaxed);
        self.repaint(ctx);
    }

    /// Các màn hình đang hiện widget này. Không còn màn hình nào đã chọn thì dùng màn hình chính.
    pub fn shown_on(&self, id: &str) -> Vec<Monitor> {
        select_monitors(&self.widget_config(id).monitors, self.monitors())
    }

    fn repaint(&self, ctx: &Context) {
        ctx.request_repaint_of(ViewportId::ROOT);
        for w in &self.widgets {
            let id = w.manifest().id;
            for m in self.shown_on(&id) {
                ctx.request_repaint_of(viewport_id(&id, &m.id));
            }
        }
    }

    fn save(&self) {
        if !self.dirty.swap(false, Relaxed) {
            return;
        }
        let config = {
            let mut config = lock(&self.config);
            for w in &self.widgets {
                config.widgets.entry(w.manifest().id).or_default().state = w.save_state();
            }
            config.clone()
        };
        if let Err(e) = config::save(&self.path, &config) {
            eprintln!("không lưu được {}: {e}", self.path.display());
            self.dirty.store(true, Relaxed);
        }
    }
}

fn select_monitors(chosen: &[String], all: Vec<Monitor>) -> Vec<Monitor> {
    let some = all.iter().any(|m| chosen.contains(&m.id));
    all.into_iter().filter(|m| if some { chosen.contains(&m.id) } else { m.primary }).collect()
}

fn viewport_id(widget: &str, monitor: &str) -> ViewportId {
    ViewportId::from_hash_of((widget, monitor))
}

pub struct App {
    pub shared: Arc<Shared>,
    pub manager: crate::manager::State,
    windows: HashMap<(String, String), Arc<Mutex<Placement>>>,
    styled: bool,
    start_hidden: bool,
    _tray: Option<tray_icon::TrayIcon>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        instance: Instance,
        start_hidden: bool,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        theme::install(&cc.egui_ctx);
        let path = config::path();
        let config = config::load(&path);
        let widgets = widget::registry();
        for w in &widgets {
            if let Some(c) = config.widgets.get(&w.manifest().id) {
                w.load_state(&c.state);
            }
        }
        let shared = Arc::new(Shared {
            config: Mutex::new(config),
            monitors: Mutex::new(win::monitors()),
            widgets,
            path,
            dirty: AtomicBool::new(false),
            relayout: AtomicBool::new(true),
            open: AtomicBool::new(false),
            quit: AtomicBool::new(false),
        });

        let (s, ctx) = (shared.clone(), cc.egui_ctx.clone());
        instance.on_second_launch(move || {
            s.open.store(true, Relaxed);
            ctx.request_repaint_of(ViewportId::ROOT);
        });
        let (s, ctx) = (shared.clone(), cc.egui_ctx.clone());
        let tray = tray::create(move |command| {
            match command {
                Command::Open => s.open.store(true, Relaxed),
                Command::Quit => s.quit.store(true, Relaxed),
            }
            ctx.request_repaint_of(ViewportId::ROOT);
        })
        .inspect_err(|e| eprintln!("không tạo được biểu tượng khay: {e}"))
        .ok();
        if tray.is_none() && start_hidden {
            // Không có khay thì đừng để app chạy mà không có lối vào.
            shared.open.store(true, Relaxed);
        }
        let (s, ctx) = (shared.clone(), cc.egui_ctx.clone());
        std::thread::spawn(move || background(&s, &ctx));

        Ok(Self {
            shared,
            manager: crate::manager::State::default(),
            windows: HashMap::new(),
            styled: false,
            start_hidden,
            _tray: tray,
        })
    }

    fn show_widgets(&mut self, ctx: &Context) {
        let mut alive = Vec::new();
        for w in &self.shared.widgets {
            let id = w.manifest().id;
            if !self.shared.widget_config(&id).enabled {
                continue;
            }
            for m in self.shared.shown_on(&id) {
                let key = (id.clone(), m.id.clone());
                alive.push(key.clone());
                let placement = self.windows.entry(key).or_default().clone();
                let title = format!("{TITLE} · {id} · {}", m.id);
                let builder = ViewportBuilder::default()
                    .with_title(title.clone())
                    .with_inner_size([200.0, 80.0])
                    .with_decorations(false)
                    .with_transparent(true)
                    .with_resizable(false)
                    .with_always_on_top()
                    .with_taskbar(false)
                    .with_active(false);
                let host =
                    Host { shared: self.shared.clone(), widget: w.clone(), monitor: m, title };
                ctx.show_viewport_deferred(
                    viewport_id(&id, &host.monitor.id),
                    builder,
                    move |ui, _| {
                        host.show(ui, &mut lock(&placement));
                    },
                );
            }
        }
        self.windows.retain(|k, _| alive.contains(k));
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &eframe::egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        let root = |c| ctx.send_viewport_cmd_to(ViewportId::ROOT, c);
        if self.shared.quit.load(Relaxed) {
            self.shared.save();
            root(ViewportCommand::Close);
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            root(ViewportCommand::CancelClose);
            root(ViewportCommand::Visible(false));
        }
        if self.shared.open.swap(false, Relaxed) {
            root(ViewportCommand::Visible(true));
            root(ViewportCommand::Minimized(false));
            root(ViewportCommand::Focus);
        }
        if self.shared.relayout.swap(false, Relaxed) {
            root(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        if std::mem::take(&mut self.start_hidden) {
            // eframe luôn hiện cửa sổ gốc sau khung hình đầu tiên, kể cả khi yêu cầu ẩn.
            ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
        }
        if !self.styled
            && let Some(w) = Window::find(TITLE)
        {
            w.round_corners();
            self.styled = true;
        }
        self.show_widgets(&ui.ctx().clone());
        crate::manager::show(self, ui);
    }
}

fn background(shared: &Shared, ctx: &Context) {
    let mut speaker = Speaker::default();
    let mut checked = Instant::now();
    let mut saved = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let mut sound = None;
        for w in &shared.widgets {
            if !shared.widget_config(&w.manifest().id).enabled {
                continue;
            }
            let tick = w.tick(&shared.values(&**w));
            sound = sound.or(tick.sound);
            if tick.changed {
                shared.dirty.store(true, Relaxed);
                shared.repaint(ctx);
            }
        }
        speaker.set(sound);

        if checked.elapsed() > Duration::from_secs(2) {
            checked = Instant::now();
            let now = win::monitors();
            // Lúc máy ngủ hoặc khoá, danh sách có thể tạm rỗng.
            if !now.is_empty() && now != *lock(&shared.monitors) {
                *lock(&shared.monitors) = now;
                shared.relayout.store(true, Relaxed);
                shared.repaint(ctx);
            }
        }
        if saved.elapsed() > Duration::from_secs(1) {
            saved = Instant::now();
            shared.save();
        }
    }
}

// ---------------------------------------------------------------- cửa sổ widget

#[derive(Default)]
struct Placement {
    window: Option<Window>,
    blur: Option<bool>,
    raised: f64,
    /// Con trỏ và khung cửa sổ lúc bắt đầu kéo.
    drag: Option<((i32, i32), PxRect)>,
}

struct Host {
    shared: Arc<Shared>,
    widget: Arc<dyn Widget>,
    monitor: Monitor,
    title: String,
}

impl Host {
    fn show(&self, ui: &mut Ui, place: &mut Placement) {
        let ctx = ui.ctx().clone();
        let id = self.widget.manifest().id;
        let values = self.shared.values(&*self.widget);

        let first = place.window.is_none();
        if first {
            place.window = Window::find(&self.title);
            if let Some(w) = place.window {
                w.make_tool_window();
                w.round_corners();
            }
            // Chưa đúng chỗ, đúng cỡ thì khoan hiện.
            ui.multiply_opacity(0.0);
            ctx.request_repaint();
        }
        let blur = values.bool("window.blur");
        if let Some(w) = place.window
            && !first
            && place.blur != Some(blur)
        {
            w.set_blur(blur);
            place.blur = Some(blur);
        }

        glass(ui, values.f32("window.opacity"));
        let full = ui.max_rect();
        let drag = ui.interact(full, Id::unique("widget-drag"), Sense::DRAG);

        let mut cx = Cx { values: &values, preview: false, actions: Vec::new() };
        let size = self.widget.ui(ui, &mut cx);
        for action in cx.actions {
            match action {
                Action::OpenSettings => {
                    self.shared.open.store(true, Relaxed);
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
                Action::StateChanged => {
                    self.shared.dirty.store(true, Relaxed);
                    self.shared.repaint(&ctx);
                }
            }
        }

        let Some(window) = place.window else { return };
        let now = ui.input(|i| i.time);
        if now - place.raised > 2.0 {
            place.raised = now;
            window.raise_topmost();
        }

        let scale = ctx.pixels_per_point();
        let px = ((size.x * scale).ceil() as i32, (size.y * scale).ceil() as i32);
        let Some(actual) = window.rect() else { return };

        if drag.drag_started() && !values.bool("window.lock") {
            // Tính từ điểm nhấn, không phải từ lúc vượt ngưỡng kéo.
            place.drag = win::cursor().map(|c| (c, actual));
        }
        let wanted = if let Some((from, start)) = place.drag {
            let Some(cursor) = win::cursor() else { return };
            let moved = PxRect {
                x: start.x + cursor.0 - from.0,
                y: start.y + cursor.1 - from.1,
                w: px.0,
                h: px.1,
            };
            let target = self.target_monitor(&id, cursor);
            let rect =
                moved.snapped_to(target.work, (SNAP * scale) as i32).clamped_into(target.rect);
            if drag.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
                place.drag = None;
                self.drop_on(&ctx, &id, &target, rect);
            }
            rect
        } else {
            self.resting_rect(&id, px, scale)
        };
        if wanted != actual {
            window.set_rect(wanted);
            ctx.request_repaint();
        }
    }

    fn resting_rect(&self, id: &str, (w, h): (i32, i32), scale: f32) -> PxRect {
        let m = &self.monitor;
        let rect = match self.shared.widget_config(id).positions.get(&m.id) {
            Some((x, y)) => PxRect { x: m.rect.x + x, y: m.rect.y + y, w, h },
            None => {
                let margin = DEFAULT_MARGIN * scale;
                PxRect {
                    x: m.work.right() - w - margin.x as i32,
                    y: m.work.y + margin.y as i32,
                    w,
                    h,
                }
            }
        };
        rect.clamped_into(m.rect)
    }

    /// Màn hình dưới con trỏ, trừ khi ở đó đã có sẵn widget này.
    fn target_monitor(&self, id: &str, cursor: (i32, i32)) -> Monitor {
        let taken = self.shared.shown_on(id);
        self.shared
            .monitors()
            .into_iter()
            .find(|m| m.rect.contains(cursor) && !taken.contains(m))
            .unwrap_or_else(|| self.monitor.clone())
    }

    fn drop_on(&self, ctx: &Context, id: &str, target: &Monitor, rect: PxRect) {
        let mut shown: Vec<String> = self.shared.shown_on(id).into_iter().map(|m| m.id).collect();
        self.shared.edit(ctx, id, |c| {
            let at = (rect.x - target.rect.x, rect.y - target.rect.y);
            c.positions.insert(target.id.clone(), at);
            if target.id != self.monitor.id {
                shown.retain(|m| *m != self.monitor.id);
                shown.push(target.id.clone());
                c.monitors = shown;
            }
        });
    }
}

/// Nền kính và viền mảnh.
pub fn glass(ui: &Ui, opacity: f32) {
    let rect = ui.max_rect();
    let fill = theme::OBSIDIAN.gamma_multiply(opacity);
    ui.painter().rect(rect, theme::RADIUS, fill, theme::hairline(), StrokeKind::Inside);
}

/// Kích thước widget ở lần vẽ trước, dùng để căn giữa bản xem trước.
pub fn preview(ui: &mut Ui, shared: &Shared, w: &dyn Widget, area: eframe::egui::Rect) {
    let values = shared.values(w);
    let key = Id::unique(("preview-size", w.manifest().id));
    let size: Vec2 = ui.data(|d| d.get_temp(key)).unwrap_or(vec2(200.0, 80.0));
    let rect = eframe::egui::Rect::from_center_size(area.center(), size);
    let mut cx = Cx { values: &values, preview: true, actions: Vec::new() };
    // Ui con tách rời để không đẩy con trỏ bố cục của trang.
    let mut child = ui.new_child(eframe::egui::UiBuilder::new().max_rect(rect));
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    glass(&child, values.f32("window.opacity"));
    let next = w.ui(&mut child, &mut cx);
    if next != size {
        ui.data_mut(|d| d.insert_temp(key, next));
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(id: &str, primary: bool) -> Monitor {
        Monitor { id: id.into(), rect: PxRect::default(), work: PxRect::default(), primary }
    }

    fn pick(chosen: &[&str]) -> Vec<String> {
        let all = vec![monitor("A", true), monitor("B", false)];
        let chosen: Vec<String> = chosen.iter().map(|s| (*s).into()).collect();
        select_monitors(&chosen, all).into_iter().map(|m| m.id).collect()
    }

    #[test]
    fn chooses_monitors() {
        assert_eq!(pick(&[]), ["A"]);
        assert_eq!(pick(&["B"]), ["B"]);
        assert_eq!(pick(&["A", "B"]), ["A", "B"]);
        assert_eq!(pick(&["đã rút", "B"]), ["B"]);
        assert_eq!(pick(&["đã rút"]), ["A"]);
    }
}
