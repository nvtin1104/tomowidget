//! Vẽ logo thành các tệp PNG cho gói cài đặt Linux: `cargo run --example icon -- <thư mục>`.
//! Tên tệp là cạnh ảnh, ví dụ `48.png`.

#[path = "../src/logo.rs"]
#[allow(dead_code)]
mod logo;

fn main() {
    let folder = std::path::PathBuf::from(std::env::args_os().nth(1).expect("thiếu thư mục"));
    std::fs::create_dir_all(&folder).unwrap();
    for size in [16, 24, 32, 48, 64, 128, 256, 512] {
        let picture = image::RgbaImage::from_raw(size, size, logo::rgba(size)).unwrap();
        picture.save(folder.join(format!("{size}.png"))).unwrap();
    }
}
