//! Kéo file từ widget sang app khác theo giao thức XDND.
//!
//! Nút trái còn được giữ nên cửa sổ widget vẫn đang nhận chuột. Ở đây không giành lại mà chỉ hỏi
//! xem con trỏ đang ở đâu, trên một kết nối và một luồng riêng để các widget vẫn chạy.

use super::{Res, Window, escape_key, file_uri};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask, KeyButMask,
    PropMode, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, SelectionRequestEvent, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE};

const VERSION: u32 = 5;
const TURN: Duration = Duration::from_millis(8);
/// App nhận không trả lời trong chừng này thì hỏi lại.
const PATIENCE: Duration = Duration::from_millis(400);

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        TARGETS,
        XdndActionCopy,
        XdndActionList,
        XdndActionMove,
        XdndAware,
        XdndDrop,
        XdndEnter,
        XdndFinished,
        XdndLeave,
        XdndPosition,
        XdndProxy,
        XdndSelection,
        XdndStatus,
        URIS: b"text/uri-list",
    }
}

impl Window {
    /// Kéo `paths` đi theo con trỏ, lúc nút trái đang được giữ. `done` chạy khi kéo xong.
    ///
    /// App nhận tự quyết định chép hay chuyển. Ở đây không bao giờ xóa file gốc.
    pub fn drag_files(self, paths: &[PathBuf], done: fn()) {
        let paths = paths.iter().filter(|path| path.exists());
        let uris: String = paths.map(|path| file_uri(path) + "\r\n").collect();
        if uris.is_empty() {
            return done();
        }
        std::thread::spawn(move || {
            let mut done = Some(done);
            let mut finish = || {
                if let Some(done) = done.take() {
                    done();
                }
            };
            if let Err(e) = Drag::open(uris.into_bytes()).and_then(|mut d| d.run(&mut finish)) {
                eprintln!("không kéo được file: {e}");
            }
            finish();
        });
    }
}

/// Cửa sổ đang ở dưới con trỏ.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    window: u32,
    /// Nơi nhận tin thay cho `window`, thường là chính nó.
    to: u32,
    version: u32,
}

struct Over {
    target: Target,
    /// Chỗ và việc đã báo lần cuối, cùng lúc báo.
    told: Option<((i16, i16, Atom), Instant)>,
    /// Số lần báo chưa được trả lời.
    waiting: u32,
    accepts: bool,
}

struct Drag {
    c: RustConnection,
    root: u32,
    /// Cửa sổ ẩn đứng tên bên gửi.
    me: u32,
    atoms: Atoms,
    time: u32,
    uris: Vec<u8>,
    over: Option<Over>,
    finished: bool,
}

