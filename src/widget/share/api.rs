//! Các lời gọi mà trang web và app ở máy khác dùng, mô tả ở `docs/SHARING.md`.

use super::files::{self, BLOCK, Halt};
use super::hub::{
    Declared, Hello, Hub, Id, Item, Kind, Paired, Parcel, Refusal, Trouble, Visit, Who,
};
use super::key::{Key, hex, unhex};
use super::server::{Handler, Reply, Request, Response};
use super::{net, page, zip};
use serde::Deserialize;
use serde_json::json;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// Cookie nhận ra máy đã liên kết. Máy chủ quên nó khi tắt chia sẻ.
const COOKIE: &str = "tomo";
const COOKIE_DAYS: u32 = 7;
/// Không có tin mới thì trả lời sau chừng này, để biết máy kia còn ở đó.
const PATIENCE: Duration = Duration::from_secs(15);

pub fn handler(hub: Arc<Hub>) -> Box<Handler> {
    Box::new(move |request| route(&hub, request).unwrap_or_else(Response::empty))
}

/// Yêu cầu này từ đâu tới.
#[derive(Clone, Copy)]
struct Source {
    ip: IpAddr,
    /// Qua đường hầm, tức là qua https.
    far: bool,
}

fn route(hub: &Arc<Hub>, r: &mut Request<'_>) -> Result<Response, u16> {
    let source = trusted(hub, r)?;
    if !r.from.ip().is_loopback() {
        hub.reach();
    }
    let path = r.path.clone();
    let parts: Vec<&str> = path.split('/').skip(1).collect();
    let method = if r.method == "HEAD" { "GET".to_owned() } else { r.method.clone() };
    let call = match (method.as_str(), &parts[..]) {
        ("GET", [""]) => return Ok(page::show(r.header("accept-language").unwrap_or_default())),
        ("GET", ["icon.png"]) => return Ok(page::icon()),
        ("POST", ["api", "1", "pair"]) if r.peer.is_none() => return pair(hub, source, r),
        ("POST", ["api", "1", "meet"]) => return meet(hub, r),
        ("POST", ["api", "1", "leave"]) if r.peer.is_some() => {
            r.peer.into_iter().for_each(|key| hub.goodbye(key));
            return Ok(Response::empty(204));
        }
        (_, ["api", "1", call @ ..]) => call,
        ("GET", _) => return Err(404),
        _ => return Err(405),
    };
    let visit = match r.peer {
        // Máy tính khác được nhận ra bằng khóa của nó.
        Some(key) => hub.visit_mate(key),
        None => r.cookie(COOKIE).and_then(|token| hub.visit(token)),
    };
    let visit = visit.ok_or(401_u16)?;
    let device = visit.device;
    hub.passed(source.ip, source.far);
    if r.peer.is_some() && call != ["join"] && !hub.serves(device) {
        // Cuộc gọi này đã được thay bằng cuộc gọi khác.
        return Err(409);
    }
    match (method.as_str(), call) {
        ("GET", ["state"]) => {
            let since = r.query("since").and_then(|n| n.parse().ok()).unwrap_or(0);
            let mut news = hub.news(device, since, &r.line, PATIENCE).ok_or(401_u16)?;
            news["host"] = net::host_name().into();
            Ok(Response::json(200, &news))
        }
        ("POST", ["send"]) => {
            #[derive(Deserialize)]
            struct Sending {
                #[serde(default)]
                key: String,
                files: Vec<Declared>,
            }
            let Sending { key, files } = r.json()?;
            let declared = hub.declare(device, &key, &files);
            let (batch, ids, ask) =
                declared.map_err(|why| if why == Refusal::Gone { 410 } else { 413_u16 })?;
            Ok(Response::json(200, &json!({ "batch": batch, "ids": ids, "ask": ask })))
        }
        ("GET", ["files", id]) => Ok(match hub.received(device, number(id)?) {
            Ok(at) => Response::json(200, &json!({ "at": at })),
            Err(refusal) => refuse(refusal),
        }),
        ("PUT", ["files", id]) => put(hub, device, number(id)?, r),
        ("GET", ["get", offer, row]) => {
            let row = if *row == "all" { None } else { Some(number(row)? as usize) };
            let parcel = hub.parcel(device, number(offer)?, row).ok_or(404_u16)?;
            if parcel.zip { Ok(pack(hub, visit, &parcel)) } else { get(hub, visit, &parcel, r) }
        }
        ("POST", ["cancel"]) => {
            #[derive(Deserialize)]
            struct Cancel {
                id: Id,
            }
            let Cancel { id } = r.json()?;
            // Mã dùng chung một dãy số nên không lẫn giữa hai chiều.
            hub.dismiss(device, id);
            hub.withdraw(device, id);
            Ok(Response::empty(204))
        }
        ("POST", ["name"]) => {
            #[derive(Deserialize)]
            struct Name {
                name: String,
            }
            hub.rename(device, &r.json::<Name>()?.name);
            Ok(Response::empty(204))
        }
        ("POST", ["leave"]) => {
            hub.left(device);
            Ok(Response::empty(204))
        }
        _ if r.peer.is_some() => mate(hub, visit, method.as_str(), call, r),
        _ => Err(404),
    }
}

