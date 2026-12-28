//! Mọi lời gọi X11 nằm ở đây. Trên desktop Wayland app chạy qua XWayland, vì Wayland không cho
//! ứng dụng tự đặt chỗ cửa sổ. Không kết nối được thì các hàm trả về rỗng.

mod drag;

use super::{Font, Monitor, Press, PxRect, SEGOE_WEIGHT};
use eframe::egui::FontData;
use fontdb::{Database, Family, Query, Source, Weight};
use std::error::Error;
use std::io::Write;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, LazyLock, OnceLock};
use x11rb::connection::Connection;
use x11rb::properties::{WmHints, WmSizeHints, WmSizeHintsSpecification};
use x11rb::protocol::Event;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ClipOrdering, ConfigureWindowAux, ConnectionExt as _, EventMask,
    MapState, PropMode,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        UTF8_STRING,
        _GTK_WORKAREAS_D0,
        _NET_ACTIVE_WINDOW,
        _NET_CURRENT_DESKTOP,
        _NET_WM_DESKTOP,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_STATE,
        _NET_WM_STATE_ABOVE,
        _NET_WM_STATE_SKIP_PAGER,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_STATE_STICKY,
        _NET_WM_USER_TIME,
        _NET_WORKAREA,
    }
}

type Res<T> = Result<T, Box<dyn Error>>;

struct X {
    c: RustConnection,
    root: u32,
    atoms: Atoms,
}

impl X {
    fn open() -> Res<Self> {
        let (c, screen) = RustConnection::connect(None)?;
        let root = c.setup().roots[screen].root;
        let atoms = Atoms::new(&c)?.reply()?;
        Ok(Self { c, root, atoms })
    }

    fn numbers(&self, window: u32, property: u32) -> Res<Vec<u32>> {
        let reply =
            self.c.get_property(false, window, property, AtomEnum::ANY, 0, 1024)?.reply()?;
        Ok(reply.value32().map(Iterator::collect).unwrap_or_default())
    }

    /// Nhờ trình quản lý cửa sổ đổi trạng thái của một cửa sổ đang hiện.
    fn ask(&self, window: u32, kind: u32, data: [u32; 5]) -> Res<()> {
        let event = ClientMessageEvent::new(32, window, kind, data);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        self.c.send_event(false, self.root, mask, event)?;
        Ok(())
    }
}

/// Một kết nối riêng cho cả app, độc lập với kết nối của winit.
fn x() -> Option<&'static X> {
    static X11: OnceLock<Option<X>> = OnceLock::new();
    X11.get_or_init(|| X::open().inspect_err(|e| eprintln!("không kết nối được X11: {e}")).ok())
        .as_ref()
}

fn with<T>(f: impl FnOnce(&X) -> Res<T>) -> Option<T> {
    let x = x()?;
    let out = f(x).ok();
    let _ = x.c.flush();
    // Kết nối này không đọc sự kiện nào, nhưng máy chủ vẫn gửi lỗi của các cửa sổ vừa đóng.
    while let Ok(Some(_)) = x.c.poll_for_event() {}
    out
}

// ---------------------------------------------------------------- màn hình và chuột

