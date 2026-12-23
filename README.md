# TomoWidget

Bộ widget desktop cho Windows, viết bằng Rust và [egui](https://github.com/emilk/egui). Giao diện tối theo phong cách Obsidian Glass: nền đen than bán trong suốt, mờ hậu cảnh, viền mảnh, một màu nhấn.

## Chạy

```powershell
cargo run --release
```

File chạy nằm ở `target/release/tomowidget.exe`. Đóng cửa sổ quản lý thì app thu về khay hệ thống, widget vẫn chạy. Muốn thoát hẳn, bấm chuột phải vào biểu tượng khay và chọn **Thoát**.

## Widget đồng hồ

- Luôn nổi trên cùng, chọn được một hoặc nhiều màn hình. Kéo để di chuyển, vị trí được nhớ riêng cho từng màn hình.
- Rê chuột lên đồng hồ để mở **hẹn giờ**, **báo thức** (lặp theo thứ), **đếm ngược** tới một ngày giờ, và cài đặt.
- Ba kiểu mặt: tối giản, kèm ngày, kim. Đổi được font, kích thước, màu nhấn, độ mờ, 12/24 giờ, âm báo.
- Nếu máy ngủ qua giờ báo: trễ dưới 10 phút thì vẫn kêu khi máy thức dậy, lâu hơn thì hiện "Đã lỡ".

Cửa sổ nổi không đè được game chạy fullscreen độc quyền.

## Cấu hình

Lưu tại `%APPDATA%\TomoWidget\config\config.json`. Đặt biến `TOMOWIDGET_CONFIG_DIR` để dùng thư mục khác khi thử nghiệm.

## Thêm widget mới

Cài đặt trait `Widget` trong `src/widget/`, rồi thêm vào `registry()` ở `src/widget/mod.rs`. Widget khai báo `Manifest` và danh sách `SettingField`; app tự dựng trang cài đặt, cửa sổ kính, việc chọn màn hình và lưu trạng thái.

Hai phần khai báo này là dữ liệu serde thuần, để sau này đọc được từ gói widget cài ngoài. Store và widget do người dùng tự code chưa được làm.

## Kiểm tra

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
```