impl Drag {
    fn open(uris: Vec<u8>) -> Res<Self> {
        let (c, screen) = RustConnection::connect(None)?;
        let root = c.setup().roots[screen].root;
        let atoms = Atoms::new(&c)?.reply()?;
        let me = c.generate_id()?;
        c.create_window(
            COPY_DEPTH_FROM_PARENT,
            me,
            root,
            -10,
            -10,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            COPY_FROM_PARENT,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?;
        // Danh sách này cho trình quản lý file biết nó được chọn giữa chép và chuyển.
        let actions = [atoms.XdndActionCopy, atoms.XdndActionMove];
        let kind = AtomEnum::ATOM;
        c.change_property32(PropMode::REPLACE, me, atoms.XdndActionList, kind, &actions)?;
        c.flush()?;
        // Giao thức cần giờ của máy chủ X, và chỉ có sự kiện mới mang nó.
        let time = loop {
            if let Event::PropertyNotify(e) = c.wait_for_event()? {
                break e.time;
            }
        };
        c.set_selection_owner(me, atoms.XdndSelection, time)?;
        if c.get_selection_owner(atoms.XdndSelection)?.reply()?.owner != me {
            return Err("app khác đang kéo".into());
        }
        Ok(Self { c, root, me, atoms, time, uris, over: None, finished: false })
    }

    fn run(&mut self, done: &mut dyn FnMut()) -> Res<()> {
        let escape = u8::try_from(escape_key(&self.c)?)?;
        loop {
            let held = self.follow()?;
            let keys = self.c.query_keymap()?.reply()?.keys;
            if keys[usize::from(escape / 8)] & (1 << (escape % 8)) != 0 {
                return self.leave();
            }
            if !held {
                break;
            }
            std::thread::sleep(TURN);
        }
        // Đợi câu trả lời cho đúng chỗ vừa thả.
        self.serve(PATIENCE, |drag| drag.over.as_ref().is_none_or(|over| over.waiting == 0))?;
        let Some(target) = self.over.as_ref().filter(|o| o.accepts).map(|o| o.target) else {
            return self.leave();
        };
        self.tell(target, self.atoms.XdndDrop, [0, self.time, 0, 0])?;
        // Có app hỏi người dùng muốn chép hay chuyển rồi mới đọc danh sách file.
        self.serve(Duration::from_secs(1), |drag| drag.finished)?;
        done();
        self.serve(Duration::from_secs(120), |drag| drag.finished)
    }

    /// Báo cho cửa sổ dưới con trỏ. Trả về nút trái còn được giữ không.
    fn follow(&mut self) -> Res<bool> {
        self.read()?;
        let at = self.c.query_pointer(self.root)?.reply()?;
        let held = at.mask.contains(KeyButMask::BUTTON1);
        let under = self.under(at.root_x, at.root_y);
        if self.over.as_ref().map(|over| over.target) != under {
            self.leave()?;
            if let Some(target) = under {
                let version = target.version.min(VERSION) << 24;
                self.tell(target, self.atoms.XdndEnter, [version, self.atoms.URIS, 0, 0])?;
                self.over = Some(Over { target, told: None, waiting: 0, accepts: false });
            }
        }
        let (copy, shift) = (self.atoms.XdndActionCopy, at.mask.contains(KeyButMask::SHIFT));
        let action = if shift { self.atoms.XdndActionMove } else { copy };
        let now = (at.root_x, at.root_y, action);
        if let Some(over) = &mut self.over {
            // Mỗi lần chỉ một câu hỏi, trừ khi bên kia im quá lâu hoặc đây là chỗ thả.
            if over.told.is_some_and(|(_, when)| when.elapsed() > PATIENCE) {
                over.waiting = 0;
            }
            let new = over.told.is_none_or(|(told, _)| told != now);
            if new && (over.waiting == 0 || !held) {
                over.told = Some((now, Instant::now()));
                over.waiting += 1;
                let place = u32::from(at.root_x as u16) << 16 | u32::from(at.root_y as u16);
                let target = over.target;
                self.tell(target, self.atoms.XdndPosition, [0, place, self.time, action])?;
            }
        }
        self.c.flush()?;
        Ok(held)
    }

    /// Cửa sổ trong cùng ở chỗ này có nhận kéo thả.
    fn under(&self, x: i16, y: i16) -> Option<Target> {
        let mut window = self.root;
        loop {
            // Cửa sổ có thể vừa đóng, khi đó coi như không có gì.
            let found = self.c.translate_coordinates(self.root, window, x, y).ok()?.reply().ok()?;
            if found.child == NONE {
                return None;
            }
            window = found.child;
            if let Some(version) = self.number(window, self.atoms.XdndAware) {
                let proxy = self.number(window, self.atoms.XdndProxy);
                let to = proxy.filter(|p| self.number(*p, self.atoms.XdndProxy) == proxy);
                return Some(Target { window, to: to.unwrap_or(window), version });
            }
        }
    }

    fn number(&self, window: u32, property: Atom) -> Option<u32> {
        let asked = self.c.get_property(false, window, property, AtomEnum::ANY, 0, 1);
        asked.ok()?.reply().ok()?.value32()?.next()
    }

    fn tell(&self, target: Target, kind: Atom, [a, b, c, d]: [u32; 4]) -> Res<()> {
        let event = ClientMessageEvent::new(32, target.window, kind, [self.me, a, b, c, d]);
        self.c.send_event(false, target.to, EventMask::NO_EVENT, event)?;
        self.c.flush()?;
        Ok(())
    }

    fn leave(&mut self) -> Res<()> {
        match self.over.take() {
            Some(over) => self.tell(over.target, self.atoms.XdndLeave, [0; 4]),
            None => Ok(()),
        }
    }

    /// Trả lời app nhận cho tới khi `enough`, hoặc hết `time`.
    fn serve(&mut self, time: Duration, enough: impl Fn(&Self) -> bool) -> Res<()> {
        let start = Instant::now();
        loop {
            self.read()?;
            if enough(self) || start.elapsed() > time {
                return Ok(());
            }
            std::thread::sleep(TURN);
        }
    }

    fn read(&mut self) -> Res<()> {
        while let Some(event) = self.c.poll_for_event()? {
            match event {
                Event::ClientMessage(e) if e.type_ == self.atoms.XdndStatus => {
                    let [window, flags, ..] = e.data.as_data32();
                    if let Some(over) = self.over.as_mut().filter(|o| o.target.window == window) {
                        over.waiting = over.waiting.saturating_sub(1);
                        over.accepts = flags & 1 != 0;
                    }
                }
                Event::ClientMessage(e) if e.type_ == self.atoms.XdndFinished => {
                    self.finished = true;
                }
                Event::SelectionRequest(e) => self.give(e)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// App nhận xin danh sách file.
    fn give(&self, ask: SelectionRequestEvent) -> Res<()> {
        let SelectionRequestEvent { requestor, selection, target, time, .. } = ask;
        // App rất cũ không nói chỗ đặt câu trả lời.
        let place = if ask.property == NONE { target } else { ask.property };
        let mode = PropMode::REPLACE;
        let known = target == self.atoms.URIS || target == self.atoms.TARGETS;
        if target == self.atoms.URIS {
            self.c.change_property8(mode, requestor, place, target, &self.uris)?;
        } else if known {
            let list = [self.atoms.TARGETS, self.atoms.URIS];
            self.c.change_property32(mode, requestor, place, AtomEnum::ATOM, &list)?;
        }
        let answer = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: if time == CURRENT_TIME { self.time } else { time },
            requestor,
            selection,
            target,
            property: if known { place } else { NONE },
        };
        self.c.send_event(false, requestor, EventMask::NO_EVENT, answer)?;
        self.c.flush()?;
        Ok(())
    }
}
