//! Việc chia sẻ của cả app: máy nào đang liên kết, file nào đang đi và đến.
//!
//! Mọi widget chia sẻ dùng chung một bản. Luồng máy chủ và luồng giao diện chỉ giữ khóa trong lúc
//! đọc ghi bộ nhớ, không bao giờ trong lúc đọc ghi file hay mạng.

mod incoming;
mod outgoing;
mod work;

pub use incoming::{Declared, Refusal};
pub use outgoing::Parcel;

use super::files::Incoming;
use super::net::Address;
use super::server::Line;
use eframe::egui::ColorImage;
use incoming::Arrival;
use outgoing::Offer;
use qrcodegen::{QrCode, QrCodeEcc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Mã trong QR dùng được trong chừng này.
pub const CODE_TIME: Duration = Duration::from_secs(180);
/// Sai mã chừng này lần thì phải đợi.
const WRONG: u32 = 5;
const LOCKED: Duration = Duration::from_secs(60);
/// Máy xin kết nối mà không ai trả lời thì thôi.
const ASK_TIME: Duration = Duration::from_secs(90);
const MOST_GUESTS: usize = 3;
pub const MOST_DEVICES: usize = 8;
/// Trang web chờ tin liên tục, nên im lặng lâu hơn chừng này là đã đóng.
const AWAY: Duration = Duration::from_secs(4);
/// Lời báo ngắn trên widget hiện trong chừng này.
const NOTE_TIME: Duration = Duration::from_secs(6);

pub type Id = u64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Phone,
    Tablet,
    Computer,
}

/// Máy kia tự giới thiệu.
#[derive(Clone, Debug, Deserialize)]
pub struct Who {
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
}

/// Cài đặt chung cho mọi widget chia sẻ.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wish {
    pub on: bool,
    /// Hỏi trước khi nhận file.
    pub ask: bool,
    pub folder: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Trouble {
    /// Ổ đĩa hết chỗ.
    Full,
    /// Không ghi được vào thư mục nhận.
    Folder,
    /// Không đọc được file muốn gửi.
    Missing,
    /// Máy kia mất liên lạc giữa chừng.
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    /// Chờ đồng ý.
    Waiting,
    Running,
    Done,
    Failed(Trouble),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Door {
    #[default]
    Closed,
    Open(u16),
    /// Không mở được cổng nào.
    Stuck,
}

/// Mã QR đang hiện.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub url: String,
    pub from: Instant,
    pub until: Instant,
    pub side: usize,
    /// Các ô, từng hàng một. `true` là ô đậm.
    pub cells: Vec<bool>,
}

// ---------------------------------------------------------------- phần giao diện nhìn thấy

/// Một máy đang liên kết.
#[derive(Clone, Debug, PartialEq)]
pub struct Peer {
    pub id: Id,
    pub name: String,
    pub kind: Kind,
    pub online: bool,
    /// Phần đã đi của những gì đang gửi tới máy này. `None` khi không gửi gì.
    pub sending: Option<f32>,
    /// Máy kia đang tải về, chứ không phải còn chờ bấm nút.
    pub running: bool,
    /// Số lượt gửi đã xong, để biết lúc nào vừa xong thêm một lượt.
    pub sent: u64,
}

/// Một máy đang xin kết nối.
#[derive(Clone, Debug, PartialEq)]
pub struct Guest {
    pub id: Id,
    pub name: String,
    pub kind: Kind,
    pub ip: IpAddr,
}

/// Một ô ở hàng dưới: một lượt gửi tới, có thể gồm nhiều file.
#[derive(Clone, Debug)]
pub struct Tile {
    pub id: Id,
    pub from: Option<Id>,
    pub sender: String,
    /// Tên file, hoặc tên thư mục. Nhiều thứ thì là tên của thứ đầu tiên.
    pub name: String,
    pub folder: bool,
    pub count: usize,
    pub size: u64,
    pub got: u64,
    pub step: Step,
    /// Những gì kéo ra được, có khi đã nhận xong.
    pub paths: Arc<[PathBuf]>,
    pub thumb: Option<Arc<ColorImage>>,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub on: bool,
    pub door: Door,
    pub addresses: Vec<Address>,
    /// Vị trí của địa chỉ đang dùng trong `addresses`.
    pub chosen: usize,
    pub link: Option<Arc<Link>>,
    pub peers: Vec<Peer>,
    pub guests: Vec<Guest>,
    pub tiles: Vec<Tile>,
    /// Số thứ đang nằm chờ chọn máy nhận.
    pub waiting: usize,
    pub note: Option<Trouble>,
    /// Đã có máy khác vào được, nên mạng và tường lửa đều thông.
    pub reached: bool,
}

