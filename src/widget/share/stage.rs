//! Chuyển động của widget chia sẻ. Vị trí tính từ tâm quỹ đạo, ở tỉ lệ 1.
//!
//! Mọi thứ đều có đích đến và tự dừng hẳn khi tới nơi, nên widget đứng yên thì không phải vẽ lại.

use super::hub::{Card, Gate, Guest, Id, Link, Meet, Peer, Step, Tile, View, Way};
use eframe::egui::{Context, ImageData, TextureHandle, TextureOptions, Vec2, vec2};
use std::f32::consts::TAU;
use std::sync::Arc;

/// Bán trục của quỹ đạo.
pub const REACH: Vec2 = vec2(100., 64.);
pub const CORE: f32 = 40.;
pub const PLANET: f32 = 17.;
/// Góc của máy đầu tiên: chếch lên bên phải.
const START: f32 = -0.62;
/// Số giây một tờ giấy bay hết đường.
const FLIGHT: f32 = 0.75;
/// Đang truyền thì cứ chừng này giây lại có một tờ bay.
const PUFF: f32 = 0.4;
/// Số giây một vòng sóng lan ra rồi tan.
pub const WAVE: f32 = 0.8;
/// Số giây hiện dấu kiểm sau khi xong.
pub const CHEER: f32 = 1.8;
/// Đang gọi máy khác thì cứ chừng này giây sóng lại lan ra một lần.
const RING: f32 = 1.1;
/// Số giây thẻ liên kết lật sang nội dung khác.
const SPIN: f32 = 0.42;
/// Lâu không vẽ thì không nhảy bù quá chừng này.
const LONGEST: f32 = 0.05;

/// Nhịp của lò xo: tốc độ, và độ êm từ 0 (nảy mãi) đến 1 (không nảy).
type Pace = (f32, f32);
const QUICK: Pace = (18., 1.);
const SOFT: Pace = (9., 0.95);
const BOUNCY: Pace = (13., 0.52);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring {
    pub at: f32,
    speed: f32,
}

impl Spring {
    fn new(at: f32) -> Self {
        Self { at, speed: 0. }
    }

    /// Kéo về `to`. Trả về `true` khi còn chuyển động. `dt` vô hạn thì tới nơi ngay.
    fn pull(&mut self, to: f32, (pace, calm): Pace, dt: f32) -> bool {
        if dt.is_infinite() || (self.at == to && self.speed == 0.) {
            *self = Self::new(to);
            return false;
        }
        // Chia nhỏ khung hình dài, nếu không lò xo cứng văng đi mất.
        let steps = (dt * pace / 0.15).ceil().max(1.);
        let h = dt / steps;
        for _ in 0..steps as u32 {
            self.speed += ((to - self.at) * pace * pace - self.speed * 2. * calm * pace) * h;
            self.at += self.speed * h;
        }
        let near = (to - self.at).abs() < 0.002 && self.speed.abs() < 0.02;
        if near {
            *self = Self::new(to);
        }
        !near
    }
}

/// Một điểm mà giấy bay qua hay sóng lan ra. Máy và ô file có thể đang di chuyển.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    Core,
    Planet(Id),
    Slot(Id),
    At(Vec2),
}

/// Một tờ giấy đang bay.
pub struct Paper {
    pub from: Spot,
    pub to: Spot,
    /// Âm là còn chờ tới lượt.
    age: f32,
    /// Đường bay cong về bên nào, bao nhiêu.
    pub bend: f32,
}

impl Paper {
    /// Đã đi được bao nhiêu phần đường. `None` khi chưa bay.
    pub fn part(&self) -> Option<f32> {
        (self.age >= 0.).then(|| (self.age / FLIGHT).min(1.))
    }
}

pub struct Wave {
    pub spot: Spot,
    pub age: f32,
}

