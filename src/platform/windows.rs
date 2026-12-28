//! Mọi lời gọi Win32 nằm ở đây.

mod drag;

use super::{Font, Monitor, Press, PxRect, SEGOE_WEIGHT};
use eframe::egui::FontData;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWCP_ROUNDSMALL, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_ESCAPE, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GWL_EXSTYLE, GWL_STYLE, GetCursorPos, GetWindowLongPtrW, GetWindowRect,
    MONITORINFOF_PRIMARY, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WM_NCACTIVATE, WM_NCCALCSIZE,
    WS_CAPTION, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
    WS_SYSMENU, WS_THICKFRAME,
};
use windows::core::{BOOL, PCWSTR, s, w};

impl From<RECT> for PxRect {
    fn from(r: RECT) -> Self {
        Self { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
    }
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        // SAFETY: `out` trỏ tới Vec của hàm cha, còn sống trong suốt lời gọi đồng bộ.
        let out = unsafe { &mut *(out.0 as *mut Vec<Monitor>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: MONITORINFOEXW bắt đầu bằng MONITORINFO và cbSize đã khai đúng kích thước.
        if unsafe { GetMonitorInfoW(m, (&raw mut info).cast::<MONITORINFO>()) }.as_bool() {
            let len = info.szDevice.iter().position(|c| *c == 0).unwrap_or(info.szDevice.len());
            out.push(Monitor {
                id: String::from_utf16_lossy(&info.szDevice[..len]),
                rect: info.monitorInfo.rcMonitor.into(),
                work: info.monitorInfo.rcWork.into(),
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        true.into()
    }
    let mut out: Vec<Monitor> = Vec::new();
    // SAFETY: callback chỉ chạy trong lời gọi này.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut out as isize));
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

pub fn cursor() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    // SAFETY: con trỏ hợp lệ.
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

/// Theo dõi các lần nhấn ở bất kỳ cửa sổ nào, từ lúc tạo.
pub struct Presses(());

impl Presses {
    pub fn listen() -> Self {
        // Bỏ các lần nhấn cũ.
        let presses = Self(());
        presses.take();
        presses
    }

    /// Nút chuột hoặc phím Esc đang nhấn, hoặc đã nhấn kể từ lần hỏi trước.
    pub fn take(&self) -> Option<Press> {
        // SAFETY: không có tham số con trỏ. Hỏi đủ mọi phím để xóa dấu đã nhấn của từng phím.
        let hit = |keys: &[VIRTUAL_KEY]| {
            keys.iter().fold(false, |any, k| any | (unsafe { GetAsyncKeyState(k.0.into()) } != 0))
        };
        let (mouse, escape) = (hit(&[VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]), hit(&[VK_ESCAPE]));
        if escape { Some(Press::Escape) } else { mouse.then_some(Press::Mouse) }
    }
}

/// Mở thư mục chứa `path` và chọn sẵn nó.
pub fn reveal(path: &Path) {
    // Explorer đọc dòng lệnh theo cách riêng, dấu nháy phải nằm sau dấu phẩy.
    let what = format!("/select,\"{}\"", path.display());
    let _ = Command::new("explorer.exe").raw_arg(what).spawn();
}

pub fn open_folder(path: &Path) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}

/// Mở một địa chỉ https có sẵn trong app bằng trình duyệt của người dùng.
pub fn open_url(url: &'static str) {
    let _ = Command::new("explorer.exe").arg(url).spawn();
}

/// `Presses` thấy cả những lần nhấn vào app khác.
pub fn sees_all_presses() -> bool {
    true
}

/// Cách tạo vòng lặp sự kiện, nếu khác mặc định.
pub fn event_loop() -> Option<eframe::EventLoopBuilderHook> {
    None
}

/// Có chỗ hiện biểu tượng khay hay không.
pub fn has_tray() -> bool {
    true
}

#[derive(Clone, Copy)]
pub struct Window(isize);

pub const CAN_BLUR: bool = true;
/// Góc bo lớn nhất mà lớp làm mờ còn theo được.
pub const MAX_BLUR_RADIUS: f32 = 8.;

/// Vùng nội dung phủ kín cửa sổ. winit chừa một hàng pixel ở mép trên để hệ thống vẽ bóng, và
/// egui không cho tắt; hàng đó hiện thành vạch đen trên cửa sổ trong suốt.
///
/// Khung của DWM đã tắt nên mỗi khi cửa sổ đổi tiêu điểm, như lúc mở hay đóng cài đặt, Windows tự
/// vẽ thanh tiêu đề kiểu cũ đè lên widget thành một nháy. Chặn ở đây và bỏ kiểu khung ở
/// [`Window::make_tool_window`]; thiếu một trong hai thì vẫn nháy.
unsafe extern "system" fn whole_client(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if message == WM_NCCALCSIZE && wparam.0 != 0 {
        return LRESULT(0);
    }
    // winit vẫn cần thông điệp này để biết tiêu điểm; lparam -1 báo Windows đừng vẽ lại khung.
    let lparam = if message == WM_NCACTIVATE { LPARAM(-1) } else { lparam };
    // SAFETY: các tham số khác giữ nguyên như Windows đưa vào.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

impl Window {
    pub fn find(title: &str) -> Option<Self> {
        let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
        // SAFETY: chuỗi kết thúc bằng 0 và sống qua lời gọi.
        unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) }
            .ok()
            .map(|h| Self(h.0 as isize))
    }

    fn hwnd(self) -> HWND {
        HWND(self.0 as *mut c_void)
    }

    pub fn is_visible(self) -> bool {
        // SAFETY: IsWindowVisible trả FALSE nếu HWND không còn hợp lệ.
        unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(self.hwnd()).as_bool() }
    }

    pub fn rect(self) -> Option<PxRect> {
        let mut r = RECT::default();
        // SAFETY: con trỏ hợp lệ; HWND cũ chỉ làm hàm trả lỗi.
        unsafe { GetWindowRect(self.hwnd(), &mut r) }.ok()?;
        Some(r.into())
    }

    pub fn set_rect(self, r: PxRect) {
        // SAFETY: HWND cũ chỉ làm hàm trả lỗi.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd(),
                None,
                r.x,
                r.y,
                r.w,
                r.h,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS,
            );
        }
    }

    /// Không hiện trong Alt+Tab, và không để DWM vẽ nút đóng dưới lớp nền trong suốt.
    /// winit luôn giữ kiểu có thanh tiêu đề và viền nên phải tự bỏ, xem [`whole_client`].
    pub fn make_tool_window(self) {
        // SAFETY: HWND cũ chỉ làm hàm trả lỗi.
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE);
            SetWindowLongPtrW(
                self.hwnd(),
                GWL_EXSTYLE,
                style | (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) as isize,
            );
            let style = GetWindowLongPtrW(self.hwnd(), GWL_STYLE);
            let frame = (WS_SYSMENU.0 | WS_CAPTION.0 | WS_THICKFRAME.0) as isize;
            SetWindowLongPtrW(self.hwnd(), GWL_STYLE, style & !frame | WS_POPUP.0 as isize);
        }
    }

    /// Chỉ cho phép nhận tiêu điểm khi mở trình sửa báo thức.
    pub fn allow_keyboard(self, editing: bool) {
        // SAFETY: chỉ đổi cờ kích hoạt của cửa sổ widget do ứng dụng tạo.
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE);
            let flag = WS_EX_NOACTIVATE.0 as isize;
            SetWindowLongPtrW(
                self.hwnd(),
                GWL_EXSTYLE,
                if editing { style & !flag } else { style | flag },
            );
        }
    }

    /// Cho chuột bấm xuyên xuống cửa sổ bên dưới. Không dùng lệnh sẵn có của egui vì winit ghi lại
    /// cả kiểu cửa sổ, làm mất các cờ đặt ở [`Self::make_tool_window`].
    pub fn click_through(self, on: bool) {
        // SAFETY: chỉ đổi cờ nhận chuột của cửa sổ widget do ứng dụng tạo.
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE);
            let flags = (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0) as isize;
            SetWindowLongPtrW(
                self.hwnd(),
                GWL_EXSTYLE,
                if on { style | flags } else { style & !flags },
            );
        }
    }

    /// Bo góc kiểu Windows 11 và bỏ viền hệ thống (app tự vẽ viền).
    pub fn round_corners(self) {
        let corner = DWMWCP_ROUND;
        let no_border: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
        // SAFETY: con trỏ và kích thước khớp kiểu mà DWM yêu cầu. Windows 10 trả lỗi, bỏ qua được.
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.hwnd(),
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corner).cast(),
                4,
            );
            let _ = DwmSetWindowAttribute(
                self.hwnd(),
                DWMWA_BORDER_COLOR,
                (&raw const no_border).cast(),
                4,
            );
        }
    }

    /// Bỏ khung và bóng của hệ thống. Chúng luôn theo góc bo cố định của Windows nên lộ
    /// ra ở góc widget, và để lại một vạch đen ở mép trên khi nền trong suốt.
    pub fn remove_frame(self) {
        let policy = DWMNCRP_DISABLED;
        // SAFETY: con trỏ và kích thước khớp kiểu mà DWM yêu cầu.
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.hwnd(),
                DWMWA_NCRENDERING_POLICY,
                (&raw const policy).cast(),
                4,
            );
            let _ = SetWindowSubclass(self.hwnd(), Some(whole_client), 1, 0);
            // Để Windows tính lại vùng nội dung theo hàm vừa gắn.
            let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(self.hwnd(), None, 0, 0, 0, 0, flags);
        }
    }

    /// Góc bo của hệ thống, thứ duy nhất cắt được lớp làm mờ. Windows chỉ có ba mức: 0, 4 và 8
    /// điểm; chọn mức gần `radius` nhất. Trả về `false` nếu `radius` lớn hơn mọi mức.
    pub fn set_corners(self, radius: f32) -> bool {
        let corner = match radius {
            r if r > MAX_BLUR_RADIUS => DWMWCP_DONOTROUND,
            r if r >= 6. => DWMWCP_ROUND,
            r if r >= 2. => DWMWCP_ROUNDSMALL,
            _ => DWMWCP_DONOTROUND,
        };
        // SAFETY: con trỏ và kích thước khớp kiểu mà DWM yêu cầu. Windows 10 trả lỗi, bỏ qua được.
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.hwnd(),
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corner).cast(),
                4,
            );
        }
        radius <= MAX_BLUR_RADIUS
    }

    /// Làm mờ hậu cảnh. Dùng API không có tài liệu vì backdrop chính thức của Windows 11
    /// chuyển thành màu đặc khi cửa sổ mất focus. Trả về `false` nếu không áp dụng được.
    pub fn set_blur(self, on: bool) -> bool {
        #[repr(C)]
        struct AccentPolicy {
            state: u32,
            flags: u32,
            color: u32,
            animation: u32,
        }
        #[repr(C)]
        struct CompositionData {
            attribute: u32,
            data: *mut c_void,
            size: usize,
        }
        const WCA_ACCENT_POLICY: u32 = 19;
        const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
        type SetComposition = unsafe extern "system" fn(HWND, *mut CompositionData) -> i32;

        // SAFETY: chữ ký ổn định từ Windows 10; hàm vắng mặt thì trả về false.
        unsafe {
            let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else { return false };
            let Some(f) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else {
                return false;
            };
            let f: SetComposition = std::mem::transmute(f);
            let mut policy = AccentPolicy {
                state: if on { ACCENT_ENABLE_BLURBEHIND } else { 0 },
                flags: 0,
                color: 0,
                animation: 0,
            };
            let mut data = CompositionData {
                attribute: WCA_ACCENT_POLICY,
                data: (&raw mut policy).cast(),
                size: size_of::<AccentPolicy>(),
            };
            f(self.hwnd(), &mut data) != 0
        }
    }
}

