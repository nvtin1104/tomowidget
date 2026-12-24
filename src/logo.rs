//! Logo TomoWidget: mặt đồng hồ trắng trên ô đen, hai kim đen.
//! `build.rs` cũng dùng tệp này để tạo biểu tượng cho file .exe, nên không phụ thuộc crate nào.
//! Tọa độ tính từ tâm, nửa cạnh ô bằng 1.

pub const CORNER: f32 = 0.44;
pub const DIAL: f32 = 0.68;
/// Nửa bề dày kim.
pub const HAND: f32 = 0.085;
pub const MINUTE: (f32, f32) = (0.0, -0.44);
pub const HOUR: (f32, f32) = (0.30, 0.17);

/// Ảnh RGBA vuông, có khử răng cưa.
pub fn rgba(size: u32) -> Vec<u8> {
    let half = size as f32 / 2.0;
    let cover = |dist: f32| (0.5 - dist * half).clamp(0.0, 1.0);
    let hand = |x: f32, y: f32, (bx, by): (f32, f32)| {
        let k = ((x * bx + y * by) / (bx * bx + by * by)).clamp(0.0, 1.0);
        (x - k * bx).hypot(y - k * by) - HAND
    };
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for row in 0..size {
        for col in 0..size {
            let (x, y) = ((col as f32 + 0.5 - half) / half, (row as f32 + 0.5 - half) / half);
            let (qx, qy) = (x.abs() - 1.0 + CORNER, y.abs() - 1.0 + CORNER);
            let tile = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - CORNER;
            let hands = cover(hand(x, y, MINUTE).min(hand(x, y, HOUR)));
            let light = (cover(x.hypot(y) - DIAL) * (1.0 - hands) * 255.0) as u8;
            out.extend([light, light, light, (cover(tile) * 255.0) as u8]);
        }
    }
    out
}
