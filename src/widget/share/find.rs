//! Tìm các máy tính khác đang bật chia sẻ trong cùng mạng.
//!
//! Mỗi máy chào vào một nhóm multicast vài giây một lần. Lời chào không có gì bí mật và ai cũng giả
//! được, nên nó chỉ dùng để biết địa chỉ. Máy nào là máy nào thì lúc kết nối mới xét, theo khóa.

use super::hub::{Hello, Hub};
use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, Socket, Type};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Nhóm dùng riêng trong một mạng, không ra khỏi router.
const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 47, 82);
const PORT: u16 = 47820;
const EVERY: Duration = Duration::from_secs(5);
/// Lúc mới bật thì chào dồn vài lần, vì Wi-Fi hay làm rơi gói multicast.
const FIRST: [Duration; 2] = [Duration::from_millis(400), Duration::from_millis(1200)];
/// Có máy mới thì chào lại ngay để nó thấy mình, nhưng không dày hơn chừng này.
const REPLY: Duration = Duration::from_secs(1);
const TURN: Duration = Duration::from_millis(500);

#[derive(Serialize, Deserialize)]
struct Call {
    /// Phiên bản của lời chào.
    tomo: u32,
    /// Phần đầu dấu của máy.
    key: String,
    #[serde(flatten)]
    hello: Hello,
}

/// Đang tìm. Bỏ đi thì ngừng, và chào tạm biệt.
pub struct Finder(Arc<AtomicBool>);

impl Finder {
    pub fn start(hub: Arc<Hub>, only: Option<Ipv4Addr>) -> Option<Self> {
        let socket = open(only.unwrap_or(Ipv4Addr::UNSPECIFIED)).ok()?;
        let stop = Arc::new(AtomicBool::new(false));
        let own = stop.clone();
        std::thread::Builder::new()
            .name("share-find".into())
            .spawn(move || listen(&hub, &socket, &own))
            .ok()?;
        Some(Self(stop))
    }
}

impl Drop for Finder {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

fn open(ip: Ipv4Addr) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    // Hai bản của app trên cùng một máy đều nghe được.
    socket.set_reuse_address(true)?;
    socket.bind(&SocketAddr::from((ip, PORT)).into())?;
    socket.set_multicast_ttl_v4(1)?;
    socket.set_read_timeout(Some(TURN))?;
    Ok(socket.into())
}

fn listen(hub: &Hub, socket: &UdpSocket, stop: &AtomicBool) {
    let mut joined: Vec<Ipv4Addr> = vec![];
    let mut greeted: Option<Instant> = None;
    let mut early = FIRST.iter();
    let mut wait = Duration::ZERO;
    let mut block = [0; 1024];
    while !stop.load(Relaxed) {
        if greeted.is_none_or(|at| at.elapsed() >= wait) {
            let own = hub.places();
            // Đổi mạng thì phải vào nhóm lại ở card mới.
            for ip in joined.iter().filter(|ip| !own.contains(ip)) {
                let _ = socket.leave_multicast_v4(&GROUP, ip);
            }
            joined.retain(|ip| own.contains(ip));
            for ip in own {
                if !joined.contains(&ip) && socket.join_multicast_v4(&GROUP, &ip).is_ok() {
                    joined.push(ip);
                }
            }
            greet(hub, socket, &joined, false);
            greeted = Some(Instant::now());
            wait = early.next().copied().unwrap_or(EVERY);
        }
        let Ok((len, from)) = socket.recv_from(&mut block) else { continue };
        let Some((call, IpAddr::V4(ip))) = parse(&block[..len]).map(|call| (call, from.ip()))
        else {
            continue;
        };
        if hub.heard(&call.key, &call.hello, ip.into()) {
            // Máy đó mới tới. Gửi thẳng cho nó, vì có bộ phát Wi-Fi chỉ chuyển multicast một chiều.
            let _ = socket.send_to(&words(hub, false), (ip, PORT));
            if greeted.is_none_or(|at| at.elapsed() >= REPLY) {
                wait = Duration::ZERO;
            }
        }
    }
    greet(hub, socket, &joined, true);
}

fn parse(bytes: &[u8]) -> Option<Call> {
    let call: Call = serde_json::from_slice(bytes).ok()?;
    let short = call.key.len() == 32 && call.key.bytes().all(|b| b.is_ascii_hexdigit());
    (call.tomo == 1 && short).then_some(call)
}

/// Lời chào của máy này. Cổng 0 nghĩa là đang đi.
fn words(hub: &Hub, bye: bool) -> Vec<u8> {
    let mut hello = hub.hello();
    if bye {
        hello.port = 0;
    }
    let call = Call { tomo: 1, key: hub.own().key.short(), hello };
    serde_json::to_vec(&call).unwrap_or_default()
}

fn greet(hub: &Hub, socket: &UdpSocket, from: &[Ipv4Addr], bye: bool) {
    let words = words(hub, bye);
    let socket = socket2::SockRef::from(socket);
    for ip in from {
        if socket.set_multicast_if_v4(ip).is_ok() {
            let _ = socket.send_to(&words, &SocketAddr::from((GROUP, PORT)).into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_greeting_from_a_stranger_is_checked() {
        let hub = Hub::default();
        hub.open_for_tests(([127, 0, 0, 1], 47821).into());
        let words = words(&hub, false);
        let call = parse(&words).unwrap();
        assert_eq!((call.key, call.hello.port), (hub.own().key.short(), 47821));
        assert!(words.len() < 512);
        for bad in [
            "",
            "{}",
            r#"{"tomo":2,"key":"00112233445566778899aabbccddeeff","name":"A","port":1}"#,
            r#"{"tomo":1,"key":"../..","name":"A","port":1}"#,
            r#"{"tomo":1,"key":"00112233445566778899aabbccddeeff","name":"A","port":70000}"#,
        ] {
            assert!(parse(bad.as_bytes()).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_machine_appears_moves_and_leaves() {
        let hub = Hub::default();
        let key = "00112233445566778899aabbccddeeff";
        let ip: IpAddr = [192, 168, 1, 7].into();
        let hello = |name: &str, port| Hello { name: name.into(), port, ..hub.hello() };
        // Chính mình thì bỏ qua.
        assert!(!hub.heard(&hub.own().key.short(), &hello("Tôi", 47820), ip));
        assert!(hub.heard(key, &hello("Laptop", 47820), ip));
        assert!(!hub.heard(key, &hello("Laptop mới", 47820), ip));
        let near = hub.view().near;
        assert!(near.len() == 1 && near[0].name == "Laptop mới" && near[0].near);
        // Máy khác không đuổi nó đi được.
        hub.heard(key, &hello("", 0), [192, 168, 1, 66].into());
        assert_eq!(hub.view().near.len(), 1);
        hub.heard(key, &hello("", 0), ip);
        assert!(hub.view().near.is_empty());
    }
}
