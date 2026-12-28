//! Chia sẻ file với điện thoại và máy tính khác.
//!
//! [`hub`] giữ dữ liệu chung của cả app, [`server`] và [`api`] nói chuyện với các máy khác, còn
//! widget chỉ vẽ [`hub::View`] và chuyển thao tác của người dùng cho hub.

mod api;
mod dial;
mod files;
mod find;
pub mod firewall;
mod hotspot;
pub mod hub;
mod key;
mod net;
pub mod orbit;
mod page;
mod peer;
mod server;
pub mod settings;
mod stage;
pub mod tunnel;
mod zip;

use super::{Action, Cx, Manifest, SettingGroup, Template, Tick, Values, Widget, settings_button};
use crate::i18n::{self, Lang, t, tf};
use crate::platform;
use crate::theme::{self, Icon};
use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, Response, Sense, Ui, Vec2, pos2};
use hub::{Door, Gate, Id, Kind, Peer, Step, Tile, Trouble, View, Way, Wish, hub};
use orbit::{Hover, Layout, Line, Pen};
use serde_json::Value;
use stage::{Ask, Cue, Event, Face, Spot, Stage};
use std::fmt::Debug;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_millis(16);
/// Hệ thống đưa từng file một khi thả nhiều file. Im trong chừng này là đã đưa hết.
const GATHER: Duration = Duration::from_millis(120);
/// Lời báo vừa gửi hay nhận xong hiện trong chừng này.
const NEWS: Duration = Duration::from_secs(8);
const COPIED: Duration = Duration::from_secs(2);

/// Người dùng đang kéo file ở hàng dưới đi.
static LIFTED: AtomicBool = AtomicBool::new(false);
/// Lần kéo gần nhất đã kết thúc lúc nào.
static LANDED: Mutex<Option<Instant>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Phần diễn của một widget trên màn hình.
#[derive(Default)]
struct Play {
    stage: Stage,
    last: Option<Instant>,
    dropped: Option<Dropped>,
    news: Option<(Event, Instant)>,
    /// Máy và phần đang ở dưới con trỏ, tính từ lần vẽ trước.
    aim: Option<Id>,
    hover: Hover,
    /// Lúc vừa chép liên kết.
    copied: Option<Instant>,
}

/// File vừa thả vào.
struct Dropped {
    paths: Vec<PathBuf>,
    /// Máy ở dưới con trỏ lúc thả.
    to: Option<Id>,
    when: Instant,
}

#[derive(Default)]
pub struct Share {
    /// Phiên bản dữ liệu đã xem, và nét chính của nó.
    seen: Mutex<(u64, u64)>,
    play: Mutex<Play>,
    preview: Mutex<Play>,
}

impl Widget for Share {
    fn spawn(&self) -> Arc<dyn Widget> {
        Arc::new(Self::default())
    }

    fn manifest(&self) -> Manifest {
        Manifest {
            id: "share".into(),
            name: "Chia sẻ file".into(),
            version: "1.0.0".into(),
            description: "Chia sẻ file".into(),
        }
    }

    fn settings(&self) -> Vec<SettingGroup> {
        settings::schema()
    }

    fn display_settings(&self, _: &Values) -> Vec<SettingGroup> {
        settings::own()
    }

    fn templates(&self) -> Vec<Template> {
        settings::templates()
    }

    fn load_state(&self, _: &Value) {}

    fn save_state(&self) -> Value {
        Value::Null
    }

    fn tick(&self, values: &Values) -> Tick {
        let version = hub().watch(wish(values));
        let mut seen = lock(&self.seen);
        let old = *seen;
        if old.0 != version {
            *seen = (version, outline(&hub().view()));
        }
        Tick { changed: old.1 != seen.1, sound: None }
    }

    fn natural_size(&self, _: &Ui, values: &Values) -> Option<Vec2> {
        let mut values = values.clone();
        values.set("scale", 1.);
        Some(Layout::new(&values, Pos2::ZERO).full.size())
    }

    fn sample(&self, ui: &Ui, area: Rect, values: &Values) {
        let mut values = values.clone();
        values.set("scale", 1.);
        let size = Layout::new(&values, Pos2::ZERO).full.size();
        let scale = (area.width() / size.x).min(area.height() / size.y);
        values.set("scale", scale);
        let rect = Rect::from_center_size(area.center(), size * scale);
        let radius = values.f32("window.radius") * scale;
        ui.painter().rect_filled(rect, radius, values.color("window.background"));
        still(ui, &Layout::new(&values, rect.min), &values);
    }

    fn ui(&self, ui: &mut Ui, cx: &mut Cx<'_>) -> Vec2 {
        let l = Layout::new(cx.values, ui.max_rect().min);
        let mut play = lock(if cx.preview { &self.preview } else { &self.play });
        let view = if cx.preview { demo() } else { hub().view() };
        play.show(ui, cx, &l, &view);
        l.full.size()
    }
}

