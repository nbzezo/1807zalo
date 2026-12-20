# E6 — Trả lời tự động đúng chỗ (A7) (nhánh fix/auto-reply-per-account)

**Xác nhận lỗi** (qua mã, không chạy thật được vì cần tài khoản Zalo thật):
- Trong `worker.rs`, khối trả lời tự động của lượt poll HTTP nằm **ngoài** điều kiện `is_fresh`. Nó duyệt **mọi** tin đến trong `temp_threads`, không khử trùng.
  - Hệ quả 1: mỗi lượt poll (vài giây một lần) lại trả lời mọi tin khớp từ khóa.
  - Hệ quả 2: hai tài khoản cùng bật trả lời tự động sẽ đối đáp nhau không dừng.
- Socket không gọi trả lời tự động, nên hành vi khác nhau tùy đường tin đến.
- Quy tắc nằm trong một tệp dùng chung cho mọi tài khoản.

**Thiết kế.**
- `auto_reply.rs`, kiểu `ReplyGate::decide` (hàm thuần):
  - Mỗi (tài khoản, msg_id) chỉ được xét một lần, với bộ nhớ tối đa 4096 mục.
  - Tin cũ hơn thời điểm thấy tài khoản lần đầu trừ 30 giây là lịch sử, không trả lời.
  - Nghỉ 60 giây giữa hai lần trả lời trong cùng hội thoại.
  - Mỗi tài khoản tối đa 6 lần trả lời trong cửa sổ trượt 1 phút.
  - Không trả lời tin trùng chữ với chính câu trả lời của mình (bot phản chiếu).
- Một điểm móc chung `auto_reply_incoming(origin, threads)` cho cả socket lẫn poll.
  - Câu trả lời đi qua `WorkerCmd::SendMessage`, nên sau khi gộp sẽ đi qua hàng đợi E5.
  - Bỏ qua khi đang chuyển tài khoản.
- Quy tắc theo từng tài khoản: `accounts/<uin>/autoreply_rules.json`.
  - Tài khoản chưa có tệp riêng thì được chép từ tệp chung cũ một lần, để không mất cấu hình đã có.
  - API/MCP và giao diện đọc và ghi theo tài khoản đang dùng.

**Kiểm thử** (`tests/auto_reply_regressions.rs`):
- Cùng ID chỉ trả lời một lần, qua nhiều lượt poll.
- Lịch sử không được trả lời.
- Hai bot không đối đáp được.
- Trần mỗi phút.
- Tin gửi đi và tin không khớp đều bị bỏ qua.
- Đường dẫn quy tắc theo tài khoản.
- Quét mã: hai điểm gọi, không còn bộ so khớp thứ hai.

## Bản 2 sau phản biện

- #2 Chỉ chép quy tắc chung khi tệp riêng **chưa có** (`NotFound`). Tệp riêng hỏng hoặc không đọc được thì không có quy tắc (tắt trả lời tự động), không ghi đè, không chép. Bản chép được tạo kiểu "chỉ tạo nếu chưa có" (ghi tạm rồi `hard_link`); nếu bên khác đã tạo trước thì đọc lại tệp của bên đó. Hàm theo đường dẫn: `load_rules_at` / `save_rules_at`.
- #3 Lệnh riêng `WorkerCmd::SendAutoReply`: luôn gửi tin chữ thuần (cùng gói tin như trước), không dò liên kết, không lấy thông tin trang, không thành thẻ liên kết.
- #5 Khử trùng theo ID máy chủ (`chat::server_message_id`, nay `pub`): bản socket (`globalMsgId` + `cliMsgId`) và bản HTTP (`msgId`) của cùng tin có cùng khóa. Tin không có ID máy chủ thì không trả lời (thận trọng).
- #6 Loại tin lịch sử trước khi ghi ID vào bộ nhớ khử trùng, nên lịch sử không đẩy ID đã trả lời ra khỏi bộ nhớ.
- #7 Thời gian chuẩn hóa bằng `clock::normalize_ts_ms` (giây hoặc mili giây); thiếu thời gian thì coi là lịch sử.
- #9 Trả lời tự động lỗi chỉ ghi nhật ký, không phát `SendFailed`, nên không chép chữ vào ô soạn hay bản nháp; khi đổi tài khoản thì bỏ, không báo lỗi.
- #12 `Incoming` bỏ `Debug` (chứa nội dung tin).
- Khóa cổng được nhả trước khi ghi nhật ký và xếp lệnh gửi.
- Clippy: phép kiểm hằng chuyển thành `const _: () = assert!(...)`.
- Chưa làm (để sau): #1, #4, #8, #10.
- Test thêm: khóa chung cho bản socket/HTTP (qua bộ phân tích thật), hai tin khác ID máy chủ cùng `cliMsgId`, tin không có ID máy chủ, giây/mili giây/thiếu thời gian/biên ân hạn, lịch sử không đẩy ID ra, di chuyển tệp khi chưa có / tệp riêng thắng / tệp hỏng / không đọc được.
