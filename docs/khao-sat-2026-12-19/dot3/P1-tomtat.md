Việc: P1 – Chặn `UPDATE` thừa khi ghi lại tin không đổi (D1 bước 1)
Nhánh: claude/confident-allen-fzlh16 (tách từ main sau khi PR #6 đã gộp)
Tệp đã đổi: src/store.rs
- `upsert_message_on_conn`, nhánh `raw_json`:
  - thêm `SELECT` thăm dò tính giá trị sau cùng (giữ logic `backup_wire` và thu hồi);
  - chỉ chạy `UPDATE` (giữ nguyên văn) khi có thay đổi, hoặc khi trigger `clear_inactive_backup_media` cần chạy.
- `same_json_value`: giữ chuỗi `raw_json` đang lưu khi JSON bằng nhau về giá trị.
- Mọi câu SQL trong `upsert_message_on_conn` đi qua `prepare_cached` (`cached_execute`, `cached_query_row`).
- Trigger FTS `messages_fts_au` thêm `WHEN OLD.text IS NOT NEW.text OR OLD.sender_name IS NOT NEW.sender_name`:
  - DB đã có được thay trigger khi mở (`ensure_fts_update_trigger`, trong SAVEPOINT, lỗi chỉ ghi log);
  - không tăng `user_version`, không viết lại dữ liệu.
Kiểm thử đã thêm: tests/redundant_update_regressions.rs (9 ca):
- ghi lại tin không đổi thì 0 dòng đổi;
- sửa và thu hồi vẫn cập nhật dòng và chỉ mục;
- `backup_wire`, thu hồi, tin đã biến mất cho đúng giá trị như cũ;
- dòng gửi đi đã thu hồi vẫn xoá `backup_media`;
- đổi tên người gửi được đánh lại chỉ mục;
- trigger cũ được thay khi mở, mở lần hai không đổi gì;
- cột NULL và trường hợp chỉ đổi `raw_json` (kèm `integrity-check` của FTS5);
- dòng cũ gửi đi có `text` NULL vẫn ghi được (lỗi phản biện tìm ra);
- quét mã: hàm ghi đi qua bộ nhớ đệm câu lệnh.
Kết quả:
- Đỏ trước: P1-red.txt. Riêng ca NULL và ca bộ nhớ đệm được viết sau, mỗi ca đã thấy đỏ trước khi sửa.
- invariants 0 vi phạm; clippy sạch; cargo test 1677 đạt, 0 lỗi (P1-*.txt).
- Số đo (P1-so-do.md): ghi lại 1.000 tin không đổi 164–185 ms → 13,1–13,2 ms; 13.625 → 0 lượt đổi dòng. Trên DB tệp: khoảng 900 ms → 57 ms cho 5.000 tin.
- Đột biến (cả 6 đều làm test đỏ):
  - bỏ `WHEN`;
  - luôn ghi;
  - bỏ nhánh giữ trigger `backup_media`;
  - bỏ bước nâng cấp trigger;
  - bỏ `same_json_value`;
  - bỏ `COALESCE`.
Phản biện độc lập (subagent, 3 lượt):
- Thiết kế: điều kiện viết dạng khẳng định; dùng một hằng chung cho chuỗi `WHEN`; nâng cấp trigger trong SAVEPOINT và chỉ ghi log khi lỗi. Đã làm cả ba.
- Mã lượt 1: không có lỗi chặn; bỏ một dòng `use` thừa.
- Mã lượt 2: một lỗi thật (NULL làm `upsert` báo lỗi), đã sửa và có test. Một điểm nhỏ về khoảng trắng, đã dọn.
- Khoảng hở giữa đọc và ghi khi có kết nối khác ghi xen vào đã có từ trước, không do P1 tạo ra.
Khác với kế hoạch:
- Thêm bộ nhớ đệm câu lệnh, vì đây mới là chi phí chính.
- Không dùng `UPDATE … FROM` vì đo thấy chậm hơn.
Thay đổi hành vi người dùng thấy được: không có, ngoài việc ghi lô tin nhanh hơn.
Chưa kiểm được: số đo trên máy người dùng có DB lớn thật; hướng dẫn đo ở huong-dan-do-tren-may.md.