/// Widget muốn hub làm gì, theo cài đặt.
fn wish(v: &Values) -> Wish {
    Wish {
        on: v.bool(settings::ON),
        ask: v.bool(settings::ASK),
        find: v.bool(settings::FIND),
        folder: settings::folder(v),
    }
}

/// Nét chính của `view`. Đổi thì phải đánh thức widget; lượng đã truyền không tính, vì đang truyền
/// thì widget tự vẽ liên tục.
fn outline(view: &View) -> u64 {
    let mut h = DefaultHasher::new();
    (view.on, view.door, view.waiting, view.note, view.reached).hash(&mut h);
    (view.addresses.len(), view.chosen, view.card.is_some()).hash(&mut h);
    view.link().map(|link| &link.url).hash(&mut h);
    let ways = &view.ways;
    (ways.now, ways.far, ways.own, ways.tool, ways.second).hash(&mut h);
    for peer in &view.peers {
        (peer.id, &peer.name, peer.online).hash(&mut h);
        (peer.sending.is_some(), peer.running, peer.asked, peer.sent).hash(&mut h);
    }
    for near in &view.near {
        (near.id, &near.name).hash(&mut h);
    }
    if let Some(meet) = &view.meet {
        (meet.id, &meet.name, &meet.code, meet.sure).hash(&mut h);
    }
    for guest in &view.guests {
        guest.id.hash(&mut h);
    }
    for tile in &view.tiles {
        (tile.id, tile.step, tile.count, tile.thumb.is_some()).hash(&mut h);
    }
    h.finish()
}

impl Play {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, l: &Layout, view: &View) {
        let v = cx.values;
        let live = !cx.preview;
        let carrying = live && ui.input(|i| !i.raw.hovered_files.is_empty());
        let mut dropped = if live { dropped(ui) } else { vec![] };
        let ours = live && lifted();
        // Khi kéo file từ app khác, hệ thống không báo con trỏ đang ở đâu nên phải tự hỏi.
        let at = if carrying || !dropped.is_empty() {
            cx.pointer
        } else {
            ui.input(|i| i.pointer.hover_pos())
        };
        let pointer = at.filter(|at| l.full.contains(*at)).map(|at| l.back(at));
        let kept = self.aim.filter(|id| {
            let cross = self.stage.planet(*id).map(|p| cross_of(l, p.at()).expand(2. * l.s));
            !carrying && at.zip(cross).is_some_and(|(at, cross)| cross.contains(at))
        });
        let full = carrying || !dropped.is_empty();
        self.aim = pointer.and_then(|at| kept.or_else(|| self.stage.aim(at, full)));
        if LIFTED.load(Relaxed) && live {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if ours {
            // File của chính widget chỉ để gửi tiếp cho một máy. Thả chỗ khác là đổi ý.
            if self.aim.is_none() {
                dropped.clear();
            }
        }
        if live {
            self.take(dropped, pointer, cx, view);
        }

        let core = pointer.is_some_and(|at| at.length() < stage::CORE) && self.aim.is_none();
        let opens = carrying && !ours;
        let tray = l.tray.is_some();
        let cue = Cue { pointer, carrying, opens, aim: self.aim, core, tray };
        let now = Instant::now();
        let dt = self.last.replace(now).map_or(0., |at| now.duration_since(at).as_secs_f32());
        let moving = if v.bool(settings::ANIMATE) {
            self.stage.follow(view, &cue, dt)
        } else {
            self.stage.jump(view, &cue);
            false
        };
        if let Some(event) = self.stage.events.pop() {
            self.news = Some((event, now));
        }
        self.stage.events.clear();
        self.news.take_if(|(_, at)| at.elapsed() > NEWS);

        let inside = ui.rect_contains_pointer(l.full);
        let p = ui.painter().clone();
        let pen = Pen::new(&p, l, v);
        pen.orbit(&self.stage);
        let (line, press) = match self.hover.hint.filter(|_| !carrying) {
            Some(hint) => (Line { text: hint.into(), strong: true, link: false }, None),
            None => self.line(view, carrying, ours),
        };
        let line_rect = pen.line(&self.stage, &line, self.hover);
        pen.tray(&mut self.stage, self.hover);
        let mut hover = Hover::default();
        if live {
            self.header(ui, cx, l, view, (&pen, inside), &mut hover);
            if view.card.is_some() {
                self.card(ui, cx, l, view, &pen, &mut hover);
            } else {
                self.core(ui, cx, l, view, &pen, &mut hover);
                self.planets(ui, l, view, (&pen, carrying), &mut hover);
                if let Some(press) = press.filter(|_| line.link) {
                    let r = press_area(ui, "line", line_rect, &line.text);
                    hover.line = r.hovered();
                    if r.clicked() {
                        press();
                    }
                }
                self.slots(ui, cx, l, &pen, &mut hover);
            }
            pen.bubble(&self.stage, self.hover);
            // Lời hỏi trượt lên xong mới bấm được, kẻo đang bấm chỗ khác lại trúng "Cho phép".
            if let Some(ask) = Ask::first(view).filter(|_| self.stage.bubble.at > 0.95) {
                answers(ui, l, &ask, &mut hover);
            }
        } else {
            pen.head(view, l.button(0).left());
        }
        if self.hover != hover {
            self.hover = hover;
            ui.ctx().request_repaint();
        }

        let busy = view.peers.iter().any(|p| p.running || p.sending.is_some() && p.direct)
            || view.tiles.iter().any(|tile| tile.step == Step::Running);
        if moving || carrying || self.dropped.is_some() {
            ui.ctx().request_repaint_after(FRAME);
        } else if live && busy {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        } else if live && view.link().is_some() {
            // Vòng đếm ngược quanh mã QR.
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        } else if let Some((_, at)) = &self.news {
            ui.ctx().request_repaint_after(NEWS.saturating_sub(at.elapsed()) + FRAME);
        }
    }

