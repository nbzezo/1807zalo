Việc: P7 – Hàm gọi API thống nhất (lát đầu: một nhóm endpoint)
Nhánh: claude/confident-allen-fzlh16
Tệp đã đổi:
- src/api_call.rs (mới):
  - `ApiError` gồm NotLoggedIn, Transport, Decrypt, Rejected, Api;
  - `is_auth`, `into_anyhow`;
  - `encoded_get_url`, `encoded_post_url`, `open_envelope`, `has_zero_code`, `classify_send_error`.
- src/session.rs: `call_get`, `call_post` (chỉ ghép các bước có sẵn, không đổi mã hoá).
- src/feed.rs: 4 lời gọi hồ sơ mạng xã hội chuyển sang `call_get`/`call_post`; bỏ đưa phản hồi đã giải mã vào chuỗi lỗi.
- src/lib.rs: đăng ký mô-đun.
Kiểm thử đã thêm: tests/api_call_regressions.rs (10 ca).
- URL giống từng byte với `format!` cũ.
- Mở phong bì có mã hoá; phong bì thô đi thẳng.
- Giải mã hỏng thành lỗi.
- Mã lỗi trong phần đã giải mã; mã hết phiên.
- `Rejected` khác `Api`; giữ `SessionStatus`.
- Quét `feed.rs`.
Kết quả:
- Đỏ trước: P7-red.txt.
- invariants 0 vi phạm; clippy sạch; cargo test 1610 đạt, 0 lỗi, 10 bỏ qua.
- Đột biến (đều làm test đỏ, có một đột biến phải thêm test mới bắt được):
  - `Rejected` thành `Api`;
  - `code != 0` thành `code > 0`;
  - bỏ điều kiện chuỗi `{`;
  - bỏ điều kiện chuỗi rỗng.
- Phản biện subagent: gói tin và mã hoá không đổi. Hai điểm hành vi (giữ `SessionError`; giữ điều kiện `error_code == 0`) đã sửa và có test (P7-thiet-ke.md).
Khác với kế hoạch:
- Chưa làm điểm xử lý hết phiên duy nhất và xô token theo tài khoản, vì đụng `worker.rs` (P8, nhóm A/B).
- Chỉ chuyển 1 nhóm (4/81 lời gọi).
Thay đổi hành vi người dùng thấy được:
- Khi phản hồi hồ sơ không giải mã được, app thử đường dự phòng thay vì hiện hồ sơ trống. Nếu vẫn hỏng thì báo lỗi.
Chưa kiểm được: tải Nhật ký và hồ sơ bạn bè với tài khoản thật (không có phiên Zalo trong cloud).
