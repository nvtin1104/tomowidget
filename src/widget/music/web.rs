//! Tải qua HTTPS, chỉ đủ cho lời bài hát, ảnh bìa và vài câu hỏi ngắn của phần chia sẻ file.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use self::linux::Client;
#[cfg(windows)]
pub use self::windows::Client;

/// LRCLIB yêu cầu ứng dụng tự xưng tên.
const AGENT: &str = concat!("TomoWidget/", env!("CARGO_PKG_VERSION"));

/// Mã trạng thái, số giây máy chủ bảo phải đợi và nội dung.
type Reply = (i32, Option<u64>, String);
