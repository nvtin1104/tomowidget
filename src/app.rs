//! Vòng đời app: cửa sổ quản lý (gốc), mỗi widget trên mỗi màn hình là một viewport con,
//! và một luồng nền lo báo giờ, âm thanh, màn hình, lưu cấu hình.

use crate::config::{self, Config, WidgetConfig};
use crate::i18n::{self, Lang};
use crate::menu::{self, Menu};
use crate::platform::{self as win, Instance, Monitor, PxRect, Window};
use crate::sound::Speaker;
use crate::theme::{self, Theme};
use crate::tray::{self, Command};
use crate::widget::{self, Action, Cx, Values, Widget};
use eframe::egui::{
    Context, Id, Sense, StrokeKind, Ui, UiBuilder, Vec2, ViewportBuilder, ViewportCommand,
    ViewportId, X11WindowType, pos2, vec2,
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

type Key = (String, String);
type Instances = HashMap<Key, Arc<dyn Widget>>;
pub struct Shared {
    instances: Mutex<Instances>,
    bounds: Mutex<HashMap<Key, (String, PxRect, bool)>>,
    pub focus: Mutex<Option<Key>>,
    /// Menu chuột phải đang mở trên desktop.
    menu: Mutex<Option<Menu>>,
    saving: Mutex<()>,
    config: Mutex<Config>,
    monitors: Mutex<Vec<Monitor>>,
    pub widgets: Vec<Arc<dyn Widget>>,
    path: PathBuf,
    dirty: AtomicBool,
    /// Danh sách viewport cần dựng lại, kể cả khi cửa sổ gốc đang ẩn.
    relayout: AtomicBool,
    redraw_widgets: AtomicBool,
    open: AtomicBool,
    quit: AtomicBool,
}

impl Shared {
    fn new(config: Config, path: PathBuf, monitors: Vec<Monitor>) -> Self {
        let widgets = widget::registry();
        Self {
            instances: Mutex::default(),
            bounds: Mutex::default(),
            focus: Mutex::default(),
            menu: Mutex::default(),
            saving: Mutex::default(),
            config: Mutex::new(config),
            monitors: Mutex::new(monitors),
            widgets,
            path,
            dirty: AtomicBool::new(false),
            relayout: AtomicBool::new(true),
            redraw_widgets: AtomicBool::new(true),
            open: AtomicBool::new(false),
            quit: AtomicBool::new(false),
        }
    }

    pub fn monitors(&self) -> Vec<Monitor> {
        lock(&self.monitors).clone()
    }

    pub fn widget_config(&self, id: &str) -> WidgetConfig {
        lock(&self.config).widgets.get(id).cloned().unwrap_or_default()
    }

    pub fn instance(&self, w: &dyn Widget, source: &str) -> Arc<dyn Widget> {
        let id = w.manifest().id;
        let source = if id == "clock" { "" } else { source };
        let mut instances = lock(&self.instances);
        instances
            .entry((id.clone(), source.to_owned()))
            .or_insert_with(|| {
                let copy = w.spawn();
                let group = self.widget_config(&id);
                if let Some(c) =
                    if id == "clock" { Some(&group.shared) } else { group.copies.get(source) }
                {
                    copy.load_state(&c.state);
                }
                copy
            })
            .clone()
    }
    pub fn values(&self, w: &dyn Widget, source: &str) -> Values {
        let cfg = lock(&self.config);
        let mut stored = Default::default();
        let mut name = String::new();
        if let Some(group) = cfg.widgets.get(&w.manifest().id) {
            stored = group.copies.get(source).map(|c| c.values.clone()).unwrap_or_default();
            stored.extend(group.shared.values.clone());
            name = group.copies.get(source).map(|c| c.name.clone()).unwrap_or_default();
        }
        let mut values = Values::resolve(&widget::all_settings(w), &stored);
        values.set("item.name", name);
        values
    }
    /// Sửa cấu hình của một widget, hẹn lưu và vẽ lại mọi cửa sổ.
    pub fn edit(&self, ctx: &Context, id: &str, f: impl FnOnce(&mut WidgetConfig)) {
        f(lock(&self.config).widgets.entry(id.to_owned()).or_default());
        self.dirty.store(true, Relaxed);
        self.relayout.store(true, Relaxed);
        self.repaint(ctx);
    }

    pub fn set_language(&self, ctx: &Context, lang: Lang) {
        i18n::set_lang(lang);
        lock(&self.config).language = lang.code().to_owned();
        self.dirty.store(true, Relaxed);
        self.relayout.store(true, Relaxed);
        self.repaint(ctx);
    }

    pub fn set_theme(&self, ctx: &Context, theme: Theme) {
        theme::set_current(theme);
        theme::install_colors(ctx);
        lock(&self.config).theme = theme.code().to_owned();
        self.dirty.store(true, Relaxed);
        self.repaint(ctx);
    }

    /// Lần mở đầu tiên, chưa bấm "Bắt đầu" ở màn hình chào.
    pub fn welcoming(&self) -> bool {
        !lock(&self.config).welcomed
    }

    pub fn finish_welcome(&self, ctx: &Context) {
        lock(&self.config).welcomed = true;
        self.dirty.store(true, Relaxed);
        self.repaint(ctx);
    }

    pub fn set_shared(&self, ctx: &Context, id: &str, key: &str, value: serde_json::Value) {
        self.edit(ctx, id, |c| {
            c.shared.values.insert(key.to_owned(), value);
        });
    }

    fn shown_on(&self, id: &str) -> Vec<(String, Monitor)> {
        let all = self.monitors();
        let main = all.iter().find(|m| m.primary).or(all.first());
        self.widget_config(id)
            .copies
            .into_iter()
            .filter(|(key, item)| item.visible && !self.blocked(id, key))
            .filter_map(|(key, item)| {
                let screen = all.iter().find(|m| m.id == item.screen).or(main)?;
                Some((key, screen.clone()))
            })
            .collect()
    }
    /// Mục còn phải thiết lập thì không hiện, và tự hiện khi xong.
    pub fn blocked(&self, id: &str, key: &str) -> bool {
        let w = self.widgets.iter().find(|w| w.manifest().id == id);
        w.is_some_and(|w| w.blocked(&self.values(&**w, key)))
    }
    pub fn set_copy(&self, ctx: &Context, id: &str, source: &str, on: bool) {
        self.edit(ctx, id, |c| {
            if let Some(item) = c.copies.get_mut(source) {
                item.visible = on
            }
        });
    }
    pub fn remove_item(&self, ctx: &Context, id: &str, key: &str) {
        let mut instances = lock(&self.instances);
        instances.remove(&(id.into(), key.into()));
        self.edit(ctx, id, |c| {
            c.copies.remove(key);
        });
    }
    /// Mục đang ẩn vẫn phải tick: ẩn widget không được làm mất báo giờ.
    fn tick_sources(&self, id: &str) -> Vec<String> {
        if id == "clock" {
            return vec![String::new()];
        }
        let copies = self.widget_config(id).copies.into_iter();
        // Các loại này chỉ đọc số liệu để vẽ, ẩn đi thì khỏi đọc.
        let idle = ["usage", "limits", "music", "share"].contains(&id);
        copies.filter(|(_, item)| item.visible || !idle).map(|(key, _)| key).collect()
    }
    pub fn state_changed(&self, ctx: &Context) {
        self.dirty.store(true, Relaxed);
        self.repaint(ctx);
    }
    pub fn menu(&self) -> MutexGuard<'_, Option<Menu>> {
        lock(&self.menu)
    }
    pub fn repaint(&self, ctx: &Context) {
        // request_repaint_of tạo viewport mặc định nếu ID chưa được đăng ký.
        // Chỉ cửa sổ gốc được lên lịch vẽ cho các widget sau khi đăng ký chúng.
        self.redraw_widgets.store(true, Relaxed);
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    fn save(&self) {
        let _guard = lock(&self.saving);
        if !self.dirty.swap(false, Relaxed) {
            return;
        }
        let config = {
            let instances = lock(&self.instances);
            let mut config = lock(&self.config);
            for ((id, source), w) in instances.iter() {
                if let Some(group) = config.widgets.get_mut(id) {
                    if id == "clock" {
                        group.shared.state = w.save_state();
                    } else if let Some(item) = group.copies.get_mut(source) {
                        item.state = w.save_state();
                    }
                }
            }
            config.clone()
        };
        if let Err(e) = config::save(&self.path, &config) {
            eprintln!("không lưu được {}: {e}", self.path.display());
            self.dirty.store(true, Relaxed);
        }
    }
}

fn viewport_id(widget: &str, key: &str) -> ViewportId {
    ViewportId::from_hash_of((widget, key))
}
pub struct App {
    pub shared: Arc<Shared>,
    pub manager: crate::manager::State,
    windows: HashMap<ViewportId, Arc<Mutex<Placement>>>,
    styled: bool,
    start_hidden: bool,
    tray: Option<tray_icon::TrayIcon>,
    /// Ngôn ngữ mà font và menu khay đang dùng.
    lang: Lang,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        instance: Instance,
        start_hidden: bool,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let path = config::path();
        let config = config::load(&path).inspect_err(|e| {
            win::report_config_error(&format!(
                "Không thể đọc hoặc sao lưu {}. Tệp gốc được giữ nguyên.\n{e}",
                path.display()
            ))
        })?;
        i18n::set_lang(Lang::from_code(&config.language));
        theme::set_current(Theme::from_code(&config.theme));
        theme::install(&cc.egui_ctx);
        let shared = Arc::new(Shared::new(config, path, win::monitors()));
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
            tray,
            lang: i18n::lang(),
        })
    }

    fn show_widgets(&mut self, ctx: &Context) {
        let mut alive = Vec::new();
        let mut visible = Vec::new();
        let redraw = self.shared.redraw_widgets.swap(false, Relaxed);
        for w in &self.shared.widgets {
            let id = w.manifest().id;
            for (source, m) in self.shared.shown_on(&id) {
                alive.push((id.clone(), source.clone()));
                let viewport = viewport_id(&id, &source);
                visible.push(viewport);
                let placement = self.windows.entry(viewport).or_default().clone();
                if !cfg!(windows) && lock(&placement).window.is_none() {
                    let draw = ViewportCommand::RequestPaintWhileHidden;
                    ctx.send_viewport_cmd_to(viewport, draw);
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
                let title = format!("{TITLE} · {id} · {source}");
                let builder = ViewportBuilder::default()
                    .with_title(title.clone())
                    .with_inner_size([200.0, 80.0])
                    .with_decorations(false)
                    .with_transparent(true)
                    .with_resizable(false)
                    .with_always_on_top()
                    .with_taskbar(false)
                    .with_active(false)
                    .with_window_type(X11WindowType::Utility)
                    // Trên X11, cửa sổ hiện ra trước khi đặt cờ sẽ giành mất tiêu điểm.
                    .with_visible(cfg!(windows));
                let host = Host {
                    shared: self.shared.clone(),
                    widget: self.shared.instance(&**w, &source),
                    source: source.clone(),
                    monitor: m,
                    title,
                };
                ctx.show_viewport_deferred(viewport, builder, move |ui, _| {
                    host.show(ui, &mut lock(&placement));
                });
                if redraw {
                    ctx.request_repaint_of(viewport);
                }
            }
        }
        menu::show(&self.shared, ctx);
        lock(&self.shared.bounds).retain(|k, _| alive.contains(k));
        self.windows.retain(|k, _| visible.contains(k));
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
            // Không có khay thì ẩn hẳn sẽ mất lối quay lại.
            root(if win::has_tray() {
                ViewportCommand::Visible(false)
            } else {
                ViewportCommand::Minimized(true)
            });
        }
        if self.shared.open.swap(false, Relaxed) {
            let window = Window::find(TITLE);
            if window.is_none_or(|w| !w.is_visible()) {
                root(ViewportCommand::Visible(true));
            }
            if ctx.input(|i| i.viewport().minimized == Some(true)) {
                root(ViewportCommand::Minimized(false));
            }
            if !ctx.input(|i| i.focused) {
                root(ViewportCommand::Focus);
            }
            ctx.request_repaint_of(ViewportId::ROOT);
        }
        if self.shared.relayout.swap(false, Relaxed) {
            root(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        if self.lang != i18n::lang() {
            self.lang = i18n::lang();
            theme::install_fonts(ui.ctx());
            if let (Some(tray), Ok(menu)) = (&self.tray, tray::menu()) {
                tray.set_menu(Some(Box::new(menu)));
            }
        }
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
        crate::manager::show(self, ui);
        self.show_widgets(&ui.ctx().clone());
    }
}

fn background(shared: &Shared, ctx: &Context) {
    let mut speakers = HashMap::<Key, Speaker>::new();
    let mut checked = Instant::now();
    let mut saved = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let mut playing = Vec::new();
        for w in &shared.widgets {
            for source in shared.tick_sources(&w.manifest().id) {
                let copy = shared.instance(&**w, &source);
                let tick = copy.tick(&shared.values(&*copy, &source));
                if tick.sound.is_some() {
                    let key = (w.manifest().id, source);
                    speakers.entry(key.clone()).or_default().set(tick.sound);
                    playing.push(key);
                }
                if tick.changed {
                    shared.dirty.store(true, Relaxed);
                    shared.repaint(ctx);
                }
            }
        }
        speakers.retain(|k, _| playing.contains(k));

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
    /// Đang làm mờ hay không, cùng góc bo đã báo cho hệ thống.
    blur: Option<(bool, f32)>,
    editing: bool,
    /// Chuột đang ở chỗ trống phía trên khung nên được bấm xuyên qua.
    through: bool,

    source: String,

    drag: Option<((i32, i32), PxRect)>,
    /// Chỗ đã xin hệ thống lần cuối và lúc bắt đầu xin.
    asked: Option<(PxRect, Instant)>,
}

impl Placement {
    /// Trên X11, trình quản lý cửa sổ có quyền từ chối chỗ được xin; xin mãi thì chỉ tốn CPU.
    fn refused(&mut self, wanted: PxRect) -> bool {
        let since = match self.asked {
            Some((rect, since)) if rect == wanted => since,
            _ => Instant::now(),
        };
        self.asked = Some((wanted, since));
        !cfg!(windows) && since.elapsed() > Duration::from_secs(1)
    }
}

struct Host {
    source: String,
    shared: Arc<Shared>,
    widget: Arc<dyn Widget>,
    monitor: Monitor,
    title: String,
}

impl Host {
    fn show(&self, ui: &mut Ui, place: &mut Placement) {
        let ctx = ui.ctx().clone();
        let id = self.widget.manifest().id;
        let values = self.shared.values(&*self.widget, &self.source);

        if place.source != self.source {
            place.source.clone_from(&self.source);
            place.drag = None;
        }
        let first = place.window.is_none();
        if first {
            place.window = Window::find(&self.title);
            if let Some(w) = place.window {
                w.make_tool_window();
                w.remove_frame();
                if !cfg!(windows) {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                }
            }
            // Chưa đúng chỗ, đúng cỡ thì khoan hiện.
            ui.multiply_opacity(0.0);
            ctx.request_repaint();
        }
        let scale = ctx.pixels_per_point();
        // Tròn pixel để khung không lệch khỏi vị trí đã lưu.
        let head = (self.widget.headroom(&values) * scale).ceil() as i32;
        let extra = (self.widget.extra_space(&values) * scale).ceil();
        // Windows làm mờ cả cửa sổ, nên dải trong suốt phía trên khung sẽ hiện thành ô mờ.
        let blur = (values.bool("window.blur") && head == 0, values.f32("window.radius"));
        if let Some(w) = place.window
            && !first
            && place.blur != Some(blur)
        {
            let (on, radius) = blur;
            // Không làm mờ thì phần ngoài góc bo vốn trong suốt, hệ thống khỏi cắt.
            let fits = w.set_corners(if on { radius } else { 0. });
            w.set_blur(on && fits);
            place.blur = Some(blur);
        }

        let full = ui.max_rect();
        let drag = ui.interact(full, Id::unique("widget-drag"), Sense::DRAG);

        // Vị trí chuột trên cả màn hình, để mắt của khung nhìn theo được.
        let pointer = place
            .window
            .and_then(Window::rect)
            .zip(win::cursor())
            .map(|(r, (x, y))| pos2((x - r.x) as f32, (y - r.y) as f32) / scale);
        let mut cx = Cx {
            editing: false,
            values: &values,
            preview: false,
            hit: Vec::new(),
            pointer,
            actions: Vec::new(),
        };
        let mut panel = full;
        panel.min.y = (full.top() + head as f32 / scale).min(full.bottom());
        panel.max = (panel.max - extra / scale).max(panel.min);
        let mut inner = ui.new_child(UiBuilder::new().max_rect(panel));
        if !self.widget.custom_backdrop(&values) {
            glass(&inner, &values);
        }
        let size = theme::with(values.palette(), || self.widget.ui(&mut inner, &mut cx));
        let hit = cx.hit;
        for action in cx.actions {
            match action {
                Action::OpenSettings => {
                    *lock(&self.shared.focus) = Some((id.clone(), self.source.clone()));
                    self.shared.open.store(true, Relaxed);
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
                Action::StateChanged => {
                    self.shared.state_changed(&ctx);
                }
                Action::SetShared(key, value) => {
                    self.shared.set_shared(&ctx, &id, key, value);
                }
                Action::DragFiles(paths, done) => match place.window {
                    Some(window) => window.drag_files(&paths, done),
                    None => done(),
                },
            }
        }

        if !cx.editing && ui.input(|i| i.pointer.secondary_clicked()) {
            *self.shared.menu() = Menu::open(&id, &self.source);
            self.shared.repaint(&ctx);
        }

        let Some(window) = place.window else { return };
        if place.editing != cx.editing {
            window.allow_keyboard(cx.editing);
            place.editing = cx.editing;
        }

        let px = (
            (size.x * scale).ceil() as i32 + extra.x as i32,
            (size.y * scale).ceil() as i32 + head + extra.y as i32,
        );
        let Some(actual) = window.rect() else { return };
        let through = place.drag.is_none()
            && win::cursor().is_some_and(|(x, y)| {
                let at = pos2((x - actual.x) as f32, (y - actual.y) as f32) / scale;
                actual.contains((x, y))
                    && !panel.contains(at)
                    && !hit.iter().any(|r| r.contains(at))
            });
        if place.through != through {
            window.click_through(through);
            place.through = through;
        }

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
            let target = self
                .shared
                .monitors()
                .into_iter()
                .find(|m| m.rect.contains(cursor))
                .unwrap_or_else(|| self.monitor.clone());
            let rect =
                moved.snapped_to(target.work, (SNAP * scale) as i32).clamped_into(target.rect);
            if drag.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
                place.drag = None;
                // Lưu vị trí của khung, để bật tắt nhân vật không làm nó xê dịch.
                let at = (rect.x - target.rect.x, rect.y + head - target.rect.y);
                self.shared.edit(&ctx, &id, |c| {
                    if let Some(item) = c.copies.get_mut(&self.source) {
                        item.screen = target.id.clone();
                        item.position = Some(at);
                    }
                });
            }
            rect
        } else {
            self.resting_rect(&id, px, head, scale)
        };
        let pinned = self
            .shared
            .widget_config(&id)
            .copies
            .get(&self.source)
            .is_some_and(|c| c.screen == self.monitor.id && c.position.is_some());
        let previous = lock(&self.shared.bounds)
            .insert((id, self.source.clone()), (self.monitor.id.clone(), wanted, pinned));
        // Đổi cỡ hoặc chỗ thì các mục chưa ghim phải xếp lại; đang kéo thì đợi thả ra.
        let still = place.drag.is_none();
        if previous.as_ref().is_none_or(|(target, rect, was_pinned)| {
            *target != self.monitor.id || pinned != *was_pinned || (still && *rect != wanted)
        }) {
            self.shared.repaint(&ctx);
        }
        if wanted == actual {
            place.asked = None;
        } else if !place.refused(wanted) {
            window.set_rect(wanted);
            ctx.request_repaint();
        }
    }

    fn resting_rect(&self, id: &str, (w, h): (i32, i32), head: i32, scale: f32) -> PxRect {
        let m = &self.monitor;
        let item = self.shared.widget_config(id);
        let item = item.copies.get(&self.source);
        let home = item.is_some_and(|c| c.screen == m.id);
        let position = item.filter(|_| home).and_then(|c| c.position);
        let rect = match position {
            Some((x, y)) => PxRect { x: m.rect.x + x, y: m.rect.y + y - head, w, h },
            None => {
                let margin = DEFAULT_MARGIN * scale;
                PxRect {
                    x: m.work.right() - w - margin.x as i32,
                    y: m.work.y + margin.y as i32 - head,
                    w,
                    h,
                }
            }
        };
        if position.is_some() {
            return rect.clamped_into(m.rect);
        }
        // Ưu tiên bản tại chỗ, sau đó đến các bản tạm theo thứ tự cố định.
        let key = (id.to_owned(), self.source.clone());
        let bounds = lock(&self.shared.bounds);
        let occupied: Vec<_> = bounds
            .iter()
            .filter(|(k, (target, _, pinned))| {
                **k != key && target == &m.id && (*pinned || *k < &key)
            })
            .map(|(_, (_, r, _))| *r)
            .collect();
        free_rect(rect, m.work, &occupied)
    }
}

