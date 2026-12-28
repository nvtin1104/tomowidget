//! Gọi tới máy chủ của một máy khác cài TomoWidget, qua đường mã hóa.

use super::key::{Key, Own};
use super::server::{Line, Wire};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const REACH_TIME: Duration = Duration::from_secs(4);
/// Máy kia trả lời một yêu cầu thường trong chừng này. Đủ lâu để ổ đĩa chậm ghi xong một khúc.
pub const PATIENCE: Duration = Duration::from_secs(30);
const STUCK: Duration = Duration::from_secs(30);
/// Danh sách file của một thư mục lớn.
const LONGEST_ANSWER: u64 = 16 << 20;

/// Mọi kết nối của một cuộc gọi, để dừng tất cả cùng lúc từ nơi khác.
#[derive(Default)]
pub struct Session {
    over: AtomicBool,
    lines: Mutex<Vec<Line>>,
}

impl Session {
    pub fn over(&self) -> bool {
        self.over.load(Relaxed)
    }

    pub fn stop(&self) {
        self.over.store(true, Relaxed);
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        lines.drain(..).for_each(|line| line.cut());
    }

    fn add(&self, line: &Line) -> io::Result<()> {
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        if self.over() {
            return Err(ErrorKind::ConnectionAborted.into());
        }
        lines.retain(|line| !line.is_cut());
        lines.push(line.clone());
        Ok(())
    }
}

/// Đường gọi tới một máy. Đứt thì tự nối lại ở yêu cầu kế tiếp.
pub struct Caller {
    own: Arc<Own>,
    pub at: SocketAddr,
    /// Dấu phải gặp ở đầu kia. Chưa quen thì ghi lại dấu gặp ở lần đầu.
    pub key: Option<Key>,
    session: Arc<Session>,
    wire: Option<Wire>,
}

pub struct Answer<'a> {
    pub status: u16,
    /// Số byte còn lại của câu trả lời.
    pub left: u64,
    keep: bool,
    wire: &'a mut Option<Wire>,
}

impl Caller {
    pub fn new(own: Arc<Own>, at: SocketAddr, key: Option<Key>, session: Arc<Session>) -> Self {
        Self { own, at, key, session, wire: None }
    }

    /// Đường đang dùng, nối nếu chưa có.
    pub fn line(&mut self) -> io::Result<Line> {
        if self.wire.is_none() {
            if self.session.over() {
                return Err(ErrorKind::ConnectionAborted.into());
            }
            let stream = TcpStream::connect_timeout(&self.at, REACH_TIME)?;
            stream.set_nodelay(true)?;
            stream.set_write_timeout(Some(STUCK))?;
            stream.set_read_timeout(Some(REACH_TIME))?;
            let line = Line::new(stream);
            self.session.add(&line)?;
            let (stream, key) = self.own.call(line.clone(), self.at.ip())?;
            if *self.key.get_or_insert(key) != key {
                line.cut();
                return Err(ErrorKind::PermissionDenied.into());
            }
            self.wire = Some(Wire { stream, line, held: vec![] });
        }
        Ok(self.wire.as_ref().unwrap().line.clone())
    }

