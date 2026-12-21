# Việc 5 — dấu "phiên hết hạn" bền qua khởi động lại

Lỗi: khi máy chủ từ chối phiên, worker ghi `expired_at` vào session.json (bỏ qua lỗi) và vào
`accounts/<uin>.json`; nếu ghi snapshot hỏng thì chỉ nhớ trong RAM (`UNMARKED_EXPIRY`). Khởi động
lại: session.json chưa có dấu → GUI coi là đăng nhập được, rồi `save_current_account_snapshot`
chép bản chưa dấu đè lên snapshot (kể cả khi snapshot đã có dấu) → dấu mất hẳn.

Bất biến: tệp `accounts/<uin>.expired` (chỉ chứa số giây expired_at, không bí mật) tồn tại khi
thông tin đăng nhập mới nhất của uin đã bị từ chối và chưa có lần đăng nhập mới thay thế.

- Ghi: mọi lần hết hạn (`record_expiry_in`) ghi tệp đánh dấu trước, rồi đánh dấu snapshot.
- Xoá: chỉ khi đăng nhập mới thành công cho uin đó (`clear_expiry_after_login`: install_login
  của GUI, nhánh `logged_in_now` của TUI). Lưu snapshot không xoá tệp đánh dấu.
- Lưu snapshot khi còn tệp đánh dấu: đóng dấu lại `expired_at` vào snapshot vừa chép.
- Đổi tài khoản: `retry_unmarked_expiry_in` đọc cả tệp đánh dấu.
- Khởi động (`main.rs`): sau khi nạp session.json, nếu uin có tệp đánh dấu mà phiên chưa có dấu
  → đặt `expired_at` từ tệp, thử ghi lại session.json (báo lỗi tiếng Việt nếu hỏng).