/// Một máy trên quỹ đạo. Máy vừa ngắt còn ở lại tới khi bay khuất.
pub struct Planet {
    pub peer: Peer,
    angle: Spring,
    /// 0 là ở trong ô giữa, 1 là trên quỹ đạo.
    far: Spring,
    lean: [Spring; 2],
    pub size: Spring,
    /// Sáng lên khi con trỏ ở trên.
    pub lit: Spring,
    /// Vòng tiến độ.
    pub ring: Spring,
    /// Số giây từ lúc gửi xong một lượt.
    pub cheer: f32,
    /// Bao lâu nữa thì thả tờ kế tiếp, và phần đã gửi ở lần thả trước.
    puff: (f32, f32),
    gone: bool,
}

impl Planet {
    fn home(&self) -> Vec2 {
        let a = self.angle.at;
        vec2(a.cos() * REACH.x, a.sin() * REACH.y) * self.far.at
    }

    pub fn at(&self) -> Vec2 {
        self.home() + vec2(self.lean[0].at, self.lean[1].at)
    }

    /// Ở nửa trên thì tên nằm phía trên, để không đè lên ô giữa.
    pub fn upper(&self) -> bool {
        self.angle.at.sin() < -0.02
    }
}

/// Một ô ở hàng file.
pub struct Slot {
    pub tile: Tile,
    /// Thứ tự trong hàng, 0 là ô đầu.
    pub x: Spring,
    pub size: Spring,
    pub ring: Spring,
    pub cheer: f32,
    puff: (f32, f32),
    texture: Option<TextureHandle>,
    gone: bool,
}

impl Slot {
    /// Hình nhỏ của ảnh đã nhận.
    pub fn texture(&mut self, ctx: &Context) -> Option<&TextureHandle> {
        if self.texture.is_none() {
            let image = ImageData::Color(self.tile.thumb.clone()?);
            self.texture = Some(ctx.load_texture("share", image, TextureOptions::LINEAR));
        }
        self.texture.as_ref()
    }

    pub fn part(&self) -> f32 {
        if self.tile.size == 0 { 0. } else { self.tile.got as f32 / self.tile.size as f32 }
    }
}

/// Lời hỏi đang chờ người dùng trả lời.
#[derive(Clone)]
pub enum Ask {
    Guest(Guest),
    /// Mình đang làm quen với máy khác.
    Meet(Meet),
    Files(Tile),
}

impl Ask {
    pub fn first(view: &View) -> Option<Self> {
        let files = || view.tiles.iter().find(|tile| tile.step == Step::Waiting);
        let guest = view.guests.first().cloned().map(Self::Guest);
        let meet = || view.meet.clone().map(Self::Meet);
        guest.or_else(meet).or_else(|| files().cloned().map(Self::Files))
    }

    /// Đổi khi câu hỏi hoặc các nút đổi.
    pub fn id(&self) -> (Id, bool, bool) {
        match self {
            Self::Guest(guest) => (guest.id, false, false),
            Self::Meet(meet) => (meet.id, meet.code.is_some(), meet.sure),
            Self::Files(tile) => (tile.id, false, false),
        }
    }

    /// Số để so với màn hình của máy kia.
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Guest(guest) => guest.code.as_deref(),
            Self::Meet(meet) => meet.code.as_deref(),
            Self::Files(_) => None,
        }
    }

    /// Chỉ có nút thôi, vì còn phải chờ máy kia.
    pub fn waiting(&self) -> bool {
        matches!(self, Self::Meet(meet) if meet.code.is_none() || meet.sure)
    }
}

/// Việc vừa xong, để báo bằng lời.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Sent(Id),
    Got(Id),
}

/// Người dùng đang làm gì với widget.
#[derive(Clone, Copy, Default)]
pub struct Cue {
    /// Con trỏ, khi ở trong widget.
    pub pointer: Option<Vec2>,
    /// Đang mang file ở trên widget.
    pub carrying: bool,
    /// Ô giữa nhận những file đó.
    pub opens: bool,
    /// Máy dưới con trỏ.
    pub aim: Option<Id>,
    /// Ô giữa dưới con trỏ.
    pub core: bool,
    /// Có hàng file để giấy rơi xuống.
    pub tray: bool,
}

