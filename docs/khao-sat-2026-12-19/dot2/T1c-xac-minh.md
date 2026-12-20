# T1-c — Cờ "đang chuyển tài khoản" khi cửa sổ thu nhỏ: xác minh

**Câu hỏi.** Cờ `SWITCH_IN_PROGRESS` chỉ hạ khi giao diện áp dụng `AccountSwitched` (gui.rs, trong `check_events`). Nếu cửa sổ thu nhỏ và egui không chạy `update`, cờ bị giữ, lệnh gửi/tin hẹn giờ/trả lời tự động/API cục bộ (409) bị chặn.

**Đo thực tế** (chương trình thử winit 0.30.13, đúng bản dự án dùng, Windows 11, không mạng):
- Thu nhỏ: 30/31 lần `request_redraw` sinh `RedrawRequested`.
- Đỗ khay đúng trình tự `windows_tray::park` (SW_HIDE → WS_EX_TOOLWINDOW → vùng rỗng → SW_SHOWMINNOACTIVE; `IsIconic=1, IsWindowVisible=1`): 31/35.
- Ẩn hẳn (`set_visible(false)`): 0/31.
eframe 0.29.1 không bỏ `update` khi thu nhỏ (chỉ ngủ 10 ms sau khi vẽ).

**Chuỗi trong ứng dụng.** Worker gửi `AccountSwitched` qua `GuiTx::send`, hàm này luôn `request_repaint()`. `update_frame` gọi `check_events` trước nhánh đỗ khay và trước mọi nhánh khoá; lệnh `return` duy nhất trước đó nằm trong khối `#[cfg(not(windows))]` (thoát ứng dụng). Trên Windows, đóng cửa sổ chỉ thu nhỏ hoặc đỗ khay (giữ trạng thái iconic), không bao giờ `Visible(false)`.

**Kết luận.** Trên Windows (nền tảng duy nhất được phát hành) lỗi không xảy ra: cờ hạ ngay khung kế tiếp kể cả khi thu nhỏ, đỗ khay hay đang khoá. Trên Linux, ẩn xuống khay dùng `Visible(false)` nên có thể giữ cờ, nhưng khi đó toàn bộ giao diện cũng dừng; ngoài phạm vi phát hành, ghi lại làm giới hạn.

**Không sửa mã.** Thêm `tests/switch_flag_release_regressions.rs` (3 test dò mã) giữ ba điều kiện trên: `GuiTx::send` đánh thức sau khi xếp sự kiện; không `return` trước `check_events` ngoài nhánh không-Windows; `park` kết thúc ở iconic và đường đóng trên Windows không ẩn hẳn. Thử đột biến: thêm `if self.app_locked { return; }` trước `check_events` → test đỏ.

## Bổ sung: lỗi giữ cờ có thật (tìm thấy khi xác minh, Codex chỉ hướng)
Nhánh "sự kiện cũ" của `AccountSwitched` (`epoch < active_account_epoch` hoặc `account_epoch() != epoch`) `continue` mà **không hạ cờ**, theo giả định sẽ có một lần chuyển mới hơn hạ nó. Giả định sai khi danh tính đổi qua đường không phải chuyển tài khoản trước khi giao diện áp dụng kết quả (thêm tài khoản `begin_add_account`, đăng xuất, hết hạn phiên, đăng nhập QR): không còn `AccountSwitched` nào nữa, cờ giữ mãi, mọi lệnh gửi/tin hẹn giờ/trả lời tự động bị chặn và API cục bộ trả 409 tới lần chuyển thành công kế tiếp.

**Sửa.** Mỗi lần chuyển có số thứ tự: `account_bind::raise_switch()` (giao diện, khi xếp lệnh) tăng số và bật cờ; `finish_switch(seq)` chỉ hạ cờ khi `seq` vẫn là lần chuyển mới nhất (cùng một khoá, nên không có tranh chấp giữa luồng giao diện và worker). `WorkerCmd::SwitchAccount` và `GuiEvent::AccountSwitched` mang `seq`. Kết thúc một lần chuyển ở cả ba kết cục: worker báo lỗi → `finish_switch(seq)`; giao diện áp dụng → `finish_switch(seq)` sau khi cài danh tính (giữ thứ tự E2); giao diện nhận sự kiện cũ → `finish_switch(seq)` (nếu có lần chuyển mới hơn đang xếp thì cờ vẫn giữ). Worker không còn tự bật cờ. Không còn `SWITCH_IN_PROGRESS.store` nào ngoài hai hàm này.

**Test.** `tests/switch_flag_release_regressions.rs` thêm 2 test (đỏ trước: thiếu hàm): ngữ nghĩa số thứ tự (lần cũ kết thúc không hạ lần mới; kết thúc hai lần vô hại; kết thúc muộn của lần cũ không hạ lần mới) và dò mã ba kết cục. Mốc dò mã của test Đợt 1/E2 đổi theo tên mới; ý "sự kiện cũ giữ cờ" của `account_bound_sends_regressions::round_three_fixes` thay bằng quy tắc chặt hơn "sự kiện cũ chỉ kết thúc chính lần chuyển của nó".

**Sau phản biện Codex (PASS).**
- Chú thích test đã ghi đúng số đo: thu nhỏ nhận 30/31 lần vẽ lại, cất vào khay 31/35, ẩn 0. Số lần thiếu khớp với việc winit gộp các yêu cầu vẽ.
- Việc hạ cờ không dựa vào một lần đánh thức riêng lẻ, vì mọi sự kiện worker gửi lên đều kèm yêu cầu vẽ lại.
- Test được siết lại cho chặt như mốc cũ:
  - Nhánh `AccountSwitched` của giao diện gọi `finish_switch` đúng 2 lần: một trong nhánh sự kiện cũ, một sau khi cài danh tính.
  - Worker gọi đúng 1 lần, trong nhánh lỗi.
- Hoãn điểm #1 (lỗi có sẵn): `AccountSwitchFailed` không mang `seq`, nên lỗi của một lần chuyển cũ có thể làm rối lần chuyển mới hơn. Ghi thành việc sau.