    /// Gom những file vừa được thả vào tại `at`, đủ rồi thì gửi đi.
    fn take(&mut self, new: Vec<PathBuf>, at: Option<Vec2>, cx: &mut Cx<'_>, view: &View) {
        if !new.is_empty() {
            let at = at.unwrap_or_default();
            let to = self.stage.aim(at, true);
            self.stage.throw(new.len(), at, to.map_or(Spot::Core, Spot::Planet));
            let when = Instant::now();
            let all = self.dropped.get_or_insert(Dropped { paths: vec![], to, when });
            all.paths.extend(new);
            all.when = when;
            if !view.on {
                cx.actions.push(Action::SetShared(settings::ON, true.into()));
            }
        }
        // Đang tắt thì đợi bật xong đã, vì tắt chia sẻ là bỏ hết những gì đang chờ.
        if let Some(all) = self.dropped.take_if(|all| view.on && all.when.elapsed() > GATHER) {
            match all.to {
                Some(id) => hub().give(all.paths, id),
                None => hub().drop_files(all.paths),
            }
        }
    }

    /// Dòng chữ dưới quỹ đạo, và việc cần làm khi bấm vào nó.
    fn line(&self, view: &View, carrying: bool, ours: bool) -> (Line, Option<Box<dyn FnOnce()>>) {
        let plain = |text: String| (Line { text, ..Line::default() }, None);
        let strong = |text: String| (Line { text, strong: true, link: false }, None);
        let peer = |id: Id| view.all().find(|p| p.id == id);
        // Bấm vào giữa thì được mã QR, và quanh đó cũng không có máy nào để chọn.
        let lone = view.alone() && view.near.is_empty();
        let percent = |part: f32| format!("{:.0}%", (part * 100.).floor());
        if !view.on {
            return match carrying {
                true => strong(t("Thả vào đây rồi quét mã QR").into()),
                false => plain(t("Bấm để bật chia sẻ").into()),
            };
        }
        if view.door == Door::Stuck {
            return strong(t("Không mở được cổng kết nối").into());
        }
        if matches!(view.door, Door::Open(_)) && view.addresses.is_empty() {
            return strong(t("Máy tính chưa vào mạng nào").into());
        }
        if carrying && ours {
            return strong(match self.aim.and_then(peer) {
                Some(to) => tf("Thả để gửi tới {}", &to.name),
                None => t("Kéo ra ngoài để lấy file").into(),
            });
        }
        if carrying {
            let online: Vec<_> = view.peers.iter().filter(|p| p.online).collect();
            let to = self.aim.and_then(peer).or(match online[..] {
                [one] => Some(one),
                _ => view.peers.first().filter(|p| view.peers.len() == 1 && !p.direct),
            });
            return strong(match to {
                Some(to) => tf("Thả để gửi tới {}", &to.name),
                None if lone => t("Thả vào đây rồi quét mã QR").into(),
                None => t("Thả vào máy muốn gửi").into(),
            });
        }
        if let Some(note) = view.note {
            return strong(trouble(note).into());
        }
        if view.waiting > 0 && !lone {
            return strong(tf("Bấm vào máy nhận {} mục", view.waiting));
        }
        if let Some(slot) = self.hover.slot.and_then(|id| view.tiles.iter().find(|t| t.id == id)) {
            return strong(match (slot.step, slot.size) {
                (Step::Failed(why), _) => trouble(why).into(),
                (_, 0) => slot.name.clone(),
                (_, size) => format!("{} · {}", slot.name, amount(size)),
            });
        }
        if let Some(peer) = view.peers.iter().find(|p| p.sending.is_some()) {
            let part = percent(peer.sending.unwrap_or(0.));
            return strong(match (peer.online, peer.running) {
                (_, true) => tf("Đang gửi tới {}", format!("{} · {part}", peer.name)),
                (true, _) if peer.asked => tf("Chờ {} đồng ý nhận", &peer.name),
                (true, _) if peer.direct => tf("Đang gửi tới {}", &peer.name),
                (false, _) if peer.direct => tf("Chờ {} mở TomoWidget", &peer.name),
                (true, _) => tf("Bấm tải về trên {}", &peer.name),
                (false, _) => tf("Mở lại trang web trên {}", &peer.name),
            });
        }
        if let Some(tile) = view.tiles.iter().find(|tile| tile.step == Step::Running) {
            let part = percent(tile.got as f32 / tile.size.max(1) as f32);
            return strong(tf("Đang nhận từ {}", format!("{} · {part}", tile.sender)));
        }
        if let Some(peer) = self.aim.and_then(peer) {
            return plain(match peer.near {
                true => tf("Bấm để liên kết với {}", &peer.name),
                false => tf("Chọn file gửi tới {}", &peer.name),
            });
        }
        match &self.news {
            Some((Event::Got(id), _)) => {
                if let Some(tile) = view.tiles.iter().find(|tile| tile.id == *id) {
                    let text = match tile.count {
                        0 | 1 => tf("Đã nhận {}", &tile.name),
                        n => tf("Đã nhận {} mục", n),
                    };
                    let path = tile.paths.first().cloned();
                    let open = move || {
                        if let Some(path) = path {
                            platform::reveal(&path);
                        }
                    };
                    return (Line { text, strong: true, link: true }, Some(Box::new(open)));
                }
            }
            Some((Event::Sent(id), _)) => {
                if let Some(peer) = peer(*id) {
                    return strong(tf("Đã gửi tới {}", &peer.name));
                }
            }
            None => {}
        }
        plain(match (view.alone(), lone) {
            (false, _) => t("Thả file vào đây, hoặc bấm để chọn").into(),
            (_, true) => t("Bấm để hiện mã QR, hoặc thả file vào đây").into(),
            (_, false) => t("Bấm vào máy bên cạnh để liên kết").into(),
        })
    }