// ---------------------------------------------------------------- bên trong

struct Device {
    id: Id,
    token: String,
    name: String,
    kind: Kind,
    /// Lần cuối nghe từ máy này, và số yêu cầu đang chạy.
    seen: Instant,
    open: u32,
    /// Trạng thái đã báo cho giao diện.
    online: bool,
    /// Đổi khi trang web ở máy đó cần vẽ lại.
    version: u64,
    sent: u64,
}

struct Knock {
    guest: Guest,
    /// Chỉ máy đang xin biết chuỗi này, nên máy khác không nhận thay được câu trả lời.
    secret: String,
    at: Instant,
    /// `Some(None)` là bị từ chối, có chuỗi là được vào.
    answer: Option<Option<String>>,
}

struct Code {
    text: String,
    from: Instant,
    until: Instant,
}

#[derive(Default)]
struct State {
    version: u64,
    next: Id,
    /// Lần cuối có widget hỏi tới.
    wanted: Option<Instant>,
    wish: Wish,
    door: Door,
    addresses: Vec<Address>,
    /// Tên card mạng người dùng tự chọn.
    chosen: Option<String>,
    code: Option<Code>,
    link: Option<Arc<Link>>,
    devices: Vec<Device>,
    knocks: Vec<Knock>,
    offers: Vec<Offer>,
    arrivals: Vec<Arrival>,
    /// Phần nhận dở đã bỏ, chờ xóa khỏi đĩa.
    trash: Vec<Incoming>,
    waiting: Vec<PathBuf>,
    note: Option<(Trouble, Instant)>,
    /// Lần cuối người dùng kéo file ở hàng dưới sang chỗ khác.
    taken: Option<Instant>,
    wrong: HashMap<IpAddr, (u32, Instant)>,
    reached: bool,
}

#[derive(Default)]
pub struct Hub {
    state: Mutex<State>,
    /// Đánh thức những yêu cầu đang chờ tin.
    bell: Condvar,
    /// Hai file cùng thư mục tới một lúc thì chỉ một bên được tạo thư mục.
    making: Mutex<()>,
}

/// Kết quả của việc xin vào.
#[derive(Debug, PartialEq, Eq)]
pub enum Paired {
    /// Được vào, kèm chuỗi để những lần sau được nhận ra.
    In(String),
    /// Chờ người dùng trả lời trên widget. Hỏi lại bằng chuỗi này.
    Asked(String),
    Refused,
    Wrong,
    Locked,
    Crowded,
}

/// Một yêu cầu đang chạy của máy đã liên kết. Còn yêu cầu thì máy còn ở đó.
pub struct Visit {
    hub: Arc<Hub>,
    pub device: Id,
}

impl Drop for Visit {
    fn drop(&mut self) {
        if let Some(device) = self.hub.lock().device(self.device) {
            device.open -= 1;
            device.seen = Instant::now();
        }
    }
}

/// Bản dùng cho cả app.
pub fn hub() -> &'static Arc<Hub> {
    static HUB: OnceLock<Arc<Hub>> = OnceLock::new();
    HUB.get_or_init(|| {
        let hub = Arc::<Hub>::default();
        if !cfg!(test) {
            let own = hub.clone();
            std::thread::spawn(move || own.work());
        }
        hub
    })
}

/// Chuỗi ngẫu nhiên, mỗi ký tự 5 bit. Bảng chữ bỏ I, L, O, U vì dễ đọc nhầm.
pub fn secret(len: usize) -> String {
    let mut bytes = vec![0; len];
    getrandom::fill(&mut bytes).expect("hệ thống không có nguồn số ngẫu nhiên");
    let letters = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    bytes.into_iter().map(|b| char::from(letters[usize::from(b % 32)])).collect()
}

/// So hai chuỗi bí mật mà thời gian so không để lộ giống nhau tới đâu.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |all, (x, y)| all | (x ^ y)) == 0
}

