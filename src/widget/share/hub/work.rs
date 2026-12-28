//! Luồng lo việc mở, đóng cổng và dọn dẹp cho việc chia sẻ.

use super::super::key::{Own, Papers};
use super::super::server::Server;
use super::super::{api, files, find, net};
use super::incoming::{Arrival, Thumb};
use super::peers::Known;
use super::ways::Roads;
use super::{ASK_TIME, AWAY, Door, Hub, NOTE_TIME, State, Step};
use crate::config;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const PORT: u16 = 47820;
/// Cổng đang bận thì thử các cổng kế tiếp.
const PORTS: u16 = 10;
/// Không widget nào hỏi tới trong chừng này thì đóng cổng.
const IDLE: Duration = Duration::from_secs(5);
const TURN: Duration = Duration::from_millis(250);
/// Việc không gấp: xem lại địa chỉ mạng, file còn ở chỗ cũ không, mở lại cổng.
const SLOW: Duration = Duration::from_secs(3);
/// Kéo file đi xong thì trình quản lý file có thể còn chuyển nó trong chừng này.
const MOVING: Duration = Duration::from_secs(5);
/// Hàng dưới nhớ tối đa chừng này lượt nhận.
const MOST_KEPT: usize = 40;

/// Những gì còn nhớ sau khi tắt app.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Memory {
    received: Vec<Kept>,
    /// Chứng chỉ và khóa của máy này. Mất nó thì phải làm quen lại với mọi máy tính.
    own: Option<Papers>,
    /// Các máy tính đã liên kết.
    known: Vec<Known>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Kept {
    sender: String,
    paths: Vec<PathBuf>,
}

/// Việc cần làm ở lượt này.
struct Plan {
    /// Có widget đang hiện.
    watched: bool,
    /// Cổng nên mở.
    open: bool,
    /// Chào các máy khác trong mạng.
    find: bool,
    /// Thư mục nhận.
    folder: PathBuf,
}

impl Hub {
    pub(super) fn work(self: Arc<Self>) {
        let file = config::path().with_file_name("share.json");
        // Bản thử chỉ nghe trong máy thì tường lửa khỏi hỏi.
        let only = std::env::var("TOMOWIDGET_SHARE_BIND").ok().and_then(|ip| ip.parse().ok());
        self.recall(&file);
        let mut saved = self.memory();
        let mut server: Option<Server> = None;
        let mut finder: Option<find::Finder> = None;
        let mut roads = Roads::default();
        let mut swept = PathBuf::new();
        let mut looked: Option<Instant> = None;
        let mut before = false;
        loop {
            std::thread::sleep(TURN);
            let Plan { watched, open, find, folder } = self.plan();
            if server.is_some() && !open {
                // Báo trước để các trang web ngừng chờ, rồi mới đóng cổng.
                self.shut();
                server = None;
            }
            if finder.is_some() && !(open && find) {
                finder = None;
                self.deaf();
            }
            self.tidy();
            // Vừa bật thì mở ngay, không đợi tới lượt.
            let new = open && !std::mem::replace(&mut before, open);
            let slow = watched && (new || looked.is_none_or(|at| at.elapsed() >= SLOW));
            if open && slow {
                self.locate(only);
                if server.is_none() {
                    server = self.open(only);
                }
                if finder.is_none() && find {
                    finder = find::Finder::start(self.clone(), only);
                }
            }
            if server.is_some() {
                self.dial();
            }
            roads.follow(&self, server.as_ref().map(|s| s.at.port()));
            if slow {
                looked = Some(Instant::now());
                if swept != folder {
                    files::sweep(&folder);
                    swept = folder;
                }
            }
            if slow || self.lock().taken.is_some_and(|at| at.elapsed() < MOVING) {
                self.check_files();
            }
            if watched {
                self.picture();
            }
            let memory = self.memory();
            if memory != saved {
                match save(&file, &memory) {
                    Ok(()) => saved = memory,
                    Err(e) => eprintln!("không lưu được {}: {e}", file.display()),
                }
            }
        }
    }

    fn plan(&self) -> Plan {
        let mut state = self.lock();
        let watched = state.wanted.is_some_and(|at| at.elapsed() < IDLE);
        if !state.wish.on {
            state.leave_all();
        }
        // Ẩn widget giữa chừng thì file đang chạy vẫn đi nốt.
        let open = state.wish.on && (watched || state.busy());
        Plan { watched, open, find: state.wish.find, folder: state.wish.folder.clone() }
    }