/// Giữ cho chỉ một bản chạy; bản mở sau báo cho bản đầu hiện cửa sổ rồi thoát.
pub struct Instance(isize);

impl Instance {
    /// `None` nghĩa là đã có bản khác đang chạy (và nó vừa được báo).
    pub fn acquire() -> Option<Self> {
        // SAFETY: handle được giữ tới khi tiến trình thoát.
        unsafe {
            let name = w!(r"Local\TomoWidget.show");
            let Ok(event) = CreateEventW(None, false, false, name) else {
                return Some(Self(0));
            };
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = SetEvent(event);
                return None;
            }
            Some(Self(event.0 as isize))
        }
    }

    pub fn on_second_launch(self, f: impl Fn() + Send + 'static) {
        if self.0 == 0 {
            return;
        }
        std::thread::spawn(move || {
            loop {
                // SAFETY: handle không bao giờ bị đóng.
                if unsafe { WaitForSingleObject(HANDLE(self.0 as *mut c_void), INFINITE) }.0 != 0 {
                    return;
                }
                f();
            }
        });
    }
}

/// `None` nếu máy không có font đó: Windows Server, nơi GitHub chạy test, thiếu một số font.
pub fn font(font: Font) -> Option<FontData> {
    let (file, axes): (_, &[(&[u8; 4], f32)]) = match font {
        Font::Body => ("segoeui.ttf", &[]),
        Font::Semibold => ("seguisb.ttf", &[]),
        Font::Bahnschrift => ("bahnschrift.ttf", &[(b"wght", 340.)]),
        Font::Segoe => ("SegUIVar.ttf", &[(b"wght", SEGOE_WEIGHT), (b"opsz", 36.)]),
        Font::Mono => ("CascadiaMono.ttf", &[(b"wght", 300.)]),
        Font::Serif(false) => ("cambria.ttc", &[]),
        Font::Serif(true) => ("cambriab.ttf", &[]),
        Font::Zh(false) => ("msyh.ttc", &[]),
        Font::Zh(true) => ("msyhbd.ttc", &[]),
        Font::Ko(false) => ("malgun.ttf", &[]),
        Font::Ko(true) => ("malgunbd.ttf", &[]),
        Font::Ja(false) => ("YuGothM.ttc", &[]),
        Font::Ja(true) => ("YuGothB.ttc", &[]),
    };
    let dir = std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into());
    let path = std::path::Path::new(&dir).join("Fonts").join(file);
    let mut data = FontData::from_blob(std::sync::Arc::new(super::map_file(&path)?), 0);
    for (tag, value) in axes {
        data.tweak.coords.push(*tag, *value);
    }
    Some(data)
}

pub fn report_config_error(message: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    let wide: Vec<u16> = message.encode_utf16().chain([0]).collect();
    // SAFETY: Chuỗi kết thúc bằng NUL và tồn tại đến khi hộp thoại đóng.
    unsafe {
        let _ = MessageBoxW(None, PCWSTR(wide.as_ptr()), w!("TomoWidget"), MB_ICONERROR);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floating_window_does_not_activate_on_click() {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE,
        };
        // SAFETY: cửa sổ thử nghiệm ẩn chỉ tồn tại trên luồng tạo nó.
        unsafe {
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!("TomoWidget test"),
                WS_CAPTION | WS_THICKFRAME,
                0,
                0,
                40,
                40,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let window = Window(hwnd.0 as isize);
            window.make_tool_window();
            window.set_rect(PxRect { x: 2, y: 2, w: 50, h: 50 });
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let frame = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            DestroyWindow(hwnd).unwrap();
            assert_ne!(style & WS_EX_NOACTIVATE.0, 0);
            assert_ne!(style & WS_EX_TOOLWINDOW.0, 0);
            assert_eq!(frame & (WS_CAPTION.0 | WS_THICKFRAME.0), 0, "còn khung thì còn nháy");
        }
    }
}
