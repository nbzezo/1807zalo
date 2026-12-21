# V1 (F-T10b-1) — tin hẹn giờ `sending` không được gửi tới hội thoại đã xoá

Lỗi (còn trên main d846038): `Store::delete_conversation_data` chỉ xoá dòng `pending/failed`. Dòng đã
được `claim_due_on` chuyển sang `sending` (cả lô) vẫn nằm trong bộ nhớ của vòng hẹn giờ
(src/gui/worker.rs ~2710). Hai đường gửi tới hội thoại đã xoá:
(a) vòng lặp đi tiếp từng mục của lô — mục chưa tới lượt vẫn được gửi;
(b) lô bị dừng (chuyển TK / mất phiên) → `release_claimed` trả `sending` → `pending` → tick sau gửi.

Thiết kế:
1. Trạng thái mới `cancelled` (đã có trong chú thích ScheduledMessage). Trong transaction của
   `delete_conversation_data`, các dòng `sending` của hội thoại (so `targets_conversation`) chuyển
   `status='cancelled'` (hàm mới `scheduler::cancel_in_flight_for(conn, thread_id, is_group)`). Không cộng
   vào `cancelled_scheduled` (có thể đã đang bay trên mạng).
2. `release_claimed` giữ nguyên (chỉ đổi `sending`→`pending`), nên dòng `cancelled` không quay lại.
3. Hàm mới `scheduler::begin_send(db_path, id) -> Result<bool>`: một transaction IMMEDIATE; dòng còn
   `sending` → true; dòng `cancelled` → xoá dòng, false; không còn dòng → false. Vòng hẹn giờ gọi ngay trước
   lệnh gửi mạng; false thì bỏ mục; lỗi DB thì coi như chưa gửi: trả phần còn lại bằng release (như nhánh dừng) — thực tế: bỏ qua mục, release mục đó.
4. `mark_scheduled_failed`: dòng `cancelled` thì xoá thay vì đánh dấu failed (không hiện lại lỗi cho hội
   thoại đã xoá). `mark_scheduled_sent` đã xoá bất kể trạng thái.
5. `recover_stale_sending_messages` (lúc khởi động): xoá dòng `cancelled` còn sót.
6. Danh sách hiển thị đã lọc `IN ('pending','sending','failed')` nên `cancelled` không hiện.
Khe còn lại (chấp nhận): xoá xảy ra sau `begin_send` và trong lúc gửi mạng — tin đã đi.

Test (tests/scheduled_cancel_in_flight_regressions.rs, :memory:):
- claim → delete_conversation_data → release_claimed → claim lại: không trả mục đó; hội thoại khác vẫn trả.
- claim → delete → begin_send == false và dòng biến mất; hội thoại khác begin_send == true.
- delete → mark_scheduled_failed: dòng biến mất, không hiện trong danh sách.
- recover_stale_sending_messages xoá `cancelled`.
- nhóm so dạng chuẩn (g-prefix) cũng bị huỷ; 1-1 cùng số không bị.

## Bản 2 (sau Codex vòng thiết kế: FAIL 9 điểm)
- Bỏ trạng thái `cancelled`: `delete_conversation_data` XOÁ luôn dòng `sending` của hội thoại (bảng thiếu → bỏ qua). Không cộng vào `cancelled_scheduled`.
- `scheduler::begin_send_on(conn,id)` / `begin_send(db,id)`: true khi dòng còn và đang `sending`. Đây là mốc mất quyền huỷ (ghi trong chú thích): xoá sau mốc này thì tin vẫn đi.
- Vòng hẹn giờ: `begin_send` TRƯỚC, rồi mới lấy phiên và kiểm SWITCH/stale_origin (Codex #2). false → bỏ mục. Lỗi DB → release phần còn lại (kể cả mục này), thất bại thì vào `unreleased`, dừng lô.
- `mark_scheduled_failed(_on)`: `UPDATE ... WHERE id=? AND status='sending'` (không hồi sinh, kể cả retry `unmarked`).
- Test cũ delete_conversation_data_regressions.rs:149-152 đổi: dòng `sending` bị xoá.