    fn header(
        &self,
        ui: &mut Ui,
        cx: &mut Cx<'_>,
        l: &Layout,
        view: &View,
        (pen, inside): (&Pen<'_>, bool),
        hover: &mut Hover,
    ) {
        // Có hàng tên máy thì hai nút chính luôn hiện, còn không thì chờ con trỏ tới.
        let shown = inside || l.head.is_some();
        let count = match (shown, inside) {
            (false, _) => 0,
            (true, true) if view.card.is_none() => 3 + usize::from(view.on),
            _ => 1 + usize::from(view.on),
        };
        pen.head(view, l.button(count.max(1) - 1).left());
        if !shown {
            return;
        }
        settings_button(ui, cx);
        let muted = theme::colors().muted;
        let mut next = 1;
        let mut button = |icon: Icon, name: &'static str, color: Color32| {
            let r = theme::icon_button(ui, l.button(next), icon, name, color);
            next += 1;
            if r.hovered() {
                hover.hint = Some(name);
            }
            r.clicked()
        };
        if view.on {
            let open = view.card.is_some();
            let name = if open { t("Cất mã QR") } else { t("Hiện mã QR") };
            let color = if open { theme::colors().text } else { muted };
            if button(Icon::Qr, name, color) {
                if open { hub().uninvite() } else { hub().invite() }
            }
        }
        // Hiện mã QR thì hai nút này sẽ đè lên mã ở mẫu không có hàng tên máy.
        if inside && view.card.is_none() {
            let name = if view.on { t("Tắt chia sẻ") } else { t("Bật chia sẻ") };
            if button(Icon::Power, name, muted) {
                switch(cx, !view.on);
            }
            if button(Icon::Folder, t("Mở thư mục nhận"), muted) {
                let folder = settings::folder(cx.values);
                let _ = std::fs::create_dir_all(&folder);
                platform::open_folder(&folder);
            }
        }
    }

    fn core(
        &self,
        ui: &Ui,
        cx: &mut Cx<'_>,
        l: &Layout,
        view: &View,
        pen: &Pen<'_>,
        hover: &mut Hover,
    ) {
        let name = match (view.on, view.alone()) {
            (false, _) => t("Bật chia sẻ"),
            (true, true) => t("Hiện mã QR"),
            (true, false) => t("Chọn file để gửi"),
        };
        if press_area(ui, "core", l.core(), name).clicked() {
            match (view.on, view.alone()) {
                (false, _) => switch(cx, true),
                (true, true) => hub().invite(),
                (true, false) => pick(None),
            }
        }
        if view.waiting > 0 {
            let r = hinted(ui, "waiting", l.badge(), t("Bỏ các file đang chờ"), hover);
            pen.badge(view.waiting, r.hovered());
            if r.clicked() {
                hub().drop_waiting();
            }
        }
    }

