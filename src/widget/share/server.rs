//! Máy chủ HTTP/1.1 nhỏ cho việc chia sẻ file.
//!
//! Mỗi kết nối một luồng nên một máy chậm không giữ chân máy khác hay giao diện. Mọi thứ đọc được
//! đều đến từ bên ngoài, nên độ dài, số kết nối và thời gian chờ đều có trần.

use super::key::{Key, Own};
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

const LONGEST_HEAD: usize = 16 << 10;
const MOST_HEADERS: usize = 64;
/// Lớn hơn một khúc của file một chút.
const LONGEST_BODY: u64 = 9 << 20;
const LONGEST_JSON: u64 = 1 << 20;
const CONNECTIONS: usize = 96;
/// Trình duyệt chỉ mở khoảng 6 kết nối tới một máy.
const FROM_ONE: usize = 24;

const HEAD_TIME: Duration = Duration::from_secs(10);
/// Giữa hai yêu cầu trên cùng một kết nối.
const IDLE: Duration = Duration::from_secs(30);
/// Điện thoại ngừng gửi hay ngừng nhận quá chừng này thì coi như đã đứt.
const STUCK: Duration = Duration::from_secs(30);

pub type Handler = dyn Fn(&mut Request<'_>) -> Response + Send + Sync;

pub struct Server {
    pub at: SocketAddr,
    shared: Arc<Shared>,
    door: Option<JoinHandle<()>>,
}

struct Shared {
    /// Có khóa thì nhận cả máy cài TomoWidget, qua đường mã hóa.
    own: Option<Arc<Own>>,
    handler: Box<Handler>,
    closing: AtomicBool,
    open: Mutex<HashMap<u64, Line>>,
}

impl Shared {
    fn open(&self) -> MutexGuard<'_, HashMap<u64, Line>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Nhận thêm kết nối này nếu còn chỗ.
    fn admit(&self, id: u64, line: &Line, from: IpAddr) -> bool {
        let mut open = self.open();
        let same = |l: &&Line| l.0.stream.peer_addr().is_ok_and(|a| a.ip() == from);
        // Đường hầm trên chính máy này gom kết nối của mọi máy ở xa.
        let crowded = !from.is_loopback() && open.values().filter(same).count() >= FROM_ONE;
        let room = open.len() < CONNECTIONS && !crowded;
        if room {
            open.insert(id, line.clone());
        }
        room
    }
}

impl Server {
    pub fn start(at: SocketAddr, own: Option<Arc<Own>>, handler: Box<Handler>) -> io::Result<Self> {
        let listener = TcpListener::bind(at)?;
        let at = listener.local_addr()?;
        let closing = AtomicBool::new(false);
        let shared = Arc::new(Shared { own, handler, closing, open: Mutex::default() });
        let inside = shared.clone();
        let door = Builder::new().name("share".into()).spawn(move || accept(&listener, &inside))?;
        Ok(Self { at, shared, door: Some(door) })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.closing.store(true, Relaxed);
        self.shared.open().values().for_each(Line::cut);
        // Gõ cửa chính mình để đánh thức luồng đang chờ khách, rồi đợi nó trả lại cổng.
        let mut at = self.at;
        if at.ip().is_unspecified() {
            at.set_ip(Ipv4Addr::LOCALHOST.into());
        }
        if TcpStream::connect_timeout(&at, Duration::from_secs(1)).is_ok()
            && let Some(door) = self.door.take()
        {
            let _ = door.join();
        }
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    for id in 0.. {
        let guest = listener.accept();
        if shared.closing.load(Relaxed) {
            return;
        }
        let Ok((socket, from)) = guest else {
            // Hệ thống đang cạn tài nguyên. Thử lại ngay thì chỉ tốn máy.
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let line = Line::new(socket);
        if !shared.admit(id, &line, from.ip()) {
            continue;
        }
        let inside = shared.clone();
        let work = move || {
            let _ = serve(&inside, line, from);
            inside.open().remove(&id);
        };
        if Builder::new().name("share-peer".into()).spawn(work).is_err() {
            shared.open().remove(&id);
        }
    }
}

pub trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

struct Socket {
    stream: TcpStream,
    cut: AtomicBool,
}

/// Đầu dây của một kết nối, để xem hoặc cắt nó từ nơi khác.
#[derive(Clone)]
pub struct Line(Arc<Socket>);

impl Line {
    pub fn new(stream: TcpStream) -> Self {
        Self(Arc::new(Socket { stream, cut: AtomicBool::new(false) }))
    }

    pub fn cut(&self) {
        self.0.cut.store(true, Relaxed);
        let _ = self.0.stream.shutdown(Shutdown::Both);
    }

    pub fn is_cut(&self) -> bool {
        self.0.cut.load(Relaxed)
    }

    /// Mỗi lần đọc đợi lâu nhất chừng này.
    pub fn set_patience(&self, patience: Duration) -> io::Result<()> {
        self.0.stream.set_read_timeout(Some(patience))
    }

    /// Byte đầu tiên máy kia gửi, chưa lấy ra khỏi đường. `None` là nó đóng mà không nói gì.
    fn first(&self) -> io::Result<Option<u8>> {
        self.set_patience(HEAD_TIME)?;
        #[cfg(windows)]
        self.wait()?;
        let mut first = [0];
        Ok((self.0.stream.peek(&mut first)? > 0).then_some(first[0]))
    }

    /// Máy kia đã đóng kết nối. Chỉ hỏi được khi không có luồng nào đang đọc.
    pub fn gone(&self) -> bool {
        if self.0.cut.load(Relaxed) || self.0.stream.set_nonblocking(true).is_err() {
            return true;
        }
        let seen = self.0.stream.peek(&mut [0]);
        let _ = self.0.stream.set_nonblocking(false);
        match seen {
            Ok(n) => n == 0,
            Err(e) => e.kind() != ErrorKind::WouldBlock,
        }
    }

    /// Đợi tới khi có dữ liệu. Trên Windows, đóng kết nối từ luồng khác không đánh thức luồng đang
    /// đọc, và một lần đọc quá giờ có thể làm mất dữ liệu. Vì vậy chỉ đọc khi chắc chắn có, và xem
    /// lại sau từng quãng ngắn.
    #[cfg(windows)]
    fn wait(&self) -> io::Result<()> {
        use std::os::windows::io::AsRawSocket;
        use windows::Win32::Networking::WinSock::{POLLRDNORM, SOCKET, WSAPOLLFD, WSAPoll};
        let end = self.0.stream.read_timeout()?.map(|limit| Instant::now() + limit);
        let fd = SOCKET(self.0.stream.as_raw_socket() as usize);
        while !self.0.cut.load(Relaxed) {
            let mut one = WSAPOLLFD { fd, events: POLLRDNORM, ..Default::default() };
            match unsafe { WSAPoll(&mut one, 1, 200) } {
                0 if end.is_some_and(|end| Instant::now() >= end) => {
                    return Err(ErrorKind::TimedOut.into());
                }
                0 => {}
                n if n > 0 => return Ok(()),
                _ => return Err(io::Error::last_os_error()),
            }
        }
        Err(ErrorKind::ConnectionAborted.into())
    }
}

/// Đường không mã hóa.
pub struct Plain(pub Line);

impl Read for Plain {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        #[cfg(windows)]
        self.0.wait()?;
        (&self.0.0.stream).read(to)
    }
}

impl Write for Plain {
    fn write(&mut self, from: &[u8]) -> io::Result<usize> {
        (&self.0.0.stream).write(from)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Một kết nối, cùng phần đã đọc mà chưa dùng tới.
pub struct Wire {
    pub stream: Box<dyn Stream>,
    pub line: Line,
    pub held: Vec<u8>,
}

impl Wire {
    /// Đọc tới hết phần đầu của yêu cầu kế tiếp. `None` là máy kia đã đóng kết nối.
    pub fn head(&mut self, patience: Duration) -> io::Result<Option<usize>> {
        let mut end = Instant::now() + patience;
        let mut started = false;
        loop {
            if !self.held.is_empty() && !started {
                started = true;
                // Tính cho cả phần đầu, không phải từng lần đọc: gửi nhỏ giọt cũng hết giờ.
                end = Instant::now() + HEAD_TIME;
            }
            if let Some(at) = self.held.windows(4).position(|w| w == b"\r\n\r\n") {
                return Ok(Some(at + 4));
            }
            if self.held.len() >= LONGEST_HEAD {
                return Err(ErrorKind::InvalidData.into());
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            self.line.0.stream.set_read_timeout(Some(left))?;
            let mut block = [0; 4096];
            match self.stream.read(&mut block)? {
                0 if self.held.is_empty() => return Ok(None),
                0 => return Err(ErrorKind::UnexpectedEof.into()),
                n => self.held.extend(&block[..n]),
            }
        }
    }

    pub fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        if self.held.is_empty() {
            return self.stream.read(to);
        }
        let n = to.len().min(self.held.len());
        to[..n].copy_from_slice(&self.held[..n]);
        self.held.drain(..n);
        Ok(n)
    }

    fn answer(&mut self, response: Response, only_head: bool, keep: bool) -> io::Result<()> {
        let mut head = format!("HTTP/1.1 {} {}\r\n", response.status, reason(response.status));
        let len = match &response.body {
            Reply::Bytes(bytes) => bytes.len() as u64,
            Reply::Stream(len, _) => *len,
        };
        let fixed = [
            ("Content-Length", len.to_string()),
            ("Connection", if keep { "keep-alive" } else { "close" }.to_owned()),
            ("X-Content-Type-Options", "nosniff".to_owned()),
            ("Referrer-Policy", "no-referrer".to_owned()),
            ("Cross-Origin-Resource-Policy", "same-origin".to_owned()),
        ];
        for (name, value) in fixed.into_iter().chain(response.headers) {
            let value: String = value.chars().filter(|c| !c.is_control()).collect();
            head += &format!("{name}: {value}\r\n");
        }
        head += "\r\n";
        self.stream.write_all(head.as_bytes())?;
        if only_head {
            return Ok(());
        }
        match response.body {
            Reply::Bytes(bytes) => self.stream.write_all(&bytes),
            Reply::Stream(len, write) => {
                let mut out = Exact { to: &mut self.stream, left: len };
                write(&mut out)?;
                // Thiếu byte thì phải đóng kết nối, để máy kia biết là chưa đủ.
                if out.left == 0 { Ok(()) } else { Err(ErrorKind::UnexpectedEof.into()) }
            }
        }
    }

    /// Đóng sau khi đã trả lời. Đóng ngay lúc máy kia còn đang gửi thì nó không kịp đọc câu trả lời.
    fn finish(&mut self) {
        let _ = self.line.0.stream.shutdown(Shutdown::Write);
        let _ = self.line.0.stream.set_read_timeout(Some(Duration::from_secs(1)));
        let end = Instant::now() + Duration::from_secs(5);
        let mut block = vec![0; 64 << 10];
        while Instant::now() < end && self.stream.read(&mut block).is_ok_and(|n| n > 0) {}
    }
}

/// Chỉ cho ghi đúng số byte đã hứa.
struct Exact<'a> {
    to: &'a mut dyn Write,
    left: u64,
}

impl Write for Exact<'_> {
    fn write(&mut self, from: &[u8]) -> io::Result<usize> {
        if from.len() as u64 > self.left {
            return Err(ErrorKind::InvalidInput.into());
        }
        let n = self.to.write(from)?;
        self.left -= n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

/// Phần thân của yêu cầu, đọc tới đâu lấy tới đó.
pub struct Body<'a> {
    wire: &'a mut Wire,
    pub left: u64,
    /// Máy kia chờ được mời rồi mới gửi thân.
    greet: bool,
}

impl Read for Body<'_> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Ok(0);
        }
        if std::mem::take(&mut self.greet) {
            self.wire.stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        }
        let room = to.len().min(self.left.try_into().unwrap_or(usize::MAX));
        let n = self.wire.read(&mut to[..room])?;
        self.left -= n as u64;
        Ok(n)
    }
}

