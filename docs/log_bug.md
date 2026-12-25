# Lỗi của bản egui cần sửa sau

Các lỗi có sẵn của bản egui, phát hiện trong lúc chuyển giao diện sang GPUI. Chưa sửa mục nào; để dành tới khi xong kế hoạch chuyển đổi. Sửa xong thì đánh dấu mục đó.

Tệp ở cột vị trí tính theo ngày ghi; số dòng có thể đổi, nên tìm theo chữ trên màn hình hoặc tên hàm.

- [ ] **"Báo xấu" không gửi gì** (ghi 25/12/2026, S4.3)
  - Hiện tượng: bấm "Báo xấu" ở menu chuột phải hoặc khung thông tin hội thoại thì hiện "Đã gửi báo xấu … tới hệ thống Zalo", nhưng ứng dụng không gửi yêu cầu nào.
  - Vị trí: `ThreadCtxAction::ReportConv` và mục "Báo xấu" của khung thông tin trong `src/gui/workspace.rs`.
  - Hướng sửa: gửi báo xấu thật, hoặc bỏ mục này. Người dùng chọn.
- [ ] **Nút "Xem lịch sử đã lưu" gần như không hiện khi mở máy** (ghi 25/12/2026, S4.3)
  - Hiện tượng: mở ứng dụng với phiên đã hết hạn thì chỉ thấy màn hình đăng nhập, không có nút.
  - Nguyên nhân: lệnh xin mã QR chạy cùng lúc đổi lượt tài khoản, nên danh sách đã lưu (`StartupThreadsLoaded`) bị coi là cũ và bị bỏ.
  - Vị trí: `check_events` trong `src/gui.rs`, `request_qr_login` trong `src/app_core/worker.rs`.
  - Hướng sửa: giữ danh sách của tài khoản vừa hết hạn dù lượt đã đổi, như `Shell::stored_list` trong `src/gpui_ui/shell.rs`.
- [ ] **Ô "Mật khẩu mở khoá" bị kéo cao hết màn hình khoá** (S3.2)
  - Vị trí: `src/gui/app_lock_ui.rs`.
- [ ] **Dòng báo lỗi và nút "Dùng mã QR khác" đè lên khung mã QR** khi mã hết hạn, lỗi hoặc đã quét (S3.2)
  - Vị trí: màn hình đăng nhập trong `src/gui.rs`.
- [ ] **Chữ trên thẻ "Tìm Zalo qua SĐT" chạy xuống dưới nút** (S4.2)
  - Vị trí: `src/gui/workspace.rs`.
- [ ] **Xem lịch sử của tài khoản đã hết hạn thì không tải được tin cũ hơn** (ghi 25/12/2026, S5.2)
  - Hiện tượng: chỉ đọc được khoảng 20 tin mới nhất của mỗi hội thoại; "Tải thêm tin nhắn cũ" đứng mãi ở "Đang tải tin nhắn cũ…". Phát hiện khi đọc mã, chưa thử trên máy.
  - Nguyên nhân: xin mã QR đã đăng xuất phiên cũ, nên `load_group_history` kết thúc mà không báo gì về giao diện.
  - Vị trí: `load_group_history` trong `src/app_core/worker.rs`.
  - Hướng sửa: đọc tin trên máy theo tài khoản đang xem, như `ask_older` trong `src/gpui_ui/views/chat.rs`.
- [ ] **Dòng giờ dài tràn ra ngoài bong bóng ngắn khi cửa sổ hẹp** (ghi 25/12/2026, S5.3)
  - Hiện tượng: tin mình gửi có chữ ngắn và dòng "giờ · Đã nhận · (đã sửa)" thì phần giờ nằm ngoài bong bóng, bong bóng lệch ra mép phải. Thấy ở cửa sổ rộng 620.
  - Vị trí: phần tính chiều rộng bong bóng trong `src/gui/messages.rs`.
  - Hướng sửa: bong bóng rộng ít nhất bằng dòng giờ, như `message_bubble` trong `src/gpui_ui/views/message_row.rs`.
- [ ] **Khối code mất thụt đầu dòng khi dòng dài phải xuống dòng** (ghi 25/12/2026, S5.3)
  - Hiện tượng: dòng code có thụt đầu dòng bị đẩy hẳn xuống dòng dưới, để lại một dòng trống ở trên.
  - Vị trí: phần vẽ khối code trong `src/gui/messages.rs`.
- [ ] **Chữ đậm trong tin nhắn không thật sự đậm** (ghi 25/12/2026, S5.3)
  - Hiện tượng: `**chữ**` chỉ đổi sang màu trắng (hoặc màu chữ chính ở nền sáng) và to hơn 0,4 điểm. GPUI đang làm giống vậy.
  - Vị trí: `InlineMdRun::Bold` trong `src/gui/messages.rs`.
