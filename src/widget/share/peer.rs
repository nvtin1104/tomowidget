//! Hai máy tính cài TomoWidget nói chuyện với nhau, phần của máy gọi đi.
//!
//! Máy gọi đẩy file của mình sang, và lấy file máy kia muốn gửi. Phần của máy được gọi nằm trong
//! `api.rs`. Giao thức mô tả ở `docs/SHARING.md`.

use super::dial::{Caller, PATIENCE, Session};
use super::files::Halt;
use super::hub::{Declared, End, Hello, Hub, Id, Item, PORT, Refusal, Trouble, Visit};
use super::key::{Key, Own, code, hex, nonce, sha, unhex};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Seek, SeekFrom};
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// Máy kia trả lời sau nhiều nhất 15 giây khi không có tin gì.
const NEWS: Duration = Duration::from_secs(25);
/// Đợi người dùng ở máy này so số.
const COMPARE: Duration = Duration::from_secs(90);
/// Mỗi yêu cầu gửi nhiều nhất chừng này, để đứt mạng thì mất ít.
const CHUNK: u64 = 8 << 20;
/// Hỏng liên tiếp chừng này lần mà không gửi thêm được gì thì thôi.
const TRIES: u32 = 6;
const REST: Duration = Duration::from_millis(700);
/// Số lượt cùng lấy về một lúc.
const TOGETHER: usize = 3;

// ---------------------------------------------------------------- làm quen

/// Tách tên máy và cổng từ thứ người dùng gõ hoặc dán: địa chỉ, tên máy, hoặc cả liên kết.
pub fn place(text: &str) -> (String, Option<u16>) {
    let text = text.trim();
    let text = text.split_once("://").map_or(text, |(_, rest)| rest);
    let text = text.split(['/', '#', '?']).next().unwrap_or_default();
    match text.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => (host.to_owned(), port.parse().ok()),
        _ => (text.to_owned(), None),
    }
}

pub fn find((host, port): &(String, Option<u16>)) -> Option<SocketAddr> {
    if host.is_empty() {
        return None;
    }
    let mut all = (host.as_str(), port.unwrap_or(PORT)).to_socket_addrs().ok()?;
    all.find(SocketAddr::is_ipv4)
}

/// Làm quen với máy ở địa chỉ này: trao số bí mật, chờ cả hai người dùng thấy cùng một số.
pub fn meet(hub: &Arc<Hub>, id: Id, at: SocketAddr, session: &Arc<Session>) -> Result<(), Trouble> {
    #[derive(Deserialize)]
    struct Met {
        #[serde(flatten)]
        hello: Hello,
        nonce: String,
    }
    let own = hub.own().clone();
    let mut caller = Caller::new(own.clone(), at, None, session.clone());
    let mine = nonce();
    let mut first = json!(hub.hello());
    first["commit"] = hex(&sha(&mine)).into();
    let (status, answer) =
        caller.json("POST", "meet", Some(&first), PATIENCE).map_err(|_| Trouble::Unreachable)?;
    let met = match status {
        200 => serde_json::from_value::<Met>(answer).ok(),
        409 => {
            hub.give_way(id);
            return Ok(());
        }
        429 | 503 => return Err(Trouble::Refused),
        _ => None,
    };
    let met = met.ok_or(Trouble::Unreachable)?;
    let theirs = unhex(&met.nonce).and_then(|n| <[u8; 32]>::try_from(n).ok());
    let (theirs, key) = theirs.zip(caller.key).ok_or(Trouble::Unreachable)?;
    if key == own.key || !hub.compare(id, &met.hello, key, code(own.key, key, &mine, &theirs)) {
        return Err(Trouble::Unreachable);
    }
    let open = json!({ "open": hex(&mine) });
    let end = loop {
        match caller.json("POST", "meet", Some(&open), NEWS) {
            Ok((202, _)) => {}
            // Bên kia đã đồng ý. Người dùng ở đây cũng phải thấy đúng số đó thì mới tin máy kia.
            Ok((200, _)) if hub.confirmed(id, COMPARE) => break Ok(()),
            Ok((200, _)) => break Err(Trouble::Refused),
            Ok(_) => return Err(Trouble::Refused),
            Err(_) => break Err(Trouble::Unreachable),
        }
    };
    match end {
        Ok(()) => hub.met(id, key, at),
        // Bên kia có thể vừa đồng ý xong, hoặc còn đang hỏi.
        Err(_) => leave(own, key, at),
    }
    end
}

/// Báo cho máy kia là không liên kết nữa.
pub fn leave(own: Arc<Own>, key: Key, at: SocketAddr) {
    let mut caller = Caller::new(own, at, Some(key), Arc::default());
    let _ = caller.json("POST", "leave", None, Duration::from_secs(5));
}

