# TomoWidget

Bộ widget desktop cho Windows, viết bằng Rust và [egui](https://github.com/emilk/egui). Giao diện dùng tông than chì và trắng ngà, không có màu nhấn chói. Widget có nền bán trong suốt và làm mờ hậu cảnh.

## Chạy

```powershell
cargo run --release
```

File chạy nằm ở `target/release/tomowidget.exe`. Đóng cửa sổ quản lý thì app thu về khay hệ thống, widget vẫn chạy. Muốn thoát hẳn, bấm chuột phải vào biểu tượng khay và chọn **Thoát**.

## Quản lý widget

Góc trên bên phải cửa sổ quản lý có ba nút: thu nhỏ xuống thanh tác vụ, phóng to hoặc khôi phục kích thước, và thu về khay. Bấm đúp vào thanh tiêu đề cũng phóng to hoặc khôi phục. Widget vẫn hiện khi cửa sổ quản lý được thu nhỏ.

Thanh bên luôn hiện mọi widget, chia thành nhóm **Đang hoạt động** và **Đã ẩn**. Bấm vào một mục để đặt tên, đổi giao diện hoặc xóa; gạt công tắc để ẩn hay hiện. Nút **Thêm widget** ở trên cùng mở trang chọn đồng hồ, đếm ngược, đếm giờ, token AI, hạn mức AI hoặc trình phát nhạc. Widget chưa thiết lập xong nằm ở nhóm **Cần thiết lập** và chưa bật được. Tab **Báo thức** nằm ngay dưới nút đó. Nút **Cài đặt** ở góc dưới bên trái chứa ngôn ngữ, công tắc bật báo thức và khởi động cùng Windows. Bánh răng trên widget mở đúng mục đang dùng. Có thể kéo nhiều widget đến cùng một màn hình. Nút **Đặt lại vị trí** đưa mục đã chọn về màn hình chính.

### Báo thức chung

Báo thức hoạt động khi TomoWidget đang chạy, kể cả khi đã ẩn hoặc xóa tất cả đồng hồ. Tất cả đồng hồ dùng chung lịch. Khi đến giờ, ứng dụng lặp âm báo của báo thức đó trong tối đa 5 phút và hiển thị nút tắt và báo lại ngay trong dòng báo thức của các đồng hồ đang hiện, không làm đồng hồ đổi kích thước. Khi không có đồng hồ, ứng dụng không tự mở cửa sổ. Có thể quản lý lịch và âm báo trong tab **Báo thức** ngay cả khi danh sách trống. Tắt **Bật báo thức** trong **Cài đặt** thì tab và nút chuông được ẩn, lịch vẫn giữ nhưng không reo; các lần đã qua trong lúc tắt sẽ không báo bù.

Bấm nút **+** để tạo báo thức, bấm vào một thẻ để sửa hoặc xóa. Chọn giờ bằng bánh xe: kéo, cuộn chuột, bấm vào số, dùng phím mũi tên hoặc gõ số. Bỏ trống các thứ để báo một lần. Lưu một báo thức đang tắt sẽ bật lại nó. Nút chuông dưới mặt đồng hồ mở cùng giao diện này ngay trên widget; bấm lần nữa hoặc nhấn Esc để thu gọn.

Mỗi báo thức chọn được âm và âm lượng riêng, hoặc theo **Âm mặc định**. Bấm vào một âm để chọn và nghe thử tối đa 10 giây. Nút **Tải lên** thêm tệp MP3, WAV, OGG, FLAC hoặc M4A (tối đa 50 MB); ứng dụng giữ bản sao trong thư mục `sounds` cạnh tệp cấu hình, nên tệp gốc có thể xóa hoặc di chuyển. Âm đã tải lên dùng được cho mọi báo thức và đếm ngược. Nếu tệp bị mất, báo thức phát chuông mặc định.

### Bộ đếm

Đếm giờ và đếm ngược là hai loại widget riêng, mỗi loại thêm từ trang **Thêm widget**.

- **Đếm giờ** chỉ hiện chữ số. Di chuột vào widget để thấy nút đặt lại, bắt đầu hoặc tạm dừng, và cài đặt. Trang tùy chỉnh có cùng các nút trong khung xem trước.
- **Đếm ngược** dùng cùng kiểu nút và có thêm thanh tiến trình. Ở trang tùy chỉnh, chọn thời lượng bằng bánh xe hoặc mức có sẵn, hoặc chọn ngày giờ đích. Khi hết giờ, widget chỉ hiện tên; di chuột vào để thấy nút chạy lại, bấm vào tên để tắt và đưa bộ đếm về thời lượng ban đầu. Thêm mục khác để chạy nhiều đếm ngược độc lập.

Trang tùy chỉnh của cả hai có năm **mẫu có sẵn**: Mặc định, Công tơ mét, LCD xe, Đổ nền và Giấy. Giữ Ctrl và lăn chuột trên hàng mẫu để cuộn ngang. Chọn mẫu thay toàn bộ hình thức, nhưng giữ add-on, kích thước, khóa vị trí, âm báo và việc hiện tên hay phần trăm giây. Sau đó chỉnh tiếp từng mục: phông, độ đậm, cỡ, giãn cách và màu chữ số, phần cuối có màu và cỡ riêng, ẩn giờ khi bằng 0, dấu ngăn, vị trí tên, và tiến trình dạng thanh, từng đoạn hoặc đổ nền. Mục **Kiểu đếm** chọn cách hiện thời gian: chữ số, số cuộn như công tơ mét hoặc LCD bảy đoạn. Chọn **Mặc định** để bỏ mọi chỉnh sửa. Mẫu khai báo ở `templates` trong `src/widget/clock/settings.rs`.

### Token AI

Biểu đồ token theo ngày và tổng của **Claude Code**, **Codex** hoặc **Antigravity** trong 7 hoặc 30 ngày. Mỗi widget theo dõi một công cụ; thêm nhiều widget để xem nhiều công cụ. Số liệu cập nhật khoảng 10 giây một lần.

Tổng gồm token vào, ghi cache và ra. Phần đọc lại từ cache thường lớn hơn nhiều lần nên chỉ cộng khi bật **Tính cả token đọc từ cache**.

Token được tính từ tệp có sẵn trên máy. Ứng dụng chỉ đọc, không đọc thông tin đăng nhập và không ghi vào thư mục của các công cụ:

| Công cụ | Nguồn |
|---|---|
| Claude Code | `~/.claude/projects`, hoặc `CLAUDE_CONFIG_DIR` |
| Codex | `~/.codex/sessions` và `archived_sessions`, hoặc `CODEX_HOME` |
| Antigravity | `~/.gemini/antigravity*/conversations` |

- Phần dùng trên máy khác hoặc trên web không được tính. Nếu công cụ đã tự xóa nhật ký cũ thì số 30 ngày sẽ thiếu.
- Định dạng của Antigravity không có tài liệu. Khi một công cụ đổi định dạng, widget báo không đọc được thay vì hiện số 0.

Bộ đọc nằm trong `src/widget/usage/`, mỗi nguồn cài đặt trait `Reader`.

### Hạn mức AI

Phần đã dùng của hạn mức 5 giờ và tuần, vẽ thành hai **vòng tròn** lồng nhau (vòng trong là 5 giờ) hoặc **hai vạch** riêng. Antigravity tính riêng hai nhóm mô hình, Gemini và Claude/GPT, nên có hai cặp. Logo của công cụ nằm giữa vòng, hoặc cạnh tên ở kiểu vạch.

Chọn **Nhiều app** ở mục **Công cụ** để theo dõi nhiều công cụ trong một widget, rồi bấm từng tên ở **App hiển thị** để thêm hoặc bỏ. App nào chưa thiết lập xong thì chưa có trong widget, các app còn lại vẫn hiện. Bỏ hết thì widget không hiện cho tới khi bạn chọn lại ít nhất một app.

Khi chưa có công cụ nào sẵn sàng, widget không hiện trên desktop và công tắc bị khóa. Trang tùy chỉnh liệt kê các bước còn lại, mỗi bước có nút **Chạy** để mở lệnh trong cửa sổ PowerShell riêng, và nút **Sao chép**. Làm xong thì widget tự hiện.

| Công cụ | Cần có | Nguồn |
|---|---|---|
| Claude Code | `claude`, đã đăng nhập | yêu cầu `get_usage`, 5 phút một lần |
| Antigravity | `agy` từ bản 1.5.22, đã đăng nhập | `agy usage --json`, 10 phút một lần |
| Codex | đã dùng ít nhất một lần | nhật ký của lần Codex chạy gần nhất |

CLI tự kết nối tới máy chủ của hãng và không gửi tin nhắn nên không tốn token; TomoWidget không đọc thông tin đăng nhập. `get_usage` còn là thử nghiệm nên bản CLI sau có thể đổi.

Logo nằm ở `assets/logos`, lấy từ ứng dụng chính thức của từng hãng. Nguồn và điều khoản nhãn hiệu ghi trong [assets/logos/README.md](assets/logos/README.md); đọc phần đó trước khi phát hành app.

### Trình phát nhạc

Hiện và điều khiển bài đang phát trong app khác, chẳng hạn Spotify hoặc YouTube trong trình duyệt. Widget dùng bảng media của Windows nên không cần đăng nhập, và không tự phát tệp nhạc.

- **Sóng nhạc** nhảy theo âm thanh thật và cũng là thanh tua: bấm hoặc kéo để đổi chỗ đang phát. Chọn kiểu cột, cột đối xứng, đường sóng hoặc chấm, rồi chỉnh số cột, chiều cao, độ nhạy, độ mượt và màu.
- **Lời bài hát** chạy theo nhạc; bấm vào một câu để tua tới đó. Lời không có mốc thời gian thì cuộn bằng chuột. Nếu lời đi chậm hay nhanh hơn nhạc, chỉnh **Hiện lời sớm hơn**.
- **Màu sóng** tự chọn, hoặc **Theo ảnh bìa** để lấy màu nổi nhất của ảnh.
- **Ảnh bìa** đứng yên, hoặc là đĩa tròn xoay khi nhạc đang phát.
- **Hiển thị** chọn đầy đủ, chỉ sóng hoặc chỉ lời.
- **Nút điều khiển** luôn hiện, hoặc chỉ hiện khi di chuột vào. Ở kiểu chỉ sóng và chỉ lời, nút luôn chỉ hiện khi di chuột.
- Bốn mẫu có sẵn: Mặc định, Gọn, Karaoke và Sóng lớn.

Bài không có lời thì phần lời tự ẩn và khung thu lại. Nếu đang chọn chỉ lời, widget còn một dòng tên bài.

Nút nào app đang phát không hỗ trợ thì bị mờ. Sóng lấy từ toàn bộ âm thanh ra loa, nên tiếng của app khác cũng làm sóng nhảy. Mẫu âm chỉ nằm trong bộ nhớ, và việc thu dừng khi nhạc tạm dừng hoặc widget bị ẩn.

Lời lấy từ [LRCLIB](https://lrclib.net). Khi bật **Hiện lời**, tên bài, ca sĩ, album và thời lượng được gửi tới đó; với YouTube, đó là tiêu đề video và tên kênh. Tắt mục này thì widget không dùng mạng. Lời không được ghi ra đĩa.

Mã nằm trong `src/widget/music/`. Các test `real_session`, `real_sound` và `real_lookup` chạy với dữ liệu thật, cần thêm `--ignored`.

### Add-on

Nhóm **Add-on** nằm ngay dưới hàng mẫu, mỗi ô bật tắt một phần gắn thêm. Add-on đi cùng mẫu nào cũng được và giữ nguyên khi đổi mẫu.

**Tai mèo** gắn đôi tai liền với khung, theo màu nền, độ mờ, viền, màu nhấn và phần đổ nền của mẫu đang dùng. Bật **Mắt nhìn theo chuột** để có thêm đôi mắt nhỏ, nhắm lại khi tạm dừng và cười khi hết giờ. Phần vẽ nằm trong `src/widget/clock/frame.rs`.

**Cô gái anime** là nhân vật sống trên mép khung, chỉnh được kích thước, màu tóc và màu trang phục.

- Chưa chạy thì ngồi trên mép khung, đang đếm thì đi qua lại, tạm dừng thì ngủ.
- Đếm ngược xong, nhân vật nhảy lên gọi bạn. Bấm vào nhân vật để tắt chuông và đưa bộ đếm về thời lượng ban đầu.

Chỗ trống quanh add-on cho bấm xuyên xuống cửa sổ bên dưới. Khi bật add-on, **Làm mờ hậu cảnh** tự tắt vì Windows làm mờ cả cửa sổ. Hình vẽ và chuyển động nằm trong `src/widget/clock/pet.rs`, không dùng tệp ảnh.

### Mặt đồng hồ

Bấm vào một đồng hồ trong thanh bên để chọn mặt cho nó.

- **Tối giản** có phông chữ số, giờ 12/24, màu riêng cho giờ, phút và giây.
- **Kèm ngày** có thêm phông chữ, màu và định dạng cho dòng ngày.
- **Đồng hồ kim** có ba kiểu mặt, màu từng kim, vạch chia, số La Mã và kim giây chạy mượt hoặc từng nhịp.

Các nhóm Hiển thị, Giao diện, Định dạng và Âm báo thay đổi theo loại đồng hồ. Bản xem trước tự thu nhỏ nếu đồng hồ lớn hơn khung.

## Ngôn ngữ

Mặc định là tiếng Việt. Vào **Cài đặt** > **Ngôn ngữ** để chuyển sang English, Español, 简体中文, 한국어 hoặc 日本語; toàn bộ giao diện, ngày tháng, widget và menu khay đổi ngay. Tên bạn tự đặt được giữ nguyên, chỉ tên có sẵn như "Đồng hồ 1" đổi theo ngôn ngữ. Chữ Trung, Hàn và Nhật dùng font có sẵn của Windows (Microsoft YaHei, Malgun Gothic, Yu Gothic).

Bản dịch nằm trong `src/i18n/table.rs`, mỗi dòng một chuỗi, tiếng Việt là khóa. Trong mã, bọc chuỗi mới bằng `t("…")` hoặc `tf("… {}", giá_trị)`; test báo lỗi nếu bảng thiếu chuỗi đó.

## Dùng nhiều màn hình

Kéo widget đến màn hình và vị trí mong muốn. Nếu đã khóa vị trí, hãy tắt khóa trong cài đặt của mục đó. Khi ngắt màn hình, widget chuyển tạm về màn hình chính. Nếu bạn chưa di chuyển widget, kết nối lại màn hình sẽ khôi phục vị trí cũ.

## Cấu hình

Tệp chính nằm tại `%APPDATA%\TomoWidget\config\config.json`. Đặt biến `TOMOWIDGET_CONFIG_DIR` để dùng thư mục khác khi thử nghiệm.

Cấu hình phiên bản 7 lưu từng widget theo mã riêng, đếm giờ và đếm ngược nằm ở hai nhóm. Khi nâng cấp từ phiên bản 5, ứng dụng sao lưu vào `config.v5.json`; mục có dữ liệu ở cả hai chế độ được tách đôi, phần đang không hiển thị nằm trong nhóm **Đã ẩn**. Từ phiên bản 6, lượt hẹn giờ trong **Đếm giờ** được chuyển thành một mục **Đếm ngược**. Khi nâng cấp từ phiên bản 4, ứng dụng sao lưu vào `config.v4.json`, chuyển các bản trên từng màn hình thành các mục độc lập, tách từng đếm ngược và gộp lịch báo thức. Các phiên bản 2 và 3 cũng được sao lưu trước khi chuyển đổi. Nếu tên tệp sao lưu đã tồn tại, ứng dụng thêm số thứ tự.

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
