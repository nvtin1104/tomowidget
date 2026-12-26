//! Lời gọi hệ điều hành. Mỗi hệ một tệp với cùng các hàm; toạ độ luôn là pixel vật lý.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use self::linux::*;
#[cfg(windows)]
pub use self::windows::*;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// Tên thiết bị, ví dụ `\\.\DISPLAY1` trên Windows hay `DP-1` trên Linux.
    pub id: String,
    pub rect: PxRect,
    pub work: PxRect,
    pub primary: bool,
}

/// Những kiểu chữ app cần. Mỗi hệ điều hành có font riêng cho từng kiểu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    Body,
    Semibold,
    /// Ba kiểu chữ số, gọi theo font của Windows.
    Bahnschrift,
    Segoe,
    Mono,
    /// Chữ có chân; `true` là bản đậm.
    Serif(bool),
    /// Chữ Trung, Hàn, Nhật; `true` là bản đậm.
    Zh(bool),
    Ko(bool),
    Ja(bool),
}

/// Độ đậm của chữ số "segoe".
pub const SEGOE_WEIGHT: f32 = 330.;

pub enum Press {
    Mouse,
    Escape,
}

/// Ánh xạ tệp vào bộ nhớ thay vì đọc hết: font chữ Á nặng hàng chục MB nhưng chỉ dùng vài trang.
pub fn map_file(path: &std::path::Path) -> Option<memmap2::Mmap> {
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: chỉ dùng cho font hệ thống. Windows không cho cắt ngắn tệp đang được ánh xạ, còn
    // trình quản lý gói trên Linux thay tệp mới chứ không sửa tệp cũ.
    unsafe { memmap2::Mmap::map(&file) }.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const UPPER: PxRect = PxRect { x: 1, y: -1080, w: 1920, h: 1080 };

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
