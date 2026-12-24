# TomoWidget

Bộ widget desktop cho Windows, viết bằng Rust và [egui](https://github.com/emilk/egui). Giao diện dùng tông than chì và trắng ngà, không có màu nhấn chói. Widget có nền bán trong suốt và làm mờ hậu cảnh.

## Chạy

```powershell
cargo run --release
```

File chạy nằm ở `target/release/tomowidget.exe`. Đóng cửa sổ quản lý thì app thu về khay hệ thống, widget vẫn chạy. Muốn thoát hẳn, bấm chuột phải vào biểu tượng khay và chọn **Thoát**.

## Quản lý widget

Thanh bên luôn hiện mọi widget, chia thành nhóm **Đang hoạt động** và **Đã ẩn**. Bấm vào một mục để đặt tên, đổi giao diện hoặc xóa; gạt công tắc để ẩn hay hiện. Nút **Thêm widget** ở trên cùng mở trang chọn đồng hồ, đếm ngược hoặc đếm giờ. Tab **Báo thức** nằm ngay dưới nút đó. Nút **Cài đặt** ở góc dưới bên trái chứa công tắc bật báo thức và khởi động cùng Windows. Bánh răng trên widget mở đúng mục đang dùng. Có thể kéo nhiều widget đến cùng một màn hình. Nút **Đặt lại vị trí** đưa mục đã chọn về màn hình chính.

### Báo thức chung

Báo thức hoạt động khi TomoWidget đang chạy, kể cả khi đã ẩn hoặc xóa tất cả đồng hồ. Tất cả đồng hồ dùng chung lịch và âm báo. Khi đến giờ, ứng dụng phát âm báo một lần theo cài đặt và hiển thị nút tắt hoặc báo lại trên các đồng hồ đang hiện. Khi không có đồng hồ, ứng dụng không tự mở cửa sổ. Có thể quản lý lịch và âm báo trong tab **Báo thức** ngay cả khi danh sách trống. Tắt **Bật báo thức** trong **Cài đặt** thì tab và nút chuông được ẩn, lịch vẫn giữ nhưng không reo; các lần đã qua trong lúc tắt sẽ không báo bù.

Bấm nút chuông dưới mặt đồng hồ để quản lý lịch ngay trên widget. Nhập giờ, phút và tên, chọn các thứ muốn lặp rồi bấm **Thêm**. Bỏ trống các thứ để báo một lần. Bấm chuông lần nữa hoặc nhấn Esc để thu gọn.

### Bộ đếm

Mỗi mục có hai chế độ. Đổi chế độ ở đầu trang cài đặt của mục hoặc bằng biểu tượng cạnh bánh răng. Bộ đếm hiện tại tạm dừng để bạn tiếp tục sau.

- **Đếm giờ** có bấm giờ và hẹn giờ theo thời lượng.
- **Đếm ngược** nhận thời lượng hoặc ngày giờ đích. Đặt nhãn và bấm **Bắt đầu** để tự hiện widget, hoặc lưu thời lượng vào hàng chờ. Khi hết giờ, chọn **Bắt đầu lại** hoặc **Tắt**. Thêm mục khác để chạy nhiều đếm ngược độc lập.

### Mặt đồng hồ

Bấm vào một đồng hồ trong thanh bên để chọn mặt cho nó.

- **Tối giản** có phông chữ số, giờ 12/24, màu riêng cho giờ, phút và giây.
- **Kèm ngày** có thêm phông chữ, màu và định dạng cho dòng ngày.
- **Đồng hồ kim** có ba kiểu mặt, màu từng kim, vạch chia, số La Mã và kim giây chạy mượt hoặc từng nhịp.

Các nhóm Hiển thị, Giao diện, Định dạng và Âm báo thay đổi theo loại đồng hồ. Bản xem trước tự thu nhỏ nếu đồng hồ lớn hơn khung.

## Dùng nhiều màn hình

Kéo widget đến màn hình và vị trí mong muốn. Nếu đã khóa vị trí, hãy tắt khóa trong cài đặt của mục đó. Khi ngắt màn hình, widget chuyển tạm về màn hình chính. Nếu bạn chưa di chuyển widget, kết nối lại màn hình sẽ khôi phục vị trí cũ.

## Cấu hình

Tệp chính nằm tại `%APPDATA%\TomoWidget\config\config.json`. Đặt biến `TOMOWIDGET_CONFIG_DIR` để dùng thư mục khác khi thử nghiệm.

Cấu hình phiên bản 5 lưu từng widget theo mã riêng. Khi nâng cấp từ phiên bản 4, ứng dụng sao lưu vào `config.v4.json`, chuyển các bản trên từng màn hình thành các mục độc lập, tách từng đếm ngược và gộp lịch báo thức. Các phiên bản 2 và 3 cũng được sao lưu trước khi chuyển đổi. Nếu tên tệp sao lưu đã tồn tại, ứng dụng thêm số thứ tự.

## Thêm widget mới

Cài đặt trait `Widget` (gồm `spawn` để tạo trạng thái độc lập cho mỗi màn hình) trong `src/widget/`, rồi thêm vào `registry()` ở `src/widget/mod.rs`. Widget khai báo `Manifest` và danh sách `SettingField`; app tự dựng trang cài đặt, cửa sổ kính, việc chọn màn hình và lưu trạng thái.

Hai phần khai báo này là dữ liệu serde thuần, để sau này đọc được từ gói widget cài ngoài. Store và widget do người dùng tự code chưa được làm.

## Logo

Hình logo được định nghĩa trong `src/logo.rs`. Biểu tượng của file `.exe`, cửa sổ, khay hệ thống và thanh tiêu đề đều dựng từ đó, nên chỉ cần sửa một chỗ. `build.rs` tạo tệp `.ico` và gắn vào `.exe` khi build.

## Kiểm tra

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
```