    fn open(self: &Arc<Self>, only: Option<Ipv4Addr>) -> Option<Server> {
        let ip = IpAddr::V4(only.unwrap_or(Ipv4Addr::UNSPECIFIED));
        let start = |port| {
            let own = Some(self.own().clone());
            Server::start((ip, port).into(), own, api::handler(self.clone())).ok()
        };
        let server = (PORT..PORT + PORTS).find_map(start);
        self.change(|state| {
            state.door = server.as_ref().map_or(Door::Stuck, |s| Door::Open(s.at.port()));
            state.draw_link();
        });
        server
    }

    fn shut(&self) {
        self.change(|state| {
            state.door = Door::Closed;
            state.shut_ways();
            state.code = None;
            state.knocks.clear();
            state.hang_up_all();
            state.draw_link();
        });
    }

    fn locate(&self, only: Option<Ipv4Addr>) {
        let found = match only {
            Some(ip) => vec![net::Address { ip, name: "127.0.0.1".into(), wifi: false }],
            None => net::addresses(),
        };
        let mut state = self.lock();
        if state.addresses != found {
            state.addresses = found;
            state.version += 1;
            state.draw_link();
        }
    }

    /// Những thứ hết hạn theo thời gian.
    pub fn tidy(&self) {
        let (trash, changed) = {
            let mut state = self.lock();
            let changed = state.expire();
            state.version += u64::from(changed);
            (std::mem::take(&mut state.trash), changed)
        };
        if changed {
            self.bell.notify_all();
        }
        // Bỏ file nhận dở là xóa nó trên đĩa, nên phải làm sau khi đã thả khóa.
        drop(trash);
    }

    /// File ở hàng dưới vừa được kéo sang chỗ khác, có thể đã bị chuyển đi.
    pub fn taken(&self) {
        self.lock().taken = Some(Instant::now());
    }

    /// Bỏ khỏi hàng dưới những file đã được kéo đi hoặc xóa.
    fn check_files(&self) {
        let all: Vec<_> = {
            let state = self.lock();
            let done = state.arrivals.iter().filter(|a| a.step == Step::Done);
            done.map(|a| (a.id, a.paths.clone())).collect()
        };
        for (id, paths) in all {
            let left: Vec<_> = paths.iter().filter(|p| p.exists()).cloned().collect();
            if left.len() < paths.len() {
                self.change(|state| {
                    if let Some(one) = state.arrivals.iter_mut().find(|a| a.id == id) {
                        one.paths = left.into();
                    }
                    state.arrivals.retain(|a| a.step != Step::Done || !a.paths.is_empty());
                });
            }
        }
    }

    /// Làm hình nhỏ cho một lượt nhận vừa xong.
    pub(super) fn picture(&self) {
        let next = {
            let state = self.lock();
            let mut new = state.arrivals.iter().filter(|a| a.step == Step::Done);
            new.find(|a| matches!(a.thumb, Thumb::Unseen)).map(|a| (a.id, a.paths.clone()))
        };
        let Some((id, paths)) = next else { return };
        let image = |p: &&PathBuf| files::image_type(&p.to_string_lossy()).is_some();
        let thumb = paths.iter().find(image).and_then(|path| files::thumbnail(path));
        self.change(|state| {
            if let Some(one) = state.arrivals.iter_mut().find(|a| a.id == id) {
                one.thumb = thumb.map_or(Thumb::Plain, |image| Thumb::Image(Arc::new(image)));
            }
        });
    }

    fn memory(&self) -> Memory {
        let state = self.lock();
        let done = state.arrivals.iter().filter(|a| a.step == Step::Done);
        let kept = done.map(|a| Kept { sender: a.sender.clone(), paths: a.paths.to_vec() });
        let own = self.own.get().map(|own| own.papers.clone());
        Memory { received: kept.collect(), own, known: state.known() }
    }