impl State {
    fn device(&mut self, id: Id) -> Option<&mut Device> {
        self.devices.iter_mut().find(|d| d.id == id)
    }

    fn new_id(&mut self) -> Id {
        self.next += 1;
        self.next
    }

    /// Trang web của máy này cần biết tin mới.
    fn tell(&mut self, device: Id) {
        if let Some(device) = self.device(device) {
            device.version += 1;
        }
    }

    fn locked(&self, ip: IpAddr) -> bool {
        self.wrong.get(&ip).is_some_and(|(n, at)| *n >= WRONG && at.elapsed() < LOCKED)
    }

    /// Thêm một máy vừa được phép vào. `None` nếu đã đủ máy và máy nào cũng đang dùng.
    fn link_device(&mut self, who: &Who) -> Option<(Id, String)> {
        if self.devices.len() >= MOST_DEVICES {
            let gone = self.devices.iter().filter(|d| d.open == 0).min_by_key(|d| d.seen)?.id;
            self.unlink(gone);
        }
        let id = self.new_id();
        let token = secret(26);
        self.devices.push(Device {
            id,
            token: token.clone(),
            name: self.free_name(&who.name, None),
            kind: who.kind,
            seen: Instant::now(),
            open: 0,
            online: true,
            version: 1,
            sent: 0,
        });
        Some((id, token))
    }

    /// Tên chưa máy nào dùng, để hai chiếc cùng loại không lẫn vào nhau.
    fn free_name(&self, wanted: &str, own: Option<Id>) -> String {
        let kept: String = wanted.chars().filter(|c| !c.is_control()).take(28).collect();
        let base = match kept.trim() {
            "" => "?",
            name => name,
        };
        let taken = |name: &str| self.devices.iter().any(|d| Some(d.id) != own && d.name == name);
        let mut names = (1..).map(|n| if n == 1 { base.into() } else { format!("{base} {n}") });
        names.find(|name| !taken(name)).unwrap_or_default()
    }

    fn unlink(&mut self, id: Id) {
        self.devices.retain(|d| d.id != id);
        self.offers.retain(|o| o.to != id);
        self.stop_arrivals(|a| a.from == Some(id));
    }

    /// Vẽ lại mã QR cho mã và địa chỉ hiện tại.
    fn draw_link(&mut self) {
        let address = self.addresses.get(self.chosen_index());
        self.link = match (&self.code, self.door, address) {
            (Some(code), Door::Open(port), Some(at)) => {
                let url = format!("http://{}:{port}/#c={}", at.ip, code.text);
                if self.link.as_ref().is_some_and(|link| link.url == url) {
                    return;
                }
                QrCode::encode_text(&url, QrCodeEcc::Medium).ok().map(|qr| {
                    let cells = (0..qr.size())
                        .flat_map(|y| (0..qr.size()).map(move |x| (x, y)))
                        .map(|(x, y)| qr.get_module(x, y))
                        .collect();
                    let side = qr.size() as usize;
                    Arc::new(Link { url, from: code.from, until: code.until, side, cells })
                })
            }
            _ => None,
        };
    }

    fn chosen_index(&self) -> usize {
        let wanted = self.chosen.as_ref();
        self.addresses.iter().position(|a| Some(&a.name) == wanted).unwrap_or(0)
    }
}

