# V4 — gửi lại tín hiệu cuộc gọi sang máy chủ dự phòng phải kiểm lại tài khoản

Lỗi (còn trên main d846038): `call::voicecall_get` → `Session::get_endpoint("voice_call")` →
`request_with_candidates` thử lần lượt các máy chủ (VOICE_CALL, VOICE_CALL_FALLBACK, ...). Khi máy chủ
đầu lỗi mạng/timeout (có thể vài chục giây), vòng lặp gửi lại cùng yêu cầu (bằng bản chụp `Session` của
tài khoản cũ) sang máy chủ kế tiếp mà không kiểm xem tài khoản đã đổi chưa. Bên gọi chỉ kiểm trước lần đầu.

Thiết kế:
1. session.rs: `request_with_candidates_guarded(endpoint, path, may_retry: impl Fn() -> bool, send_fn)`;
   `request_with_candidates` gọi nó với `|| true` (hành vi cũ cho mọi endpoint khác). Trước mỗi máy chủ
   SAU máy chủ đầu: `!may_retry()` → dừng, trả lỗi cuối kèm ngữ cảnh "Tài khoản đã đổi, không thử máy chủ
   dự phòng" (log tiếng Anh). Thêm `get_endpoint_guarded(endpoint, path, may_retry)`.
2. call.rs: hàm thuần `pub fn signal_failover_allowed(entry: &AccountStamp, now: &AccountStamp, switching: bool) -> bool`
   = `entry == now && !switching`. `voicecall_get` chụp `entry = active_stamp()` lúc bắt đầu, dùng
   `get_endpoint_guarded("voice_call", .., || signal_failover_allowed(&entry, &active_stamp(), SWITCH_IN_PROGRESS))`.
   Không từ chối lần thử đầu (bên gọi đã kiểm; `call_probe` không có tài khoản hoạt động vẫn chạy như cũ:
   stamp rỗng không đổi → vẫn được thử dự phòng).
3. Không đổi luồng mã hoá/ký; chỉ thêm điểm dừng giữa các lần thử.

Test (tests/call_signal_failover_regressions.rs, không mạng):
- `request_with_candidates_guarded` với send_fn giả: lần 1 trả lỗi "connection refused"; guard false → chỉ 1 lần gọi,
  lỗi trả về; guard true → gọi máy chủ thứ 2. Session::new(false,false,false) (không session.json).
- guard không được gọi trước lần thử đầu.
- `signal_failover_allowed`: đổi uin, đổi epoch, đang chuyển → false; giữ nguyên → true.
- Dò nguồn: `voicecall_get` dùng `get_endpoint_guarded` và không còn `get_endpoint("voice_call"`.

## Bản 2 (sau Codex thiết kế: FAIL 2 điểm)
Guard so cả danh tính của bản chụp Session: `signal_failover_allowed(entry, session_uin, now, switching)` =
`!switching && now == entry && session_uin == Some(entry.uin)`. Ca Codex nêu (A→B trong lúc chờ upgrade, Session A,
entry B) → session_uin A ≠ B → chặn. Còn lại (chấp nhận, ghi rõ): A(e1)→B→A(e3) với bản chụp Session A cũ,
cùng uin, cùng khoá — tín hiệu vẫn thuộc đúng tài khoản A. `call_probe` (không có tài khoản hoạt động):
entry.uin rỗng ≠ session uin → không thử dự phòng; chấp nhận (công cụ dò, log lỗi rõ).
Không truyền origin qua ~35 chỗ gọi (phạm vi lớn, rủi ro cao trong call.rs 5000 dòng).
Test thêm: Session A + entry B; cho máy chủ 2 nhưng chặn máy chủ 3.
