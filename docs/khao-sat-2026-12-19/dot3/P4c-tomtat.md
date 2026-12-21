Việc: P4 đợt 3 – thêm 6 chỗ mở SQLite ra khỏi luồng giao diện (nháp, nhắc hẹn, theo dõi từ khoá nhóm)
Nhánh: perf/dot3-p4c (tách từ main ee6107f)
Tệp đã đổi:
- src/thread_draft.rs:
  - `LoadedDrafts`;
  - `DraftChangeLog`: đánh số các lần nháp trong bộ nhớ thay đổi (lưu, xoá, gỡ);
  - `apply_loaded_drafts`: áp kết quả đọc nháp, bỏ qua hội thoại có nháp đổi sau khi lượt đọc được xếp hàng.
- src/store_reads.rs:
  - `StoreReadKind::DraftsReminders { change_mark }` và `StoreReadKind::GroupWatch { thread_id, added }`, kèm kết quả tương ứng;
  - `watch_keyword_to_add`, `watch_list_lacks`.
- src/gui.rs:
  - `refresh_draft_reminder_cache` xếp một lượt đọc thay vì mở DB hai lần trên luồng giao diện;
  - `apply_store_read` áp nháp, nhắc hẹn và danh sách từ khoá;
  - các chỗ đổi nháp gọi `note_change`;
  - sổ ghi thay đổi `draft_change_log` nằm trên `ZaloGuiApp`, ngoài trạng thái theo tài khoản, nên không bị đặt lại về 0.
- src/gui/workspace.rs:
  - xoá nhắc hẹn qua `store_jobs`;
  - thêm và bỏ từ khoá theo dõi nhóm: cập nhật giao diện ngay, ghi qua `store_jobs`, rồi đọc lại danh sách.
- scripts/check_invariants.py: ratchet R15 32 → 26.
Kiểm thử đã thêm:
- tests/ui_draft_reminder_reads_regressions.rs (6 ca):
  - lượt đọc trả đủ huy hiệu, nháp và nhắc hẹn;
  - nháp trong bộ nhớ được ưu tiên hơn nháp đọc về;
  - **nháp bị xoá sau khi lượt đọc đã xếp hàng không quay lại**;
  - nháp lưu sau khi lượt đọc đã xếp hàng vẫn giữ huy hiệu;
  - quét mã: hai chỗ này không mở SQLite;
  - sổ ghi nằm ngoài `DraftsState`, nên sống qua mọi lần đặt lại.
- tests/ui_group_watch_regressions.rs (4 ca):
  - chuẩn hoá và chặn trùng từ khoá;
  - nhận ra lần lưu thất bại;
  - đọc đúng danh sách của nhóm;
  - quét mã: không mở SQLite.
Kết quả:
- Đỏ trước: P4c-red.txt.
- Danh sách trước và sau: P4c-truoc.txt (32), P4c-sau.txt (26).
- invariants, clippy, test: P4c-invariants.txt (0 vi phạm, R15 ≤ 26), P4c-clippy.txt (sạch), P4c-test.txt (1865 đạt, 0 lỗi; sau khi gộp main f013303).
- Clippy cho windows-gnu **chưa chạy được** trên máy phiên: thiếu `x86_64-w64-mingw32-gcc` để build các thư viện C (P4c-clippy-windows-gnu.txt). Trông vào job Windows của CI.
- Đột biến (cả 6 đều làm test đỏ):
  - bỏ lọc huy hiệu theo sổ ghi;
  - bỏ lọc nháp theo sổ ghi;
  - đổi `>` thành `>=`;
  - bỏ huy hiệu của hội thoại vừa đổi;
  - kiểm trùng phân biệt hoa/thường;
  - `watch_list_lacks` sai.
Rủi ro "khôi phục nháp đã xoá" (`refresh_draft_reminder_cache`):
- **Mã cũ** đọc ngay trên luồng giao diện, trong khi lượt xoá nháp đã nằm trong hàng đợi `store_jobs` mà có thể chưa chạy. Vì vậy mã cũ **đã có thể** khôi phục một nháp vừa xoá.
- **Mã mới** có hai lớp chặn:
  - lượt đọc xếp sau mọi lượt ghi nháp đã gửi trước nó (FIFO), nên thấy được các lần xoá đó;
  - lần đổi nháp xảy ra sau khi lượt đọc đã xếp hàng được ghi vào `DraftChangeLog`. Kết quả đọc bỏ qua các hội thoại đó và giữ nguyên trạng thái trong bộ nhớ.
Phản biện độc lập (subagent): không có lỗi chặn. Các điểm đã xử lý:
- **Đã sửa:** khi xoá dữ liệu máy, trạng thái nháp được tạo mới làm bộ đếm sổ ghi về 0. Lượt đọc xếp trước đó mang mốc cũ lớn hơn, nên so sánh sai.
  - Cách sửa đầu tiên (giữ sổ ghi khi đặt lại `DraftsState`) làm đỏ 2 test có sẵn, vì chúng bắt buộc mỗi nhóm được đặt lại bằng đúng một phép gán `::default()`.
  - Không nới test; chuyển sổ ghi ra `ZaloGuiApp`, kèm test.
- **Ghi nhận, nhẹ:**
  - Kiểm trùng từ khoá nay dựa trên danh sách đang hiện. Nếu danh sách chưa nạp, thêm trùng sẽ lặng lẽ không làm gì, không có thông báo.
  - Thêm hoặc xoá liên tiếp rất nhanh có thể làm danh sách nhấp nháy một khung rồi tự đúng.
  - Xoá từ khoá cũ có chữ hoa tiếng Việt: `LOWER` của SQLite chỉ xử lý ASCII, nên từ đó có thể biến mất rồi hiện lại cho khớp DB (như mã cũ).
  - Tài khoản có mã không hợp lệ thì không đọc, trong khi mã cũ xoá danh sách.
Khác với kế hoạch / để lát sau (26 chỗ còn lại):
- Hẹn giờ gửi tin (`render_schedule_modal` 4 chỗ, huỷ ở `render_chat_central`): "Gửi ngay" phải huỷ lịch thành công rồi mới gửi, và luồng nền gửi tin hẹn giờ có thể chạy xen vào. Cần thiết kế sự kiện trả lời riêng.
- Đếm tin hẹn giờ khi xoá hội thoại: số đếm phải có ngay trong hộp xác nhận.
- `save_reminder_at`: cần kết quả ngay để hiện lỗi trong hộp chọn giờ.
- Ghi chú cá nhân (13 chỗ), nhãn chung (2), tra số điện thoại (1), `new` (khởi động), `flush_group_note_pending`.
Thay đổi hành vi người dùng thấy được:
- Huy hiệu "nháp" và danh sách nhắc hẹn cập nhật sau một đến vài khung.
- Thêm hoặc bỏ từ khoá hiện ngay.
- Thông báo "Từ khóa đã có hoặc lưu thất bại" hiện ngay khi trùng, hoặc sau vài khung khi lưu thất bại.
Chưa kiểm được: bấm thật trên Windows.
