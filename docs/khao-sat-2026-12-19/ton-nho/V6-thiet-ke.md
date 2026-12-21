# V6 — ghim/bỏ ghim liên tiếp: hoàn tác lạc quan đúng trạng thái

Lỗi (còn trên main d846038): workspace.rs đảo `is_pinned` lạc quan rồi gửi `WorkerCmd::PinMessage`;
gui.rs khi nhận `MessagePinResult { error: Some }` đặt `is_pinned = !pin` (và xoá/đặt lại topic). Bỏ ghim
(topic X) rồi ghim lại, cả hai bị từ chối: kết quả 1 → pinned+X, kết quả 2 → unpinned, xoá topic. Đúng ra
phải là pinned+X. Hai tác vụ chạy song song nên kết quả còn có thể đến lệch thứ tự.

Thiết kế: module thuần `src/pin_pending.rs`:
```
pub struct PinState { pub pinned: bool, pub topic_id: String }
pub struct PinTracker { map: HashMap<(String,String), Entry> }  // (thread_id, msg_id)
struct Entry { in_flight: u32, base: PinState, base_seq: u64 }   // base = trạng thái máy chủ đã biết
impl PinTracker {
  pub fn begin(&mut self, thread, msg, before: PinState) -> u64   // seq tăng toàn cục; base = before nếu chưa có entry
  pub fn settle(&mut self, thread, msg, seq, result: Result<PinState, ()>) -> Option<PinState>
      // Ok(s) và seq > base_seq → base = s, base_seq = seq. in_flight -= 1.
      // in_flight == 0 → bỏ entry, trả Some(base) để GUI áp vào tin; còn > 0 → None (giữ trạng thái lạc quan).
      // seq không có entry (đã reset) → None.
  pub fn clear(&mut self)   // khi reset trạng thái theo tài khoản
}
```
- `WorkerCmd::PinMessage` và `GuiEvent::MessagePinResult` thêm `seq: u64` (mọi chỗ tạo kết quả, kể cả lệnh bị bỏ).
- workspace.rs: trước khi đảo, `seq = pin_tracker.begin(..., PinState{pinned: cũ, topic: cũ})`.
- gui.rs: kết quả → `settle` với Ok(PinState{pinned: pin, topic: pin ? topic trả về : ""}) hoặc Err. Some(s) → đặt
  `is_pinned`, `board_topic_id` của tin; thông báo lỗi giữ nguyên chữ; persist khi đổi.
- Kết quả bị lọc vì khác tài khoản không về → `reset_account_scoped_state` gọi `pin_tracker.clear()`.
- Kết quả thành công khi còn lệnh khác đang chờ: chỉ cập nhật base; ghi topic vào tin khi settle.

Test (tests/pin_pending_regressions.rs, thuần):
- bỏ ghim rồi ghim, cả hai lỗi (cả hai thứ tự đến) → pinned+X.
- bỏ ghim OK, ghim lỗi → unpinned, topic rỗng; ghim OK (topic Y), bỏ ghim lỗi → pinned+Y.
- một lệnh ghim OK → Some(pinned, Y); một lệnh lỗi → trạng thái trước.
- kết quả đến khi còn lệnh khác → None; clear() rồi kết quả cũ → None.
- tin khác/hội thoại khác độc lập.
- Dò nguồn: handler gui.rs dùng settle, không còn `m.is_pinned = !pin`; reset gọi clear.

## Bản 2 (sau Codex thiết kế: FAIL 6 điểm) — mỗi tin chỉ một lệnh đang chạy
Entry { in_flight: u64 (seq), base: PinState (máy chủ đã biết), desired: bool }. seq tăng toàn cục.
- `toggle(key, current: PinState) -> Option<PinSend{seq, pin, topic}>`: chưa có entry → base=current,
  desired=!current.pinned, in_flight=seq mới, trả lệnh gửi (pin=desired, topic=base.topic). Đã có entry →
  desired = !desired, KHÔNG gửi (chờ lệnh đang chạy). GUI hiện `desired`.
- `settle(key, seq, Result<PinState,()>) -> Settle`: không có entry hoặc seq != in_flight → `Ignore` (kết quả
  cũ/trùng/sau clear). Ok(s) → base = s; desired != base.pinned → seq mới, `Next(PinSend{pin: desired, topic: base.topic})`
  (topic của lệnh ghim vừa xong dùng cho bỏ ghim); bằng → bỏ entry, `Apply(base)`. Err → bỏ entry, `Apply(base)`.
- Gửi tới worker thất bại (không có WORKER_TX / send lỗi) → settle(Err) ngay.
- `forget(key)`: đường "Bỏ ghim" chỉ-cục-bộ ở thanh ghim (workspace.rs ~7312, có từ trước, không gọi máy chủ)
  bỏ entry để kết quả đang chờ không ghi đè. `clear()` khi reset tài khoản.
- Thứ tự máy chủ: chỉ một lệnh/tin tại một thời điểm nên base luôn đúng thứ tự.
- Test cũ account_bound_message_ops_regressions.rs:137 (dò `m.is_pinned = !pin;`) đổi sang dò dùng tracker;
  ý "bỏ ghim bị hoàn tác giữ topic" được test thuần thay thế.
