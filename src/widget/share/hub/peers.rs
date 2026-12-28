//! Các máy tính khác cài TomoWidget: đang ở gần, đang làm quen, và đã liên kết.
//!
//! Hai máy đã quen chỉ cần một bên gọi được bên kia. Bên gọi vừa đẩy file của mình sang, vừa lấy
//! file bên kia muốn gửi, nên một chiều bị tường lửa chặn thì vẫn dùng được cả hai chiều.

use super::super::dial::Session;
use super::super::key::{Key, Own, code, nonce, sha};
use super::super::peer;
use super::{Device, Guest, Hub, Id, Kind, Knock, MOST_GUESTS, Peer, State, Trouble, Visit, Who};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Không nghe lời chào trong chừng này thì máy đó đã tắt chia sẻ hoặc đi khỏi.
const GONE: Duration = Duration::from_secs(16);
const MOST_NEAR: usize = 32;
/// Gọi lại một máy vừa nghe thấy, và một máy chỉ nhớ địa chỉ cũ.
const SOON: Duration = Duration::from_secs(5);
const LATER: Duration = Duration::from_secs(20);
/// Máy nhường gọi thì đợi thêm chừng này, để hai máy khỏi gọi nhau cùng lúc.
const YIELD: Duration = Duration::from_secs(3);

/// Hai máy đã quen đang nối theo chiều nào.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    #[default]
    Apart,
    /// Mình gọi sang máy kia.
    Calling,
    /// Máy kia gọi vào.
    Serving,
}

/// Phần chỉ có ở máy cài TomoWidget.
pub struct Mate {
    pub key: Key,
    /// Địa chỉ gần nhất.
    pub at: Option<SocketAddr>,
    pub way: Way,
    /// Cuộc gọi đang chạy, kể cả lúc còn đang nối.
    pub session: Option<Arc<Session>>,
    tried: Option<Instant>,
    heard: Option<Instant>,
}

/// Máy chào trong cùng mạng mà chưa liên kết.
pub struct Near {
    id: Id,
    /// Phần đầu của dấu.
    short: String,
    name: String,
    kind: Kind,
    at: SocketAddr,
    heard: Instant,
}

/// Lời chào, cả khi phát trong mạng lẫn khi gọi thẳng.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hello {
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
    /// Cổng máy đó đang nghe. 0 là không mở cổng nào.
    #[serde(default)]
    pub port: u16,
}

/// Đang làm quen với một máy, do mình bấm trước.
pub struct Meeting {
    id: Id,
    name: String,
    kind: Kind,
    code: Option<String>,
    /// Biết từ lúc bắt tay xong.
    key: Option<Key>,
    sure: bool,
    session: Arc<Session>,
}

/// Như giao diện nhìn thấy.
#[derive(Clone, Debug, PartialEq)]
pub struct Meet {
    pub id: Id,
    pub name: String,
    pub kind: Kind,
    /// Số cần so. `None` là còn đang gọi.
    pub code: Option<String>,
    /// Người dùng đã xác nhận số giống nhau, giờ chờ máy kia.
    pub sure: bool,
}

/// Một máy tính nhớ trong file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Known {
    key: Key,
    name: String,
    #[serde(default)]
    kind: Kind,
    #[serde(default)]
    at: Option<SocketAddr>,
}

/// Lời hứa của máy gọi tới: nộp dấu của số bí mật trước, mở ra sau.
pub struct Promise {
    pub key: Key,
    commit: [u8; 32],
    nonce: [u8; 32],
    at: Option<SocketAddr>,
    /// Đã mở số nên hỏi người dùng được rồi.
    pub open: bool,
}

impl Promise {
    pub fn parts(&self) -> (Key, Option<SocketAddr>) {
        (self.key, self.at)
    }
}

/// Cuộc gọi kết thúc thế nào.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// Đứt, hoặc máy kia tắt chia sẻ. Sẽ gọi lại.
    Lost,
    /// Máy kia không còn nhận ra mình.
    Forgotten,
}