/// Thẻ liên kết: đường đang chọn, tình trạng của nó, và mã QR nếu đã có.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub way: Way,
    pub gate: Gate,
    /// Chưa cài `cloudflared`.
    pub bare: bool,
    /// Đã vào Wi-Fi của máy này, giờ tới bước mở trang.
    pub second: bool,
    pub link: Option<Arc<Link>>,
}

impl Face {
    pub fn of(view: &View) -> Option<Self> {
        let ways = &view.ways;
        let link = match view.card.as_ref()? {
            Card::Code(link) => Some(link.clone()),
            Card::Shut => None,
        };
        Some(Self {
            way: ways.now,
            gate: ways.gate(ways.now),
            bare: ways.now == Way::Far && ways.tool == Some(false),
            second: ways.now == Way::Own && ways.second,
            link,
        })
    }

    /// Cùng một nội dung, có khi chỉ khác mã.
    fn like(&self, new: &Self) -> bool {
        let bones = |f: &Self| (f.way, f.gate, f.bare, f.second, f.link.is_some());
        bones(self) == bones(new)
    }
}

#[derive(Default)]
pub struct Stage {
    started: bool,
    /// 0 là tắt chia sẻ, 1 là đang bật.
    pub power: Spring,
    /// Ô giữa mở ra khi có file kéo vào.
    pub open: Spring,
    pub lit: Spring,
    /// 0 là ô giữa, 1 là thẻ liên kết.
    pub flip: Spring,
    /// Thẻ đang lật sang nội dung khác: đi từ 1 về 0, qua nửa đường thì đổi.
    pub spin: f32,
    /// Giờ của hình đang chờ trên thẻ.
    pub wait: f32,
    pub bubble: Spring,
    flow: Spring,
    /// Bao lâu nữa thì sóng gọi lại lan ra.
    ring: f32,
    /// Quãng đường nét đứt của quỹ đạo đã chạy.
    pub turn: f32,
    /// Giờ của những thứ lắc lư khi có file kéo vào.
    pub time: f32,
    pub planets: Vec<Planet>,
    pub papers: Vec<Paper>,
    pub waves: Vec<Wave>,
    pub events: Vec<Event>,
    pub slots: Vec<Slot>,
    /// Ô đầu tiên đang thấy ở hàng file.
    pub first: usize,
    pub scroll: Spring,
    /// Thẻ và lời hỏi gần nhất, còn được vẽ trong lúc lật về hay trượt xuống.
    pub face: Option<Face>,
    pub ask: Option<Ask>,
}