struct Head {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
    len: u64,
    keep: bool,
    greet: bool,
}

pub struct Request<'a> {
    pub method: String,
    pub path: String,
    query: String,
    headers: Vec<(String, String)>,
    pub from: SocketAddr,
    /// Dấu của máy gọi tới, khi nó đi đường mã hóa.
    pub peer: Option<Key>,
    pub line: Line,
    pub body: Body<'a>,
}

impl Request<'_> {
    /// `name` viết thường.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    pub fn query(&self, name: &str) -> Option<&str> {
        self.query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
    }

    pub fn cookie(&self, name: &str) -> Option<&str> {
        let all = self.header("cookie")?;
        all.split(';').find_map(|pair| pair.trim().strip_prefix(name)?.strip_prefix('='))
    }

    pub fn json<T: DeserializeOwned>(&mut self) -> Result<T, u16> {
        // Hai máy tính gửi cho nhau cả thư mục, nên danh sách file có thể rất dài.
        let longest = if self.peer.is_some() { LONGEST_BODY } else { LONGEST_JSON };
        if self.body.left > longest {
            return Err(413);
        }
        let mut text = vec![];
        self.body.read_to_end(&mut text).map_err(|_| 400_u16)?;
        serde_json::from_slice(&text).map_err(|_| 400)
    }
}

