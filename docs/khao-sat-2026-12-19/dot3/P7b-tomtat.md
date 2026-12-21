Việc: P7 đợt 2 – nhóm kết bạn qua lời gọi chung; lỗi mạng giữ nguyên nguyên nhân
Nhánh: claude/confident-allen-fzlh16
Tệp đã đổi:
- src/api_call.rs:
  - `ApiError::Transport` giữ nguyên lỗi gốc của `send` (`SendFailure`, bọc `Arc<anyhow::Error>`); `into_anyhow` trả lại đúng lỗi đó;
  - tách `open_payload` (chỉ giải mã) khỏi `open_envelope` (giải mã + kiểm mã);
  - thêm `api_host` (host cấu hình hoặc host dự phòng, bỏ `/` cuối);
  - `classify_send_error` nhận lỗi theo giá trị.
- src/session.rs: `call_get_payload`, `call_post_payload`. Lỗi mã hoá và lỗi gửi trả về y nguyên; chỉ lỗi giải mã là lỗi mới (`ApiError::Decrypt`).
- src/chat.rs: 7 hàm kết bạn (`reqstatus`, `lastOnline`, `sendreq`, `accept`, `undo`, `reject`, `profile/get`) dùng lời gọi chung. Phần xử lý mã lỗi và câu thông báo riêng của từng hàm giữ nguyên.
Kiểm thử đã thêm:
- tests/api_call_friend_regressions.rs (4 ca):
  - lỗi mạng giữ nguyên nguyên nhân;
  - host dự phòng và bỏ `/`;
  - `open_payload` để mã lỗi cho người gọi và coi giải mã hỏng là lỗi;
  - quét 7 hàm.
- tests/api_call_regressions.rs:
  - đổi cách gọi `classify_send_error(x)`;
  - một kỳ vọng đổi có chủ đích: `into_anyhow` của lỗi mạng nay trả đúng lỗi gốc, không còn chuỗi "lỗi kết nối: …".
Kết quả:
- Đỏ trước: P7b-red.txt.
- invariants 0 vi phạm; clippy sạch; cargo test 1618 đạt, 0 lỗi, 10 bỏ qua (P7b-*.txt).
- Số chỗ tự giải mã ngoài session.rs: 85 → 78. Số chỗ tự mã hoá tham số: 77 → 70.
- Đột biến (đều làm test đỏ, một đột biến phải thêm test mới bắt được):
  - bỏ việc bỏ `/` cuối;
  - `into_anyhow` dựng lỗi mới thay vì trả lỗi gốc;
  - `open_payload` tự kiểm mã ở phong bì thô.
Phản biện độc lập (subagent):
- Gói tin giống từng byte với mọi giá trị host (rỗng, có hoặc không có `/`).
- Lỗi mạng, phong bì thô có mã khác 0, mã trong phần giải mã, và thành công: hành vi và câu lỗi không đổi.
- Không lộ dữ liệu mới.
- **Thay đổi duy nhất:** phản hồi không giải mã được nay là lỗi. Trước đây hàm trả phong bì ngoài (`error_code` 0) và người gọi coi là thành công.
  - Với gửi/đồng ý kết bạn: trước báo "thành công", nay báo lỗi.
  - Với undo/reject: không hiện câu báo thành công.
  - Với trạng thái online: hiện "không rõ".
  - **Giữ thay đổi này** vì đúng yêu cầu "giải mã thất bại là lỗi" của P7 và nhất quán với đợt 1. Giải mã chỉ hỏng khi khoá phiên sai; khi đó yêu cầu cũng mã hoá sai nên máy chủ không thực hiện, và báo "thành công" như cũ mới là sai.
- Ghi nhận ngoài phạm vi: lỗi `resp.text()` trong `send` (đã có từ trước) có thể mang URL đầy đủ (gồm `params` đã mã hoá) vào chuỗi lỗi. Đề xuất cắt URL ở đó trong một việc riêng.
Khác với kế hoạch:
- Chưa làm điểm xử lý hết phiên duy nhất và xô token (đụng `worker.rs`, P8).
- Đã chuyển 11 trên 81 lời gọi.
Thay đổi hành vi người dùng thấy được: chỉ trường hợp giải mã hỏng nêu trên.
Chưa kiểm được: kết bạn và tìm theo số điện thoại với tài khoản thật.
