# P1 – Chặn `UPDATE` thừa khi ghi lại tin không đổi (thiết kế)

## Vấn đề (đã đo)

Mỗi lần ghi theo lô (`PersistBatch`), mọi tin trong lô đều đi qua `upsert_message`. Tin đã có thì `INSERT OR IGNORE` bỏ qua, rồi nhánh `raw_json` không rỗng luôn chạy `UPDATE messages SET raw_json, msg_type, text`, kể cả khi giá trị không đổi.

Vì cột `text` có trong `SET`, trigger `messages_fts_au` (`AFTER UPDATE OF text, sender_name`) chạy mỗi lần: xoá rồi chèn lại dòng FTS5.

Số đo trên nhánh hiện tại (release, `P1-truoc.txt`): ghi lại 1.000 tin không đổi mất 164–185 ms và tạo **13.625** lượt đổi dòng (`total_changes`).

## Thiết kế

### 1. Nhánh `raw_json` của `upsert_message_on_conn`

- Viết lại thành `UPDATE … FROM (SELECT <ba biểu thức cũ> FROM messages WHERE …) AS n`.
  - Ba biểu thức `CASE` giữ **nguyên văn**, gồm `backup_wire`, `msg_type`, các trường hợp thu hồi.
  - Chỉ cột nguồn đổi sang bí danh `cur.`.
- Thêm điều kiện `WHERE`: chỉ ghi khi `raw_json IS NOT n.raw_json OR msg_type IS NOT n.msg_type OR text IS NOT n.text`.
  - Như vậy giá trị so sánh là **giá trị sau cùng**, tức sau logic `backup_wire` và thu hồi. Kế hoạch yêu cầu đúng điều này.
- **Giữ tác dụng phụ của trigger `clear_inactive_backup_media`.** Trigger này (`AFTER UPDATE OF raw_json, msg_type, text`) xoá `backup_media` khi dòng mới ở trạng thái đã biến mất hoặc đã thu hồi. Trước đây ghi lại một dòng không đổi ở trạng thái đó vẫn kích hoạt nó.
  - Vì vậy điều kiện bỏ qua loại trừ đúng điều kiện `WHEN` của trigger: dòng nào thoả điều kiện đó thì vẫn ghi như cũ.
  - Không suy đoán xem `backup_media` có thể được thêm lại sau hay không.
- Mệnh đề `raw_json NOT LIKE '%"vanished":true%'` giữ nguyên.

### 2. Trigger FTS `messages_fts_au`

- Thêm `WHEN OLD.text IS NOT NEW.text OR OLD.sender_name IS NOT NEW.sender_name`.
  - Nội dung FTS chỉ phụ thuộc hai cột này, còn `rowid` không đổi trong `UPDATE OF text, sender_name`. Vậy bỏ qua khi cả hai bằng nhau không làm chỉ mục sai.
- Điều kiện này lo cho các nhánh còn lại (thu hồi `[Đã thu hồi]`, `ELSE text`, cập nhật `sender_name`) mà không phải sửa từng câu SQL.

### 3. Nâng cấp DB đã có

- `ensure_fts_schema` thoát sớm khi đã có bảng FTS.
- Thêm bước `ensure_fts_update_trigger`, chạy mỗi lần mở:
  - nếu `sqlite_master.sql` của `messages_fts_au` chưa có điều kiện `WHEN` mới, thì trong `SAVEPOINT`: `DROP TRIGGER IF EXISTS` rồi tạo lại;
  - nếu không có trigger nào, không tạo, vì bảng FTS thiếu trigger là trạng thái `rebuild` / hỏng do nơi khác xử lý.
- **Không tăng `user_version`.**
  - Bộ FTS cố ý nằm ngoài thang (chú thích của `ensure_fts_schema`).
  - Nhóm A/B vừa đưa A1 lên `main` mà cũng không tăng số. Tăng số ở đây sẽ giành số của P3.
  - Ứng dụng bản cũ mở DB đã nâng cấp vẫn chạy được: trigger có `WHEN` là SQL hợp lệ với mọi bản SQLite đi kèm.
- Không viết lại dữ liệu nào, nên không cần sao lưu.

## Không làm

- Nhánh tin tự xoá (tombstone) và nhánh thu hồi đến (`chat.undo`): ít gặp, và chúng là chỗ kích hoạt `clear_inactive_backup_media` có chủ đích. Giữ nguyên.
- P2 (ghi theo tin "bẩn"): việc riêng.

## Tự phản biện

- `UPDATE … FROM` cần SQLite ≥ 3.33. `rusqlite` dùng bản `bundled` mới hơn nhiều. Test sẽ chạy thật nên lỗi cú pháp lộ ra ngay.
- Rủi ro lớn nhất là chép ba biểu thức sai một ký tự. Giảm rủi ro bằng test so dòng: ghi vào DB cũ và DB mới cùng một chuỗi tin (thường, `backup_wire`, thu hồi các kiểu, `chat.text` trên `backup_wire`), rồi so `raw_json`, `msg_type`, `text` từng dòng với kết quả mong đợi tính sẵn.
- `IS NOT` thay cho `!=` để xử lý `NULL` đúng.
- Giá trị trả về `Ok(rows > 0)` lấy từ `INSERT`, không đổi.

## Test (viết trước, phải đỏ)

- Ghi lại 1.000 tin không đổi: `total_changes` tăng 0.
- Cập nhật `sender_name` hoặc thu hồi vẫn cập nhật FTS: tìm được theo từ mới, không còn theo từ cũ.
- Ghi lại một dòng đã thu hồi (gửi đi) vẫn xoá `backup_media`.
- DB có trigger cũ (không `WHEN`), khi mở lại sẽ được thay; mở lần hai không đổi gì.
- Các biến thể `backup_wire` và thu hồi cho đúng giá trị như trước.

## Sau khi làm: thay đổi so với thiết kế

- **Bỏ `UPDATE … FROM`.** Đo thấy chậm gấp đôi: SQLite dựng phép nối vào bảng tạm. Thay bằng một `SELECT` thăm dò, dùng đúng ba biểu thức `CASE`, trả về "có cần ghi không". Câu `UPDATE` cũ giữ **nguyên văn**, chỉ chạy khi cần.
- **Thêm `same_json_value`.** `merge_raw_json_preserving_oa_card` viết lại JSON với khoá đã sắp xếp, nên payload không đổi vẫn khác chuỗi đang lưu. Khi hai bên bằng nhau về giá trị JSON, giữ chuỗi đang lưu.
- **Thêm bộ nhớ đệm câu lệnh (`prepare_cached`) cho cả hàm `upsert_message_on_conn`.** Đo cho thấy chi phí chính là biên dịch lại SQL mỗi lần gọi, không phải lần ghi thừa. Kế hoạch không nêu việc này, nhưng nó phục vụ đúng mục tiêu đã đo của P1. Nội dung SQL không đổi.
- **Thăm dò bọc `COALESCE(…, 0)`.** Phản biện lần hai chỉ ra: dòng cũ có `text` NULL làm biểu thức ra NULL, và rusqlite không đọc NULL thành `bool`, nên hàm báo lỗi. Trigger cũng không chạy khi điều kiện là NULL, nên coi NULL là "không cần ghi" thì khớp với hành vi cũ.
- **FTS không còn tự sửa lệch** khi một tin được ghi lại (ví dụ sau `VACUUM` đánh lại rowid). Việc này nay chỉ do `rebuild_fts` làm, đúng như chú thích có sẵn ở `ensure_fts_schema`.