pub fn monitors() -> Vec<Monitor> {
    with(|x| {
        let found = x.c.randr_get_monitors(x.root, true)?.reply()?.monitors;
        let areas = work_areas(x).unwrap_or_default();
        let mut out = Vec::new();
        for m in found {
            let name = x.c.get_atom_name(m.name)?.reply()?.name;
            let rect =
                PxRect { x: m.x.into(), y: m.y.into(), w: m.width.into(), h: m.height.into() };
            out.push(Monitor {
                id: String::from_utf8_lossy(&name).into_owned(),
                rect,
                work: work_area(rect, &areas),
                primary: m.primary,
            });
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    })
    .unwrap_or_default()
}

/// Vùng không bị thanh công cụ che. GNOME báo riêng từng màn hình; nơi khác chỉ báo một vùng chung.
fn work_areas(x: &X) -> Res<Vec<PxRect>> {
    let rects = |list: Vec<u32>| -> Vec<PxRect> {
        let side = |v: u32| v as i32;
        list.as_chunks::<4>()
            .0
            .iter()
            .map(|[x, y, w, h]| PxRect { x: side(*x), y: side(*y), w: side(*w), h: side(*h) })
            .collect()
    };
    let each = rects(x.numbers(x.root, x.atoms._GTK_WORKAREAS_D0)?);
    if !each.is_empty() {
        return Ok(each);
    }
    let desktop = x.numbers(x.root, x.atoms._NET_CURRENT_DESKTOP)?.first().copied().unwrap_or(0);
    let all = rects(x.numbers(x.root, x.atoms._NET_WORKAREA)?);
    Ok(all.get(desktop as usize).or(all.first()).copied().into_iter().collect())
}

/// Phần chung lớn nhất của màn hình với một vùng làm việc, hoặc cả màn hình nếu không có.
fn work_area(screen: PxRect, areas: &[PxRect]) -> PxRect {
    areas
        .iter()
        .map(|a| {
            let (x, y) = (a.x.max(screen.x), a.y.max(screen.y));
            let (right, bottom) = (a.right().min(screen.right()), a.bottom().min(screen.bottom()));
            PxRect { x, y, w: right - x, h: bottom - y }
        })
        .filter(|r| r.w > 0 && r.h > 0)
        .max_by_key(|r| i64::from(r.w) * i64::from(r.h))
        .unwrap_or(screen)
}

pub fn cursor() -> Option<(i32, i32)> {
    with(|x| {
        let at = x.c.query_pointer(x.root)?.reply()?;
        Ok((at.root_x.into(), at.root_y.into()))
    })
}

/// Theo dõi các lần nhấn ở bất kỳ cửa sổ nào, từ lúc tạo. Có kết nối riêng và chỉ sống khi menu
/// đang mở, để lúc khác app không nhận phím của người dùng.
pub struct Presses(Option<(RustConnection, u32)>);

impl Presses {
    pub fn listen() -> Self {
        let open = || -> Res<_> {
            let (c, screen) = RustConnection::connect(None)?;
            let root = c.setup().roots[screen].root;
            c.xinput_xi_query_version(2, 2)?.reply()?;
            let mask = xinput::EventMask {
                deviceid: xinput::Device::ALL_MASTER.into(),
                mask: vec![
                    xinput::XIEventMask::RAW_BUTTON_PRESS | xinput::XIEventMask::RAW_KEY_PRESS,
                ],
            };
            c.xinput_xi_select_events(root, &[mask])?.check()?;
            let escape = escape_key(&c)?;
            Ok((c, escape))
        };
        Self(open().inspect_err(|e| eprintln!("không theo dõi được chuột: {e}")).ok())
    }

    /// Nút chuột hoặc phím Esc đã nhấn kể từ lần hỏi trước.
    pub fn take(&self) -> Option<Press> {
        let (c, escape) = self.0.as_ref()?;
        let mut out = None;
        while let Ok(Some(event)) = c.poll_for_event() {
            match event {
                Event::XinputRawKeyPress(e) if e.detail == *escape => out = Some(Press::Escape),
                // Từ 4 trở lên là lăn chuột và các nút phụ.
                Event::XinputRawButtonPress(e) if e.detail <= 3 && out.is_none() => {
                    out = Some(Press::Mouse);
                }
                _ => {}
            }
        }
        out
    }
}

fn escape_key(c: &RustConnection) -> Res<u32> {
    const ESCAPE: u32 = 0xFF1B;
    let (first, last) = (c.setup().min_keycode, c.setup().max_keycode);
    let map = c.get_keyboard_mapping(first, last - first + 1)?.reply()?;
    let width = usize::from(map.keysyms_per_keycode).max(1);
    let at = map.keysyms.chunks(width).position(|keys| keys.contains(&ESCAPE));
    Ok(at.map_or(9, |at| u32::from(first) + at as u32))
}

/// `Presses` thấy cả những lần nhấn vào app khác. XWayland thì chỉ thấy app X11.
pub fn sees_all_presses() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_none_or(|v| v.is_empty())
}

