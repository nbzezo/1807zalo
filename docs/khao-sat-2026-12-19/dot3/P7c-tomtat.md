Việc: P7 đợt 3 – nhóm cài đặt hội thoại qua lời gọi chung
Nhánh: claude/confident-allen-fzlh16
Tệp đã đổi:
- src/api_call.rs: thêm `encoded_get_path`, `encoded_post_path` (đường dẫn kèm tham số, không có host) cho endpoint có dự phòng.
- src/session.rs: thêm `call_get_payload_at`, `call_post_payload_at`. Hai hàm này đi qua `get_endpoint` / `post_endpoint_form`, nên giữ nguyên cơ chế thử host dự phòng; sau đó dùng `open_payload`.
- src/chat.rs: 11 lời gọi dùng lời gọi chung:
  - ghim (`pinconvers/updatev2`), đánh dấu chưa đọc, ẩn hội thoại;
  - xoá hội thoại (2 nhánh nhóm/cá nhân), rời nhóm;
  - tắt thông báo (`setmute`, `getmute`, qua `profile`);
  - danh sách lưu trữ (`archivedchat/list`, `archivedchat/update`, qua `label`);
  - trạng thái lưu trữ (`setting/update`, qua `wpa_chat`).
  - Host truyền nguyên như mã cũ, không bỏ `/` cuối. Mã kiểm lỗi riêng của từng hàm giữ nguyên.
Kiểm thử đã thêm: tests/api_call_conversation_regressions.rs (2 ca):
- đường dẫn có dự phòng giống từng byte với chuỗi `format!` cũ;
- quét 10 hàm: không còn `maybe_decrypt(` / `encoded_params(`, có đúng lời gọi chung, nhánh xoá có 2 lời gọi.
Kết quả:
- Đỏ trước: P7c-red.txt.
- invariants 0 vi phạm; clippy sạch; cargo test 1620 đạt, 0 lỗi (P7c-*.txt).
- Số chỗ tự giải mã ngoài session.rs: 78 → 67. Số chỗ tự mã hoá tham số: 70 → 59.
- Đột biến: `encoded_post_path` dựng chuỗi tay thiếu `&` làm test đỏ.
Phản biện độc lập (subagent):
- Gói tin giống từng byte cho cả 11 lời gọi; nhãn endpoint và chuỗi đường dẫn đưa vào cơ chế dự phòng không đổi.
- Lỗi mạng, mã khác 0 ở phong bì thô, mã trong phần giải mã, thành công: không đổi.
- Không lộ dữ liệu mới. Dòng `eprintln` in một phần bản rõ khi không phải JSON đã bỏ.
- Thay đổi duy nhất vẫn là "giải mã hỏng thành lỗi", giống đợt 1–2:
  - tắt thông báo báo "thất bại" thay vì im lặng coi là được;
  - xoá hội thoại gửi `ThreadServerDeleteFailed`;
  - rời nhóm báo thất bại;
  - danh sách lưu trữ trả lỗi thay vì danh sách rỗng;
  - ghim, chưa đọc, ẩn: kết quả vốn bị bỏ qua, không thấy khác.
- Ghi nhận nhỏ: hai dòng trong session.rs dài hơn 100 cột. CI không chạy `cargo fmt --check`, nên để nguyên.
Khác với kế hoạch: Còn 59 chỗ chưa chuyển.