fn free_rect(rect: PxRect, work: PxRect, occupied: &[PxRect]) -> PxRect {
    let base = rect.clamped_into(work);
    let mut xs = vec![base.x, work.x];
    let mut ys = vec![base.y, work.y];
    for r in occupied {
        xs.extend([r.x - base.w - 10, r.right() + 10]);
        ys.extend([r.bottom() + 10, r.y - base.h - 10]);
    }
    for x in xs {
        for &y in &ys {
            let candidate = PxRect { x, y, ..base }.clamped_into(work);
            if occupied.iter().all(|r| {
                candidate.right() <= r.x
                    || candidate.x >= r.right()
                    || candidate.bottom() <= r.y
                    || candidate.y >= r.bottom()
            }) {
                return candidate;
            }
        }
    }
    base
}

fn glass(ui: &Ui, v: &Values) {
    let fill = v.color("window.background").gamma_multiply(v.f32("window.opacity"));
    let line = crate::widget::border(ui.ctx(), v);
    // Vẽ nền riêng: vẽ chung thì egui thu nền vào trong viền, để hậu cảnh lộ qua viền mờ.
    let (full, radius) = (ui.max_rect(), v.f32("window.radius"));
    ui.painter().rect_filled(full, radius, fill);
    ui.painter().rect_stroke(full, radius, line, StrokeKind::Inside);
}