/// Luôn dùng X11, vì winit tự chọn Wayland nếu có.
pub fn event_loop() -> Option<eframe::EventLoopBuilderHook> {
    use winit::platform::x11::EventLoopBuilderExtX11;
    Some(Box::new(|builder| {
        builder.with_x11();
    }))
}

/// Mở thư mục chứa `path` và chọn sẵn nó.
pub fn reveal(path: &Path) {
    let path = path.to_owned();
    // Trình quản lý file có thể mất vài giây để mở nên không đợi ở luồng gọi.
    std::thread::spawn(move || {
        let ask = || -> zbus::Result<()> {
            let bus = zbus::blocking::Connection::session()?;
            let files = zbus::blocking::Proxy::new(
                &bus,
                "org.freedesktop.FileManager1",
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1",
            )?;
            files.call("ShowItems", &(vec![file_uri(&path)], ""))
        };
        if ask().is_err()
            && let Some(folder) = path.parent()
        {
            open_folder(folder);
        }
    });
}

pub fn open_folder(path: &Path) {
    open(path.as_os_str());
}

/// Mở một địa chỉ https có sẵn trong app bằng trình duyệt của người dùng.
pub fn open_url(url: &'static str) {
    open(url.as_ref());
}

fn open(what: &std::ffi::OsStr) {
    let mut open = Command::new("xdg-open");
    open.arg(what);
    // Đợi nó kết thúc để không còn tiến trình xác sống.
    std::thread::spawn(move || open.status());
}