    /// Thẻ liên kết: các đường để chọn, mã QR hoặc lời giải thích, và những chữ dưới nó.
    fn card(
        &mut self,
        ui: &Ui,
        cx: &mut Cx<'_>,
        l: &Layout,
        view: &View,
        pen: &Pen<'_>,
        hover: &mut Hover,
    ) {
        let (Door::Open(port), Some(face)) = (view.door, Face::of(view)) else { return };
        let many = face.way == Way::Near && view.addresses.len() > 1;
        let [first, second] = words(view, &face, port);
        let second = self.hover.hint.filter(|hint| *hint != first).unwrap_or(&second);
        let copied = self.copied.is_some_and(|at| at.elapsed() < COPIED);
        let feet = feet(&face);
        let names: Vec<_> = feet.iter().map(|foot| foot.name(copied)).collect();
        pen.tabs(&self.stage, &view.ways, self.hover);
        let (arrows, spots) =
            pen.card_words(&self.stage, [&first, second], &names, many, self.hover);
        if face.link.is_none() {
            pen.press(&self.stage, &face, self.hover.press);
        }
        if face.bare {
            hub().look_for_tool();
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        if self.stage.flip.at < 0.5 {
            return;
        }
        for (i, way) in Way::ALL.into_iter().enumerate() {
            let r = hinted(ui, ("tab", i), l.tab(i).expand(4. * l.s), orbit::title(way), hover);
            if r.hovered() {
                hover.tab = Some(i);
            }
            if r.clicked() && way != face.way {
                self.copied = None;
                hub().choose_way(way);
            }
        }
        // Đang lật dở thì chưa bấm được những gì theo mặt thẻ, kẻo trúng nút của mặt vừa đi khuất.
        if self.stage.spin > 0. {
            return;
        }
        if let Some(name) = orbit::explain(&face).1.filter(|_| face.link.is_none()) {
            let r = press_area(ui, "press", l.press(), name);
            hover.press = r.hovered();
            if r.clicked() {
                match (face.way, face.gate) {
                    (Way::Near, _) => hub().choose_way(Way::Own),
                    (way, Gate::Opening) => hub().close_way(way),
                    _ if face.bare => tunnel::install(),
                    (way, _) => hub().open_way(way),
                }
            }
        } else if press_area(ui, "card", l.card, t("Cất mã QR")).clicked() {
            hub().uninvite();
        }
        if many {
            for (key, rect) in ["back", "next"].into_iter().zip(arrows) {
                if press_area(ui, key, rect, t("Dùng địa chỉ khác")).clicked() {
                    hub().next_address();
                }
            }
        }
        for (i, (foot, rect)) in feet.into_iter().zip(spots).enumerate() {
            let r = press_area(ui, ("foot", i), rect, names[i]);
            if r.hovered() {
                hover.foot = Some(i);
            }
            if r.clicked() {
                match foot {
                    Foot::Help => cx.actions.push(Action::OpenSettings),
                    Foot::Terms => platform::open_url(tunnel::TERMS),
                    Foot::Copy => {
                        if let Some(link) = &face.link {
                            ui.ctx().copy_text(link.url.clone());
                            self.copied = Some(Instant::now());
                            ui.ctx().request_repaint_after(COPIED + FRAME);
                        }
                    }
                    Foot::Step(second) => hub().second_step(second),
                    Foot::Close(way) => hub().close_way(way),
                }
            }
        }
    }

    fn planets(
        &self,
        ui: &Ui,
        l: &Layout,
        view: &View,
        (pen, carrying): (&Pen<'_>, bool),
        hover: &mut Hover,
    ) {
        for peer in view.all() {
            let Some(planet) = self.stage.planet(peer.id) else { continue };
            let size = Vec2::splat(stage::PLANET * 2.3 * l.s);
            let rect = Rect::from_center_size(l.at(planet.at()), size);
            let name = match peer.near {
                true => tf("Bấm để liên kết với {}", &peer.name),
                false => tf("Chọn file gửi tới {}", &peer.name),
            };
            if press_area(ui, ("planet", peer.id), rect, &name).clicked() {
                if peer.near {
                    hub().meet(peer.id);
                } else if view.waiting > 0 {
                    hub().send_waiting(peer.id);
                } else {
                    pick(Some(peer.id));
                }
            }
            if self.aim != Some(peer.id) || carrying || peer.near {
                continue;
            }
            let sending = peer.sending.is_some();
            let name = if sending { t("Thôi gửi") } else { t("Ngắt kết nối") };
            let cross = cross_of(l, planet.at());
            let r = hinted(ui, ("unlink", peer.id), cross, name, hover);
            pen.cross(cross, r.hovered());
            if r.clicked() {
                if sending {
                    hub().cancel_sending(peer.id);
                } else {
                    hub().disconnect(peer.id);
                }
            }
        }
    }

    fn slots(&mut self, ui: &Ui, cx: &mut Cx<'_>, l: &Layout, pen: &Pen<'_>, hover: &mut Hover) {
        let Some(tray) = l.tray else { return };
        let area = tray.expand(6. * l.s);
        let over = ui.rect_contains_pointer(area);
        let last = self.stage.slots.len().saturating_sub(orbit::SHOWN);
        if over && last > 0 {
            let wheel = ui.input(|i| i.smooth_scroll_delta());
            let turned = wheel.x + wheel.y;
            // Một nấc lăn chuột là một ô.
            if turned.abs() > 6. && !ui.input(|i| i.pointer.any_down()) {
                let step = if turned < 0. { 1 } else { -1 };
                let near = (self.stage.scroll.at - self.stage.first as f32).abs() < 0.35;
                if near {
                    self.stage.first = self.stage.first.saturating_add_signed(step).min(last);
                }
            }
        }
        for slot in &self.stage.slots {
            let x = slot.x.at - self.stage.scroll.at;
            let Some(cell) = l.slot(slot.x.at, self.stage.scroll.at) else { return };
            if !(-0.4..=orbit::SHOWN as f32 - 0.6).contains(&x) {
                continue;
            }
            let tile = &slot.tile;
            let area = cell.expand(4. * l.s);
            let mut r = press_area(ui, ("slot", tile.id), area, &tile.name);
            // File đã về đủ thì kéo ra được. Còn đang về thì kéo ở đây là dời widget.
            if tile.step == Step::Done && !tile.paths.is_empty() {
                r = r.interact(Sense::click_and_drag());
                if r.drag_started_by(egui::PointerButton::Primary) && !lifted() {
                    LIFTED.store(true, Relaxed);
                    cx.actions.push(Action::DragFiles(tile.paths.clone(), landed));
                }
            }
            if r.clicked()
                && let Some(path) = tile.paths.first()
            {
                platform::reveal(path);
            }
            if !ui.rect_contains_pointer(area) {
                continue;
            }
            hover.slot = Some(tile.id);
            let cross = l.cross(cell.center(), cell.width() / 2.);
            let name =
                if tile.step == Step::Running { t("Thôi nhận") } else { t("Bỏ khỏi hàng") };
            let r = hinted(ui, ("forget", tile.id), cross, name, hover);
            pen.cross(cross, r.hovered());
            if r.clicked() {
                hub().forget(tile.id);
            }
        }
    }
}

/// Hai nút của lời hỏi.
fn answers(ui: &Ui, l: &Layout, ask: &Ask, hover: &mut Hover) {
    let [frame, no, yes] = l.bubble(ask);
    // Chặn để bấm vào khung không trúng thứ nằm dưới.
    ui.interact(frame, ui.scope_id().with("share-ask"), Sense::click());
    let [refuse, accept] = orbit::words(ask);
    let no = press_area(ui, "no", no, refuse);
    let mut agreed = false;
    if !ask.waiting() {
        let yes = press_area(ui, "yes", yes, accept);
        (hover.yes, agreed) = (yes.hovered(), yes.clicked());
    }
    hover.no = no.hovered();
    if no.clicked() || agreed {
        match ask {
            Ask::Guest(guest) => hub().answer(guest.id, agreed),
            Ask::Meet(_) => hub().confirm(agreed),
            Ask::Files(tile) => hub().accept(tile.id, agreed),
        }
    }
}

/// Những file được thả vào ở khung hình này.
fn dropped(ui: &Ui) -> Vec<PathBuf> {
    let all = |i: &egui::InputState| -> Vec<_> {
        i.raw.dropped_files.iter().map(|file| file.path().to_owned()).collect()
    };
    let mut all = ui.input(all);
    all.retain(|path| !path.as_os_str().is_empty());
    all
}

/// Đang kéo file ở hàng dưới đi, hoặc vừa thả xong nên tin về nó còn có thể tới muộn.
fn lifted() -> bool {
    let late = || lock(&LANDED).is_some_and(|at| at.elapsed() < Duration::from_millis(500));
    LIFTED.load(Relaxed) || late()
}

fn landed() {
    *lock(&LANDED) = Some(Instant::now());
    LIFTED.store(false, Relaxed);
    hub().taken();
}

/// Dấu bỏ của một máy ở `at` trên quỹ đạo.
fn cross_of(l: &Layout, at: Vec2) -> Rect {
    l.cross(l.at(at), stage::PLANET * l.s)
}

/// Việc làm được ở chân thẻ liên kết.
#[derive(Clone, Copy, PartialEq)]
enum Foot {
    Help,
    Terms,
    Copy,
    /// Sang mã để mở trang, hoặc về mã để vào Wi-Fi.
    Step(bool),
    Close(Way),
}

impl Foot {
    fn name(self, copied: bool) -> &'static str {
        match self {
            Self::Help => t("Không vào được?"),
            Self::Terms => t("Điều khoản của Cloudflare"),
            Self::Copy if copied => t("Đã chép"),
            Self::Copy => t("Chép liên kết"),
            Self::Step(true) => t("Đã vào Wi-Fi"),
            Self::Step(false) => t("Mã vào Wi-Fi"),
            Self::Close(Way::Own) => t("Ngừng phát"),
            Self::Close(_) => t("Đóng đường hầm"),
        }
    }
}

fn feet(face: &Face) -> Vec<Foot> {
    match (face.way, face.link.is_some()) {
        (Way::Near, _) => vec![Foot::Help],
        (Way::Far, true) => vec![Foot::Copy, Foot::Close(Way::Far)],
        (Way::Far, false) => vec![Foot::Terms],
        (Way::Own, true) => vec![Foot::Step(!face.second), Foot::Close(Way::Own)],
        (Way::Own, false) => vec![],
    }
}

/// Hai dòng dưới thẻ liên kết.
fn words(view: &View, face: &Face, port: u16) -> [String; 2] {
    let ways = &view.ways;
    if face.link.is_none() {
        let slow = face.way == Way::Far && face.gate == Gate::Opening;
        let note = if slow { t("Có lúc phải đợi gần một phút") } else { "" };
        return [orbit::title(face.way).into(), note.into()];
    }
    match (face.way, view.addresses.get(view.chosen)) {
        (Way::Near, at) => {
            let text = match at {
                Some(at) if view.addresses.len() > 1 => format!("{} · {}:{port}", at.name, at.ip),
                Some(at) => format!("{}:{port}", at.ip),
                None => String::new(),
            };
            [text, t("Quét bằng camera của điện thoại cùng Wi-Fi").into()]
        }
        (Way::Far, _) => [
            ways.host.clone().unwrap_or_default(),
            t("Quét bằng điện thoại ở bất cứ đâu, hoặc gửi liên kết").into(),
        ],
        (Way::Own, _) if face.second => {
            let at = ways.own_address().map(|ip| format!("{ip}:{port}"));
            [at.unwrap_or_default(), t("Bước 2: quét tiếp để mở trang gửi file").into()]
        }
        (Way::Own, _) => {
            let air = ways.air.as_ref().map(|air| format!("{} · {}", air.name, air.password));
            [air.unwrap_or_default(), t("Bước 1: quét để vào Wi-Fi của máy tính").into()]
        }
    }
}

/// Bật thì hiện luôn mã QR, vì chưa có máy nào thì đó là việc kế tiếp.
fn switch(cx: &mut Cx<'_>, on: bool) {
    cx.actions.push(Action::SetShared(settings::ON, on.into()));
    if on { hub().invite() } else { hub().uninvite() }
}

fn press_area(ui: &Ui, key: impl Hash + Debug, rect: Rect, name: &str) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(("share", key)), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    r.on_hover_cursor(theme::HAND)
}