impl State {
    pub(super) fn mate(&mut self, id: Id) -> Option<&mut Mate> {
        self.device(id)?.mate.as_mut()
    }

    fn by_key(&self, key: Key) -> Option<&Device> {
        self.devices.iter().find(|d| d.mate.as_ref().is_some_and(|m| m.key == key))
    }

    /// Nhớ một máy tính vừa được cả hai bên đồng ý.
    fn link_mate(&mut self, key: Key, who: &Who, at: Option<SocketAddr>, id: Id) -> Option<Id> {
        let short = key.short();
        self.near.retain(|n| n.short != short);
        self.knocks.retain(|k| {
            // Lời xin đang được trả lời thì để lại, máy kia còn chờ nghe.
            let same = k.promise.as_ref().is_some_and(|p| p.key == key);
            !same || k.guest.id == id
        });
        if let Some(old) = self.by_key(key).map(|d| d.id) {
            let name = self.free_name(&who.name, Some(old));
            let device = self.device(old)?;
            (device.name, device.kind) = (name, who.kind);
            if let Some(mate) = &mut device.mate {
                mate.at = at.or(mate.at);
                mate.tried = Some(Instant::now());
            }
            return Some(old);
        }
        self.make_room()?;
        let mut device = Device::new(id, self.free_name(&who.name, None), who.kind);
        device.mate = Some(Mate::new(key, at));
        self.devices.push(device);
        Some(id)
    }

    /// Người dùng cho máy trong lời xin này vào.
    pub(super) fn accept_mate(
        &mut self,
        guest: &Guest,
        (key, at): (Key, Option<SocketAddr>),
    ) -> Option<Id> {
        let who = Who { name: guest.name.clone(), kind: guest.kind };
        self.link_mate(key, &who, at, guest.id)
    }

    /// Mã nên dùng cho máy có dấu này, để hình của nó trên quỹ đạo không phải bay ra rồi bay vào.
    fn id_for(&mut self, key: Key) -> Id {
        let short = key.short();
        let near = self.near.iter().find(|n| n.short == short).map(|n| n.id);
        near.unwrap_or_else(|| self.new_id())
    }

    pub(super) fn near(&self) -> Vec<Peer> {
        let near = self.near.iter().map(|n| Peer {
            id: n.id,
            name: n.name.clone(),
            kind: n.kind,
            online: true,
            near: true,
            direct: true,
            sending: None,
            running: false,
            asked: false,
            sent: 0,
        });
        near.collect()
    }

    pub(super) fn meet(&self) -> Option<Meet> {
        self.meeting.as_ref().map(|m| Meet {
            id: m.id,
            name: m.name.clone(),
            kind: m.kind,
            code: m.code.clone(),
            sure: m.sure,
        })
    }

    pub(super) fn known(&self) -> Vec<Known> {
        let mates = self.devices.iter().filter_map(|d| Some((d, d.mate.as_ref()?)));
        let known = mates.map(|(d, mate)| Known {
            key: mate.key,
            name: d.name.clone(),
            kind: d.kind,
            at: mate.at,
        });
        known.collect()
    }

    pub(super) fn remember(&mut self, known: Vec<Known>) {
        for one in known {
            let (id, who) = (self.new_id(), Who { name: one.name, kind: one.kind });
            if let Some(id) = self.link_mate(one.key, &who, one.at, id)
                && let Some(device) = self.device(id)
            {
                device.online = false;
                if let Some(mate) = &mut device.mate {
                    mate.tried = None;
                }
            }
        }
    }