// ---------------------------------------------------------------- cuộc gọi

/// Một cuộc gọi tới máy đã quen.
struct Call {
    hub: Arc<Hub>,
    device: Id,
    key: Key,
    at: SocketAddr,
    session: Arc<Session>,
    pulls: Mutex<Pulls>,
}

/// Những lượt đang lấy về, và những lượt máy kia còn muốn gửi.
#[derive(Default)]
struct Pulls {
    wanted: Vec<Id>,
    running: HashSet<Id>,
    /// Đã lấy xong hoặc từ chối, mà danh sách của máy kia có thể chưa kịp đổi.
    over: HashSet<Id>,
}

#[derive(Deserialize)]
struct News {
    version: u64,
    offers: Vec<Offered>,
}

#[derive(Deserialize)]
struct Offered {
    id: Id,
    key: String,
    done: bool,
}

/// Vì sao một lượt gửi ngừng lại.
enum Stop {
    /// Đứt giữa chừng, thử lại được.
    Line,
    /// Không gửi nhận được nữa.
    For(Trouble),
    /// Bị hủy ở máy này.
    Canceled,
}

impl From<io::Error> for Stop {
    fn from(_: io::Error) -> Self {
        Self::Line
    }
}

/// Gọi tới máy đã quen và giữ liên lạc tới khi đứt.
pub fn call(hub: &Arc<Hub>, device: Id, key: Key, at: SocketAddr, session: &Arc<Session>) -> End {
    let pulls = Mutex::default();
    let (hub, session) = (hub.clone(), session.clone());
    let call = Arc::new(Call { hub, device, key, at, session, pulls });
    call.run().unwrap_or(End::Lost)
}

impl Call {
    fn caller(&self) -> Caller {
        Caller::new(self.hub.own().clone(), self.at, Some(self.key), self.session.clone())
    }

    fn pulls(&self) -> std::sync::MutexGuard<'_, Pulls> {
        self.pulls.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run(self: &Arc<Self>) -> io::Result<End> {
        let mut caller = self.caller();
        let mut hello = json!(self.hub.hello());
        hello["keys"] = self.hub.keys(self.device).into();
        let (status, answer) = caller.json("POST", "join", Some(&hello), PATIENCE)?;
        match status {
            200 => {}
            401 => return Ok(End::Forgotten),
            _ => return Ok(End::Lost),
        }
        let theirs: Hello = serde_json::from_value(answer)?;
        if !self.hub.joined(self.device, &self.session, &theirs) {
            return Ok(End::Lost);
        }
        // Còn giữ cái này thì máy kia hiện là đang có mặt.
        let _here: Option<Visit> = self.hub.visit_mate(self.key);
        let inside = self.clone();
        std::thread::spawn(move || inside.push_all());
        let mut since = 0;
        loop {
            let path = format!("state?since={since}");
            let answer = caller.ask("GET", &path, "", b"", NEWS)?;
            match answer.status {
                200 => {}
                401 => return Ok(End::Forgotten),
                _ => return Ok(End::Lost),
            }
            let news: News = answer.json()?;
            since = news.version;
            let keys: Vec<_> = news.offers.iter().map(|o| o.key.clone()).collect();
            self.hub.keep_only(self.device, &keys);
            let open = news.offers.iter().filter(|o| !o.done).map(|o| o.id).collect();
            self.pull_all(open);
        }
    }

    // ------------------------------------------------------------ gửi đi

    fn push_all(self: &Arc<Self>) {
        while let Some(offer) = self.hub.next_push(self.device, &self.session) {
            let call = self.clone();
            std::thread::spawn(move || {
                call.push(offer);
                call.hub.let_go(offer);
            });
        }
    }

    fn push(&self, offer: Id) {
        let mut caller = self.caller();
        let mut batch = None;
        let mut tries = 0;
        let end = loop {
            let mut moved = false;
            let end = self.push_once(offer, &mut caller, &mut batch, &mut moved);
            tries = if moved { 1 } else { tries + 1 };
            match end {
                Err(Stop::Line) if self.session.over() => return,
                Err(Stop::Line) if tries < TRIES => std::thread::sleep(REST),
                end => break end,
            }
        };
        match end {
            Ok(lost) => return self.hub.delivered(self.device, offer, lost),
            Err(Stop::Canceled) => {}
            Err(Stop::Line) => self.hub.undelivered(self.device, offer, Trouble::Lost),
            Err(Stop::For(why)) => self.hub.undelivered(self.device, offer, why),
        }
        // Máy kia bỏ phần đang nhận dở.
        if let Some(batch) = batch {
            let _ = caller.json("POST", "cancel", Some(&json!({ "id": batch })), PATIENCE);
        }
    }

