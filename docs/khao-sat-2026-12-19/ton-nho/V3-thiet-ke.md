# Việc 3 (F-T7-7) — thiết kế

Bất biến: mọi lần đánh dấu phiên hết hạn đều kiểm, trong vùng khoá phiên, rằng lượt poll
(`POLL_STATE`) mà yêu cầu thất bại đã dùng vẫn là lượt đang sống.

- Bỏ hẳn `expire_if_current` (chỉ kiểm dấu tài khoản). Ba nơi gọi còn lại (RefreshThreads,
  poll lần đầu sau kích hoạt, gửi sticker) chuyển sang `expire_if_current_gen(.., &gen)`.
- RefreshThreads và poll đầu đã chụp `gen` cùng lúc với bản sao phiên; gửi sticker đổi sang
  chụp `(g.clone(), POLL_STATE.current())` dưới cùng một khoá.
- `expire_if_current_gen` cũng chặn khi đang đổi tài khoản (`SWITCH_IN_PROGRESS`) — chặt hơn, chấp nhận.
- Test: tests/expire_generation_regressions.rs (4 ca, dò mã nguồn); sửa kỳ vọng
  account_bound_commands_regressions (đếm lời gọi) và generation_cell_regressions (thân hàm).