/// Địa chỉ `file://` của một file, viết theo dạng mọi trình quản lý file đọc được.
pub fn file_uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        match byte {
            b'/' | b'-' | b'.' | b'_' | b'~' | b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' => {
                out.push(byte.into());
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Có chỗ hiện biểu tượng khay hay không. GNOME mặc định không có.
pub fn has_tray() -> bool {
    let ask = || -> zbus::Result<bool> {
        let bus = zbus::blocking::Connection::session()?;
        let watcher = zbus::blocking::Proxy::new(
            &bus,
            "org.kde.StatusNotifierWatcher",
            "/StatusNotifierWatcher",
            "org.kde.StatusNotifierWatcher",
        )?;
        watcher.get_property("IsStatusNotifierHostRegistered")
    };
    ask().unwrap_or(false)
}

// ---------------------------------------------------------------- cửa sổ

#[derive(Clone, Copy)]
pub struct Window(u32);

/// X11 không có cách làm mờ chung cho mọi desktop.
pub const CAN_BLUR: bool = false;
pub const MAX_BLUR_RADIUS: f32 = 8.;

impl Window {
    /// Cửa sổ của chính app có tiêu đề `title`.
    pub fn find(title: &str) -> Option<Self> {
        with(|x| {
            let pid = std::process::id();
            // Trình quản lý cửa sổ có thể bọc cửa sổ của app trong một hai lớp khung.
            let mut level = vec![x.root];
            for _ in 0..4 {
                let asked: Vec<_> =
                    level.iter().map(|w| x.c.query_tree(*w)).collect::<Result<_, _>>()?;
                level = asked
                    .into_iter()
                    .filter_map(|tree| tree.reply().ok())
                    .flat_map(|tree| tree.children)
                    .collect();
                let (name, kind) = (x.atoms._NET_WM_NAME, x.atoms.UTF8_STRING);
                let names: Vec<_> = level
                    .iter()
                    .map(|w| x.c.get_property(false, *w, name, kind, 0, 256))
                    .collect::<Result<_, _>>()?;
                for (window, name) in level.iter().zip(names) {
                    if name.reply().is_ok_and(|n| n.value == title.as_bytes())
                        && x.numbers(*window, x.atoms._NET_WM_PID).is_ok_and(|p| p == [pid])
                    {
                        return Ok(Some(Self(*window)));
                    }
                }
            }
            Ok(None)
        })
        .flatten()
    }

    pub fn is_visible(self) -> bool {
        with(|x| Ok(x.c.get_window_attributes(self.0)?.reply()?.map_state == MapState::VIEWABLE))
            .unwrap_or(false)
    }

    pub fn rect(self) -> Option<PxRect> {
        with(|x| {
            let size = x.c.get_geometry(self.0)?;
            let at = x.c.translate_coordinates(self.0, x.root, 0, 0)?;
            let (size, at) = (size.reply()?, at.reply()?);
            Ok(PxRect {
                x: at.dst_x.into(),
                y: at.dst_y.into(),
                w: size.width.into(),
                h: size.height.into(),
            })
        })
    }

    pub fn set_rect(self, r: PxRect) {
        with(|x| {
            // winit khóa cỡ của cửa sổ không cho kéo giãn, nên phải dời khóa sang cỡ mới.
            let mut hints =
                WmSizeHints::get_normal_hints(&x.c, self.0)?.reply()?.unwrap_or_default();
            hints.position = Some((WmSizeHintsSpecification::UserSpecified, r.x, r.y));
            hints.size = Some((WmSizeHintsSpecification::ProgramSpecified, r.w, r.h));
            (hints.min_size, hints.max_size) = (Some((r.w, r.h)), Some((r.w, r.h)));
            hints.set_normal_hints(&x.c, self.0)?;
            let to = ConfigureWindowAux::new()
                .x(r.x)
                .y(r.y)
                .width(r.w.max(1) as u32)
                .height(r.h.max(1) as u32);
            x.c.configure_window(self.0, &to)?;
            Ok(())
        });
    }

    /// Không hiện trong danh sách cửa sổ, có mặt trên mọi desktop ảo và không giành tiêu điểm.
    pub fn make_tool_window(self) {
        with(|x| {
            let a = &x.atoms;
            let states = [
                a._NET_WM_STATE_ABOVE,
                a._NET_WM_STATE_STICKY,
                a._NET_WM_STATE_SKIP_TASKBAR,
                a._NET_WM_STATE_SKIP_PAGER,
            ];
            // Thuộc tính có tác dụng khi cửa sổ sắp hiện, lời nhờ có tác dụng khi nó đã hiện.
            let number = AtomEnum::CARDINAL;
            x.c.change_property32(
                PropMode::REPLACE,
                self.0,
                a._NET_WM_STATE,
                AtomEnum::ATOM,
                &states,
            )?;
            x.c.change_property32(
                PropMode::REPLACE,
                self.0,
                a._NET_WM_DESKTOP,
                number,
                &[u32::MAX],
            )?;
            x.c.change_property32(PropMode::REPLACE, self.0, a._NET_WM_USER_TIME, number, &[0])?;
            for pair in states.as_chunks::<2>().0 {
                x.ask(self.0, a._NET_WM_STATE, [1, pair[0], pair[1], 1, 0])?;
            }
            x.ask(self.0, a._NET_WM_DESKTOP, [u32::MAX, 1, 0, 0, 0])
        });
        self.accept_focus(false);
    }

    fn accept_focus(self, on: bool) {
        with(|x| {
            let mut hints = WmHints::get(&x.c, self.0)?.reply()?.unwrap_or_default();
            hints.input = Some(on);
            hints.set(&x.c, self.0)?;
            Ok(())
        });
    }

    /// Chỉ cho phép nhận tiêu điểm khi mở trình sửa báo thức.
    pub fn allow_keyboard(self, editing: bool) {
        self.accept_focus(editing);
        if editing {
            // Cú bấm vừa rồi không trao tiêu điểm, nên phải tự xin.
            with(|x| x.ask(self.0, x.atoms._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0]));
        }
    }

    /// Cho chuột bấm xuyên xuống cửa sổ bên dưới.
    pub fn click_through(self, on: bool) {
        with(|x| {
            let (set, input) = (shape::SO::SET, shape::SK::INPUT);
            if on {
                x.c.shape_rectangles(set, input, ClipOrdering::UNSORTED, self.0, 0, 0, &[])?;
            } else {
                x.c.shape_mask(set, input, self.0, 0, 0, x11rb::NONE)?;
            }
            Ok(())
        });
    }

    // Phần dưới chỉ Windows mới cần: X11 không tự vẽ gì quanh cửa sổ không có khung.

    pub fn round_corners(self) {}

    pub fn remove_frame(self) {}

    pub fn set_corners(self, _radius: f32) -> bool {
        false
    }

    pub fn set_blur(self, _on: bool) -> bool {
        false
    }
}