pub type Writing = Box<dyn FnOnce(&mut dyn Write) -> io::Result<()> + Send>;

pub enum Reply {
    Bytes(Vec<u8>),
    /// Độ dài, và việc ghi ra đúng chừng đó.
    Stream(u64, Writing),
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Reply,
}

impl Response {
    pub fn empty(status: u16) -> Self {
        Self { status, headers: vec![], body: Reply::Bytes(vec![]) }
    }

    pub fn json(status: u16, value: &serde_json::Value) -> Self {
        let body = Reply::Bytes(value.to_string().into_bytes());
        Self { status, headers: vec![], body }
            .with("Content-Type", "application/json")
            .with("Cache-Control", "no-store")
    }

    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        206 => "Partial Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        413 => "Content Too Large",
        416 => "Range Not Satisfiable",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        507 => "Insufficient Storage",
        _ => "Error",
    }
}

fn parse(bytes: &[u8]) -> Result<Head, u16> {
    let mut lines = [httparse::EMPTY_HEADER; MOST_HEADERS];
    let mut request = httparse::Request::new(&mut lines);
    match request.parse(bytes) {
        Ok(httparse::Status::Complete(_)) => {}
        Err(httparse::Error::TooManyHeaders) => return Err(431),
        _ => return Err(400),
    }
    let mut headers = Vec::new();
    for line in request.headers.iter() {
        let value = std::str::from_utf8(line.value).map_err(|_| 400_u16)?;
        headers.push((line.name.to_ascii_lowercase(), value.trim().to_owned()));
    }
    // Hai dòng trùng nhau thì hai phần mềm có thể hiểu hai kiểu, nên từ chối luôn.
    let one = |name: &str| {
        let mut all =
            headers.iter().filter(|(key, _)| key == name).map(|(_, value)| value.as_str());
        match (all.next(), all.next()) {
            (first, None) => Ok(first),
            _ => Err(400_u16),
        }
    };
    if one("transfer-encoding")?.is_some() {
        return Err(411);
    }
    let len = match one("content-length")? {
        Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
            n.parse().map_err(|_| 413_u16)?
        }
        Some(_) => return Err(400),
        None => 0,
    };
    if len > LONGEST_BODY {
        return Err(413);
    }
    if one("host")?.is_none() {
        return Err(400);
    }
    let modern = request.version == Some(1);
    let closing = one("connection")?.is_some_and(|c| c.to_ascii_lowercase().contains("close"));
    let greet = one("expect")?.is_some_and(|e| e.eq_ignore_ascii_case("100-continue"));
    let target = request.path.filter(|p| p.starts_with('/')).ok_or(400_u16)?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    Ok(Head {
        method: request.method.unwrap_or_default().to_owned(),
        path: path.to_owned(),
        query: query.to_owned(),
        len,
        keep: modern && !closing,
        greet: modern && greet,
        headers,
    })
}