/// Nút nhỏ chỉ có hình: con trỏ ở trên thì dòng chữ nói nó làm gì.
fn hinted(
    ui: &Ui,
    key: impl Hash + Debug,
    rect: Rect,
    name: &'static str,
    hover: &mut Hover,
) -> Response {
    let r = press_area(ui, key, rect, name);
    if r.hovered() {
        hover.hint = Some(name);
    }
    r
}

/// Mở hộp thoại chọn file ở luồng riêng. Không nêu máy nhận thì như thả vào ô giữa.
fn pick(to: Option<Id>) {
    static OPEN: AtomicBool = AtomicBool::new(false);
    if OPEN.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        let dialog = rfd::FileDialog::new().set_title(t("Chọn file để gửi"));
        let picked = dialog.pick_files().unwrap_or_default();
        OPEN.store(false, Relaxed);
        match to {
            _ if picked.is_empty() => {}
            Some(id) => hub().give(picked, id),
            None => hub().drop_files(picked),
        }
    });
}

fn trouble(why: Trouble) -> &'static str {
    match why {
        Trouble::Full => t("Ổ đĩa hết chỗ trống"),
        Trouble::Folder => t("Không ghi được vào thư mục nhận"),
        Trouble::Missing => t("Không đọc được file muốn gửi"),
        Trouble::Lost => t("Mất kết nối giữa chừng"),
        Trouble::Refused => t("Máy kia từ chối"),
        Trouble::Theirs => t("Máy kia không lưu được file"),
        Trouble::Many => t("Quá nhiều file cho một lượt gửi"),
        Trouble::Unreachable => t("Không gọi được máy đó"),
    }
}