    /// Ngừng mọi cuộc gọi với các máy tính, nhưng vẫn nhớ chúng. Trả về `true` nếu có gì đổi.
    pub(super) fn hang_up_all(&mut self) -> bool {
        let mut changed = !self.near.is_empty() || self.meeting.is_some();
        self.near.clear();
        if let Some(meeting) = self.meeting.take() {
            meeting.session.stop();
        }
        for device in &mut self.devices {
            let Some(mate) = &mut device.mate else { continue };
            if let Some(session) = mate.session.take() {
                session.stop();
            }
            changed |= device.online || mate.way != Way::Apart;
            (mate.way, mate.tried, mate.heard) = (Way::Apart, None, None);
            device.online = false;
        }
        changed
    }

    pub(super) fn expire_mates(&mut self) -> bool {
        let before = self.near.len();
        self.near.retain(|n| n.heard.elapsed() < GONE);
        for device in &mut self.devices {
            if let Some(mate) = device.mate.as_mut().filter(|m| m.way == Way::Serving)
                && !device.online
            {
                mate.way = Way::Apart;
            }
        }
        self.near.len() != before
    }
}

impl Mate {
    fn new(key: Key, at: Option<SocketAddr>) -> Self {
        // Vừa làm quen xong thì bên bấm trước sẽ gọi ngay, bên này khỏi gọi.
        let tried = Some(Instant::now());
        Self { key, at, way: Way::Apart, session: None, tried, heard: None }
    }

    /// Đã tới lúc gọi máy này chưa. `gentle` là mình nhường cho máy kia gọi trước.
    fn due(&self, gentle: bool, seen: Instant) -> bool {
        let fresh = self.heard.is_some_and(|at| at.elapsed() < GONE);
        let pause = if fresh { SOON } else { LATER };
        self.way == Way::Apart
            && self.session.is_none()
            && self.tried.is_none_or(|at| at.elapsed() > pause)
            && (!gentle || seen.elapsed() > YIELD)
    }
}

impl Hub {
    /// Khóa của máy này, tạo ở lần đầu cần tới.
    pub fn own(&self) -> &Arc<Own> {
        self.own.get_or_init(|| Arc::new(Own::new()))
    }

    /// Lời chào của máy này.
    pub fn hello(&self) -> Hello {
        let port = if let super::Door::Open(port) = self.lock().door { port } else { 0 };
        Hello { name: super::super::net::host_name(), kind: Kind::Computer, port }
    }

    // ------------------------------------------------------------ máy ở gần

    /// Địa chỉ của máy này ở từng card mạng.
    pub fn places(&self) -> Vec<Ipv4Addr> {
        let state = self.lock();
        let own = state.ways.own_address().filter(|_| state.ways.own == super::Gate::Open);
        state.addresses.iter().map(|a| a.ip).chain(own).collect()
    }

    /// Nghe thấy một máy chào trong mạng. Trả về `true` nếu nó vừa mới tới.
    pub fn heard(&self, short: &str, hello: &Hello, ip: IpAddr) -> bool {
        if short == self.own().key.short() {
            return false;
        }
        if hello.port == 0 {
            // Máy đó chào để đi.
            let mut state = self.lock();
            let before = state.near.len();
            state.near.retain(|n| n.short != short || n.at.ip() != ip);
            state.version += u64::from(state.near.len() != before);
            return false;
        }
        let at = SocketAddr::new(ip, hello.port);
        let now = Instant::now();
        let mut state = self.lock();
        let mut mates = state.devices.iter_mut().filter_map(|d| d.mate.as_mut());
        if let Some(mate) = mates.find(|m| m.key.short() == short) {
            let new = mate.heard.is_none_or(|at| at.elapsed() > GONE);
            if new || (mate.way == Way::Apart && mate.at != Some(at)) {
                mate.tried = None;
            }
            mate.heard = Some(now);
            if mate.way == Way::Apart {
                mate.at = Some(at);
            }
            return new;
        }
        let name: String = hello.name.chars().filter(|c| !c.is_control()).take(28).collect();
        if let Some(near) = state.near.iter_mut().find(|n| n.short == short) {
            (near.at, near.heard) = (at, now);
            if near.name != name {
                near.name = name;
                state.version += 1;
            }
            return false;
        }
        if state.near.len() < MOST_NEAR {
            let id = state.new_id();
            let short = short.to_owned();
            state.near.push(Near { id, short, name, kind: hello.kind, at, heard: now });
            state.version += 1;
        }
        true
    }