// ---------------------------------------------------------------- một bản chạy

/// Giữ cho chỉ một bản chạy; bản mở sau báo cho bản đầu hiện cửa sổ rồi thoát.
pub struct Instance(Option<UnixListener>);

impl Instance {
    /// `None` nghĩa là đã có bản khác đang chạy (và nó vừa được báo).
    pub fn acquire() -> Option<Self> {
        // Thư mục này riêng cho từng người dùng, nên tên cũng vậy.
        let user =
            std::env::var("XDG_RUNTIME_DIR").or_else(|_| std::env::var("HOME")).unwrap_or_default();
        Self::named(&format!("TomoWidget.show:{user}"))
    }

    /// Tên trừu tượng không tạo tệp và tự mất khi tiến trình thoát.
    fn named(name: &str) -> Option<Self> {
        let Ok(address) = SocketAddr::from_abstract_name(name) else { return Some(Self(None)) };
        match UnixListener::bind_addr(&address) {
            Ok(listener) => Some(Self(Some(listener))),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                let _ = UnixStream::connect_addr(&address).and_then(|mut s| s.write_all(b"show"));
                None
            }
            Err(_) => Some(Self(None)),
        }
    }

    pub fn on_second_launch(self, f: impl Fn() + Send + 'static) {
        let Some(listener) = self.0 else { return };
        std::thread::spawn(move || {
            for caller in listener.incoming() {
                if caller.is_err() {
                    return;
                }
                f();
            }
        });
    }
}

// ---------------------------------------------------------------- font

/// Font đầu tiên trong danh sách mà máy có. Không distro nào có sẵn mọi font, và egui đã kèm một
/// font dự phòng cho chữ Latinh.
pub fn font(font: Font) -> Option<FontData> {
    static INSTALLED: LazyLock<Database> = LazyLock::new(|| {
        let mut all = Database::new();
        all.load_system_fonts();
        all
    });
    // Không có font Ubuntu: nó thiếu nhiều chữ tiếng Việt.
    const SANS: [&str; 4] = ["Noto Sans", "Cantarell", "Open Sans", "DejaVu Sans"];
    // Giao diện canh theo Segoe UI. Các font này có chữ thường cao hơn nên phải thu lại cho vừa.
    let shrink = |name: &str| match name {
        _ if !matches!(font, Font::Body | Font::Semibold) => 1.,
        "Inter" | "Noto Sans" | "Open Sans" => 0.93,
        "DejaVu Sans" => 0.88,
        _ => 1.,
    };
    let (first, rest, weight): (&[&str], &[&str], f32) = match font {
        Font::Body => (&["Inter"], &SANS, 400.),
        Font::Semibold => (&["Inter"], &SANS, 600.),
        Font::Bahnschrift => {
            (&["Barlow", "Roboto Condensed", "Fira Sans Condensed", "Roboto"], &SANS, 340.)
        }
        Font::Segoe => (&["Inter", "Noto Sans Display"], &SANS, SEGOE_WEIGHT),
        Font::Mono => (
            &["Cascadia Mono", "JetBrains Mono"],
            &["Noto Sans Mono", "Noto Mono", "Liberation Mono", "DejaVu Sans Mono"],
            300.,
        ),
        Font::Serif(bold) => (
            &["Noto Serif", "Source Serif 4"],
            &["DejaVu Serif", "Liberation Serif"],
            if bold { 700. } else { 400. },
        ),
        Font::Zh(bold) => (
            &["Noto Sans CJK SC", "Noto Sans SC", "Source Han Sans SC"],
            &["WenQuanYi Micro Hei", "WenQuanYi Zen Hei", "Droid Sans Fallback"],
            if bold { 700. } else { 400. },
        ),
        Font::Ko(bold) => (
            &["Noto Sans CJK KR", "Noto Sans KR", "Source Han Sans K"],
            &["NanumGothic", "Nanum Gothic", "UnDotum", "Baekmuk Dotum"],
            if bold { 700. } else { 400. },
        ),
        Font::Ja(bold) => (
            &["Noto Sans CJK JP", "Noto Sans JP", "Source Han Sans"],
            &["IPAexGothic", "IPAGothic", "VL PGothic", "TakaoPGothic"],
            if bold { 700. } else { 400. },
        ),
    };
    let found = first.iter().chain(rest).filter_map(|name| {
        let families = [Family::Name(name)];
        let query =
            Query { families: &families, weight: Weight(weight as u16), ..Query::default() };
        Some((*name, INSTALLED.query(&query)?))
    });
    let found: Vec<_> = found.collect();
    // DejaVu Sans Mono và Liberation đời cũ thiếu chữ tiếng Việt, làm dấu rời khỏi chữ. Chỉ dùng
    // khi không còn font nào khác. Font chữ Hán, Hàn, Nhật thì không cần có chữ Việt.
    let asian = matches!(font, Font::Zh(_) | Font::Ko(_) | Font::Ja(_));
    let full = |id| asian || INSTALLED.with_face_data(id, vietnamese).unwrap_or(false);
    let (name, id) = found.iter().find(|(_, id)| full(*id)).or(found.first())?;
    let face = INSTALLED.face(*id)?;
    let Source::File(path) = &face.source else { return None };
    let mut data = FontData::from_blob(Arc::new(super::map_file(path)?), face.index);
    // Chỉ có tác dụng với font đổi được độ đậm.
    data.tweak.coords.push(b"wght", weight);
    data.tweak.scale = shrink(name);
    Some(data)
}