/// Những lời gọi chỉ có giữa hai máy tính.
fn mate(
    hub: &Arc<Hub>,
    visit: Visit,
    method: &str,
    call: &[&str],
    r: &mut Request<'_>,
) -> Result<Response, u16> {
    #[derive(Deserialize)]
    struct About {
        id: Id,
        #[serde(default)]
        lost: bool,
        #[serde(default)]
        why: String,
    }
    let device = visit.device;
    match (method, call) {
        ("POST", ["join"]) => {
            #[derive(Deserialize)]
            struct Joining {
                #[serde(flatten)]
                hello: Hello,
                /// Những lượt máy kia còn đang gửi.
                #[serde(default)]
                keys: Vec<String>,
            }
            let Joining { hello, keys } = r.json()?;
            if !hub.join(device, &hello, r.from.ip()) {
                return Err(409);
            }
            hub.keep_only(device, &keys);
            Ok(Response::json(200, &json!(hub.hello())))
        }
        ("GET", ["look", offer]) => {
            let load = hub.load(device, number(offer)?).ok_or(404_u16)?;
            let files: Vec<_> = load.items.iter().map(Item::declare).collect();
            Ok(Response::json(200, &json!({ "key": load.key, "files": files })))
        }
        ("GET", ["get", offer, row, piece]) => {
            let place = (number(row)? as usize, number(piece)? as usize);
            let parcel = hub.piece(device, number(offer)?, place.0, place.1).ok_or(404_u16)?;
            get(hub, visit, &parcel, r)
        }
        ("POST", [call @ ("skip" | "asked" | "got" | "refuse")]) => {
            let About { id, lost, why } = r.json()?;
            match *call {
                "skip" => hub.skip(device, id),
                "asked" => hub.asked(device, id, true),
                "got" => hub.delivered(device, id, lost),
                _ => {
                    let why = match why.as_str() {
                        "refused" => Trouble::Refused,
                        "many" => Trouble::Many,
                        "theirs" => Trouble::Theirs,
                        _ => Trouble::Lost,
                    };
                    hub.undelivered(device, id, why);
                }
            }
            Ok(Response::empty(204))
        }
        _ => Err(404),
    }
}

/// Một máy tính muốn làm quen. Lần đầu nó nộp dấu của một số bí mật, lần sau mở số đó ra.
fn meet(hub: &Arc<Hub>, r: &mut Request<'_>) -> Result<Response, u16> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Meeting {
        Promise {
            #[serde(flatten)]
            hello: Hello,
            commit: String,
        },
        Open {
            open: String,
        },
    }
    let bytes = |text: String| unhex(&text).and_then(|b| b.try_into().ok()).ok_or(400_u16);
    let key: Key = r.peer.ok_or(404_u16)?;
    match r.json()? {
        Meeting::Promise { hello, commit } => {
            let nonce = hub.promise(key, r.from.ip(), &hello, bytes(commit)?)?;
            let mut answer = json!(hub.hello());
            answer["nonce"] = hex(&nonce).into();
            Ok(Response::json(200, &answer))
        }
        Meeting::Open { open } => {
            let secret = hub.open_promise(key, bytes(open)?).ok_or(403_u16)?;
            Ok(Response::empty(match hub.wait_for_answer(&secret, &r.line, PATIENCE) {
                Paired::In(_) => 200,
                Paired::Asked(_) => 202,
                _ => 403,
            }))
        }
    }
}

fn number(text: &str) -> Result<Id, u16> {
    text.parse().map_err(|_| 404)
}

/// Chặn trang web khác mượn trình duyệt của người dùng để vào đây.
fn trusted(hub: &Hub, r: &Request<'_>) -> Result<Source, u16> {
    // Mã QR chỉ dùng địa chỉ số, hoặc tên miền của đường hầm đang mở. Tên miền lạ mà trỏ về máy này
    // là trò đổi DNS.
    let host = r.header("host").unwrap_or_default();
    let from = r.from.ip();
    let far = from.is_loopback() && r.peer.is_none() && hub.is_tunnel(host);
    let own = far
        || host.parse::<SocketAddr>().is_ok()
        || host.parse::<IpAddr>().is_ok()
        || host.split(':').next() == Some("localhost");
    if !own {
        return Err(403);
    }
    // Cloudflare tự ghi header này, máy ở xa không giả được.
    let ip = r.header("cf-connecting-ip").filter(|_| far).and_then(|ip| ip.trim().parse().ok());
    let source = Source { ip: ip.unwrap_or(from), far };
    if matches!(r.method.as_str(), "GET" | "HEAD") {
        return Ok(source);
    }
    // Trình duyệt không cho trang khác nguồn tự thêm header riêng.
    let scheme = if far { "https://" } else { "http://" };
    let same = r.header("origin").is_none_or(|o| o.strip_prefix(scheme) == Some(host));
    if same && r.header("x-tomo").is_some() { Ok(source) } else { Err(403) }
}

fn pair(hub: &Arc<Hub>, source: Source, r: &mut Request<'_>) -> Result<Response, u16> {
    #[derive(Deserialize)]
    struct Pairing {
        #[serde(default)]
        name: String,
        #[serde(default)]
        kind: Kind,
        code: Option<String>,
        /// Chuỗi nhận được khi xin vào, để hỏi xem đã được trả lời chưa.
        ask: Option<String>,
    }
    let Pairing { name, kind, code, ask } = r.json()?;
    let answer = match ask {
        Some(secret) => hub.wait_for_answer(&secret, &r.line, PATIENCE),
        None => {
            let known = r.cookie(COOKIE);
            hub.pair(&Who { name, kind }, (source.ip, source.far), code.as_deref(), known)
        }
    };
    let refused = |status, why| Response::json(status, &json!({ "error": why }));
    Ok(match answer {
        Paired::In(token) => {
            let age = COOKIE_DAYS * 24 * 3600;
            let secure = if source.far { "; Secure" } else { "" };
            let cookie = format!(
                "{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={age}{secure}"
            );
            Response::json(200, &json!({})).with("Set-Cookie", cookie)
        }
        Paired::Asked(secret) => Response::json(202, &json!({ "ask": secret })),
        Paired::Refused => refused(403, "refused"),
        Paired::Wrong => refused(403, "code"),
        Paired::Locked => refused(429, "wait"),
        Paired::Crowded => refused(503, "crowded"),
    })
}

fn refuse(refusal: Refusal) -> Response {
    match refusal {
        Refusal::Gone => Response::empty(410),
        Refusal::Asking => Response::json(409, &json!({ "at": 0, "ask": true })),
        Refusal::Busy(at) => Response::json(409, &json!({ "at": at, "busy": true })),
        Refusal::Full(at) => Response::json(200, &json!({ "at": at, "done": true })),
        Refusal::Trouble(Trouble::Lost) => Response::empty(410),
        Refusal::Trouble(why) => {
            let why = if why == Trouble::Full { "full" } else { "folder" };
            Response::json(507, &json!({ "error": why }))
        }
    }
}