fn serve(shared: &Shared, line: Line, from: SocketAddr) -> io::Result<()> {
    line.0.stream.set_nodelay(true)?;
    line.0.stream.set_write_timeout(Some(STUCK))?;
    // Lời chào của TLS luôn bắt đầu bằng byte này, còn HTTP bắt đầu bằng chữ cái.
    let secure = line.first()? == Some(0x16);
    let (stream, peer): (Box<dyn Stream>, _) = match &shared.own {
        Some(own) if secure => own.greet(line.clone()).map(|(stream, key)| (stream, Some(key)))?,
        _ => (Box::new(Plain(line.clone())), None),
    };
    let mut wire = Wire { stream, line, held: vec![] };
    let mut patience = HEAD_TIME;
    while !shared.closing.load(Relaxed) {
        let head = match wire.head(patience) {
            Ok(Some(end)) => {
                let head = parse(&wire.held[..end]);
                wire.held.drain(..end);
                head
            }
            Ok(None) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::InvalidData => Err(431),
            Err(e) => return Err(e),
        };
        let head = match head {
            Ok(head) => head,
            Err(status) => {
                wire.answer(Response::empty(status), false, false)?;
                wire.finish();
                return Ok(());
            }
        };
        wire.line.0.stream.set_read_timeout(Some(STUCK))?;
        let line = wire.line.clone();
        let mut request = Request {
            method: head.method,
            path: head.path,
            query: head.query,
            headers: head.headers,
            from,
            peer,
            line,
            body: Body { wire: &mut wire, left: head.len, greet: head.greet },
        };
        let response = (shared.handler)(&mut request);
        let only_head = request.method == "HEAD";
        // Thân chưa đọc hết thì phần còn lại sẽ lẫn vào yêu cầu sau.
        let keep = head.keep && request.body.left == 0;
        wire.answer(response, only_head, keep)?;
        if !keep {
            wire.finish();
            return Ok(());
        }
        patience = IDLE;
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const HERE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

    fn echo() -> Server {
        Server::start(
            HERE,
            None,
            Box::new(|r| {
                let mut body = String::new();
                if r.path != "/skip" && r.body.read_to_string(&mut body).is_err() {
                    return Response::empty(400);
                }
                let text = format!("{} {} {:?} {body}", r.method, r.path, r.query("a"));
                Response { status: 200, headers: vec![], body: Reply::Bytes(text.into()) }
            }),
        )
        .unwrap()
    }

    /// Gửi nguyên văn rồi đọc tới khi máy chủ đóng kết nối.
    pub fn raw(server: &Server, text: &[u8]) -> String {
        let mut socket = TcpStream::connect(server.at).unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        socket.write_all(text).unwrap();
        let mut answer = vec![];
        let _ = socket.read_to_end(&mut answer);
        String::from_utf8_lossy(&answer).into_owned()
    }

    fn status(server: &Server, text: &str) -> String {
        raw(server, text.as_bytes()).split(' ').nth(1).unwrap_or("không trả lời").to_owned()
    }

    #[test]
    fn several_requests_share_one_connection() {
        let server = echo();
        let answer = raw(
            &server,
            b"POST /x?b=1&a=2 HTTP/1.1\r\nHost: a\r\nContent-Length: 3\r\n\r\nabc\
              GET /y HTTP/1.1\r\nhost: a\r\n\r\n\
              HEAD /z HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n",
        );
        assert!(answer.contains("POST /x Some(\"2\") abc"), "{answer}");
        assert!(answer.contains("GET /y None"), "{answer}");
        assert_eq!(answer.matches("200 OK").count(), 3);
        assert!(answer.ends_with("\r\n\r\n"), "HEAD không có thân: {answer}");
        assert_eq!(answer.matches("nosniff").count(), 3);
    }

    #[test]
    fn malformed_requests_are_refused() {
        let server = echo();
        let with = |headers: &str| format!("POST / HTTP/1.1\r\nHost: a\r\n{headers}\r\n");
        for (text, wanted) in [
            ("rác\r\n\r\n".to_owned(), "400"),
            ("GET / HTTP/1.1\r\n\r\n".to_owned(), "400"),
            ("GET http://x/ HTTP/1.1\r\nHost: a\r\n\r\n".to_owned(), "400"),
            (with("Host: b\r\n"), "400"),
            (with("Content-Length: 1\r\nContent-Length: 2\r\n"), "400"),
            (with("Content-Length: +1\r\n"), "400"),
            (with("Content-Length: 99999999999999999999\r\n"), "413"),
            (with("Content-Length: 10000000\r\n"), "413"),
            (with("Transfer-Encoding: chunked\r\n"), "411"),
            (with(&"X: y\r\n".repeat(100)), "431"),
            (with(&format!("X: {}\r\n", "y".repeat(LONGEST_HEAD))), "431"),
        ] {
            assert_eq!(status(&server, &text), wanted, "{:.80}", text);
        }
    }

    #[test]
    fn an_unread_body_does_not_leak_into_the_next_request() {
        let server = echo();
        let answer = raw(
            &server,
            b"POST /skip HTTP/1.1\r\nHost: a\r\nContent-Length: 40\r\n\r\n\
              GET /secret HTTP/1.1\r\nHost: a\r\n\r\n    ",
        );
        assert_eq!(answer.matches("HTTP/1.1 ").count(), 1, "{answer}");
        assert!(answer.contains("Connection: close"));
    }

    #[test]
    fn curl_waits_for_an_invitation() {
        let server = echo();
        let mut socket = TcpStream::connect(server.at).unwrap();
        let head = "PUT / HTTP/1.1\r\nHost: a\r\nExpect: 100-continue\r\nContent-Length: 2\r\n\r\n";
        socket.write_all(head.as_bytes()).unwrap();
        let mut block = [0; 25];
        socket.read_exact(&mut block).unwrap();
        assert_eq!(&block, b"HTTP/1.1 100 Continue\r\n\r\n");
        socket.write_all(b"ok").unwrap();
        let mut answer = [0; 15];
        socket.read_exact(&mut answer).unwrap();
        assert_eq!(&answer, b"HTTP/1.1 200 OK");
    }

    #[test]
    fn a_short_stream_closes_the_connection() {
        let server = Server::start(
            HERE,
            None,
            Box::new(|_| Response {
                status: 200,
                headers: vec![("X-Name", "a\r\nInjected: 1".into())],
                body: Reply::Stream(10, Box::new(|out| out.write_all(b"1234"))),
            }),
        )
        .unwrap();
        let answer =
            raw(&server, b"GET / HTTP/1.1\r\nHost: a\r\n\r\nGET / HTTP/1.1\r\nHost: a\r\n\r\n");
        assert!(answer.ends_with("\r\n\r\n1234"), "{answer}");
        assert!(!answer.contains("\nInjected"), "{answer}");
    }

    #[test]
    fn stopping_frees_the_port_and_cuts_guests() {
        let server = echo();
        let at = server.at;
        let mut guest = TcpStream::connect(at).unwrap();
        guest.write_all(b"GET / HTTP/1.1\r\nHost: a\r\n\r\n").unwrap();
        guest.read_exact(&mut [0; 15]).unwrap();
        drop(server);
        guest.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut rest = vec![];
        let end = guest.read_to_end(&mut rest);
        assert!(end.is_ok() || end.unwrap_err().kind() == ErrorKind::ConnectionReset);
        assert!(TcpStream::connect_timeout(&at, Duration::from_millis(300)).is_err());
    }

    #[test]
    fn one_connection_can_see_whether_the_other_side_left() {
        let listener = TcpListener::bind(HERE).unwrap();
        let guest = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let line = Line::new(listener.accept().unwrap().0);
        assert!(!line.gone());
        drop(guest);
        std::thread::sleep(Duration::from_millis(200));
        assert!(line.gone());
    }
}