impl Hub {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Đổi trạng thái rồi báo cho widget và các trang web.
    fn change<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        let result = {
            let mut state = self.lock();
            state.version += 1;
            f(&mut state)
        };
        self.bell.notify_all();
        result
    }

    // ------------------------------------------------------------ cho widget

    /// Báo là có widget đang hiện, và nó muốn gì. Trả về số phiên bản, đổi khi cần vẽ lại.
    pub fn watch(&self, wish: Wish) -> u64 {
        let mut state = self.lock();
        state.wanted = Some(Instant::now());
        if state.wish != wish {
            state.wish = wish;
            state.version += 1;
        }
        state.version
    }

    pub fn view(&self) -> View {
        let state = self.lock();
        let peers = state.devices.iter().map(|d| {
            let (sending, running) = outgoing::progress(&state.offers, d.id);
            Peer {
                id: d.id,
                name: d.name.clone(),
                kind: d.kind,
                online: d.online,
                sending,
                running,
                sent: d.sent,
            }
        });
        let asking = state.knocks.iter().filter(|k| k.answer.is_none());
        View {
            on: state.wish.on,
            door: state.door,
            addresses: state.addresses.clone(),
            chosen: state.chosen_index(),
            link: state.link.clone(),
            peers: peers.collect(),
            guests: asking.map(|k| k.guest.clone()).collect(),
            tiles: state.arrivals.iter().map(Arrival::tile).collect(),
            waiting: state.waiting.len(),
            note: state.note.map(|(note, _)| note),
            reached: state.reached,
        }
    }

    /// Hiện mã QR mới. Mã cũ hết dùng được.
    pub fn invite(&self) {
        self.change(|state| {
            let from = Instant::now();
            state.code = Some(Code { text: secret(8), from, until: from + CODE_TIME });
            state.draw_link();
        });
    }

    /// Cất mã QR. Ai chụp lại mã cũng không dùng được nữa.
    pub fn uninvite(&self) {
        self.change(|state| {
            state.code = None;
            state.draw_link();
        });
    }

    /// Dùng địa chỉ kế tiếp khi máy có nhiều đường mạng.
    pub fn next_address(&self) {
        self.change(|state| {
            let next = (state.chosen_index() + 1) % state.addresses.len().max(1);
            state.chosen = state.addresses.get(next).map(|a| a.name.clone());
            state.draw_link();
        });
    }

    pub fn answer(self: &Arc<Self>, guest: Id, yes: bool) {
        let linked = self.change(|state| {
            let index = state.knocks.iter().position(|k| k.guest.id == guest)?;
            let knock = &state.knocks[index].guest;
            let (ip, who) = (knock.ip, Who { name: knock.name.clone(), kind: knock.kind });
            let linked = if yes { state.link_device(&who) } else { None };
            if linked.is_none() {
                // Bị từ chối thì khoan cho xin lại.
                state.wrong.insert(ip, (WRONG, Instant::now()));
            }
            state.knocks[index].answer = Some(linked.clone().map(|(_, token)| token));
            linked.map(|(id, _)| id)
        });
        if let Some(id) = linked {
            self.welcome(id);
        }
    }

    pub fn disconnect(&self, device: Id) {
        self.change(|state| state.unlink(device));
    }

    // ------------------------------------------------------------ cho máy chủ

    /// Một máy muốn vào, có mã hoặc không. `known` là chuỗi máy đó được phát lần trước.
    pub fn pair(
        self: &Arc<Self>,
        who: &Who,
        ip: IpAddr,
        code: Option<&str>,
        known: Option<&str>,
    ) -> Paired {
        let (answer, linked) = self.change(|state| {
            let old = known.and_then(|token| state.devices.iter().find(|d| same(&d.token, token)));
            let old = old.map(|d| (d.id, d.token.clone()));
            let right =
                |c: &Code| Instant::now() < c.until && code.is_some_and(|t| same(&c.text, t));
            let fits = !state.locked(ip) && state.code.as_ref().is_some_and(right);
            if fits {
                // Mỗi mã chỉ dùng một lần.
                state.code = None;
                state.draw_link();
            }
            if let Some((id, token)) = old {
                return (Paired::In(token), fits.then_some(id));
            }
            if code.is_none() {
                return (state.knock(who, ip), None);
            }
            if state.locked(ip) {
                return (Paired::Locked, None);
            }
            if !fits {
                let (count, at) = state.wrong.entry(ip).or_insert((0, Instant::now()));
                *count = if at.elapsed() < LOCKED { *count + 1 } else { 1 };
                *at = Instant::now();
                return (Paired::Wrong, None);
            }
            state.wrong.remove(&ip);
            match state.link_device(who) {
                Some((id, token)) => (Paired::In(token), Some(id)),
                None => (Paired::Crowded, None),
            }
        });
        if let Some(id) = linked {
            self.welcome(id);
        }
        answer
    }

    /// Đợi người dùng trả lời trên widget.
    pub fn wait_for_answer(&self, secret: &str, line: &Line, patience: Duration) -> Paired {
        self.wait(patience, line, |state| {
            let Some(index) = state.knocks.iter().position(|k| same(&k.secret, secret)) else {
                return Some(Paired::Refused);
            };
            let answer = state.knocks[index].answer.clone()?;
            state.knocks.remove(index);
            Some(answer.map_or(Paired::Refused, Paired::In))
        })
        .unwrap_or_else(|| Paired::Asked(secret.to_owned()))
    }

    /// Nhận ra máy đã liên kết.
    pub fn visit(self: &Arc<Self>, token: &str) -> Option<Visit> {
        let mut state = self.lock();
        let device = state.devices.iter_mut().find(|d| same(&d.token, token))?;
        device.open += 1;
        device.seen = Instant::now();
        let (id, back) = (device.id, !std::mem::replace(&mut device.online, true));
        if back {
            state.version += 1;
        }
        Some(Visit { hub: self.clone(), device: id })
    }

    /// Đổi tên máy, do chính máy đó yêu cầu.
    pub fn rename(&self, device: Id, name: &str) {
        self.change(|state| {
            let name = state.free_name(name, Some(device));
            if let Some(device) = state.device(device) {
                device.name = name;
                device.version += 1;
            }
        });
    }

    /// Có máy vào được từ bên ngoài.
    pub fn reach(&self) {
        let mut state = self.lock();
        if !state.reached {
            state.reached = true;
            state.version += 1;
        }
    }

    /// Đợi tới khi có gì mới cho máy này so với bản `since`. `None` là máy đã bị ngắt.
    pub fn news(&self, device: Id, since: u64, line: &Line, patience: Duration) -> Option<Value> {
        let page = |state: &mut State| {
            let Some(known) = state.device(device) else { return Some(None) };
            let (version, name) = (known.version, known.name.clone());
            let offers = state.offers.iter().filter(|o| o.to == device).map(Offer::page);
            let offers: Vec<_> = offers.collect();
            Some(Some((version, json!({ "version": version, "you": name, "offers": offers }))))
        };
        let new =
            |state: &mut State| page(state).filter(|p| !p.as_ref().is_some_and(|p| p.0 == since));
        let found = self.wait(patience, line, new).or_else(|| page(&mut self.lock()));
        found.flatten().map(|(_, value)| value)
    }

    /// Gọi `ready` mỗi khi trạng thái đổi, tới khi nó có câu trả lời hoặc hết kiên nhẫn.
    fn wait<T>(
        &self,
        patience: Duration,
        line: &Line,
        ready: impl Fn(&mut State) -> Option<T>,
    ) -> Option<T> {
        let end = Instant::now() + patience;
        let mut looked = Instant::now();
        let mut state = self.lock();
        loop {
            if let Some(found) = ready(&mut state) {
                return Some(found);
            }
            if Instant::now() >= end {
                return None;
            }
            let second = Duration::from_secs(1);
            let turn = self.bell.wait_timeout(state, second.min(end - Instant::now()));
            state = turn.unwrap_or_else(PoisonError::into_inner).0;
            if looked.elapsed() >= second {
                drop(state);
                if line.gone() {
                    return None;
                }
                looked = Instant::now();
                state = self.lock();
            }
        }
    }
}

impl State {
    /// Một máy xin vào mà không có mã.
    fn knock(&mut self, who: &Who, ip: IpAddr) -> Paired {
        if self.locked(ip) {
            return Paired::Locked;
        }
        // Mỗi máy một lời xin, tải lại trang không làm hiện thêm.
        self.knocks.retain(|k| k.guest.ip != ip);
        if self.knocks.len() >= MOST_GUESTS {
            return Paired::Crowded;
        }
        let guest =
            Guest { id: self.new_id(), name: self.free_name(&who.name, None), kind: who.kind, ip };
        let secret = secret(26);
        self.knocks.push(Knock { guest, secret: secret.clone(), at: Instant::now(), answer: None });
        Paired::Asked(secret)
    }
}

#[cfg(test)]
impl Hub {
    /// Thay cho luồng nền: coi như đã mở cổng ở địa chỉ này.
    pub fn open_for_tests(&self, at: std::net::SocketAddr) {
        let IpAddr::V4(ip) = at.ip() else { unreachable!() };
        self.change(|state| {
            state.addresses = vec![Address { ip, name: "thử".into(), wifi: false }];
            state.door = Door::Open(at.port());
        });
    }
}