/// Nhận một khúc của file, ghi tiếp vào chỗ đang dở.
fn put(hub: &Hub, device: Id, id: Id, r: &mut Request<'_>) -> Result<Response, u16> {
    let at: u64 = r.query("at").and_then(|n| n.parse().ok()).ok_or(400_u16)?;
    let mut file = match hub.take(device, id, &r.line) {
        Ok(file) => file,
        Err(refusal) => return Ok(refuse(refusal)),
    };
    let len = r.body.left;
    if file.got != at || len > file.left() {
        // Hai bên lệch nhau, thường vì lần trước đứt giữa chừng. Báo chỗ đúng để gửi lại từ đó.
        let got = file.got;
        let _ = hub.give_back(device, id, file, None);
        return Ok(Response::json(409, &json!({ "at": got })));
    }
    let halt = file.write(&mut r.body, len, &mut |n| hub.wrote(device, id, n)).err();
    let broken = matches!(halt, Some(Halt::Line));
    match hub.give_back(device, id, file, halt) {
        Ok(_) if broken => Err(400),
        Ok((at, done)) => Ok(Response::json(200, &json!({ "at": at, "done": done }))),
        Err(refusal) => Ok(refuse(refusal)),
    }
}

// ---------------------------------------------------------------- tải về

/// Đoạn máy kia xin trong header `Range`. `None` là gửi cả file, `Some(None)` là xin ngoài file.
fn range(header: &str, size: u64) -> Option<Option<(u64, u64)>> {
    let (from, to) = header.strip_prefix("bytes=")?.split_once('-')?;
    let (from, to) = (from.trim(), to.trim());
    let part = if from.is_empty() {
        let last: u64 = to.parse().ok()?;
        (size.saturating_sub(last), size)
    } else {
        let end = if to.is_empty() { size } else { to.parse::<u64>().ok()?.saturating_add(1) };
        (from.parse().ok()?, end.min(size))
    };
    Some((part.0 < part.1).then_some(part))
}

/// Tên file trong header, kèm bản chỉ có chữ không dấu cho phần mềm cũ.
fn disposition(name: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || " .-_()".contains(c);
    let simple: String = name.chars().map(|c| if plain(c) { c } else { '_' }).collect();
    let mut full = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b".-_~".contains(&byte) {
            full.push(char::from(byte));
        } else {
            full += &format!("%{byte:02X}");
        }
    }
    format!("attachment; filename=\"{simple}\"; filename*=UTF-8''{full}")
}

fn get(hub: &Arc<Hub>, visit: Visit, parcel: &Parcel, r: &Request<'_>) -> Result<Response, u16> {
    // Xem thử ảnh trên trang thì chưa tính là đã tải về.
    let looking = r.query("view").is_some() && files::image_type(&parcel.name).is_some();
    let flight = (!looking).then(|| hub.depart(parcel));
    let opened = parcel.path().and_then(|path| {
        let file = File::open(path).ok()?;
        let data = file.metadata().ok()?;
        Some((file, data.len(), data.modified().unwrap_or(SystemTime::UNIX_EPOCH)))
    });
    let opened = opened.filter(|(_, size, time)| parcel.stands(*size, *time));
    let Some((mut file, size, time)) = opened else {
        if let Some(flight) = flight {
            flight.missing();
        }
        return Err(410);
    };
    let time = time.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    // File đổi giữa hai lần tải thì đoạn sau không được nối vào đoạn trước.
    let tag = format!("\"{size:x}-{:x}\"", time.as_nanos());
    let same = r.header("if-range").is_none_or(|t| t == tag);
    let part = r.header("range").filter(|_| same).and_then(|header| range(header, size));
    let (status, from, to) = match part {
        None => (200, 0, size),
        Some(Some((from, to))) => (206, from, to),
        Some(None) => {
            let whole = format!("bytes */{size}");
            return Ok(Response::empty(416).with("Content-Range", whole));
        }
    };
    let write = move |out: &mut dyn Write| {
        // Còn đang tải thì máy còn ở đó.
        let _visit = visit;
        file.seek(SeekFrom::Start(from))?;
        let mut block = vec![0; BLOCK];
        let mut at = from;
        while at < to {
            let room = block.len().min((to - at).try_into().unwrap_or(usize::MAX));
            let n = file.read(&mut block[..room])?;
            if n == 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            out.write_all(&block[..n])?;
            at += n as u64;
            if flight.as_ref().is_some_and(|f| !f.sent(from, at, size)) {
                return Err(ErrorKind::Interrupted.into());
            }
        }
        if let Some(flight) = flight {
            flight.landed(size);
        }
        Ok(())
    };
    let mut response =
        Response { status, headers: vec![], body: Reply::Stream(to - from, Box::new(write)) }
            .with("Content-Type", files::content_type(&parcel.name))
            .with("Accept-Ranges", "bytes")
            .with("ETag", tag);
    if status == 206 {
        response = response.with("Content-Range", format!("bytes {from}-{}/{size}", to - 1));
    }
    Ok(if looking {
        response
            .with("Cache-Control", "private, max-age=3600")
            .with("Content-Security-Policy", "default-src 'none'; sandbox")
    } else {
        response
            .with("Cache-Control", "private, no-cache")
            .with("Content-Disposition", disposition(&parcel.name))
    })
}

/// Đếm số byte đã đi, và ngừng khi lượt gửi bị hủy.
struct Counted<'a, F> {
    out: &'a mut dyn Write,
    at: u64,
    seen: F,
}

impl<F: FnMut(u64) -> bool> Write for Counted<'_, F> {
    fn write(&mut self, from: &[u8]) -> io::Result<usize> {
        let n = self.out.write(from)?;
        self.at += n as u64;
        if (self.seen)(self.at) { Ok(n) } else { Err(ErrorKind::BrokenPipe.into()) }
    }
    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// Gửi thư mục, hoặc mọi thứ của một lượt, trong một file zip.
fn pack(hub: &Arc<Hub>, visit: Visit, parcel: &Parcel) -> Response {
    let flight = hub.depart(parcel);
    let pieces = parcel.pieces();
    let size = zip::len(&pieces);
    let write = move |out: &mut dyn Write| {
        let _visit = visit;
        let mut out = Counted { out, at: 0, seen: |at| flight.sent(0, at, size) };
        zip::write(&pieces, &mut out)?;
        flight.landed(size);
        Ok(())
    };
    Response { status: 200, headers: vec![], body: Reply::Stream(size, Box::new(write)) }
        .with("Content-Type", "application/zip")
        .with("Accept-Ranges", "none")
        .with("Cache-Control", "private, no-cache")
        .with("Content-Disposition", disposition(&parcel.name))
}