    /// Đẩy mọi file của một lượt. Trả về có file nào phải bỏ qua không.
    fn push_once(
        &self,
        offer: Id,
        caller: &mut Caller,
        batch: &mut Option<Id>,
        moved: &mut bool,
    ) -> Result<bool, Stop> {
        #[derive(Deserialize)]
        struct Declaration {
            batch: Id,
            ids: Vec<Id>,
            ask: bool,
        }
        let load = self.hub.load(self.device, offer).ok_or(Stop::Canceled)?;
        if load.items.is_empty() {
            return Err(Stop::For(Trouble::Missing));
        }
        let files: Vec<_> = load.items.iter().map(Item::declare).collect();
        let body = json!({ "key": load.key, "files": files });
        let (status, answer) = caller.json("POST", "send", Some(&body), PATIENCE)?;
        let declared: Declaration = match status {
            200 => serde_json::from_value(answer).map_err(|_| Stop::Line)?,
            410 => return Err(Stop::For(Trouble::Refused)),
            413 => return Err(Stop::For(Trouble::Many)),
            _ => return Err(Stop::Line),
        };
        *batch = Some(declared.batch);
        self.hub.asked(self.device, offer, declared.ask);
        let mut lost = false;
        // Gửi lại, hoặc còn chờ đồng ý, thì hỏi trước cho khỏi phí một khúc.
        let mut ask = load.again || declared.ask;
        for (item, id) in load.items.iter().zip(declared.ids) {
            lost |= !self.push_file(offer, item, id, ask, caller, moved)?;
            ask = load.again;
        }
        Ok(lost)
    }

    /// Đẩy một file. Trả về `false` khi không đọc được nên phải bỏ qua.
    fn push_file(
        &self,
        offer: Id,
        item: &Item,
        id: Id,
        mut ask: bool,
        caller: &mut Caller,
        moved: &mut bool,
    ) -> Result<bool, Stop> {
        let size = item.file.size;
        let open = || {
            let file = File::open(&item.file.path).ok()?;
            let data = file.metadata().ok()?;
            let time = data.modified().unwrap_or(item.file.time);
            // File đổi giữa chừng thì hai nửa không khớp nhau, nên thà không gửi.
            (data.len() == size && time == item.file.time).then_some(file)
        };
        let Some(mut file) = open() else { return self.skip(id, caller) };
        let mut at = 0;
        loop {
            if !self.hub.offers(offer) {
                return Err(Stop::Canceled);
            }
            let (status, answer) = if ask {
                caller.json("GET", &format!("files/{id}"), None, PATIENCE)?
            } else {
                if file.seek(SeekFrom::Start(at)).is_err() {
                    return self.skip(id, caller);
                }
                let mut from = at;
                let mut read = true;
                let mut source = Watched { from: &mut file, whole: &mut read };
                let seen = &mut |n: u64| {
                    from += n;
                    self.hub.sent(offer, (item.row, item.piece), from - n, from)
                };
                let path = format!("files/{id}?at={at}");
                let sent = caller.put(&path, &mut source, CHUNK.min(size - at), seen);
                let sent = sent.map(|answer| (answer.status, answer.json().unwrap_or_default()));
                match sent {
                    Ok(answer) => answer,
                    Err(_) if !read => return self.skip(id, caller),
                    Err(_) if !self.hub.offers(offer) => return Err(Stop::Canceled),
                    Err(error) => return Err(error.into()),
                }
            };
            let place = answer["at"].as_u64().unwrap_or(0).min(size);
            match status {
                200 if answer["done"] == true => {
                    self.hub.sent(offer, (item.row, item.piece), 0, size);
                    *moved = true;
                    return Ok(true);
                }
                200 => {
                    *moved |= place > at;
                    self.hub.sent(offer, (item.row, item.piece), 0, place);
                    (at, ask) = (place, false);
                }
                409 if answer["ask"] == true => {
                    self.hub.asked(self.device, offer, true);
                    *moved = true;
                    std::thread::sleep(REST);
                    ask = true;
                }
                409 if answer["busy"] == true => {
                    std::thread::sleep(REST);
                    ask = true;
                }
                409 => at = place,
                410 => return Err(Stop::For(Trouble::Refused)),
                507 => return Err(Stop::For(Trouble::Theirs)),
                _ => return Err(Stop::Line),
            }
        }
    }

    fn skip(&self, id: Id, caller: &mut Caller) -> Result<bool, Stop> {
        match caller.json("POST", "skip", Some(&json!({ "id": id })), PATIENCE)?.0 {
            204 => Ok(false),
            _ => Err(Stop::Line),
        }
    }