    /// Gửi một yêu cầu có thân ngắn.
    pub fn ask(
        &mut self,
        method: &str,
        path: &str,
        headers: &str,
        body: &[u8],
        patience: Duration,
    ) -> io::Result<Answer<'_>> {
        let used = self.wire.is_some();
        let mut sent = self.begin(method, path, headers, body.len() as u64);
        sent = sent.and_then(|()| self.write(body));
        let mut head = sent.and_then(|()| self.listen(patience));
        if used && head.is_err() && !self.session.over() {
            // Máy kia có thể vừa đóng một đường để không lâu. Mọi lời gọi đều gửi lại được.
            self.wire = None;
            self.begin(method, path, headers, body.len() as u64)?;
            self.write(body)?;
            head = self.listen(patience);
        }
        self.answer(head)
    }

    /// Gửi `len` byte đọc từ `from`. `seen` biết đã gửi thêm bao nhiêu; trả về `false` thì dừng.
    pub fn put(
        &mut self,
        path: &str,
        from: &mut dyn Read,
        len: u64,
        seen: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<Answer<'_>> {
        self.begin("PUT", path, "", len)?;
        let mut block = vec![0; super::files::BLOCK.min(len as usize)];
        let mut left = len;
        while left > 0 {
            let room = block.len().min(left as usize);
            // File ngắn hơn lúc khai báo thì đường này hỏng, vì đã hứa gửi đủ `len` byte.
            let n = from.read(&mut block[..room]).ok().filter(|n| *n > 0);
            let sent = n.ok_or(ErrorKind::InvalidData.into()).and_then(|n| {
                self.write(&block[..n])?;
                left -= n as u64;
                if seen(n as u64) { Ok(()) } else { Err(ErrorKind::Interrupted.into()) }
            });
            if let Err(error) = sent {
                self.wire = None;
                return Err(error);
            }
        }
        let head = self.listen(PATIENCE);
        self.answer(head)
    }

    fn begin(&mut self, method: &str, path: &str, headers: &str, len: u64) -> io::Result<()> {
        self.line()?;
        let head = format!(
            "{method} /api/1/{path} HTTP/1.1\r\nHost: {}\r\nX-Tomo: 1\r\nContent-Length: {len}\r\n\
             {headers}\r\n",
            self.at
        );
        self.write(head.as_bytes())
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let wire = self.wire.as_mut().ok_or(ErrorKind::NotConnected)?;
        wire.stream.write_all(bytes)?;
        wire.stream.flush()
    }

    fn listen(&mut self, patience: Duration) -> io::Result<(u16, u64, bool)> {
        let wire = self.wire.as_mut().ok_or(ErrorKind::NotConnected)?;
        let end = wire.head(patience)?.ok_or(ErrorKind::UnexpectedEof)?;
        let head = parse(&wire.held[..end]).ok_or(ErrorKind::InvalidData)?;
        wire.held.drain(..end);
        wire.line.set_patience(PATIENCE)?;
        Ok(head)
    }

    fn answer(&mut self, head: io::Result<(u16, u64, bool)>) -> io::Result<Answer<'_>> {
        match head {
            Ok((status, left, keep)) => Ok(Answer { status, left, keep, wire: &mut self.wire }),
            Err(error) => {
                self.wire = None;
                Err(error)
            }
        }
    }

    /// Như [`Caller::ask`], với thân và câu trả lời là JSON.
    pub fn json(
        &mut self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        patience: Duration,
    ) -> io::Result<(u16, Value)> {
        let body = body.map(|value| value.to_string().into_bytes()).unwrap_or_default();
        let answer = self.ask(method, path, "", &body, patience)?;
        let status = answer.status;
        Ok((status, answer.json().unwrap_or_default()))
    }
}

impl Answer<'_> {
    pub fn json<T: DeserializeOwned>(mut self) -> io::Result<T> {
        if self.left > LONGEST_ANSWER {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut text = vec![];
        self.read_to_end(&mut text)?;
        Ok(serde_json::from_slice(&text)?)
    }
}

impl Read for Answer<'_> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Ok(0);
        }
        let room = to.len().min(self.left.try_into().unwrap_or(usize::MAX));
        let wire = self.wire.as_mut().ok_or(ErrorKind::NotConnected)?;
        let n = wire.read(&mut to[..room])?;
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        self.left -= n as u64;
        Ok(n)
    }
}

impl Drop for Answer<'_> {
    fn drop(&mut self) {
        // Chưa đọc hết thì phần còn lại sẽ lẫn vào câu trả lời sau.
        if !self.keep || self.left > 0 {
            *self.wire = None;
        }
    }
}

/// Mã trạng thái, độ dài thân, và còn dùng tiếp được đường này không.
fn parse(bytes: &[u8]) -> Option<(u16, u64, bool)> {
    let mut lines = [httparse::EMPTY_HEADER; 64];
    let mut response = httparse::Response::new(&mut lines);
    if !response.parse(bytes).ok()?.is_complete() {
        return None;
    }
    let find = |name: &str| {
        let line = response.headers.iter().find(|h| h.name.eq_ignore_ascii_case(name))?;
        std::str::from_utf8(line.value).ok()
    };
    let keep = !find("connection").is_some_and(|c| c.eq_ignore_ascii_case("close"));
    Some((response.code?, find("content-length")?.trim().parse().ok()?, keep))
}