/// Font có những chữ mang hai dấu của tiếng Việt.
fn vietnamese(data: &[u8], index: u32) -> bool {
    ttf_parser::Face::parse(data, index)
        .is_ok_and(|face| "ơưạảấửỹ".chars().all(|c| face.glyph_index(c).is_some()))
}

pub fn report_config_error(message: &str) {
    eprintln!("{message}");
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("TomoWidget")
        .set_description(message)
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_area_belongs_to_its_own_monitor() {
        let left = PxRect { x: 0, y: 0, w: 1920, h: 1080 };
        let right = PxRect { x: 1920, y: 0, w: 2560, h: 1440 };
        // GNOME: mỗi màn hình một vùng.
        let each = [PxRect { y: 32, h: 1048, ..left }, right];
        assert_eq!(work_area(left, &each), each[0]);
        assert_eq!(work_area(right, &each), right);
        // Nơi khác: một vùng chung cho cả hai.
        let all = [PxRect { x: 0, y: 32, w: 4480, h: 1408 }];
        assert_eq!(work_area(left, &all), each[0]);
        assert_eq!(work_area(right, &all), PxRect { x: 1920, y: 32, w: 2560, h: 1408 });
        assert_eq!(work_area(right, &[left]), right);
        assert_eq!(work_area(right, &[]), right);
    }

    /// Mỗi loại font phải lấy được font đủ chữ tiếng Việt nếu máy có sẵn.
    #[test]
    fn fonts_have_vietnamese_letters() {
        assert!(!vietnamese(b"hong", 0));
        for kind in [Font::Body, Font::Semibold, Font::Serif(false), Font::Serif(true)] {
            let data = font(kind).expect("máy chạy test cần có font Noto");
            assert!(vietnamese(data.font.as_ref().as_ref(), data.index));
        }
    }

    #[test]
    fn second_launch_wakes_the_first() {
        let name = format!("TomoWidget.test:{}", std::process::id());
        let first = Instance::named(&name).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        first.on_second_launch(move || tx.send(()).unwrap());
        assert!(Instance::named(&name).is_none());
        rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    }
}
