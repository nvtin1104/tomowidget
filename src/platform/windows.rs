//! Mọi lời gọi Win32 nằm ở đây. Toạ độ luôn là pixel vật lý.

use std::ffi::c_void;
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PxRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl PxRect {
    pub fn right(self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub fn contains(self, (x, y): (i32, i32)) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// Đẩy `self` vào trong `outer`, giữ nguyên kích thước.
    pub fn clamped_into(mut self, outer: Self) -> Self {
        self.x = self.x.min(outer.right() - self.w).max(outer.x);
        self.y = self.y.min(outer.bottom() - self.h).max(outer.y);
        self
    }

    /// Hút vào các cạnh của `outer` nếu cách chưa tới `dist`.
    pub fn snapped_to(mut self, outer: Self, dist: i32) -> Self {
        for (edge, near) in [(outer.x, true), (outer.right(), false)] {
            let gap = if near { self.x } else { self.right() } - edge;
            if gap.abs() < dist {
                self.x -= gap;
            }
        }
        for (edge, near) in [(outer.y, true), (outer.bottom(), false)] {
            let gap = if near { self.y } else { self.bottom() } - edge;
            if gap.abs() < dist {
                self.y -= gap;
            }
        }
        self
    }
}

impl From<RECT> for PxRect {
    fn from(r: RECT) -> Self {
        Self { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// Tên thiết bị, ví dụ `\\.\DISPLAY1`.
    pub id: String,
    pub rect: PxRect,
    pub work: PxRect,
    pub primary: bool,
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

pub enum Press {
    Mouse,
    Escape,
}

/// Nút chuột hoặc phím Esc đang nhấn, hoặc đã nhấn kể từ lần hỏi trước, ở bất kỳ cửa sổ nào.
pub fn take_press() -> Option<Press> {
    // SAFETY: không có tham số con trỏ. Hỏi đủ mọi phím để xóa dấu đã nhấn của từng phím.
    let hit = |keys: &[VIRTUAL_KEY]| {
        keys.iter().fold(false, |any, k| any | (unsafe { GetAsyncKeyState(k.0.into()) } != 0))
    };
    let (mouse, escape) = (hit(&[VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]), hit(&[VK_ESCAPE]));
    if escape { Some(Press::Escape) } else { mouse.then_some(Press::Mouse) }
}

#[derive(Clone, Copy)]
pub struct Window(isize);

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
    pub fn acquire(name: &str) -> Option<Self> {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: chuỗi kết thúc bằng 0; handle được giữ tới khi tiến trình thoát.
        unsafe {
            let Ok(event) = CreateEventW(None, false, false, PCWSTR(name.as_ptr())) else {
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

pub fn report_config_error(message: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    let wide: Vec<u16> = message.encode_utf16().chain([0]).collect();
    // SAFETY: Chuỗi kết thúc bằng NUL và tồn tại đến khi hộp thoại đóng.
    unsafe {
        let _ = MessageBoxW(None, PCWSTR(wide.as_ptr()), w!("TomoWidget"), MB_ICONERROR);
    }
}

/// Ánh xạ tệp vào bộ nhớ thay vì đọc hết: font chữ Á nặng hàng chục MB nhưng chỉ dùng vài trang.
pub fn map_file(path: &std::path::Path) -> Option<memmap2::Mmap> {
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: chỉ dùng cho font hệ thống; Windows không cho cắt ngắn tệp đang được ánh xạ.
    unsafe { memmap2::Mmap::map(&file) }.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const UPPER: PxRect = PxRect { x: 1, y: -1080, w: 1920, h: 1080 };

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
    #[test]
    fn clamps_into_monitor_with_negative_origin() {
        let r = PxRect { x: 1900, y: -40, w: 200, h: 80 }.clamped_into(UPPER);
        assert_eq!((r.x, r.y), (1721, -80));
    }

    #[test]
    fn snaps_only_when_close() {
        let near = PxRect { x: 8, y: -90, w: 200, h: 80 }.snapped_to(UPPER, 14);
        assert_eq!((near.x, near.y), (1, -80));
        let far = PxRect { x: 100, y: -500, w: 200, h: 80 };
        assert_eq!(far.snapped_to(UPPER, 14), far);
    }
}