/// Cỡ file cho người đọc: "840 KB", "1,2 GB".
fn amount(bytes: u64) -> String {
    let mut n = bytes as f64;
    let mut unit = 0;
    while n >= 1000. && unit < 4 {
        n /= 1024.;
        unit += 1;
    }
    let digits = usize::from(unit > 1 && n < 99.95);
    let mut text = format!("{n:.digits$}");
    if text.ends_with(".0") {
        text.truncate(text.len() - 2);
    }
    if matches!(i18n::lang(), Lang::Vi | Lang::Es) {
        text = text.replace('.', ",");
    }
    format!("{text} {}", ["B", "KB", "MB", "GB", "TB"][unit])
}

// ---------------------------------------------------------------- hình mẫu

/// Cảnh dùng cho ảnh mẫu và bản xem trước.
fn demo() -> View {
    static PICTURE: OnceLock<Arc<ColorImage>> = OnceLock::new();
    let picture = PICTURE.get_or_init(|| {
        const SIDE: usize = 96;
        // Hoàng hôn trên hai dãy đồi.
        let pixels = (0..SIDE * SIDE).map(|i| {
            let (x, y) = ((i % SIDE) as f32 / SIDE as f32, (i / SIDE) as f32 / SIDE as f32);
            let hill = |base: f32, tall: f32, turn: f32| base - tall * (x * turn + base * 9.).sin();
            let sun = ((x - 0.64).powi(2) + (y - 0.4).powi(2)).sqrt();
            if y > hill(0.82, 0.07, 5.) {
                Color32::from_rgb(38, 44, 84)
            } else if y > hill(0.66, 0.09, 7.) {
                Color32::from_rgb(92, 72, 126)
            } else if sun < 0.13 {
                Color32::from_rgb(255, 236, 190)
            } else {
                let top = Color32::from_rgb(120, 110, 190);
                top.lerp_to_gamma(Color32::from_rgb(255, 160, 122), (y * 1.5).min(1.))
            }
        });
        Arc::new(ColorImage::new([SIDE, SIDE], pixels.collect()))
    });
    let peer = |id, name: &str, kind, sending| Peer {
        id,
        name: name.into(),
        kind,
        online: true,
        near: false,
        direct: false,
        sending,
        running: false,
        asked: false,
        sent: 0,
    };
    let tile = |id, name: &str, thumb| Tile {
        id,
        from: Some(1),
        sender: String::new(),
        name: name.into(),
        folder: false,
        count: 1,
        size: 0,
        got: 0,
        step: Step::Done,
        paths: Arc::default(),
        thumb,
    };
    View {
        on: true,
        door: Door::Open(0),
        peers: vec![
            peer(1, t("Điện thoại"), Kind::Phone, Some(0.68)),
            peer(2, "Laptop", Kind::Computer, None),
        ],
        tiles: vec![
            tile(3, "slide.pptx", None),
            tile(4, "hop-dong.pdf", None),
            tile(5, "da-lat.jpg", Some(picture.clone())),
        ],
        addresses: vec![net::Address {
            ip: [192, 168, 1, 8].into(),
            name: String::new(),
            wifi: true,
        }],
        ..View::default()
    }
}