    fn recall(&self, file: &Path) {
        let text = std::fs::read(file).unwrap_or_default();
        let memory: Memory = serde_json::from_slice(&text).unwrap_or_default();
        if let Some(own) = memory.own.and_then(Own::load) {
            let _ = self.own.set(Arc::new(own));
        }
        self.change(|state| {
            state.remember(memory.known);
            for kept in memory.received {
                let id = state.new_id();
                state.arrivals.push(Arrival::kept(id, kept.sender, kept.paths));
            }
        });
        self.check_files();
    }
}

fn save(file: &Path, memory: &Memory) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = file.with_extension("json.tmp");
    // Trong file có khóa của máy này, nên người dùng khác trên máy không được đọc.
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&new)?.write_all(&serde_json::to_vec_pretty(memory)?)?;
    std::fs::rename(new, file)
}

impl State {
    fn busy(&self) -> bool {
        let going = |d: &super::Device| super::outgoing::progress(&self.offers, d.id).running;
        let sending = self.devices.iter().any(going);
        sending || self.arrivals.iter().any(Arrival::busy)
    }

    /// Tắt chia sẻ. Trang web ở máy khác phải xin vào lại từ đầu, còn máy tính đã quen thì vẫn nhớ.
    fn leave_all(&mut self) {
        let mut changed = self.hang_up_all();
        while let Some(id) = self.devices.iter().find(|d| d.mate.is_none()).map(|d| d.id) {
            self.unlink(id);
            changed = true;
        }
        if !self.offers.is_empty() || self.arrivals.iter().any(Arrival::open) {
            self.offers.clear();
            self.stop_arrivals(|_| true);
            changed = true;
        }
        self.version += u64::from(changed);
        self.waiting.clear();
        self.wrong.clear();
        self.reached = false;
    }

    /// Trả về `true` nếu có gì đổi.
    fn expire(&mut self) -> bool {
        let mut changed = self.drop_stale();
        if self.code.as_ref().is_some_and(|code| Instant::now() >= code.until) {
            // Chưa có mã QR để quét thì thẻ còn mở, vì người dùng đang cài hay đang chờ.
            let shown = self.link.is_some();
            self.code = (!shown).then(|| super::Code::new(self.ways.now));
            self.draw_link();
            changed = true;
        }
        if self.note.is_some_and(|(_, at)| at.elapsed() > NOTE_TIME) {
            self.note = None;
            changed = true;
        }
        let before = self.knocks.len();
        self.knocks.retain(|k| k.at.elapsed() < ASK_TIME);
        changed |= self.knocks.len() != before;
        for device in &mut self.devices {
            let online = device.open > 0 || device.seen.elapsed() < AWAY;
            changed |= std::mem::replace(&mut device.online, online) != online;
        }
        changed |= self.expire_mates();
        let done: Vec<_> =
            self.arrivals.iter().filter(|a| a.step == Step::Done).map(|a| a.id).collect();
        let old = &done[..done.len().saturating_sub(MOST_KEPT)];
        self.arrivals.retain(|a| !old.contains(&a.id));
        changed | !old.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::files::tests::Temp;
    use super::*;

    #[test]
    fn links_and_the_own_key_outlive_the_app() {
        let temp = Temp::new("memory");
        let file = temp.0.join("share.json");
        let (old, friend) = (Hub::default(), Own::new());
        let known = serde_json::json!({
            "key": friend.key, "name": "Laptop", "kind": "computer", "at": "192.168.1.8:47820"
        });
        let known = serde_json::from_value(known).unwrap();
        let own = old.own().key;
        old.change(|state| state.remember(vec![known]));
        save(&file, &old.memory()).unwrap();

        let new = Arc::<Hub>::default();
        new.recall(&file);
        assert_eq!(new.own().key, own);
        assert!(new.memory() == old.memory());
        new.change(|state| state.wish.on = true);
        let view = new.view();
        assert_eq!((view.peers[0].name.as_str(), view.peers[0].direct), ("Laptop", true));
        assert!(!view.peers[0].online && new.visit_mate(friend.key).is_some());

        // File của bản cũ chưa có khóa, và file hỏng, thì tạo khóa mới chứ không báo lỗi.
        for text in [r#"{"received":[]}"#, "{", r#"{"own":{"cert":"00","secret":"zz"}}"#] {
            std::fs::write(&file, text).unwrap();
            let hub = Hub::default();
            hub.recall(&file);
            assert_ne!(hub.own().key, own);
        }
    }
}
