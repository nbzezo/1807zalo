Việc: P4 đợt 2 – thêm 4 chỗ ra khỏi luồng giao diện
Nhánh: claude/confident-allen-fzlh16
Tệp đã đổi:
- src/store_reads.rs:
  - thêm `StoreReadKind::EditHistory { msg_id }` và `StoreRead::EditHistory { msg_id, rows }`;
  - `StoreReadKind` không còn `Copy` (vì chứa `String`), nên `announces_auto_send` nhận tham chiếu.
- src/gui.rs: `apply_store_read` áp lịch sử sửa (lỗi đọc → danh sách rỗng, giống `unwrap_or_default` cũ).
- src/gui/workspace.rs:
  - đổi sao ↔ lưu tin: việc ghi chuyển qua `store_jobs::shared().submit`;
  - "Lịch sử sửa": xoá mục cũ trong bộ đệm rồi xếp việc đọc.
- src/gui/modals.rs:
  - bỏ lưu và lưu ghi chú/hạn trong hộp "Đã lưu" chuyển qua `store_jobs`;
  - cửa sổ "Lịch sử sửa" hiện "Đang tải lịch sử sửa…" khi chưa có kết quả.
- scripts/check_invariants.py: ratchet R15 36 → 32.
Kiểm thử đã thêm:
- tests/ui_store_writes_regressions.rs (3 ca: đọc lịch sử sửa đúng tin; ba chỗ ghi "Đã lưu" đi qua `store_jobs` trước lần làm mới; mở "Lịch sử sửa" không chạm SQLite).
- tests/ui_store_reads_regressions.rs: chỉ đổi cách gọi `announces_auto_send(&kind, …)`, kỳ vọng giữ nguyên.
Kết quả:
- Đỏ trước: P4b-red.txt (thiếu biến thể; R15 36 > 32).
- invariants 0 vi phạm; clippy sạch; cargo test 1614 đạt, 0 lỗi, 10 bỏ qua (P4b-*.txt).
- Danh sách chỗ còn lại: P4b-sau.txt (32).
- Đột biến (đều làm test đỏ):
  - đọc lịch sử của tin khác;
  - bỏ dòng xoá mục cũ trong bộ đệm.
Tự phản biện:
- **Thứ tự ghi rồi đọc:** việc ghi được xếp trước `refresh_saved_items`, và `store_jobs` chạy FIFO, nên lần đọc thấy dữ liệu vừa ghi.
- **Lỗi ghi:** trước đây `let _ =` bỏ qua lỗi; nay `store_jobs` ghi log lỗi.
- **Chuyển tài khoản:** việc ghi đã nhắm đúng tệp DB lúc gửi. Kết quả đọc bị bỏ nếu đã đổi lượt. Khi đổi tài khoản, `edit_history_open` về `None` và bộ đệm bị xoá, nên cửa sổ không kẹt ở "Đang tải…".
Khác với kế hoạch / không làm:
- Huỷ hẹn giờ, thêm từ khoá theo dõi: cần kết quả ngay để hiện thông báo (Ok(true)/Ok(false)); phải thiết kế lại thành sự kiện trả lời.
- Xoá nhắc hẹn: ngay sau đó là `refresh_draft_reminder_cache` đồng bộ (vẫn đọc trên luồng giao diện), có thể chạy trước khi việc ghi xong.
- Đếm tin hẹn giờ khi xoá hội thoại: số đếm phải có ngay trong hộp xác nhận.
- Ghi chú cá nhân (13 chỗ): luồng đọc-ghi phức tạp, để việc riêng.
Thay đổi hành vi người dùng thấy được:
- Cửa sổ "Lịch sử sửa" có thể hiện "Đang tải…" trong một đến vài khung.
- Danh sách Đã lưu cập nhật sau một đến vài khung.
Chưa kiểm được: bấm thật trên Windows (sao, bỏ lưu, lưu ghi chú, mở lịch sử sửa).