/// Vẽ cảnh mẫu, không chuyển động.
fn still(ui: &Ui, l: &Layout, v: &Values) {
    let p = ui.painter().with_clip_rect(l.full.intersect(ui.clip_rect()));
    let view = demo();
    let mut play = Play::default();
    play.stage.jump(&view, &Cue::default());
    let pen = Pen::new(&p, l, v);
    pen.orbit(&play.stage);
    pen.head(&view, l.button(0).left());
    pen.line(&play.stage, &play.line(&view, false, false).0, Hover::default());
    pen.tray(&mut play.stage, Hover::default());
}

/// Hình trên thẻ ở trang Thêm widget.
pub fn thumbnail(ui: &Ui, area: Rect) {
    let mut v = Values::resolve(&settings::schema(), &Default::default());
    v.set("tray", false);
    v.set("host", false);
    v.set("scale", area.height() / 206.);
    v.set("window.background", super::hex(theme::colors().bg));
    let mut l = Layout::new(&v, Pos2::ZERO);
    let origin = pos2(area.center().x, area.center().y + 4.) - l.center.to_vec2();
    l = Layout::new(&v, origin);
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    let mut stage = Stage::default();
    let view = demo();
    let cue = Cue::default();
    stage.jump(&view, &cue);
    // Vài tờ giấy đang bay trên đường tới điện thoại.
    stage.freeze(&[(Spot::Core, Spot::Planet(1), 0.42), (Spot::Core, Spot::Planet(1), 0.72)]);
    Pen::new(&p, &l, &v).orbit(&stage);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_naturally() {
        for (bytes, vi, en) in [
            (0, "0 B", "0 B"),
            (999, "999 B", "999 B"),
            (1000, "1 KB", "1 KB"),
            (90_000, "88 KB", "88 KB"),
            (5 << 20, "5 MB", "5 MB"),
            (1_363_148, "1,3 MB", "1.3 MB"),
            (24 << 20, "24 MB", "24 MB"),
            (1_288_490_189, "1,2 GB", "1.2 GB"),
        ] {
            i18n::set_lang(Lang::Vi);
            assert_eq!(amount(bytes), vi);
            i18n::set_lang(Lang::En);
            assert_eq!(amount(bytes), en);
        }
    }

    #[test]
    fn only_changes_worth_seeing_wake_the_widget() {
        let mut view = demo();
        let before = outline(&view);
        view.peers[0].sending = Some(0.9);
        view.tiles[0].got = 7;
        assert_eq!(outline(&view), before);
        view.peers[0].sent += 1;
        let sent = outline(&view);
        assert_ne!(sent, before);
        view.tiles[0].step = Step::Running;
        assert_ne!(outline(&view), sent);
    }
}