    /// Thôi tìm: quên hết những máy đã nghe thấy.
    pub(super) fn deaf(&self) {
        self.change(|state| state.near.clear());
    }

    // ------------------------------------------------------------ làm quen: bên gọi

    /// Đưa file cho một máy trên quỹ đạo. Chưa liên kết thì làm quen trước, xong mới gửi.
    pub fn give(self: &Arc<Self>, paths: Vec<PathBuf>, to: Id) {
        let near = self.change(|state| {
            let near = state.near.iter().any(|n| n.id == to);
            if near {
                state.waiting.extend(paths.iter().cloned());
            }
            near
        });
        if near { self.meet(to) } else { self.send(paths, to) }
    }

    /// Người dùng muốn liên kết với một máy ở gần.
    pub fn meet(self: &Arc<Self>, near: Id) {
        let found = {
            let state = self.lock();
            let near = state.near.iter().find(|n| n.id == near);
            near.map(|n| (n.id, n.name.clone(), n.kind, n.at))
        };
        if let Some((id, name, kind, at)) = found {
            self.start_meeting(id, name, kind, move || Some(at));
        }
    }

    /// Người dùng gõ địa chỉ hoặc dán liên kết của máy kia.
    pub fn meet_at(self: &Arc<Self>, text: &str) {
        let place = peer::place(text);
        let (id, name) = (self.lock().new_id(), place.0.clone());
        self.start_meeting(id, name, Kind::Computer, move || peer::find(&place));
    }

    fn start_meeting(
        self: &Arc<Self>,
        id: Id,
        name: String,
        kind: Kind,
        at: impl FnOnce() -> Option<SocketAddr> + Send + 'static,
    ) {
        let session = Arc::<Session>::default();
        let own = session.clone();
        self.change(|state| {
            let new = Meeting { id, name, kind, code: None, key: None, sure: false, session };
            if let Some(old) = state.meeting.replace(new) {
                old.session.stop();
            }
        });
        let hub = self.clone();
        std::thread::spawn(move || {
            let end =
                at().ok_or(Trouble::Unreachable).and_then(|at| peer::meet(&hub, id, at, &own));
            if let Err(why) = end {
                hub.miss(id, why);
            }
        });
    }

    /// Đã biết số cần so. Trả về `false` khi người dùng đã đổi ý.
    pub fn compare(&self, id: Id, hello: &Hello, key: Key, code: String) -> bool {
        self.change(|state| {
            let Some(meeting) = state.meeting.as_mut().filter(|m| m.id == id) else { return false };
            meeting.name.clone_from(&hello.name);
            (meeting.kind, meeting.key, meeting.code) = (hello.kind, Some(key), Some(code));
            true
        })
    }

    /// Người dùng trả lời hai số có giống nhau không.
    pub fn confirm(&self, yes: bool) {
        self.change(|state| {
            if yes && let Some(meeting) = &mut state.meeting {
                meeting.sure = true;
            } else if let Some(meeting) = state.meeting.take() {
                meeting.session.stop();
                state.waiting.clear();
            }
        });
    }

    /// Đợi người dùng xác nhận số. `false` là đã hủy hoặc để quá lâu.
    pub fn confirmed(&self, id: Id, patience: Duration) -> bool {
        let sure = |state: &mut State| match state.meeting.as_ref().filter(|m| m.id == id) {
            Some(meeting) => meeting.sure.then_some(true),
            None => Some(false),
        };
        self.wait(patience, &|| true, sure).unwrap_or(false)
    }