    // ------------------------------------------------------------ lấy về

    fn pull_all(self: &Arc<Self>, wanted: Vec<Id>) {
        let mut pulls = self.pulls();
        pulls.over.retain(|id| wanted.contains(id));
        pulls.wanted = wanted;
        while pulls.running.len() < TOGETHER
            && let Some(offer) = pulls.next()
        {
            let call = self.clone();
            std::thread::spawn(move || {
                let mut next = Some(offer);
                while let Some(offer) = next {
                    call.pull(offer);
                    let mut pulls = call.pulls();
                    pulls.running.remove(&offer);
                    pulls.over.insert(offer);
                    next = pulls.next().filter(|_| !call.session.over());
                }
            });
        }
    }

    fn pull(&self, offer: Id) {
        let mut caller = self.caller();
        let mut arrival = None;
        let mut tries = 0;
        let end = loop {
            let mut moved = false;
            let end = self.pull_once(offer, &mut caller, &mut arrival, &mut moved);
            tries = if moved { 1 } else { tries + 1 };
            match end {
                Err(Stop::Line) if self.session.over() => return,
                Err(Stop::Line) if tries < TRIES => std::thread::sleep(REST),
                end => break end,
            }
        };
        let why = match end {
            Ok(lost) => {
                let body = json!({ "id": offer, "lost": lost });
                let _ = caller.json("POST", "got", Some(&body), PATIENCE);
                return;
            }
            Err(Stop::Canceled) => return,
            Err(Stop::Line) => "lost",
            Err(Stop::For(Trouble::Many)) => "many",
            Err(Stop::For(Trouble::Refused)) => "refused",
            Err(Stop::For(_)) => "theirs",
        };
        let body = json!({ "id": offer, "why": why });
        let _ = caller.json("POST", "refuse", Some(&body), PATIENCE);
        if let Some(arrival) = arrival {
            self.hub.withdraw(self.device, arrival);
        }
    }

    fn pull_once(
        &self,
        offer: Id,
        caller: &mut Caller,
        arrival: &mut Option<Id>,
        moved: &mut bool,
    ) -> Result<bool, Stop> {
        #[derive(Deserialize)]
        struct Listed {
            key: String,
            files: Vec<Value>,
        }
        let answer = caller.ask("GET", &format!("look/{offer}"), "", b"", PATIENCE)?;
        let list: Listed = match answer.status {
            200 => answer.json()?,
            404 => return Err(Stop::Canceled),
            _ => return Err(Stop::Line),
        };
        let files: Result<Vec<Declared>, _> =
            list.files.iter().map(Declared::deserialize).collect();
        let files = files.map_err(|_| Stop::Line)?;
        let declared = self.hub.declare(self.device, &list.key, &files);
        let (id, ids, ask) = declared.map_err(|why| {
            let gone = why == Refusal::Gone;
            Stop::For(if gone { Trouble::Refused } else { Trouble::Many })
        })?;
        *arrival = Some(id);
        if ask {
            let body = json!({ "id": offer });
            caller.json("POST", "asked", Some(&body), PATIENCE)?;
            if !self.hub.accepted(id, &|| !self.session.over()) {
                return Err(if self.session.over() {
                    Stop::Line
                } else {
                    Stop::For(Trouble::Refused)
                });
            }
        }
        let mut lost = false;
        for ((file, place), id) in files.iter().zip(&list.files).zip(ids) {
            let path = format!("get/{offer}/{}/{}", place["row"], place["piece"]);
            lost |= !self.pull_file(&path, file.size, id, caller, moved)?;
        }
        Ok(lost)
    }