impl Stage {
    /// Máy ở gần `at`. Đang mang file thì bắt từ xa hơn cho dễ thả.
    pub fn aim(&self, at: Vec2, carrying: bool) -> Option<Id> {
        if self.flip.at > 0.5 {
            return None;
        }
        let reach = PLANET * if carrying { 1.9 } else { 1.2 };
        let near = self.planets.iter().filter(|p| !p.gone);
        let near = near.map(|p| ((p.at() - at).length(), p.peer.id));
        near.filter(|(far, _)| *far < reach).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, id)| id)
    }

    pub fn planet(&self, id: Id) -> Option<&Planet> {
        self.planets.iter().find(|p| p.peer.id == id)
    }

    /// Ném các tờ giấy từ chỗ vừa thả tới đích.
    pub fn throw(&mut self, count: usize, from: Vec2, to: Spot) {
        for i in 0..count.min(5) {
            let side = if i % 2 == 0 { 1. } else { -1. };
            let bend = side * (0.18 + 0.07 * i as f32);
            let from = Spot::At(from);
            self.papers.push(Paper { from, to, age: -0.07 * i as f32, bend });
        }
    }

    /// Các tờ giấy đứng yên giữa đường, cho ảnh mẫu.
    pub fn freeze(&mut self, all: &[(Spot, Spot, f32)]) {
        let paper = |&(from, to, part)| Paper { from, to, age: part * FLIGHT, bend: 0.1 };
        self.papers = all.iter().map(paper).collect();
    }

    /// Đi tiếp `dt` giây về phía `view`. Trả về `true` khi còn thứ đang chuyển động.
    pub fn follow(&mut self, view: &View, cue: &Cue, dt: f32) -> bool {
        // Lần vẽ đầu hiện ngay hình cuối, không diễn lại từ đầu.
        let dt = if self.started { dt.min(LONGEST) } else { f32::INFINITY };
        self.started = true;
        self.step(view, cue, dt)
    }

    /// Như [`Stage::follow`] nhưng tới thẳng hình cuối.
    pub fn jump(&mut self, view: &View, cue: &Cue) {
        self.started = true;
        self.papers.clear();
        self.waves.clear();
        self.step(view, cue, f32::INFINITY);
    }

    fn step(&mut self, view: &View, cue: &Cue, dt: f32) -> bool {
        let still = dt.is_infinite();
        let goal = |yes: bool| if yes { 1. } else { 0. };
        let mut waiting = false;
        if let Some(new) = Face::of(view) {
            waiting = new.gate == Gate::Opening && !still;
            let fits = self.face.as_ref().is_some_and(|old| old.like(&new));
            let hidden = still || self.flip.at < 0.5;
            if hidden {
                self.spin = 0.;
            } else if !fits && self.spin <= 0. {
                self.spin = 1.;
            }
            self.spin = (self.spin - dt / SPIN).max(0.);
            if fits || hidden || self.spin < 0.5 {
                self.face = Some(new);
            }
        }
        self.wait = if waiting { self.wait + dt } else { 0. };
        let ask = Ask::first(view);
        let asking = ask.is_some();
        if asking {
            // Câu mới trượt lên từ đầu, kẻo bấm đúp vào câu trước lại trả lời luôn câu này.
            if !still && self.ask.as_ref().map(Ask::id) != ask.as_ref().map(Ask::id) {
                self.bubble = Spring::default();
            }
            self.ask = ask;
        }
        let sending = view.peers.iter().any(|p| p.running);
        let receiving = view.tiles.iter().any(|t| t.step == Step::Running);
        let busy = cue.carrying || sending || receiving;
        let mut moving = self.power.pull(goal(view.on), SOFT, dt);
        moving |= self.open.pull(goal(cue.opens), BOUNCY, dt);
        moving |= self.lit.pull(goal(cue.core), QUICK, dt);
        moving |= self.flip.pull(goal(view.card.is_some()), SOFT, dt);
        moving |= waiting || self.spin > 0.;
        moving |= self.bubble.pull(goal(asking), (15., 0.75), dt);
        moving |= self.flow.pull(goal(busy && !still), (4., 1.), dt);
        if !still {
            self.turn = (self.turn + self.flow.at * 24. * dt) % 9.;
            self.time = if self.open.at > 0.01 { self.time + dt } else { 0. };
        }
        moving |= busy;

        moving |= self.move_planets(view, cue, dt);
        moving |= self.move_slots(view, dt);
        let last = self.slots.iter().filter(|s| !s.gone).count().saturating_sub(1);
        self.first = self.first.min(last);
        moving |= self.scroll.pull(self.first as f32, SOFT, dt);
        if still {
            return false;
        }
        self.puff(cue.tray, dt);
        self.ring = if view.meet.is_some() { self.ring - dt } else { 0. };
        if self.ring < 0.
            && let Some(meet) = &view.meet
        {
            self.ring = RING;
            let near = self.planet(meet.id).is_some();
            let spot = if near { Spot::Planet(meet.id) } else { Spot::Core };
            self.waves.push(Wave { spot, age: 0. });
        }
        for paper in &mut self.papers {
            paper.age += dt;
        }
        // Tờ vừa tới đích thì đích gợn một vòng nhỏ; đang truyền liên tục thì thôi.
        self.papers.retain(|p| p.age < FLIGHT);
        for wave in &mut self.waves {
            wave.age += dt;
        }
        self.waves.retain(|w| w.age < WAVE);
        moving || view.meet.is_some() || !self.papers.is_empty() || !self.waves.is_empty()
    }

    fn move_planets(&mut self, view: &View, cue: &Cue, dt: f32) -> bool {
        let still = dt.is_infinite();
        let all: Vec<_> = view.all().collect();
        let count = all.len();
        let angle = |i: usize| START + TAU * i as f32 / count.max(1) as f32;
        for planet in &mut self.planets {
            planet.gone = !all.iter().any(|p| p.id == planet.peer.id);
        }
        for (i, &peer) in all.iter().enumerate() {
            if let Some(planet) = self.planets.iter_mut().find(|p| p.peer.id == peer.id) {
                if planet.peer.near && !peer.near && !still {
                    // Vừa liên kết xong thì sáng lên một nhịp.
                    self.waves.push(Wave { spot: Spot::Planet(peer.id), age: 0. });
                }
                if peer.sent > planet.peer.sent {
                    self.events.push(Event::Sent(peer.id));
                    if !still {
                        planet.cheer = 0.;
                        self.waves.push(Wave { spot: Spot::Planet(peer.id), age: 0. });
                    }
                }
                planet.peer = peer.clone();
                continue;
            }
            self.planets.push(Planet {
                peer: peer.clone(),
                angle: Spring::new(angle(i)),
                far: Spring::default(),
                lean: Default::default(),
                size: Spring::default(),
                lit: Spring::default(),
                ring: Spring::new(peer.sending.unwrap_or(0.)),
                cheer: CHEER,
                puff: (0., 0.),
                gone: false,
            });
            if !still && !peer.near {
                self.waves.push(Wave { spot: Spot::Core, age: 0. });
            }
        }
        let mut moving = false;
        for planet in &mut self.planets {
            let id = planet.peer.id;
            let index = all.iter().position(|p| p.id == id);
            let aimed = cue.aim == Some(id);
            if let Some(i) = index {
                moving |= planet.angle.pull(angle(i), SOFT, dt);
            }
            // Đang hiện mã QR thì máy mới đợi trong ô giữa, lật về rồi mới bay ra.
            if self.flip.at < 0.5 || still || planet.gone {
                let far = if planet.gone { 1.7 } else { 1. };
                moving |= planet.far.pull(far, (8., 0.62), dt);
                let size = match (planet.gone, aimed, cue.carrying) {
                    (true, ..) => 0.,
                    (_, true, true) => 1.34,
                    (_, true, false) => 1.1,
                    (_, false, true) => 1.05,
                    _ if planet.peer.near => 0.84,
                    _ => 1.,
                };
                moving |= planet.size.pull(size, BOUNCY, dt);
            } else {
                moving = true;
            }
            let lean = match cue.pointer.filter(|_| cue.carrying) {
                Some(at) if aimed => (at - planet.home()) * 0.3,
                Some(at) => {
                    let way = at - planet.home();
                    way.normalized() * 9. * (1. - way.length() / 230.).max(0.)
                }
                None => Vec2::ZERO,
            };
            moving |= planet.lean[0].pull(lean.x, SOFT, dt);
            moving |= planet.lean[1].pull(lean.y, SOFT, dt);
            moving |= planet.lit.pull(if aimed { 1. } else { 0. }, QUICK, dt);
            let cheering = planet.cheer < CHEER;
            let part = planet.peer.sending.unwrap_or(if cheering { 1. } else { 0. });
            moving |= planet.ring.pull(part, QUICK, dt);
            planet.cheer = if still { CHEER } else { (planet.cheer + dt).min(CHEER) };
            moving |= cheering && !still;
        }
        self.planets.retain(|p| !p.gone || (p.size.at > 0.02 && !still));
        moving
    }

    fn move_slots(&mut self, view: &View, dt: f32) -> bool {
        let still = dt.is_infinite();
        // Mới nhất đứng đầu. Lượt chờ đồng ý nằm ở lời hỏi, chưa vào hàng.
        let shown: Vec<_> = view.tiles.iter().rev().filter(|t| t.step != Step::Waiting).collect();
        for slot in &mut self.slots {
            slot.gone = !shown.iter().any(|t| t.id == slot.tile.id);
        }
        let mut moving = false;
        for (i, tile) in shown.into_iter().enumerate() {
            let at = i as f32;
            if let Some(slot) = self.slots.iter_mut().find(|s| s.tile.id == tile.id) {
                if tile.step == Step::Done && slot.tile.step == Step::Running {
                    self.events.push(Event::Got(tile.id));
                    if !still {
                        slot.cheer = 0.;
                        self.waves.push(Wave { spot: Spot::Slot(tile.id), age: 0. });
                    }
                }
                slot.tile = tile.clone();
                moving |= slot.x.pull(at, SOFT, dt);
                continue;
            }
            self.slots.push(Slot {
                tile: tile.clone(),
                x: Spring::new(at),
                size: Spring::default(),
                ring: Spring::default(),
                cheer: CHEER,
                puff: (0., 0.),
                texture: None,
                gone: false,
            });
            // Có file mới thì cuộn về đầu hàng cho thấy.
            self.first = 0;
        }
        for slot in &mut self.slots {
            moving |= slot.size.pull(if slot.gone { 0. } else { 1. }, BOUNCY, dt);
            let part = if slot.tile.step == Step::Running { slot.part() } else { 1. };
            moving |= slot.ring.pull(part, QUICK, dt);
            moving |= slot.cheer < CHEER && !still;
            slot.cheer = if still { CHEER } else { (slot.cheer + dt).min(CHEER) };
        }
        self.slots.retain(|s| !s.gone || (s.size.at > 0.02 && !still));
        moving
    }

    /// Thả giấy dọc đường khi dữ liệu thật sự đang chạy.
    fn puff(&mut self, tray: bool, dt: f32) {
        let due = |(wait, seen): &mut (f32, f32), now: f32, on: bool| {
            *wait = (*wait - dt).max(0.);
            let go = on && *wait == 0. && now != *seen;
            if go {
                (*wait, *seen) = (PUFF, now);
            }
            go
        };
        let mut new = Vec::new();
        for planet in &mut self.planets {
            let part = planet.peer.sending.unwrap_or(0.);
            if due(&mut planet.puff, part, planet.peer.running) {
                new.push((Spot::Core, Spot::Planet(planet.peer.id)));
            }
        }
        for slot in &mut self.slots {
            let running = slot.tile.step == Step::Running;
            if due(&mut slot.puff, slot.tile.got as f32, running)
                && let Some(from) = slot.tile.from
            {
                let to = if tray { Spot::Slot(slot.tile.id) } else { Spot::Core };
                new.push((Spot::Planet(from), to));
            }
        }
        for (from, to) in new {
            let bend = if self.papers.len().is_multiple_of(2) { 0.1 } else { -0.1 };
            self.papers.push(Paper { from, to, age: 0., bend });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::hub::{Door, Kind};
    use super::*;
    use std::time::{Duration, Instant};

    const FRAME: f32 = 1. / 60.;

    fn peer(id: Id) -> Peer {
        let name = format!("Máy {id}");
        let kind = Kind::Phone;
        Peer {
            id,
            name,
            kind,
            online: true,
            near: false,
            direct: false,
            sending: None,
            running: false,
            asked: false,
            sent: 0,
        }
    }

    fn tile(id: Id, step: Step, got: u64) -> Tile {
        Tile {
            id,
            from: Some(1),
            sender: "Máy 1".into(),
            name: "ảnh.jpg".into(),
            folder: false,
            count: 1,
            size: 100,
            got,
            step,
            paths: Arc::default(),
            thumb: None,
        }
    }

    fn view(peers: Vec<Peer>, tiles: Vec<Tile>) -> View {
        View { on: true, door: Door::Open(47820), peers, tiles, ..Default::default() }
    }

    /// Số khung hình tới khi đứng yên.
    fn settle(stage: &mut Stage, view: &View, cue: &Cue) -> usize {
        let frames = (0..600).take_while(|_| stage.follow(view, cue, FRAME)).count();
        assert!(frames < 600, "không bao giờ dừng");
        // Đã dừng thì dừng hẳn.
        assert!((0..100).all(|_| !stage.follow(view, cue, FRAME)));
        frames
    }

    #[test]
    fn everything_comes_to_rest() {
        let mut stage = Stage::default();
        let quiet = Cue::default();
        assert_eq!(settle(&mut stage, &View::default(), &quiet), 0);
        let one = view(vec![peer(1)], vec![]);
        assert!(settle(&mut stage, &one, &quiet) > 10);
        let two = view(vec![peer(1), peer(2)], vec![tile(9, Step::Done, 100)]);
        assert!(settle(&mut stage, &two, &quiet) > 10);
        for (i, planet) in stage.planets.iter().enumerate() {
            let a = START + TAU * i as f32 / 2.;
            let home = vec2(a.cos() * REACH.x, a.sin() * REACH.y);
            assert!((planet.at() - home).length() < 0.01);
            assert_eq!(planet.size.at, 1.);
        }
        let hover = Cue { pointer: Some(vec2(80., -40.)), aim: Some(1), ..quiet };
        settle(&mut stage, &two, &hover);
        // Máy ngắt kết nối bay khuất rồi biến mất.
        settle(&mut stage, &view(vec![peer(2)], vec![]), &quiet);
        assert_eq!(stage.planets.len(), 1);
        assert!(stage.slots.is_empty());
    }

    #[test]
    fn the_first_frame_shows_the_final_picture() {
        let now = Instant::now();
        let until = now + Duration::from_secs(180);
        let link = Arc::new(Link { url: "x".into(), from: now, until, side: 0, cells: vec![] });
        let mut all = view(vec![peer(1), peer(2)], vec![tile(9, Step::Done, 100)]);
        all.card = Some(Card::Code(link));
        let mut stage = Stage::default();
        assert!(!stage.follow(&all, &Cue::default(), FRAME));
        assert_eq!((stage.flip.at, stage.power.at), (1., 1.));
        assert!(stage.planets.iter().all(|p| p.size.at == 1. && p.far.at == 1.));
        assert!(stage.waves.is_empty() && stage.papers.is_empty());
        // Tắt chuyển động thì lần nào cũng tới thẳng nơi.
        all.card = None;
        all.peers.pop();
        stage.jump(&all, &Cue::default());
        assert_eq!((stage.flip.at, stage.planets.len()), (0., 1));
    }

    #[test]
    fn the_card_turns_over_to_show_something_else() {
        let mut all = view(vec![], vec![]);
        (all.card, all.ways.now) = (Some(Card::Shut), Way::Far);
        let (mut stage, quiet) = (Stage::default(), Cue::default());
        stage.follow(&all, &quiet, FRAME);
        assert_eq!(stage.face.as_ref().unwrap().gate, Gate::Shut);
        // Bấm mở: mặt cũ còn đó tới khi thẻ xoay được nửa vòng.
        all.ways.far = Gate::Opening;
        assert!(stage.follow(&all, &quiet, FRAME));
        assert_eq!(stage.face.as_ref().unwrap().gate, Gate::Shut);
        assert!(stage.spin > 0.5);
        for _ in 0..60 {
            // Còn chờ thì hình còn động.
            assert!(stage.follow(&all, &quiet, FRAME));
        }
        assert_eq!((stage.face.as_ref().unwrap().gate, stage.spin), (Gate::Opening, 0.));
        all.ways.far = Gate::Failed(super::super::hub::Snag::Offline);
        settle(&mut stage, &all, &quiet);
        // Tắt chuyển động thì đổi ngay.
        all.ways.now = Way::Own;
        stage.jump(&all, &quiet);
        assert_eq!((stage.face.as_ref().unwrap().way, stage.spin), (Way::Own, 0.));
    }

    #[test]
    fn papers_fly_only_while_data_moves() {
        let mut stage = Stage::default();
        let quiet = Cue { tray: true, ..Cue::default() };
        let mut busy = view(vec![peer(1)], vec![tile(9, Step::Running, 0)]);
        stage.follow(&busy, &quiet, FRAME);
        let mut most = 0;
        for i in 0..120 {
            busy.tiles[0].got = i / 2;
            assert!(stage.follow(&busy, &quiet, FRAME));
            most = most.max(stage.papers.len());
        }
        assert!((1..=3).contains(&most), "{most}");
        // Đứng mạng thì không còn tờ nào bay, dù lượt nhận chưa xong.
        for _ in 0..120 {
            stage.follow(&busy, &quiet, FRAME);
        }
        assert!(stage.papers.is_empty());
        // Xong thì ăn mừng một lát rồi thôi.
        busy.tiles[0] = tile(9, Step::Done, 100);
        stage.follow(&busy, &quiet, FRAME);
        assert!(stage.slots[0].cheer < CHEER && !stage.waves.is_empty());
        settle(&mut stage, &busy, &quiet);
    }

    #[test]
    fn the_next_question_slides_in_from_the_start() {
        let guest = |id| Guest {
            code: None,
            id,
            name: "Máy".into(),
            kind: Kind::Phone,
            ip: std::net::Ipv4Addr::LOCALHOST.into(),
        };
        let (mut stage, quiet) = (Stage::default(), Cue::default());
        let mut asking = view(vec![], vec![]);
        settle(&mut stage, &asking, &quiet);
        asking.guests = vec![guest(1), guest(2)];
        settle(&mut stage, &asking, &quiet);
        assert_eq!(stage.bubble.at, 1.);
        asking.guests.remove(0);
        stage.follow(&asking, &quiet, FRAME);
        assert!(stage.bubble.at < 0.5);
        settle(&mut stage, &asking, &quiet);
        assert_eq!((stage.bubble.at, stage.ask.as_ref().unwrap().id().0), (1., 2));
    }

    #[test]
    fn devices_are_easier_to_hit_while_carrying_files() {
        let mut stage = Stage::default();
        stage.follow(&view(vec![peer(1), peer(2)], vec![]), &Cue::default(), FRAME);
        let at = stage.planet(1).unwrap().at();
        assert_eq!(stage.aim(at, false), Some(1));
        assert_eq!(stage.aim(at + vec2(28., 0.), false), None);
        assert_eq!(stage.aim(at + vec2(28., 0.), true), Some(1));
        assert_eq!(stage.aim(Vec2::ZERO, true), None);
        // Con trỏ mang file tới gần thì máy nghiêng về phía nó.
        let pointer = at + vec2(20., 10.);
        let cue = Cue { pointer: Some(pointer), carrying: true, aim: Some(1), ..Cue::default() };
        for _ in 0..90 {
            assert!(stage.follow(&view(vec![peer(1), peer(2)], vec![]), &cue, FRAME));
        }
        let left = (stage.planet(1).unwrap().at() - pointer).length();
        assert!(left < (at - pointer).length() - 4.);
    }

    #[test]
    fn springs_survive_long_frames() {
        for pace in [QUICK, SOFT, BOUNCY, (30., 0.4)] {
            let mut spring = Spring::default();
            for _ in 0..200 {
                spring.pull(1., pace, 0.25);
                assert!((-1. ..=3.).contains(&spring.at), "{pace:?} {}", spring.at);
            }
            assert_eq!(spring.at, 1.);
        }
    }
}