/// Kích thước widget ở lần vẽ trước, dùng để căn giữa bản xem trước.
pub fn preview(ui: &mut Ui, values: &Values, w: &dyn Widget, area: eframe::egui::Rect) {
    let key = ui.scope_id().with("preview-size");
    let mut values = values.clone();
    let footer = if values.bool("alarms") { 26. } else { 0. };
    let fit = match w.natural_size(ui, &values) {
        Some(size) => ((area.height() - 14. - footer) / size.y).min((area.width() - 28.) / size.x),
        None => (area.width() - 28.) / 226.,
    };
    values.limit_scale(fit);
    let values = &values;
    let size: Vec2 = ui.data(|d| d.get_temp(key)).unwrap_or(vec2(200.0, 80.0));
    let head = vec2(0., w.headroom(values));
    let rect = eframe::egui::Rect::from_center_size(
        area.center() + (head - w.extra_space(values)) / 2.,
        size,
    );
    let mut cx = Cx {
        editing: false,
        values,
        preview: true,
        hit: Vec::new(),
        pointer: None,
        actions: Vec::new(),
    };
    // Ui con tách rời để không đẩy con trỏ bố cục của trang.
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    if !w.custom_backdrop(values) {
        glass(&child, values);
    }
    cx.pointer = ui.input(|i| i.pointer.latest_pos());
    let next = theme::with(values.palette(), || w.ui(&mut child, &mut cx));
    // Vị trí khung phụ thuộc cỡ, nên sai số làm tròn có thể khiến hai lần vẽ không bao giờ bằng nhau.
    if (next - size).abs().max_elem() > 0.01 {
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

    #[test]
    fn avoids_overlap() {
        let work = PxRect { x: 0, y: 0, w: 1000, h: 900 };
        let a = PxRect { x: 700, y: 20, w: 200, h: 80 };
        let b = free_rect(a, work, &[a]);
        assert!(b.y >= a.bottom());
    }

    #[test]
    fn a_character_does_not_move_the_panel() {
        let ctx = Context::default();
        let work = PxRect { x: 0, y: 0, w: 1000, h: 900 };
        let screen = Monitor { rect: work, work, ..monitor("A", true) };
        let shared = Arc::new(Shared::new(Config::default(), PathBuf::new(), vec![screen.clone()]));
        let widget = shared.widgets[1].clone();
        let mut source = String::new();
        shared.edit(&ctx, "countdown", |c| {
            let position = Some((300, 200));
            let item = config::CopyConfig { screen: "A".into(), position, ..Default::default() };
            source = c.add(item, "Đếm ngược");
        });
        let host = Host { shared, widget, source, monitor: screen, title: String::new() };
        let place = |head| host.resting_rect("countdown", (172, 66 + head), head, 1.);
        assert_eq!((place(0).y, place(50).y + 50), (200, 200));
        assert_eq!(place(0).bottom(), place(50).bottom());
        // Sát mép trên thì đẩy khung xuống vừa đủ thấy nhân vật.
        assert_eq!(place(250).y, 0);
    }

    #[test]
    fn shared_alarms_run_once_without_windows_and_survive_deletion() {
        use crate::widget::clock::engine::{Alarm, Now};
        let ctx = Context::default();
        let path = std::env::temp_dir().join(format!("tomo-global-{}.json", std::process::id()));
        let shared = Shared::new(Config::default(), path.clone(), vec![monitor("A", true)]);
        let w = &*shared.widgets[0];
        let mut key = String::new();
        shared.edit(&ctx, "clock", |c| key = c.add(Default::default(), "Đồng hồ"));
        let clock = shared.instance(w, &key);
        assert!(Arc::ptr_eq(&clock, &shared.instance(w, "other")));
        let now = Now::read();
        let mut alarm = Alarm::new(7, 15, [true; 7], "Dậy", now);
        alarm.next = Some(now.local);
        clock.load_state(&serde_json::json!({"alarms":[alarm]}));
        shared.remove_item(&ctx, "clock", &key);
        assert!(shared.shown_on("clock").is_empty());
        assert_eq!(shared.tick_sources("clock"), [""]);
        let tick = shared.instance(w, "").tick(&shared.values(w, ""));
        assert!(tick.changed && tick.sound.is_some());
        shared.save();
        let cfg = config::load(&path).unwrap();
        assert!(cfg.widgets["clock"].copies.is_empty());
        assert_eq!(cfg.widgets["clock"].shared.state["ringing"][0]["label"], "Dậy");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn items_keep_independent_state_across_moves_and_restart() {
        let ctx = Context::default();
        let path = std::env::temp_dir().join(format!("tomo-list-{}.json", std::process::id()));
        let screens = vec![monitor("A", true), monitor("B", false)];
        let shared = Shared::new(Config::default(), path.clone(), screens.clone());
        let w = &*shared.widgets[2];
        let mut keys = vec![];
        shared.edit(&ctx, "timer", |c| {
            for _ in 0..2 {
                keys.push(c.add(
                    config::CopyConfig { visible: true, screen: "A".into(), ..Default::default() },
                    "Đếm giờ",
                ));
            }
        });
        let [a, b] = keys.as_slice() else { panic!() };
        assert_eq!(shared.shown_on("timer").len(), 2);
        shared
            .instance(w, a)
            .load_state(&serde_json::json!({"stopwatch":{"started":1,"accumulated":3}}));
        let state = shared.instance(w, a).save_state();
        assert_ne!(state, shared.instance(w, b).save_state());
        shared.edit(&ctx, "timer", |c| c.copies.get_mut(a).unwrap().screen = "B".into());
        lock(&shared.monitors).pop();
        assert_eq!(shared.shown_on("timer")[0].1.id, "A");
        shared.remove_item(&ctx, "timer", b);
        shared.save();
        let next = Shared::new(config::load(&path).unwrap(), path.clone(), screens);
        assert_eq!(next.shown_on("timer").len(), 1);
        assert_eq!(next.shown_on("timer")[0].1.id, "B");
        assert_eq!(next.instance(w, a).save_state(), state);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn hidden_items_still_ring() {
        let ctx = Context::default();
        let shared = Shared::new(Config::default(), PathBuf::new(), vec![monitor("A", true)]);
        let w = &*shared.widgets[1];
        let mut key = String::new();
        shared.edit(&ctx, "countdown", |c| key = c.add(Default::default(), "Đếm ngược"));
        shared
            .instance(w, &key)
            .load_state(&serde_json::json!({"countdowns":[{"name":"A","start":"2026-01-01T00:00:00","target":"2026-01-01T00:01:00"}]}));
        assert!(shared.shown_on("countdown").is_empty());
        assert_eq!(shared.tick_sources("countdown"), [key.clone()]);
        let tick = shared.instance(w, &key).tick(&shared.values(w, &key));
        assert!(tick.changed);
    }

    #[test]
    fn language_switches_everything_and_is_saved() {
        let ctx = Context::default();
        let mut config = Config::default();
        config.widgets.entry("clock".into()).or_default().add(Default::default(), "Đồng hồ");
        let mut app = App {
            shared: Arc::new(Shared::new(config, PathBuf::new(), vec![monitor("A", true)])),
            manager: Default::default(),
            windows: Default::default(),
            styled: false,
            start_hidden: false,
            tray: None,
            lang: Lang::Vi,
        };
        for lang in Lang::ALL {
            app.shared.set_language(&ctx, lang);
            theme::install(&ctx);
            let mut texts = Vec::new();
            for _ in 0..2 {
                let mut frame =
                    ctx.run_ui(Default::default(), |ui| crate::manager::show(&mut app, ui));
                frame.textures_delta.clear();
                texts = frame
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        eframe::egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                        _ => None,
                    })
                    .collect();
            }
            for expected in [i18n::t("Cài đặt").to_owned(), i18n::name("Đồng hồ 1")] {
                assert!(texts.contains(&expected), "{lang:?}: {expected} {texts:?}");
            }
            assert_eq!(lock(&app.shared.config).language, lang.code());
            // Không có font thì chữ thành ô vuông.
            let font = eframe::egui::FontId::proportional(13.);
            let installed = match lang {
                Lang::Zh => win::font(win::Font::Zh(false)).is_some(),
                Lang::Ko => win::font(win::Font::Ko(false)).is_some(),
                Lang::Ja => win::font(win::Font::Ja(false)).is_some(),
                _ => true,
            };
            let drawn = ctx.fonts_mut(|f| f.has_glyphs(&font, lang.native_name()));
            assert!(drawn || !installed, "{lang:?}");
        }
    }

    #[test]
    fn first_launch_asks_for_language_and_theme() {
        use eframe::egui::{Event, PointerButton, Pos2, RawInput, Rect, Shape};
        let ctx = Context::default();
        theme::install(&ctx);
        let path = std::env::temp_dir().join(format!("tomo-welcome-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let config = config::load(&path).unwrap();
        let mut app = App {
            shared: Arc::new(Shared::new(config, path.clone(), vec![monitor("A", true)])),
            manager: Default::default(),
            windows: Default::default(),
            styled: false,
            start_hidden: false,
            tray: None,
            lang: Lang::Vi,
        };
        let shared = app.shared.clone();
        // Cỡ cửa sổ nhỏ nhất: nút bắt đầu vẫn phải thấy được.
        let mut draw = |events| {
            let input = RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(760., 480.))),
                ..Default::default()
            };
            let mut frame = ctx.run_ui(input, |ui| crate::manager::show(&mut app, ui));
            frame.textures_delta.clear();
            let texts = frame.shapes.iter().filter_map(|s| match &s.shape {
                Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
                _ => None,
            });
            texts.collect::<Vec<_>>()
        };
        let mut click = |name: &str| {
            draw(vec![]);
            let texts = draw(vec![]);
            let found = texts.iter().find(|(t, _)| t == name);
            let pos = found.unwrap_or_else(|| panic!("Thiếu {name}: {texts:?}")).1.center();
            assert!(pos.y < 480., "{name}");
            for pressed in [true, false] {
                let (button, modifiers) = (PointerButton::Primary, Default::default());
                draw(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton { pos, button, pressed, modifiers },
                ]);
            }
            draw(vec![]);
            draw(vec![]).into_iter().map(|(t, _)| t).collect::<Vec<_>>()
        };
        let texts = click("Tím xanh");
        assert_eq!(theme::current(), Theme::Indigo);
        assert!(!texts.iter().any(|t| t == "Thêm widget"));
        assert!(click("English").contains(&"Welcome to TomoWidget".to_owned()));
        // Chưa bấm bắt đầu mà tắt thì lần sau vẫn hỏi, với các lựa chọn đã bấm.
        shared.save();
        let saved = config::load(&path).unwrap();
        assert_eq!((saved.welcomed, saved.theme.as_str()), (false, "indigo"));
        let texts = click("Get started");
        assert!(texts.contains(&"Add widget".to_owned()), "{texts:?}");
        shared.save();
        assert!(config::load(&path).unwrap().welcomed);

        // Đổi tiếp trong Cài đặt.
        assert!(click("Settings").contains(&"Color theme".to_owned()));
        click("Graphite");
        assert_eq!(theme::current(), Theme::Graphite);
        assert_eq!(lock(&shared.config).theme, "graphite");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn sidebar_adds_groups_and_removes_items() {
        use eframe::egui::{Event, PointerButton, Pos2, RawInput, Rect, Shape};
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = App {
            shared: Arc::new(Shared::new(
                Config::default(),
                PathBuf::new(),
                vec![monitor("A", true)],
            )),
            manager: Default::default(),
            windows: Default::default(),
            styled: false,
            start_hidden: false,
            tray: None,
            lang: Lang::Vi,
        };
        let mut draw = |events| {
            let mut frame = ctx.run_ui(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(760., 900.))),
                    ..Default::default()
                },
                |ui| crate::manager::show(&mut app, ui),
            );
            frame.textures_delta.clear();
            frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Text(t) => {
                        Some((t.galley.text().to_owned(), t.visual_bounding_rect().center()))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        // Danh sách trống thì mở thẳng trang Thêm widget.
        draw(vec![]);
        assert!(draw(vec![]).iter().any(|(t, _)| t == "Chưa có widget"));
        // Xóa mục đang mở thì quay về đồng hồ.
        for (click, expected) in [
            ("Đồng hồ", "Mặt đồng hồ"),
            ("Cài đặt", crate::manager::AUTOSTART),
            ("Báo thức", "Chưa có báo thức"),
            ("Đồng hồ 1", "Mặt đồng hồ"),
            ("Thêm widget", "Chọn loại bạn muốn đặt lên desktop."),
            ("Đếm ngược", "Theo thời lượng"),
            ("Xóa", "Xác nhận xóa"),
            ("Xác nhận xóa", "Mặt đồng hồ"),
            ("Thêm widget", "Biểu đồ token theo ngày của Claude Code, Codex và Antigravity."),
            ("Token AI", "Công cụ"),
            ("Antigravity", "Token AI 1"),
            (
                "Thêm widget",
                "Theo dõi hạn mức 5 giờ và tuần của Claude Code, Codex và Antigravity.",
            ),
            ("Hạn mức AI", "Cần thiết lập"),
            ("Codex", "Công cụ"),
        ] {
            draw(vec![]);
            let pos = draw(vec![])
                .into_iter()
                .find(|(t, _)| t == click)
                .unwrap_or_else(|| panic!("Thiếu nút {click}"))
                .1;
            for pressed in [true, false] {
                draw(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
            draw(vec![]);
            let texts = draw(vec![]);
            assert!(texts.iter().any(|(t, _)| t == expected), "{click}: {texts:?}");
        }
        assert_eq!(app.shared.widget_config("clock").copies.len(), 1);
        assert!(app.shared.widget_config("countdown").copies.is_empty());
        let usage = app.shared.widget_config("usage").copies;
        assert_eq!(usage["item-00000001"].values["tool"], "antigravity");

        // Tắt báo thức thì tab biến mất và trang đang mở không bị trống.
        app.shared.edit(&ctx, "clock", |c| {
            c.shared.values.insert("alarms".into(), false.into());
        });
        let mut frame = ctx.run_ui(Default::default(), |ui| crate::manager::show(&mut app, ui));
        frame.textures_delta.clear();
        assert!(
            !frame
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Báo thức"))
        );
    }

    #[test]
    fn repaint_does_not_create_windows_for_disabled_widgets() {
        let ctx = Context::default();
        ctx.set_embed_viewports(false);
        let shared = Shared::new(Config::default(), PathBuf::new(), vec![monitor("A", true)]);
        let clock = ViewportId::from_hash_of("clock-test");
        let mut root = ctx.run_ui(Default::default(), |_| {
            ctx.show_viewport_deferred(
                clock,
                ViewportBuilder::default().with_title("clock"),
                |_, _| {},
            )
        });
        root.textures_delta.clear();
        let mut input = eframe::egui::RawInput { viewport_id: clock, ..Default::default() };
        input.viewports.insert(clock, Default::default());
        let mut output = ctx.run_ui(input, |_| shared.repaint(&ctx));
        output.textures_delta.clear();
        assert_eq!(output.viewport_output.len(), 2, "Chỉ có cửa sổ quản lý và một widget");
    }
    #[test]
    fn switching_screens_reuses_the_widget_window() {
        let ctx = Context::default();
        ctx.set_embed_viewports(false);
        let mut app = App {
            shared: Arc::new(Shared::new(
                Config::default(),
                PathBuf::new(),
                vec![monitor("A", true), monitor("B", false)],
            )),
            manager: Default::default(),
            windows: Default::default(),
            styled: false,
            start_hidden: false,
            tray: None,
            lang: Lang::Vi,
        };
        let mut key = String::new();
        app.shared.edit(&ctx, "clock", |c| {
            key = c.add(config::CopyConfig { visible: true, ..Default::default() }, "Đồng hồ")
        });
        let primary = viewport_id("clock", &key);
        let mut previous = None;
        for screen in ["A", "B", "A"] {
            app.shared
                .edit(&ctx, "clock", |c| c.copies.get_mut(&key).unwrap().screen = screen.into());
            let mut frame = ctx.run_ui(Default::default(), |_| app.show_widgets(&ctx));
            frame.textures_delta.clear();
            assert_eq!(frame.viewport_output.len(), 2);
            let current = &app.windows[&primary];
            if let Some(old) = &previous {
                assert!(Arc::ptr_eq(old, current));
            }
            previous = Some(current.clone());
            assert_eq!(app.shared.shown_on("clock")[0].1.id, screen);
        }
    }
    #[test]
    fn starting_a_hidden_countdown_shows_it() {
        use eframe::egui::{Event, PointerButton, Pos2, RawInput, Rect, Shape};
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = App {
            shared: Arc::new(Shared::new(
                Config::default(),
                PathBuf::new(),
                vec![monitor("A", true)],
            )),
            manager: Default::default(),
            windows: Default::default(),
            styled: false,
            start_hidden: false,
            tray: None,
            lang: Lang::Vi,
        };
        app.shared.edit(&ctx, "countdown", |c| {
            c.copies.entry("A".into()).or_default();
        });
        *lock(&app.shared.focus) = Some(("countdown".into(), "A".into()));
        let mut draw = |events| {
            let mut frame = ctx.run_ui(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(940., 950.))),
                    ..Default::default()
                },
                |ui| crate::manager::show(&mut app, ui),
            );
            frame.textures_delta.clear();
            frame.shapes
        };
        for (name, expected) in
            [("Bắt đầu", true), ("Tạm dừng", true), ("Tiếp tục", true), ("Đặt lại", true)]
        {
            draw(vec![]);
            let shapes = draw(vec![]);
            let pos = shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == name => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Thiếu nút {name}"));
            for pressed in [true, false] {
                draw(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
            let shapes = draw(vec![]);
            assert!(shapes.iter().any(|s|matches!(&s.shape,Shape::Text(t) if t.galley.text()==if expected{"Đang hoạt động"}else{"Đã ẩn"})),"{name}");
        }
    }

    #[test]
    fn limits_stay_off_until_set_up() {
        use eframe::egui::{Event, PointerButton, Pos2, RawInput, Rect, Shape};
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = App {
            shared: Arc::new(Shared::new(
                Config::default(),
                PathBuf::new(),
                vec![monitor("A", true)],
            )),
            manager: Default::default(),
            windows: Default::default(),
            styled: false,
            start_hidden: false,
            tray: None,
            lang: Lang::Vi,
        };
        let shared = app.shared.clone();
        let mut key = String::new();
        shared.edit(&ctx, "limits", |c| {
            key = c.add(config::CopyConfig { visible: true, ..Default::default() }, "Hạn mức AI")
        });
        *lock(&shared.focus) = Some(("limits".into(), key.clone()));
        let mut draw = |events| {
            let mut frame = ctx.run_ui(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(860., 1600.))),
                    ..Default::default()
                },
                |ui| crate::manager::show(&mut app, ui),
            );
            frame.textures_delta.clear();
            let shapes = frame.shapes.iter().filter_map(|s| match &s.shape {
                Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
                _ => None,
            });
            shapes.collect::<Vec<_>>()
        };
        for (tool, command) in [
            ("claude", Some(widget::usage::setup::INSTALL[1])),
            ("antigravity", Some(widget::usage::setup::INSTALL[2])),
            // Codex không cần CLI, và trong test thì chưa đọc gì nên chưa thể nói là thiếu.
            ("codex", None),
        ] {
            shared.edit(&ctx, "limits", |c| {
                c.copies.get_mut(&key).unwrap().values.insert("tool".into(), tool.into());
            });
            draw(vec![]);
            let texts = draw(vec![]);
            let find = |name: &str| texts.iter().find(|(t, _)| t == name).map(|(_, r)| *r);
            assert_eq!(find("Cần thiết lập").is_some(), command.is_some(), "{tool}");
            if let Some(command) = command {
                assert!(find(command).is_some(), "{tool}: {texts:?}");
            }
            assert_eq!(shared.shown_on("limits").is_empty(), command.is_some());

            // Các mục bên dưới phần thiết lập cũng chưa chỉnh được.
            let pos = find("Hai vạch").unwrap().center();
            for pressed in [true, false] {
                let (button, modifiers) = (PointerButton::Primary, Default::default());
                draw(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton { pos, button, pressed, modifiers },
                ]);
            }
            let changed = shared.widget_config("limits").copies[&key].values.contains_key("style");
            assert_eq!(changed, command.is_none(), "{tool}");
        }
    }

    #[test]
    fn one_ready_app_is_enough_for_a_widget_with_many() {
        use eframe::egui::{Event, PointerButton, Pos2, RawInput, Rect, Shape};
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = App {
            shared: Arc::new(Shared::new(
                Config::default(),
                PathBuf::new(),
                vec![monitor("A", true)],
            )),
            manager: Default::default(),
            windows: Default::default(),
            styled: false,
            start_hidden: false,
            tray: None,
            lang: Lang::Vi,
        };
        let shared = app.shared.clone();
        let mut key = String::new();
        shared.edit(&ctx, "limits", |c| {
            key = c.add(config::CopyConfig { visible: true, ..Default::default() }, "Hạn mức AI")
        });
        *lock(&shared.focus) = Some(("limits".into(), key.clone()));
        let mut draw = |events| {
            let mut frame = ctx.run_ui(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(860., 1900.))),
                    ..Default::default()
                },
                |ui| crate::manager::show(&mut app, ui),
            );
            frame.textures_delta.clear();
            let shapes = frame.shapes.iter().filter_map(|s| match &s.shape {
                Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
                _ => None,
            });
            shapes.collect::<Vec<_>>()
        };
        // Bấm vào chữ nằm ngang hàng với `beside`, vì tên app còn có ở khung xem trước.
        let mut click = |name: &str, beside: &str| {
            draw(vec![]);
            let texts = draw(vec![]);
            let y = texts.iter().find(|(t, _)| t == beside).unwrap().1.center().y;
            let near = |r: &Rect| (r.center().y - y).abs() < 6.;
            let pos = texts.iter().find(|(t, r)| t == name && near(r)).unwrap().1.center();
            for pressed in [true, false] {
                let (button, modifiers) = (PointerButton::Primary, Default::default());
                draw(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton { pos, button, pressed, modifiers },
                ]);
            }
            draw(vec![]);
            draw(vec![]).into_iter().map(|(t, _)| t).collect::<Vec<_>>()
        };
        // Trong test chỉ Codex sẵn sàng. Hai app kia có hướng dẫn riêng mà không chặn widget.
        let steps = ["Thiết lập Claude Code", "Thiết lập Antigravity"];
        let shows = |texts: &[String], name: &str| texts.iter().any(|t| t == name);
        let texts = click("Nhiều app", "Công cụ");
        assert!(steps.iter().all(|s| shows(&texts, s)), "{texts:?}");
        assert!(!shows(&texts, "Cần thiết lập") && !shows(&texts, "Thiết lập Codex"));
        assert_eq!(shared.shown_on("limits").len(), 1);
        click("Hai vạch", "Kiểu hiển thị");
        assert_eq!(shared.widget_config("limits").copies[&key].values["style"], "lines");

        // Bỏ app duy nhất đã sẵn sàng thì cả widget phải chờ.
        let texts = click("Codex", "App hiển thị");
        assert!(steps.iter().all(|s| shows(&texts, s)) && shows(&texts, "Cần thiết lập"));
        assert!(shared.shown_on("limits").is_empty());

        // Bỏ hết thì chỉ còn lời nhắc, và vẫn thêm lại được.
        click("Claude Code", "App hiển thị");
        let texts = click("Antigravity", "App hiển thị");
        assert!(shows(&texts, "Chọn ít nhất một app để widget hiện trên desktop."), "{texts:?}");
        assert!(!steps.iter().any(|s| shows(&texts, s)));
        assert!(shared.shown_on("limits").is_empty());
        click("Codex", "App hiển thị");
        assert_eq!(shared.shown_on("limits").len(), 1);
    }

    #[test]
    fn animal_cards_apply_in_one_click_and_preserve_switches() {
        use eframe::egui::{Event, PointerButton, Pos2, RawInput, Rect, Shape};
        let ctx = Context::default();
        theme::install(&ctx);
        let shared =
            Arc::new(Shared::new(Config::default(), PathBuf::new(), vec![monitor("A", true)]));
        let mut app = App {
            shared: shared.clone(),
            manager: Default::default(),
            windows: Default::default(),
            styled: false,
            start_hidden: false,
            tray: None,
            lang: Lang::Vi,
        };
        let mut key = String::new();
        shared.edit(&ctx, "clock", |c| key = c.add(Default::default(), "Đồng hồ"));
        let mut draw = |events| {
            let input = RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(760., 480.))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| crate::manager::show(&mut app, ui));
            out.textures_delta.clear();
            out.shapes
        };
        draw(vec![]);
        for (name, shape) in [
            ("Mèo", "cat"),
            ("Chó", "dog"),
            ("Thỏ", "rabbit"),
            ("Gấu", "bear"),
            ("Không có", "none"),
        ] {
            let shapes = draw(vec![]);
            let pos = shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == name => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap()
                - vec2(0., 46.);
            for pressed in [true, false] {
                let press = Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                draw(vec![Event::PointerMoved(pos), press]);
            }
            let values = shared.values(&*shared.widgets[0], &key);
            assert_eq!(values.str("shape"), shape);
            assert!(values.bool("shape_eyes"));
            assert_eq!(values.bool("shape_tail"), shape == "cat");
            if shape == "cat" {
                shared.edit(&ctx, "clock", |c| {
                    c.copies
                        .get_mut(&key)
                        .unwrap()
                        .values
                        .insert("shape_tail".into(), false.into());
                });
            }
        }
    }

    #[test]
    fn manager_lists_items_without_screen_controls() {
        use eframe::egui::{Pos2, RawInput, Rect, Shape};
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = App {
            shared: Arc::new(Shared::new(
                Config::default(),
                PathBuf::new(),
                vec![monitor("A", true), monitor("B", false)],
            )),
            manager: Default::default(),
            windows: Default::default(),
            styled: false,
            start_hidden: false,
            tray: None,
            lang: Lang::Vi,
        };
        for (id, expected) in
            [("clock", "Mặt đồng hồ"), ("timer", "Đặt lại"), ("music", "Nội dung")]
        {
            let mut key = String::new();
            app.shared.edit(&ctx, id, |c| key = c.add(Default::default(), "Kiểm tra"));
            *lock(&app.shared.focus) = Some((id.into(), key));
            for width in [760., 940.] {
                let mut output = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 760.))),
                        ..Default::default()
                    },
                    |ui| crate::manager::show(&mut app, ui),
                );
                output.textures_delta.clear();
                let labels: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        Shape::Text(t) => Some(t.galley.text()),
                        _ => None,
                    })
                    .collect();
                assert!(labels.contains(&expected), "{labels:?}");
                assert!(!labels.contains(&"Nhân bản"));
                assert!(labels.contains(&"Kiểm tra 1"));
            }
        }
    }
}