    /// Cả hai bên đã đồng ý.
    pub fn met(self: &Arc<Self>, id: Id, key: Key, at: SocketAddr) {
        let linked = self.change(|state| {
            let meeting = state.meeting.take_if(|m| m.id == id)?;
            let who = Who { name: meeting.name, kind: meeting.kind };
            state.link_mate(key, &who, Some(at), id)
        });
        if let Some(id) = linked {
            self.call(id);
            self.welcome(id);
        }
    }

    /// Máy kia cũng đang bấm làm quen với máy này, và cuộc của nó được giữ lại.
    pub fn give_way(&self, id: Id) {
        self.change(|state| state.meeting.take_if(|m| m.id == id));
    }

    fn miss(&self, id: Id, why: Trouble) {
        self.change(|state| {
            if state.meeting.take_if(|m| m.id == id).is_some() {
                state.note = Some((why, Instant::now()));
                state.waiting.clear();
            }
        });
    }

    // ------------------------------------------------------------ làm quen: bên được gọi

    /// Một máy muốn làm quen và nộp lời hứa. Trả về số bí mật của mình.
    pub fn promise(
        &self,
        key: Key,
        ip: IpAddr,
        hello: &Hello,
        commit: [u8; 32],
    ) -> Result<[u8; 32], u16> {
        let own = self.own().key;
        self.change(|state| {
            if state.locked(ip) {
                return Err(429);
            }
            // Hai người cùng bấm một lúc thì hai màn hình sẽ hiện hai số khác nhau. Chỉ giữ một.
            let short = key.short();
            let near = state.near.iter().find(|n| n.short == short).map(|n| n.id);
            let same = |m: &mut Meeting| m.key == Some(key) || Some(m.id) == near;
            if own < key && state.meeting.as_mut().is_some_and(same) {
                return Err(409);
            }
            if let Some(mine) = state.meeting.take_if(same) {
                mine.session.stop();
            }
            state
                .knocks
                .retain(|k| k.guest.ip != ip && k.promise.as_ref().is_none_or(|p| p.key != key));
            if state.knocks.len() >= MOST_GUESTS {
                return Err(503);
            }
            let id = state.id_for(key);
            let known = state.by_key(key).map(|d| d.id);
            let guest = Guest {
                id: known.unwrap_or(id),
                name: state.free_name(&hello.name, known),
                kind: hello.kind,
                ip,
                code: None,
            };
            let at = (hello.port != 0).then(|| SocketAddr::new(ip, hello.port));
            let nonce = nonce();
            let promise = Promise { key, commit, nonce, at, open: false };
            state.knocks.push(Knock::new(guest, Some(promise)));
            Ok(nonce)
        })
    }

    /// Máy kia ngắt liên kết, hoặc thôi không xin nữa.
    pub fn goodbye(&self, key: Key) {
        self.change(|state| {
            state.knocks.retain(|k| k.promise.as_ref().is_none_or(|p| p.key != key));
            if let Some(id) = state.by_key(key).map(|d| d.id) {
                state.unlink(id);
            }
        });
    }

    /// Máy đó mở số bí mật của nó. Khớp với lời hứa thì hiện số để người dùng so. Trả về chuỗi để
    /// chờ câu trả lời.
    pub fn open_promise(&self, key: Key, theirs: [u8; 32]) -> Option<String> {
        let own = self.own().key;
        self.change(|state| {
            let index = state
                .knocks
                .iter()
                .position(|k| k.promise.as_ref().is_some_and(|p| p.key == key))?;
            let knock = &mut state.knocks[index];
            let promise = knock.promise.as_mut()?;
            if sha(&theirs) != promise.commit {
                state.knocks.remove(index);
                return None;
            }
            if !promise.open {
                promise.open = true;
                knock.guest.code = Some(code(key, own, &theirs, &promise.nonce));
            }
            Some(knock.secret.clone())
        })
    }

    // ------------------------------------------------------------ hai máy đã quen