    /// Lấy một file. Trả về `false` khi máy kia không đọc được nó.
    fn pull_file(
        &self,
        path: &str,
        size: u64,
        id: Id,
        caller: &mut Caller,
        moved: &mut bool,
    ) -> Result<bool, Stop> {
        let line = caller.line()?;
        let mut file = match self.hub.take(self.device, id, &line) {
            Ok(file) => file,
            Err(Refusal::Full(_)) => return Ok(true),
            Err(Refusal::Trouble(Trouble::Lost) | Refusal::Gone) => {
                return Err(Stop::For(Trouble::Refused));
            }
            Err(Refusal::Trouble(_)) => return Err(Stop::For(Trouble::Theirs)),
            Err(Refusal::Asking | Refusal::Busy(_)) => return Err(Stop::Line),
        };
        let at = file.got;
        let range = if at > 0 { format!("Range: bytes={at}-\r\n") } else { String::new() };
        let mut halt = None;
        let mut status = 0;
        let mut whole = false;
        match caller.ask("GET", path, &range, b"", PATIENCE) {
            Ok(mut answer) => {
                status = answer.status;
                whole = matches!(status, 200 | 206) && answer.left == size - at;
                if whole {
                    let seen = &mut |n| {
                        *moved = true;
                        self.hub.wrote(self.device, id, n)
                    };
                    halt = file.write(&mut answer, size - at, seen).err();
                }
            }
            Err(_) => halt = Some(Halt::Line),
        }
        let broken = matches!(halt, Some(Halt::Line));
        // Chưa nhận được gì mà file rỗng thì `give_back` sẽ coi là đã xong, nên phải bỏ trước.
        if !broken && halt.is_none() && !whole {
            if status == 410 || matches!(status, 200 | 206) {
                self.hub.skip(self.device, id);
                *moved = true;
            }
            let _ = self.hub.give_back(self.device, id, file, Some(Halt::Line));
            return match status {
                410 | 200 | 206 => Ok(false),
                404 => Err(Stop::Canceled),
                _ => Err(Stop::Line),
            };
        }
        match self.hub.give_back(self.device, id, file, halt) {
            Ok((_, true)) => {
                *moved = true;
                Ok(true)
            }
            Ok(_) => Err(Stop::Line),
            Err(Refusal::Trouble(_)) => Err(Stop::For(Trouble::Theirs)),
            Err(_) => Err(Stop::For(Trouble::Refused)),
        }
    }
}

impl Pulls {
    fn next(&mut self) -> Option<Id> {
        let Self { wanted, running, over } = self;
        let next = *wanted.iter().find(|id| !running.contains(id) && !over.contains(id))?;
        running.insert(next);
        Some(next)
    }
}

/// Biết được vì sao dừng: file không đọc tiếp được, hay đường đứt.
struct Watched<'a> {
    from: &'a mut File,
    whole: &'a mut bool,
}