#[cfg(test)]
mod tests {
    use super::super::files::tests::Temp;
    use super::super::hub::{Step, Wish};
    use super::super::server::{Server, tests::HERE};
    use super::*;
    use serde_json::Value;
    use std::net::TcpStream;
    use std::path::PathBuf;

    /// Máy tính đang bật chia sẻ, cùng thư mục nhận riêng.
    struct Desk {
        hub: Arc<Hub>,
        server: Server,
        temp: Temp,
    }

    /// Trang web ở một điện thoại.
    struct Phone<'a> {
        desk: &'a Desk,
        cookie: String,
    }

    struct Answer {
        status: u16,
        head: String,
        body: Vec<u8>,
    }

    impl Answer {
        fn json(&self) -> Value {
            serde_json::from_slice(&self.body).unwrap_or_default()
        }

        fn header(&self, name: &str) -> Option<&str> {
            self.head.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
        }
    }

    impl Desk {
        fn new(name: &str) -> Self {
            let (hub, temp) = (Arc::<Hub>::default(), Temp::new(name));
            let server = Server::start(HERE, None, handler(hub.clone())).unwrap();
            hub.open_for_tests(server.at);
            let desk = Self { hub, server, temp };
            desk.wish(false);
            desk
        }

        fn wish(&self, ask: bool) {
            self.hub.watch(Wish { on: true, ask, find: false, folder: self.temp.0.clone() });
        }

        /// Mã trong QR đang hiện.
        fn code(&self) -> String {
            self.hub.invite();
            let url = self.hub.view().link().unwrap().url.clone();
            url.split_once("#c=").unwrap().1.to_owned()
        }

        fn phone(&self) -> Phone<'_> {
            let mut phone = Phone { desk: self, cookie: String::new() };
            let answer = phone.pair(&json!({ "name": "iPhone", "code": self.code() }));
            assert_eq!(answer.status, 200);
            phone
        }

        /// Đợi luồng khác làm xong.
        fn until(&self, ready: impl Fn(&Hub) -> bool) {
            for _ in 0..200 {
                if ready(&self.hub) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            panic!("đợi mãi không xong");
        }
    }

    impl Phone<'_> {
        fn call(&self, method: &str, path: &str, headers: &str, body: &[u8]) -> Answer {
            let mut socket = TcpStream::connect(self.desk.server.at).unwrap();
            let cookie = &self.cookie;
            let head = format!(
                "{method} {path} HTTP/1.1\r\nHost: {}\r\nCookie: a=1; {COOKIE}={cookie}\r\n\
                 X-Tomo: 1\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n",
                self.desk.server.at,
                body.len(),
            );
            socket.write_all(head.as_bytes()).unwrap();
            // Máy chủ có thể từ chối trước khi đọc hết phần gửi.
            let _ = socket.write_all(body);
            let mut all = vec![];
            let _ = socket.read_to_end(&mut all);
            let end = all.windows(4).position(|w| w == b"\r\n\r\n").expect("không có câu trả lời");
            let body = all.split_off(end + 4);
            let head = String::from_utf8(all).unwrap();
            Answer { status: head[9..12].parse().unwrap(), head, body }
        }

        fn get(&self, path: &str) -> Answer {
            self.call("GET", path, "", b"")
        }

        fn post(&self, path: &str, body: &Value) -> Answer {
            self.call("POST", path, "", body.to_string().as_bytes())
        }

        fn pair(&mut self, body: &Value) -> Answer {
            let answer = self.post("/api/1/pair", body);
            if let Some(cookie) = answer.header("Set-Cookie") {
                let token = cookie.strip_prefix("tomo=").unwrap().split(';').next().unwrap();
                self.cookie = token.to_owned();
            }
            answer
        }

        fn state(&self) -> Value {
            self.get("/api/1/state").json()
        }

        /// Báo trước rồi trả về mã của từng file.
        fn declare(&self, files: &Value) -> Vec<Id> {
            let answer = self.post("/api/1/send", &json!({ "files": files })).json();
            answer["ids"].as_array().unwrap().iter().map(|id| id.as_u64().unwrap()).collect()
        }

        fn put(&self, id: Id, at: usize, bytes: &[u8]) -> Answer {
            self.call("PUT", &format!("/api/1/files/{id}?at={at}"), "", bytes)
        }
    }

    #[test]
    fn a_code_links_one_device_once() {
        let desk = Desk::new("pair");
        let code = desk.code();
        let mut phone = Phone { desk: &desk, cookie: String::new() };
        assert_eq!(phone.get("/api/1/state").status, 401);
        let answer = phone.pair(&json!({ "name": " Máy\u{0} của Tí ", "code": code }));
        assert_eq!(answer.status, 200);
        assert!(answer.header("Set-Cookie").unwrap().contains("HttpOnly; SameSite=Strict"));
        assert_eq!(phone.state()["you"], "Máy của Tí");
        assert!(desk.hub.view().link().is_none(), "dùng xong thì cất mã");

        let mut other = Phone { desk: &desk, cookie: String::new() };
        let answer = other.pair(&json!({ "name": "Máy của Tí", "code": code }));
        assert_eq!((answer.status, &answer.json()["error"]), (403, &json!("code")));

        // Quét lại bằng máy đã liên kết thì vẫn là máy đó, và mã cũng hết hiệu lực.
        assert_eq!(phone.pair(&json!({ "name": "x", "code": desk.code() })).status, 200);
        assert_eq!(desk.hub.view().peers.len(), 1);
        assert!(desk.hub.view().link().is_none());

        // Hai máy cùng tên thì máy sau có số.
        assert_eq!(other.pair(&json!({ "name": "Máy của Tí", "code": desk.code() })).status, 200);
        let names: Vec<_> = desk.hub.view().peers.into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Máy của Tí", "Máy của Tí 2"]);

        phone.post("/api/1/name", &json!({ "name": "Tèo" }));
        assert_eq!(phone.state()["you"], "Tèo");
        assert_eq!(phone.post("/api/1/leave", &json!({})).status, 204);
        assert_eq!(phone.get("/api/1/state").status, 401);
        assert_eq!(desk.hub.view().peers.len(), 1);
    }

    #[test]
    fn guessing_codes_is_slowed_down() {
        let desk = Desk::new("guess");
        let code = desk.code();
        let mut phone = Phone { desk: &desk, cookie: String::new() };
        for _ in 0..5 {
            assert_eq!(phone.pair(&json!({ "code": "00000000" })).status, 403);
        }
        // Lúc này mã đúng cũng phải đợi.
        assert_eq!(phone.pair(&json!({ "code": code })).status, 429);
        assert_eq!(phone.pair(&json!({})).status, 429);
        assert!(desk.hub.view().guests.is_empty());
    }

    #[test]
    fn a_device_without_a_code_needs_permission() {
        let desk = Desk::new("ask");
        let mut phone = Phone { desk: &desk, cookie: String::new() };
        let ask = |answer: &Answer| {
            assert_eq!(answer.status, 202);
            json!({ "ask": answer.json()["ask"] })
        };
        ask(&phone.pair(&json!({ "name": "Lạ" })));
        // Tải lại trang rồi xin lại thì vẫn chỉ hiện một lời xin.
        let wait = ask(&phone.pair(&json!({ "name": "Lạ" })));
        let guests = desk.hub.view().guests;
        assert_eq!((guests.len(), guests[0].name.as_str()), (1, "Lạ"));
        assert_eq!(phone.get("/api/1/state").status, 401);

        let (hub, id) = (desk.hub.clone(), guests[0].id);
        let clicking = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            hub.answer(id, true);
        });
        assert_eq!(phone.pair(&wait).status, 200);
        clicking.join().unwrap();
        assert_eq!(phone.state()["you"], "Lạ");
        assert!(desk.hub.view().guests.is_empty());

        let mut other = Phone { desk: &desk, cookie: String::new() };
        let wait = ask(&other.pair(&json!({ "name": "Khác" })));
        desk.hub.answer(desk.hub.view().guests[0].id, false);
        assert_eq!(other.pair(&wait).json()["error"], "refused");
        // Bị từ chối rồi thì khoan xin tiếp.
        assert_eq!(other.pair(&json!({ "name": "Khác" })).status, 429);
        assert_eq!(desk.hub.view().peers.len(), 1);
    }

    #[test]
    fn other_web_pages_cannot_reach_in() {
        let desk = Desk::new("origin");
        let phone = desk.phone();
        let at = desk.server.at;
        let raw = |method: &str, host: &str, extra: &str| {
            let text = format!(
                "{method} /api/1/leave HTTP/1.1\r\nHost: {host}\r\nCookie: {COOKIE}={}\r\n\
                 Connection: close\r\n{extra}\r\n",
                phone.cookie
            );
            super::super::server::tests::raw(&desk.server, text.as_bytes())[9..12].to_owned()
        };
        let host = at.to_string();
        assert_eq!(raw("POST", "evil.example:47820", "X-Tomo: 1\r\n"), "403");
        assert_eq!(raw("GET", "evil.example", ""), "403");
        assert_eq!(raw("POST", &host, ""), "403");
        assert_eq!(raw("POST", &host, "X-Tomo: 1\r\nOrigin: http://evil.example\r\n"), "403");
        assert_eq!(raw("POST", &host, "X-Tomo: 1\r\nOrigin: null\r\n"), "403");
        assert_eq!(raw("OPTIONS", &host, "Origin: http://evil.example\r\n"), "403");
        assert_eq!(desk.hub.view().peers.len(), 1);
        assert_eq!(raw("POST", &host, &format!("X-Tomo: 1\r\nOrigin: http://{host}\r\n")), "204");
        assert!(desk.hub.view().peers.is_empty());
    }

    #[test]
    fn a_phone_far_away_comes_in_through_the_tunnel() {
        const FAR: &str = "mot-hai.trycloudflare.com";
        let desk = Desk::new("tunnel");
        let raw = |method: &str, path: &str, extra: &str, body: &Value| {
            let body = body.to_string();
            let text = format!(
                "{method} {path} HTTP/1.1\r\nHost: {FAR}\r\nX-Tomo: 1\r\nConnection: close\r\n\
                 Content-Length: {}\r\n{extra}\r\n{body}",
                body.len()
            );
            super::super::server::tests::raw(&desk.server, text.as_bytes())
        };
        let status = |answer: &str| answer[9..12].to_owned();
        let pair = |ip: &str, body: &Value| {
            let from = format!("Origin: https://{FAR}\r\nCf-Connecting-Ip: {ip}\r\n");
            raw("POST", "/api/1/pair", &from, body)
        };
        // Đường hầm chưa mở thì đây là một tên miền lạ.
        assert_eq!(status(&raw("GET", "/", "", &json!({}))), "403");
        desk.hub.tunnel_for_tests(FAR);
        assert_eq!(status(&raw("GET", "/", "", &json!({}))), "200");
        let http = format!("Origin: http://{FAR}\r\n");
        assert_eq!(status(&raw("POST", "/api/1/pair", &http, &json!({}))), "403");

        // Không có mã thì không được hỏi xin, để người lạ khỏi làm phiền.
        assert_eq!(status(&pair("203.0.113.5", &json!({ "name": "Lạ" }))), "403");
        assert!(desk.hub.view().guests.is_empty());
        // Một người đoán mò không khóa được người khác.
        for _ in 0..5 {
            assert_eq!(status(&pair("203.0.113.5", &json!({ "code": "00000000" }))), "403");
        }
        assert_eq!(status(&pair("203.0.113.5", &json!({ "code": desk.code() }))), "429");
        let answer = pair("2001:db8::7", &json!({ "name": "Ở xa", "code": desk.code() }));
        assert_eq!(status(&answer), "200");
        let cookie = answer.lines().find_map(|l| l.strip_prefix("Set-Cookie: ")).unwrap();
        assert!(cookie.contains("; Secure"));
        let cookie = format!("Cookie: {}\r\n", cookie.split(';').next().unwrap());
        assert_eq!(status(&raw("GET", "/api/1/state", &cookie, &json!({}))), "200");
        assert_eq!(desk.hub.view().peers.len(), 1);
        // Đóng đường hầm thì máy đó cũng hết đường vào.
        desk.hub.close_way(super::super::hub::Way::Far);
        assert_eq!(status(&raw("GET", "/api/1/state", &cookie, &json!({}))), "403");
        assert!(desk.hub.view().peers.is_empty());
    }

    #[test]
    fn a_file_arrives_in_pieces_and_survives_a_break() {
        let desk = Desk::new("receive");
        let phone = desk.phone();
        let content: Vec<u8> = (0..700_000_u32).map(|n| (n % 251) as u8).collect();
        let day = 1_700_000_000_000_u64;
        let ids = phone.declare(&json!([
            { "name": "Ảnh Đà Lạt.bin", "size": content.len(), "time": day },
            { "name": "rỗng.txt", "size": 0 },
        ]));
        let half = 300_000;
        let answer = phone.put(ids[0], 0, &content[..half]);
        assert_eq!(answer.json(), json!({ "at": half, "done": false }));
        let tile = desk.hub.view().tiles.remove(0);
        assert_eq!((tile.got, tile.count, tile.step), (half as u64, 2, Step::Running));

        // Đứt giữa một khúc: hứa gửi hết nhưng chỉ gửi được thêm một phần.
        let mut socket = TcpStream::connect(desk.server.at).unwrap();
        let head = format!(
            "PUT /api/1/files/{}?at={half} HTTP/1.1\r\nHost: {}\r\nX-Tomo: 1\r\n\
             Cookie: {COOKIE}={}\r\nContent-Length: {}\r\n\r\n",
            ids[0],
            desk.server.at,
            phone.cookie,
            content.len() - half
        );
        socket.write_all(head.as_bytes()).unwrap();
        socket.write_all(&content[half..500_000]).unwrap();
        desk.until(|hub| hub.view().tiles[0].got == 500_000);
        // Điện thoại nối lại khi máy chủ còn chưa biết đường cũ đã chết.
        let at = phone.get(&format!("/api/1/files/{}", ids[0])).json()["at"].as_u64().unwrap();
        assert_eq!(at, 500_000);
        let answer = phone.put(ids[0], at as usize, &content[at as usize..]);
        assert_eq!(answer.json(), json!({ "at": content.len(), "done": true }));
        drop(socket);

        // Nhầm chỗ thì được chỉ lại chỗ đúng, và file đã xong thì khỏi gửi nữa.
        let answer = phone.put(ids[1], 5, b"thua");
        assert_eq!((answer.status, answer.json()), (409, json!({ "at": 0 })));
        assert_eq!(phone.put(ids[1], 0, b"").json()["done"], true);
        assert_eq!(phone.put(ids[0], 0, b"x").json()["done"], true);

        let saved = desk.temp.0.join("Ảnh Đà Lạt.bin");
        assert_eq!(std::fs::read(&saved).unwrap(), content);
        let time = saved.metadata().unwrap().modified().unwrap();
        assert_eq!(time, SystemTime::UNIX_EPOCH + Duration::from_millis(day));
        assert_eq!(desk.temp.names(), ["rỗng.txt", "Ảnh Đà Lạt.bin"]);
        let tile = desk.hub.view().tiles.remove(0);
        assert_eq!((tile.step, tile.count), (Step::Done, 2));
        assert_eq!(tile.paths[0], saved);
    }

    #[test]
    fn folders_keep_their_shape_and_nothing_escapes() {
        let desk = Desk::new("folder");
        let phone = desk.phone();
        std::fs::create_dir(desk.temp.0.join("Ảnh")).unwrap();
        let ids = phone.declare(&json!([
            { "name": "1.txt", "size": 1, "path": "Ảnh/Đà Lạt/1.txt" },
            { "name": "2.txt", "size": 1, "path": "Ảnh/2.txt" },
            { "name": "../../ra ngoài.txt", "size": 1 },
        ]));
        for id in ids {
            assert_eq!(phone.put(id, 0, b"x").json()["done"], true);
        }
        assert_eq!(desk.temp.names(), ["ra ngoài.txt", "Ảnh", "Ảnh (2)"]);
        assert!(desk.temp.0.join("Ảnh (2)/Đà Lạt/1.txt").is_file());
        assert!(desk.temp.0.join("Ảnh (2)/2.txt").is_file());
        let tile = desk.hub.view().tiles.remove(0);
        // Cả thư mục tính là một thứ, và kéo ra là kéo cả thư mục.
        assert_eq!((tile.count, tile.folder, tile.name.as_str()), (2, true, "Ảnh"));
        assert_eq!(tile.paths[0], desk.temp.0.join("Ảnh (2)"));
    }

    #[test]
    fn receiving_can_wait_for_permission_and_be_stopped() {
        let desk = Desk::new("stop");
        desk.wish(true);
        let phone = desk.phone();
        let files = json!([{ "name": "a", "size": 4 }, { "name": "b", "size": 4 }]);
        let ids = phone.declare(&files);
        let path = format!("/api/1/files/{}", ids[0]);
        assert_eq!(phone.get(&path).json()["ask"], true);
        assert_eq!(phone.put(ids[0], 0, b"1234").status, 409);
        assert!(desk.temp.names().is_empty(), "chưa đồng ý thì chưa ghi gì");
        let tile = desk.hub.view().tiles[0].id;
        desk.hub.accept(tile, true);
        assert_eq!(phone.get(&path).json(), json!({ "at": 0 }));
        assert_eq!(phone.put(ids[0], 0, b"1234").json()["done"], true);
        assert_eq!(phone.put(ids[1], 0, b"12").json()["at"], 2);

        // Dừng giữa chừng: file đã đủ thì giữ, phần dở thì xóa.
        desk.hub.forget(tile);
        assert_eq!(phone.put(ids[1], 2, b"34").status, 410);
        desk.hub.tidy();
        assert_eq!(desk.temp.names(), ["a"]);
        assert!(desk.hub.view().tiles.is_empty());

        // Từ chối thì máy kia biết ngay.
        let ids = phone.declare(&files);
        desk.hub.accept(desk.hub.view().tiles[0].id, false);
        assert_eq!(phone.get(&format!("/api/1/files/{}", ids[0])).status, 410);

        // Máy kia tự hủy. Hỏi lại cùng một khóa thì không thành hai lượt.
        desk.wish(false);
        let again = json!({ "key": "k", "files": files });
        let batch = phone.post("/api/1/send", &again).json()["batch"].clone();
        assert_eq!(phone.post("/api/1/send", &again).json()["batch"], batch);
        assert_eq!(desk.hub.view().tiles.len(), 1);
        assert_eq!(phone.post("/api/1/cancel", &json!({ "id": batch })).status, 204);
        assert!(desk.hub.view().tiles.is_empty());
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_reported() {
        let desk = Desk::new("broken");
        // Một file nằm đúng chỗ của thư mục nhận.
        let folder = desk.temp.0.join("nhận");
        std::fs::write(&folder, "").unwrap();
        desk.hub.watch(Wish { on: true, ask: false, find: false, folder });
        let phone = desk.phone();
        let ids = phone.declare(&json!([{ "name": "a", "size": 1 }]));
        let answer = phone.put(ids[0], 0, b"x");
        assert_eq!((answer.status, &answer.json()["error"]), (507, &json!("folder")));
        let tile = desk.hub.view().tiles.remove(0);
        assert_eq!(tile.step, Step::Failed(Trouble::Folder));
    }

    /// Lượt gửi đầu tiên mà điện thoại thấy.
    fn offer(phone: &Phone<'_>) -> Value {
        phone.state()["offers"][0].clone()
    }

    #[test]
    fn a_file_leaves_in_ranges() {
        let desk = Desk::new("send");
        let phone = desk.phone();
        let content: Vec<u8> = (0..600_000_u32).map(|n| (n % 241) as u8).collect();
        let path = desk.temp.0.join("Hợp đồng số 1.pdf");
        std::fs::write(&path, &content).unwrap();
        desk.hub.offer(std::slice::from_ref(&path), desk.hub.view().peers[0].id);
        let shown = offer(&phone);
        assert_eq!(shown["rows"][0]["name"], "Hợp đồng số 1.pdf");
        assert_eq!(shown["rows"][0]["size"], content.len());
        assert_eq!(desk.hub.view().peers[0].sending, Some(0.));

        let url = format!("/api/1/get/{}/0", shown["id"]);
        let first = phone.call("GET", &url, "Range: bytes=0-199999\r\n", b"");
        assert_eq!((first.status, first.body.len()), (206, 200_000));
        assert_eq!(first.header("Content-Range").unwrap(), "bytes 0-199999/600000");
        assert!(
            first
                .header("Content-Disposition")
                .unwrap()
                .ends_with("filename*=UTF-8''H%E1%BB%A3p%20%C4%91%E1%BB%93ng%20s%E1%BB%91%201.pdf")
        );
        desk.until(|hub| (hub.view().peers[0].sending.unwrap() - 1. / 3.).abs() < 1e-3);
        let tag = first.header("ETag").unwrap().to_owned();
        let rest = format!("Range: bytes=200000-\r\nIf-Range: {tag}\r\n");
        let rest = phone.call("GET", &url, &rest, b"");
        assert_eq!([first.body, rest.body].concat(), content);
        desk.until(|hub| hub.view().peers[0].sending.is_none());
        assert_eq!(desk.hub.view().peers[0].sent, 1);
        assert_eq!(offer(&phone)["rows"][0]["done"], true);

        // Xin ngoài file, xin phần cuối, và file đã đổi thì gửi lại từ đầu.
        assert_eq!(phone.call("GET", &url, "Range: bytes=600000-\r\n", b"").status, 416);
        assert_eq!(phone.call("GET", &url, "Range: bytes=-3\r\n", b"").body, content[599_997..]);
        let stale = "Range: bytes=5-\r\nIf-Range: \"cũ\"\r\n";
        assert_eq!(phone.call("GET", &url, stale, b"").status, 200);
        let head = phone.call("HEAD", &url, "", b"");
        assert_eq!((head.header("Content-Length"), head.body.len()), (Some("600000"), 0));

        // Máy khác không lấy được.
        let other = Phone { desk: &desk, cookie: desk.phone().cookie };
        assert_eq!(other.get(&url).status, 404);
        // File bị xóa.
        std::fs::remove_file(path).unwrap();
        assert_eq!(phone.get(&url).status, 410);
        assert_eq!(offer(&phone)["rows"][0]["gone"], true);
        assert_eq!(phone.post("/api/1/cancel", &json!({ "id": shown["id"] })).status, 204);
        assert_eq!(phone.state()["offers"], json!([]));
    }

    #[test]
    fn many_things_leave_as_one_zip() {
        let desk = Desk::new("zip-all");
        let phone = desk.phone();
        let make = |name: &str| {
            let path = desk.temp.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, name).unwrap();
            path
        };
        let paths: Vec<PathBuf> = vec![make("x/a.jpg"), make("y/a.jpg"), {
            make("Ảnh/Đà Lạt/1.png");
            desk.temp.0.join("Ảnh")
        }];
        desk.hub.offer(&paths, desk.hub.view().peers[0].id);
        let shown = offer(&phone);
        assert_eq!(shown["rows"][0]["image"], true);
        assert_eq!(
            (&shown["rows"][2]["name"], &shown["rows"][2]["folder"]),
            (&json!("Ảnh.zip"), &json!(true))
        );

        // Xem thử ảnh thì chưa tính là đã tải.
        let seen = phone.get(&format!("/api/1/get/{}/0?view=1", shown["id"]));
        assert_eq!(seen.header("Content-Type"), Some("image/jpeg"));
        assert_eq!(seen.body, b"x/a.jpg");
        assert!(seen.head.contains("sandbox"));
        assert_eq!(offer(&phone)["rows"][0]["done"], false);

        let folder = phone.get(&format!("/api/1/get/{}/2", shown["id"]));
        assert_eq!(folder.body.len() as u64, shown["rows"][2]["size"].as_u64().unwrap());
        desk.until(|_| offer(&phone)["rows"][2]["done"] == true);
        let all = phone.get(&format!("/api/1/get/{}/all", shown["id"]));
        let text = String::from_utf8_lossy(&all.body);
        for name in ["a.jpg", "a (2).jpg", "Ảnh/Đà Lạt/1.png"] {
            assert!(text.contains(name), "thiếu {name}");
        }
        desk.until(|hub| hub.view().peers[0].sent == 1);
        assert_eq!(offer(&phone)["done"], true);
    }

    #[test]
    fn cancelling_stops_a_running_download() {
        let desk = Desk::new("cancel");
        let phone = desk.phone();
        let path = desk.temp.0.join("lớn.bin");
        File::create(&path).unwrap().set_len(200 << 20).unwrap();
        let to = desk.hub.view().peers[0].id;
        desk.hub.offer(&[path], to);
        let url = format!("/api/1/get/{}/0", offer(&phone)["id"]);
        let mut socket = TcpStream::connect(desk.server.at).unwrap();
        let at = desk.server.at;
        let head =
            format!("GET {url} HTTP/1.1\r\nHost: {at}\r\nCookie: tomo={}\r\n\r\n", phone.cookie);
        socket.write_all(head.as_bytes()).unwrap();
        socket.read_exact(&mut [0; 64 << 10]).unwrap();
        desk.until(|hub| hub.view().peers[0].running);
        desk.hub.cancel_sending(to);
        let mut left = vec![];
        let _ = socket.read_to_end(&mut left);
        assert!(left.len() < 100 << 20, "vẫn gửi tiếp {} byte", left.len());
        assert_eq!(desk.hub.view().peers[0].sending, None);
        assert_eq!(phone.get(&url).status, 404);
    }

    #[test]
    fn dropped_files_find_their_device() {
        let desk = Desk::new("waiting");
        let make = |name: &str| {
            let path = desk.temp.0.join(name);
            std::fs::write(&path, name).unwrap();
            vec![path]
        };
        // Chưa có máy nào: hiện mã, máy đầu tiên vào là nhận được.
        desk.hub.drop_files(make("a"));
        assert_eq!(desk.hub.view().waiting, 1);
        let url = desk.hub.view().link().unwrap().url.clone();
        let mut phone = Phone { desk: &desk, cookie: String::new() };
        phone.pair(&json!({ "name": "A", "code": url.split_once("#c=").unwrap().1 }));
        desk.until(|_| offer(&phone)["rows"][0]["name"] == "a");
        assert_eq!(desk.hub.view().waiting, 0);
        // Một máy thì gửi luôn.
        desk.hub.drop_files(make("b"));
        desk.until(|_| phone.state()["offers"].as_array().unwrap().len() == 2);
        // Hai máy thì chờ chọn.
        let other = desk.phone();
        desk.hub.drop_files(make("c"));
        assert_eq!(desk.hub.view().waiting, 1);
        assert!(desk.hub.view().link().is_none());
        desk.hub.send_waiting(desk.hub.view().peers[1].id);
        desk.until(|_| offer(&other)["rows"][0]["name"] == "c");
        assert_eq!(desk.hub.view().waiting, 0);
    }

    #[test]
    fn the_page_hears_about_new_files_at_once() {
        let desk = Desk::new("news");
        let phone = desk.phone();
        let since = phone.state()["version"].clone();
        let path = desk.temp.0.join("a.txt");
        std::fs::write(&path, "x").unwrap();
        let (hub, to) = (desk.hub.clone(), desk.hub.view().peers[0].id);
        let dropping = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            assert!(hub.view().peers[0].online, "đang chờ tin thì vẫn còn ở đó");
            hub.offer(&[path], to);
        });
        let started = std::time::Instant::now();
        let news = phone.get(&format!("/api/1/state?since={since}")).json();
        assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
        assert_eq!(news["offers"].as_array().unwrap().len(), 1);
        dropping.join().unwrap();
        // Bị ngắt thì đang chờ cũng biết ngay.
        let hub = desk.hub.clone();
        let cutting = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            hub.disconnect(to);
        });
        assert_eq!(phone.get(&format!("/api/1/state?since={}", news["version"])).status, 401);
        cutting.join().unwrap();
    }

    #[test]
    fn ranges_are_read_like_browsers_write_them() {
        assert_eq!(range("bytes=0-1", 10), Some(Some((0, 2))));
        assert_eq!(range("bytes=4-", 10), Some(Some((4, 10))));
        assert_eq!(range("bytes=4-99", 10), Some(Some((4, 10))));
        assert_eq!(range("bytes=-4", 10), Some(Some((6, 10))));
        assert_eq!(range("bytes=-40", 10), Some(Some((0, 10))));
        assert_eq!(range("bytes=10-", 10), Some(None));
        assert_eq!(range("bytes=0-0", 0), Some(None));
        assert_eq!(range("bytes=0-1,4-5", 10), None);
        assert_eq!(range("chars=0-1", 10), None);
        assert_eq!(range("bytes=x-", 10), None);
    }

    /// Mở trang web để xem bằng trình duyệt thật, có vài file mẫu. Chạy riêng bằng `--ignored`.
    #[test]
    #[ignore = "chờ người mở trình duyệt"]
    fn serve_the_page() {
        let desk = Desk::new("page");
        let server =
            Server::start(([127, 0, 0, 1], 47899).into(), None, handler(desk.hub.clone())).unwrap();
        desk.hub.open_for_tests(server.at);
        std::fs::write(desk.temp.0.join("Hợp đồng thuê nhà 2026.pdf"), [7; 90_000]).unwrap();
        let logo = crate::logo::rgba(400);
        image::save_buffer(
            desk.temp.0.join("Đà Lạt.png"),
            &logo,
            400,
            400,
            image::ColorType::Rgba8,
        )
        .unwrap();
        desk.hub.invite();
        eprintln!("{}", desk.hub.view().link().unwrap().url);
        let end = std::time::Instant::now() + Duration::from_secs(1800);
        let mut known = 0;
        while std::time::Instant::now() < end && !desk.temp.0.join("dừng").exists() {
            std::thread::sleep(Duration::from_millis(250));
            desk.hub.tidy();
            let view = desk.hub.view();
            if view.peers.len() > known {
                let files = ["Hợp đồng thuê nhà 2026.pdf", "Đà Lạt.png"];
                let paths: Vec<_> = files.iter().map(|name| desk.temp.0.join(name)).collect();
                desk.hub.offer(&paths, view.peers.last().unwrap().id);
            }
            known = view.peers.len();
            if view.link().is_none() {
                desk.hub.invite();
                eprintln!("{}", desk.hub.view().link().unwrap().url);
            }
            if let Some(guest) = view.guests.first() {
                eprintln!("cho {} vào", guest.name);
                std::thread::sleep(Duration::from_secs(2));
                desk.hub.answer(guest.id, true);
            }
        }
    }
}