    /// Nhận ra máy tính đã liên kết theo dấu của nó.
    pub fn visit_mate(self: &Arc<Self>, key: Key) -> Option<Visit> {
        let id = self.lock().by_key(key)?.id;
        self.visit_by(|d| d.id == id)
    }

    /// Máy kia gọi tới. Trả về `false` khi chính mình đang gọi sang nó và được ưu tiên.
    pub fn join(&self, device: Id, hello: &Hello, ip: IpAddr) -> bool {
        let own = self.own().key;
        self.change(|state| {
            let name = state.free_name(&hello.name, Some(device));
            let Some(one) = state.device(device) else { return false };
            let Some(mate) = &mut one.mate else { return false };
            if mate.way == Way::Calling && own < mate.key {
                return false;
            }
            mate.way = Way::Serving;
            // Hai máy vừa gọi nhau cùng lúc thì cuộc gọi của máy có dấu nhỏ hơn được giữ lại.
            if own > mate.key
                && let Some(session) = mate.session.take()
            {
                session.stop();
            }
            if hello.port != 0 {
                mate.at = Some(SocketAddr::new(ip, hello.port));
            }
            (one.name, one.kind) = (name, hello.kind);
            true
        })
    }

    /// Máy này đang được phép gọi vào.
    pub fn serves(&self, device: Id) -> bool {
        self.lock().mate(device).is_some_and(|m| m.way == Way::Serving)
    }

    /// Gọi những máy đã tới lượt.
    pub(super) fn dial(self: &Arc<Self>) {
        let own = self.own().key;
        let due: Vec<_> = {
            let state = self.lock();
            let due = |d: &&Device| {
                d.mate.as_ref().is_some_and(|m| m.at.is_some() && m.due(own > m.key, d.seen))
            };
            state.devices.iter().filter(due).map(|d| d.id).collect()
        };
        due.into_iter().for_each(|device| self.call(device));
    }

    fn call(self: &Arc<Self>, device: Id) {
        let session = Arc::<Session>::default();
        let found = {
            let mut state = self.lock();
            state.mate(device).filter(|m| m.way == Way::Apart).and_then(|mate| {
                mate.session = Some(session.clone());
                mate.tried = Some(Instant::now());
                Some((mate.key, mate.at?))
            })
        };
        let Some((key, at)) = found else { return };
        let hub = self.clone();
        std::thread::spawn(move || {
            let end = peer::call(&hub, device, key, at, &session);
            hub.hung_up(device, &session, end);
        });
    }

    /// Máy kia đã nhận cuộc gọi. Trả về `false` khi nó cũng vừa gọi vào và được ưu tiên.
    pub fn joined(&self, device: Id, session: &Arc<Session>, hello: &Hello) -> bool {
        let own = self.own().key;
        self.change(|state| {
            let name = state.free_name(&hello.name, Some(device));
            let Some(one) = state.device(device) else { return false };
            let Some(mate) = &mut one.mate else { return false };
            if session.over() || (mate.way == Way::Serving && own > mate.key) {
                return false;
            }
            mate.way = Way::Calling;
            mate.session = Some(session.clone());
            (one.name, one.kind) = (name, hello.kind);
            true
        })
    }

    fn hung_up(&self, device: Id, session: &Arc<Session>, end: End) {
        session.stop();
        self.change(|state| {
            let Some(mate) = state.mate(device) else { return };
            if mate.session.as_ref().is_some_and(|s| Arc::ptr_eq(s, session)) {
                mate.session = None;
                if mate.way == Way::Calling {
                    mate.way = Way::Apart;
                }
                mate.tried = Some(Instant::now());
            }
            if end == End::Forgotten {
                state.unlink(device);
            }
        });
    }

    /// Báo cho máy kia là mình ngắt liên kết, khi nó đang không gọi vào để tự biết.
    pub(super) fn say_goodbye(self: &Arc<Self>, key: Key, at: SocketAddr) {
        let own = self.own().clone();
        std::thread::spawn(move || peer::leave(own, key, at));
    }
}