impl io::Read for Watched<'_> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let n = self.from.read(to);
        if !matches!(n, Ok(n) if n > 0) {
            *self.whole = false;
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::super::api::handler;
    use super::super::files::tests::Temp;
    use super::super::hub::{Step, View, Wish};
    use super::super::server::{Server, tests::HERE};
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use std::time::Instant;

    /// Một máy tính đang bật chia sẻ, có luồng nền riêng.
    struct Desk {
        hub: Arc<Hub>,
        server: Mutex<Option<Server>>,
        temp: Temp,
        over: Arc<AtomicBool>,
    }

    impl Desk {
        fn new(name: &str) -> Self {
            let (hub, temp) = (Arc::<Hub>::default(), Temp::new(&format!("mate-{name}")));
            let over = Arc::<AtomicBool>::default();
            let desk = Self { hub, server: Mutex::default(), temp, over };
            fs::create_dir(desk.temp.0.join("nhận")).unwrap();
            desk.wish(false);
            desk.open(HERE);
            let (hub, over) = (desk.hub.clone(), desk.over.clone());
            std::thread::spawn(move || {
                while !over.load(Relaxed) {
                    hub.turn_for_tests();
                    std::thread::sleep(Duration::from_millis(30));
                }
            });
            desk
        }

        fn open(&self, at: SocketAddr) {
            let own = Some(self.hub.own().clone());
            let server = Server::start(at, own, handler(self.hub.clone())).unwrap();
            self.hub.open_for_tests(server.at);
            *self.server.lock().unwrap() = Some(server);
        }

        /// Như khi rút dây mạng một lúc.
        fn shake(&self) {
            let at = self.server.lock().unwrap().take().unwrap().at;
            self.open(at);
        }

        fn wish(&self, ask: bool) {
            self.hub.watch(Wish { on: true, ask, find: false, folder: self.got("") });
        }

        fn at(&self) -> String {
            self.server.lock().unwrap().as_ref().unwrap().at.to_string()
        }

        /// Đường dẫn trong thư mục nhận.
        fn got(&self, name: &str) -> PathBuf {
            self.temp.0.join("nhận").join(name)
        }

        fn file(&self, name: &str, content: &[u8]) -> PathBuf {
            let path = self.temp.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, content).unwrap();
            path
        }

        /// Đợi tới khi màn hình của máy này như ý.
        fn until(&self, what: &str, ready: impl Fn(&View) -> bool) -> View {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                let view = self.hub.view();
                if ready(&view) {
                    return view;
                }
                assert!(Instant::now() < end, "đợi mãi mà chưa {what}: {view:?}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        /// Địa chỉ gần nhất, kể cả khi đã đóng cổng.
        fn at_last(&self) -> SocketAddr {
            let crate::widget::share::hub::Door::Open(port) = self.hub.view().door else {
                unreachable!()
            };
            ([127, 0, 0, 1], port).into()
        }

        fn peer(&self) -> Id {
            self.until("thấy máy kia", |v| v.peers.len() == 1 && v.peers[0].online).peers[0].id
        }
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            self.over.store(true, Relaxed);
        }
    }

    fn pair(name: &str) -> (Desk, Desk) {
        let desks = (Desk::new(&format!("{name}-a")), Desk::new(&format!("{name}-b")));
        let (a, b) = &desks;
        a.hub.meet_at(&b.at());
        let code = a.until("có số", |v| v.meet.as_ref().is_some_and(|m| m.code.is_some()));
        let guest = b.until("có khách", |v| !v.guests.is_empty()).guests[0].clone();
        assert_eq!(code.meet.unwrap().code, guest.code);
        a.hub.confirm(true);
        b.hub.answer(guest.id, true);
        a.until("nối", |v| v.peers.iter().any(|p| p.online && p.direct));
        b.until("nối", |v| v.peers.iter().any(|p| p.online && p.direct));
        desks
    }

    fn noise(len: usize) -> Vec<u8> {
        let mut x = 1u32;
        let next = |_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 24) as u8
        };
        (0..len).map(next).collect()
    }

    #[test]
    fn an_address_is_read_from_whatever_was_pasted() {
        for (text, host, port) in [
            ("192.168.1.8", "192.168.1.8", None),
            (" 192.168.1.8:47821 ", "192.168.1.8", Some(47821)),
            ("http://192.168.1.8:47820/#c=ABCD1234", "192.168.1.8", Some(47820)),
            ("LAPTOP", "LAPTOP", None),
            ("LAPTOP:x", "LAPTOP", None),
            ("", "", None),
        ] {
            assert_eq!(place(text), (host.to_owned(), port), "{text}");
        }
        assert_eq!(find(&place("127.0.0.1")), Some(([127, 0, 0, 1], PORT).into()));
        assert_eq!(find(&place("")), None);
    }

    #[test]
    fn files_go_both_ways_over_one_call() {
        let (a, b) = pair("both");
        let (to_b, to_a) = (a.peer(), b.peer());
        let big = noise(20_000_001);
        let sent = [
            a.file("Báo cáo.pdf", &big),
            a.file("rỗng.txt", b""),
            a.file("ảnh/2026/hè/biển.jpg", b"one").ancestors().nth(3).unwrap().to_owned(),
        ];
        a.file("ảnh/ghi chú.txt", b"two");
        a.hub.send(sent.to_vec(), to_b);
        b.hub.send(vec![b.file("sổ.bin", &big[..9_000_000])], to_a);
        a.until("gửi xong", |v| v.peers[0].sent == 1 && v.peers[0].sending.is_none());
        b.until("gửi xong", |v| v.peers[0].sent == 1 && v.peers[0].sending.is_none());
        let done = |v: &View| v.tiles.len() == 1 && v.tiles[0].step == Step::Done;
        let tile = b.until("nhận xong", done).tiles[0].clone();
        assert_eq!((tile.count, tile.got, tile.size), (3, 20_000_007, 20_000_007));
        a.until("nhận xong", done);
        assert!(fs::read(b.got("Báo cáo.pdf")).unwrap() == big);
        assert_eq!(fs::read(b.got("rỗng.txt")).unwrap(), b"");
        assert_eq!(fs::read(b.got("ảnh/2026/hè/biển.jpg")).unwrap(), b"one");
        assert_eq!(fs::read(b.got("ảnh/ghi chú.txt")).unwrap(), b"two");
        assert!(fs::read(a.got("sổ.bin")).unwrap() == big[..9_000_000]);
        // Giờ sửa file đi theo.
        let time = |path: PathBuf| fs::metadata(path).unwrap().modified().unwrap();
        let (old, new) = (time(sent[0].clone()), time(b.got("Báo cáo.pdf")));
        let gap = old.duration_since(new).unwrap_or_else(|e| e.duration());
        assert!(gap < Duration::from_millis(2), "{gap:?}");
    }

    #[test]
    fn a_broken_line_goes_on_where_it_stopped() {
        let (a, b) = pair("shake");
        let (to_b, to_a) = (a.peer(), b.peer());
        let big = noise(150_000_000);
        a.hub.send(vec![a.file("đi.bin", &big)], to_b);
        b.hub.send(vec![b.file("về.bin", &big)], to_a);
        let begun = |v: &View| v.tiles.first().is_some_and(|t| t.got > 10_000_000);
        b.until("bắt đầu nhận", begun);
        a.until("bắt đầu nhận", begun);
        b.shake();
        let done = |v: &View| v.tiles.len() == 1 && v.tiles[0].step == Step::Done;
        b.until("nhận xong", done);
        a.until("nhận xong", done);
        assert!(fs::read(b.got("đi.bin")).unwrap() == big);
        assert!(fs::read(a.got("về.bin")).unwrap() == big);
        assert_eq!(b.hub.view().peers.len(), 1);
    }

    #[test]
    fn a_dead_call_does_no_more_work() {
        let (a, b) = pair("dead");
        a.hub.send(vec![a.file("x", b"x")], a.peer());
        b.until("nhận xong", |v| v.tiles.len() == 1);
        let session = Arc::<Session>::default();
        session.stop();
        // Còn thứ chờ gửi mà cuộc gọi đã dứt thì phải thôi, không được quay lại nối mãi.
        b.server.lock().unwrap().take();
        a.until("mất liên lạc", |v| !v.peers[0].online);
        let to = a.hub.view().peers[0].id;
        a.hub.send(vec![a.file("y", b"y")], to);
        a.until("chờ gửi", |v| v.peers[0].sending.is_some());
        assert_eq!(a.hub.next_push(to, &session), None);
        let at = b.at_last();
        let mut caller = Caller::new(a.hub.own().clone(), at, None, session);
        let error = caller.line().map(|_| ()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::ConnectionAborted);
    }

    #[test]
    fn a_file_that_is_gone_does_not_stop_the_others() {
        let (a, b) = pair("gone");
        // Hỏi trước, để kịp đổi file sau khi danh sách đã báo sang.
        for (from, to) in [(&a, &b), (&b, &a)] {
            to.wish(true);
            let folder = from.file("thư mục/1.txt", b"1").parent().unwrap().to_owned();
            let gone = from.file("thư mục/2.txt", b"2");
            let changed = from.file("thư mục/3.txt", b"3");
            from.file("thư mục/4.txt", b"4");
            from.hub.send(vec![folder], from.peer());
            let asks = |v: &View| v.tiles.iter().any(|t| t.step == Step::Waiting);
            let view = to.until("hỏi", asks);
            from.until("biết máy kia đang hỏi", |v| v.peers[0].asked);
            fs::remove_file(gone).unwrap();
            fs::write(changed, b"333").unwrap();
            let tile = view.tiles.iter().find(|t| t.step == Step::Waiting).unwrap();
            to.hub.accept(tile.id, true);
            let view = from.until("gửi xong", |v| v.peers[0].sent == 1);
            assert_eq!(view.note, Some(Trouble::Missing));
            to.until("nhận xong", |v| v.tiles.last().unwrap().step == Step::Done);
            let mut names: Vec<_> = fs::read_dir(to.got("thư mục")).unwrap().collect();
            names.sort_by_key(|f| f.as_ref().unwrap().file_name());
            let names: Vec<_> = names.into_iter().map(|f| f.unwrap().file_name()).collect();
            assert_eq!(names, ["1.txt", "4.txt"]);
        }
    }

    #[test]
    fn either_side_can_say_no() {
        let (a, b) = pair("no");
        let big = noise(200_000_000);
        for (from, to) in [(&a, &b), (&b, &a)] {
            let file = from.file("to.bin", &big);
            let id = from.peer();
            to.wish(true);
            from.hub.send(vec![file.clone()], id);
            let view = to.until("hỏi", |v| v.tiles.iter().any(|t| t.step == Step::Waiting));
            to.hub.accept(view.tiles[0].id, false);
            let view = from.until("bị từ chối", |v| v.peers[0].sending.is_none());
            assert_eq!(view.note, Some(Trouble::Refused));
            // Người nhận đổi ý giữa chừng, rồi người gửi đổi ý giữa chừng.
            to.wish(false);
            for sender in [false, true] {
                from.hub.send(vec![file.clone()], id);
                let begun = |v: &View| v.tiles.first().is_some_and(|t| t.got > 0);
                let tile = to.until("bắt đầu nhận", begun).tiles[0].id;
                if sender {
                    from.hub.cancel_sending(id)
                } else {
                    to.hub.forget(tile)
                }
                from.until("ngừng gửi", |v| v.peers[0].sending.is_none());
                to.until("ngừng nhận", |v| v.tiles.is_empty());
            }
            to.hub.tidy();
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(fs::read_dir(to.got("")).unwrap().count(), 0);
        }
    }

    #[test]
    fn a_number_that_does_not_match_links_nobody() {
        let (a, b) = (Desk::new("wrong-a"), Desk::new("wrong-b"));
        let meet = || {
            a.hub.meet_at(&b.at());
            a.until("có số", |v| v.meet.as_ref().is_some_and(|m| m.code.is_some()));
            b.until("có khách", |v| !v.guests.is_empty()).guests[0].id
        };
        // Bên được gọi đã đồng ý nhưng bên gọi thấy số khác.
        let guest = meet();
        b.hub.answer(guest, true);
        b.until("nối", |v| v.peers.len() == 1);
        a.hub.confirm(false);
        b.until("bị bỏ", |v| v.peers.is_empty());
        assert!(a.hub.view().peers.is_empty() && a.hub.view().meet.is_none());
        // Bên được gọi từ chối.
        let guest = meet();
        b.hub.answer(guest, false);
        let view = a.until("bị từ chối", |v| v.meet.is_none());
        assert_eq!(view.note, Some(Trouble::Refused));
        // Vừa bị từ chối thì phải đợi.
        a.hub.meet_at(&b.at());
        a.until("bị chặn", |v| v.meet.is_none());
        assert!(b.hub.view().guests.is_empty() && b.hub.view().peers.is_empty());
        a.hub.meet_at("127.0.0.1:9");
        let view = a.until("báo không gọi được", |v| v.meet.is_none());
        assert_eq!(view.note, Some(Trouble::Unreachable));
    }

    #[test]
    fn two_people_asking_at_once_see_one_number() {
        let (a, b) = (Desk::new("once-a"), Desk::new("once-b"));
        for (one, other) in [(&a, &b), (&b, &a)] {
            let (key, hello) = (other.hub.own().key.short(), other.hub.hello());
            one.hub.heard(&key, &hello, [127, 0, 0, 1].into());
        }
        a.hub.meet(a.hub.view().near[0].id);
        b.hub.meet(b.hub.view().near[0].id);
        let settled = |v: &View| {
            let meet = v.meet.as_ref().filter(|m| m.code.is_some());
            meet.is_some() && v.guests.is_empty() || v.meet.is_none() && !v.guests.is_empty()
        };
        let number = |v: View| {
            let meet = v.meet.and_then(|m| m.code);
            meet.or_else(|| v.guests.first().and_then(|g| g.code.clone()))
        };
        std::thread::sleep(Duration::from_millis(500));
        let (one, other) = (a.until("yên", settled), b.until("yên", settled));
        assert_ne!(one.meet.is_some(), other.meet.is_some());
        for desk in [&a, &b] {
            desk.hub.confirm(true);
            if let Some(guest) = desk.hub.view().guests.first() {
                desk.hub.answer(guest.id, true);
            }
        }
        assert_eq!(number(one), number(other));
        // Hình của máy kia trên quỹ đạo không đổi mã khi thành máy đã liên kết.
        for desk in [&a, &b] {
            let view = desk.until("nối", |v| v.peers.iter().any(|p| p.online));
            assert!(view.near.is_empty() && view.peers[0].id == 1, "{view:?}");
        }
    }

    #[test]
    fn leaving_is_noticed_on_the_other_side() {
        for caller_leaves in [true, false] {
            let (a, b) = pair(if caller_leaves { "leave-a" } else { "leave-b" });
            let (one, other) = if caller_leaves { (&a, &b) } else { (&b, &a) };
            one.hub.disconnect(one.peer());
            other.until("biết đã ngắt", |v| v.peers.is_empty());
        }
    }

    #[test]
    fn a_stranger_gets_nothing() {
        let b = Desk::new("stranger");
        let at = b.at().parse().unwrap();
        let mut caller = Caller::new(Arc::new(Own::new()), at, None, Arc::default());
        let mut ask = |method: &str, path: &str, body: Option<&Value>| {
            caller.json(method, path, body, PATIENCE).unwrap().0
        };
        assert_eq!(ask("GET", "state", None), 401);
        assert_eq!(ask("POST", "join", Some(&json!({ "name": "x" }))), 401);
        // Máy tính không vào bằng mã QR, và không mở số khi chưa hứa.
        assert_eq!(ask("POST", "pair", Some(&json!({ "name": "x" }))), 401);
        assert_eq!(ask("POST", "meet", Some(&json!({ "open": hex(&nonce()) }))), 403);
        // Mở ra số khác với số đã hứa thì bị bỏ, và người dùng không bị hỏi.
        let promise = json!({ "name": "x", "commit": hex(&sha(&nonce())) });
        assert_eq!(ask("POST", "meet", Some(&promise)), 200);
        assert!(b.hub.view().guests.is_empty());
        assert_eq!(ask("POST", "meet", Some(&json!({ "open": hex(&nonce()) }))), 403);
        assert!(b.hub.view().guests.is_empty());
        // Khóa khác thì không nói chuyện tiếp.
        let wrong = Some(Own::new().key);
        let mut caller = Caller::new(Arc::new(Own::new()), at, wrong, Arc::default());
        assert!(caller.json("GET", "state", None, PATIENCE).is_err());
    }
}
