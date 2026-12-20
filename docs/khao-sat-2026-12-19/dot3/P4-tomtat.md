Việc: P4 – Đưa truy cập DB khỏi luồng giao diện (phần chỉ đọc để hiển thị) + luật R15
Nhánh: claude/confident-allen-fzlh16
Tệp đã đổi:
- src/store_reads.rs (mới): `StoreReadKind`, `StoreRead`, `run`, `applies`.
- src/gui.rs: `request_store_read`, `apply_store_read`, sự kiện `GuiEvent::StoreReadDone`, trường `repaint_ctx`; bốn hàm làm mới chỉ còn xếp việc.
- src/gui/shared_labels.rs: `refresh_label_usage` xếp việc; `apply_label_usage` chỉ áp khi bảng nhãn còn thuộc đúng tài khoản.
- src/scheduler.rs: `list_pending_scheduled_on` từ `pub(crate)` thành `pub` (để kiểm từ `tests/`).
- src/lib.rs: đăng ký mô-đun.
- scripts/check_invariants.py: luật R15 (đếm theo ngữ cảnh gọi, có tự kiểm bằng mẫu nhỏ mỗi lần chạy), cờ `--list-ui-db-opens`.
Kiểm thử đã thêm:
- tests/ui_store_reads_regressions.rs (7 ca: thông báo "Đã gửi tự động" chỉ khi worker báo và danh sách ngắn đi; đọc hẹn giờ, Đã lưu, tới hạn, đếm nhãn theo tài khoản; áp kết quả chỉ khi đúng lượt tài khoản; kiểm mã nguồn bốn hàm không còn mở DB).
- tests/ui_db_open_baseline.rs (bài đo, bỏ qua theo mặc định).
Kết quả:
- Đỏ trước: P4-red.txt (thiếu mô-đun; R15 40 > 36).
- invariants 0 vi phạm (P4-invariants.txt); clippy sạch (P4-clippy.txt); cargo test 1594 đạt, 0 lỗi, 10 bỏ qua (P4-test.txt).
- Đột biến (mỗi lần một chỗ, đều làm test đỏ):
  - đọc sai bảng cho mục tới hạn;
  - `<` thành `<=` trong `announces_auto_send`;
  - bỏ cờ `announce_sent`.
- Phản biện subagent tìm ra 1 lỗi thật (mất chuông/thông báo tự gửi) và 1 điểm phụ; cả hai đã sửa (P4-thiet-ke.md).
Khác với kế hoạch:
- Kế hoạch kê 14 chỗ; đếm lại theo ngữ cảnh gọi được 40. Đợt này chỉ chuyển 4 chỗ chỉ đọc; còn 36 chỗ đọc-rồi-ghi hoặc trả kết quả đồng bộ, lý do ở P4-thiet-ke.md.
- `refresh_draft_reminder_cache` không chuyển (nguy cơ khôi phục nháp đã xoá).
Thay đổi hành vi người dùng thấy được:
- Danh sách hẹn giờ, Đã lưu, số mục nhãn và thông báo "Đã lưu tới hạn" hiện sau một đến vài khung thay vì ngay trong khung bấm.
- Kết quả đến sau khi đã đổi tài khoản hoặc đăng xuất bị bỏ.
Chưa kiểm được: thời gian khung thật trên Windows (ui_slow.log trước/sau khi bấm "Đã lưu").
