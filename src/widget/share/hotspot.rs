//! Máy tính tự phát Wi-Fi, để điện thoại vào thẳng khi không có mạng chung nào.
//!
//! Tên và mật khẩu đặt mới mỗi lần phát. Mạng này chỉ dẫn tới máy tính, không dẫn ra Internet trên
//! Windows, và tắt theo app.

#[cfg(target_os = "linux")]
#[path = "hotspot/linux.rs"]
mod system;
#[cfg(windows)]
#[path = "hotspot/windows.rs"]
mod system;

use super::hub::{Snag, secret};
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

/// Quá chừng này mà chưa phát được thì thôi.
const PATIENCE: Duration = Duration::from_secs(30);
const TURN: Duration = Duration::from_millis(200);

/// Mạng đang phát.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Air {
    pub name: String,
    pub password: String,
}

impl Air {
    pub fn new() -> Self {
        // Chữ trong `secret` không có ký tự nào phải né trong mã QR, và dễ gõ tay.
        Self { name: format!("TomoWidget-{}", secret(4)), password: secret(10) }
    }

    /// Nội dung mã QR mà camera của điện thoại hiểu là lời mời vào Wi-Fi.
    pub fn code(&self) -> String {
        format!("WIFI:T:WPA;S:{};P:{};;", self.name, self.password)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Đã phát. Kèm địa chỉ của máy này trong mạng đó nếu đã biết.
    Open(Option<Ipv4Addr>),
    /// Số máy đang ở trong mạng vừa đổi.
    Inside(usize, Option<Ipv4Addr>),
    Failed(Snag),
}

/// Đang phát. Bỏ nó đi là ngừng.
pub struct Hotspot {
    halt: Arc<AtomicBool>,
}

impl Hotspot {
    /// `tell` được gọi từ luồng khác.
    pub fn start(air: Air, tell: impl Fn(Step) + Send + 'static) -> Self {
        let halt = Arc::new(AtomicBool::new(false));
        let stop = halt.clone();
        std::thread::spawn(move || {
            let end = system::run(&air, &|| stop.load(Relaxed), &tell);
            if let Err(snag) = end
                && !stop.load(Relaxed)
            {
                tell(Step::Failed(snag));
            }
        });
        Self { halt }
    }
}

impl Drop for Hotspot {
    fn drop(&mut self) {
        self.halt.store(true, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_network_has_its_own_name_and_password() {
        let (a, b) = (Air::new(), Air::new());
        assert!(a.name.starts_with("TomoWidget-") && a.name.len() <= 32);
        // WPA2 cần từ 8 tới 63 ký tự.
        assert!((8..=63).contains(&a.password.len()));
        assert_ne!(a.password, b.password);
        let code = a.code();
        assert_eq!(code, format!("WIFI:T:WPA;S:{};P:{};;", a.name, a.password));
        let plain = |text: &str| text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        assert!(plain(&a.name) && plain(&a.password));
    }
}
