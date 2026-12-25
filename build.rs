//! Gắn logo vào file .exe để Explorer, taskbar và Start hiển thị đúng biểu tượng.

#[path = "src/logo.rs"]
#[allow(dead_code)]
mod logo;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/logo.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let path = std::path::Path::new(&std::env::var_os("OUT_DIR").unwrap()).join("logo.ico");
    std::fs::write(&path, ico(&[16, 20, 24, 32, 40, 48, 64, 128, 256])).unwrap();
    winresource::WindowsResource::new()
        .set_icon(path.to_str().unwrap())
        .set("ProductName", "TomoWidget")
        .set("LegalCopyright", "Copyright © 2026 nvtin1104. All rights reserved.")
        .compile()
        .unwrap();
}

/// Tệp ICO gồm các ảnh BMP 32 bit.
fn ico(sizes: &[u32]) -> Vec<u8> {
    let mut head = vec![0, 0, 1, 0];
    head.extend((sizes.len() as u16).to_le_bytes());
    let mut body = Vec::new();
    for &size in sizes {
        let start = body.len();
        // BITMAPINFOHEADER, chiều cao gồm cả mặt nạ 1 bit.
        for v in [40, size, size * 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
            body.extend(v.to_le_bytes());
        }
        for row in logo::rgba(size).chunks_exact(size as usize * 4).rev() {
            for px in row.as_chunks::<4>().0 {
                body.extend([px[2], px[1], px[0], px[3]]);
            }
        }
        // Mặt nạ để trống: độ trong đã nằm ở kênh alpha.
        body.resize(body.len() + (size.div_ceil(32) * 4 * size) as usize, 0);
        head.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]); // 256 ghi là 0
        head.extend(((body.len() - start) as u32).to_le_bytes());
        head.extend(((6 + 16 * sizes.len() + start) as u32).to_le_bytes());
    }
    head.extend(body);
    head
}
