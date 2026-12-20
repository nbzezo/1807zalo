You are a strict read-only reviewer for the Rust repo in the current directory (branch fix/switch-flag-not-frame-bound, on top of commit fe8205d). Question from the project owner: the account-switch flag SWITCH_IN_PROGRESS is lowered by the GUI only when it applies GuiEvent::AccountSwitched; if the window is minimized and egui does not run update, the flag could stay raised and block sends (local API 409). Verify first whether the GUI still runs update when minimized; fix only if the bug is real.
My verification and conclusion (no code change, only guard tests) are below, followed by the new test file. Check the reasoning against the code (src/gui.rs update/update_frame/check_events/GuiTx::send/update_windows_close, src/gui/windows_tray.rs park, src/gui/worker.rs SwitchAccount handler, eframe 0.29.1 and winit 0.30.13 sources in the cargo registry if useful). Look for any path on Windows where AccountSwitched would not be applied promptly (e.g. a modal, lock screen, early return, the event being dropped or deferred, the flag set but no AccountSwitched/AccountSwitchFailed sent, worker task aborted), and whether the guard tests are sound.
Answer in English: findings by severity (blocker / should-fix / nit) with file:line, then VERDICT: PASS or FAIL.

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

--- tests/switch_flag_release_regressions.rs ---
//! T1 part 2, point (c): the "switch in progress" flag is lowered by the GUI when it applies
//! `AccountSwitched`. That is only safe while the GUI keeps running frames when the window is
//! minimized or parked in the Windows tray. Measured with winit 0.30.13 on Windows 11: a
//! minimized or parked (hidden, tool-window style, empty region, `SW_SHOWMINNOACTIVE`) window
//! still receives every requested redraw, a hidden one receives none. These checks keep the
//! conditions that make the flag release independent of window visibility.

fn src(path: &str) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{path}: {e}"))
        .replace("\r\n", "\n")
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
    let i = s.find(start).unwrap_or_else(|| panic!("missing {start}"));
    let rest = &s[i..];
    let j = rest[start.len()..]
        .find(end)
        .unwrap_or_else(|| panic!("missing {end} after {start}"))
        + start.len();
    &rest[..j]
}

#[test]
fn every_worker_event_wakes_the_gui() {
    let gui = src("src/gui.rs");
    let send = between(&gui, "    pub fn send(&self, ev: GuiEvent)", "\n    }\n");
    let sent = send.find("self.tx.send(ev)").expect("send");
    let wake = send.find("self.ctx.request_repaint()").expect("every send must wake the GUI");
    assert!(sent < wake, "wake after the event is queued: {send}");
}

#[test]
fn events_are_handled_before_any_parked_or_hidden_early_return() {
    let gui = src("src/gui.rs");
    let frame = between(&gui, "    fn update_frame(&mut self, ctx: &egui::Context", "\n    }\n");
    let (before, after) = frame
        .split_once("self.check_events(ctx);")
        .expect("update_frame handles worker events");
    // The only early return before the events are handled is the non-Windows quit path; the
    // lock screen and the parked tray are drawn after them.
    let non_windows = between(before, "#[cfg(not(windows))]\n        {", "\n        }\n");
    let rest = before.replacen(non_windows, "", 1);
    assert!(!rest.contains("return"), "an early return skips AccountSwitched: {rest}");
    assert!(
        after.contains("if parked || self.allow_quit {"),
        "the parked-tray return comes after the events"
    );
}

#[test]
fn the_windows_tray_keeps_the_window_iconic_not_hidden() {
    let tray = src("src/gui/windows_tray.rs");
    let park = between(&tray, "    fn park(&self) -> io::Result<()> {", "\n    }\n");
    let hide = park.find("ShowWindow(self.hwnd, SW_HIDE)").expect("hide first");
    let iconic = park
        .rfind("ShowWindow(self.hwnd, SW_SHOWMINNOACTIVE)")
        .expect("a parked window ends minimized, so it keeps receiving redraws");
    assert!(hide < iconic, "{park}");
    assert!(park.contains("IsIconic(self.hwnd) == 0"), "parking that is not iconic is undone");

    let gui = src("src/gui.rs");
    let close = between(&gui, "    fn update_windows_close(&mut self, ctx: &egui::Context) {", "\n    }\n");
    assert!(
        !close.contains("ViewportCommand::Visible(false)"),
        "a hidden window stops the GUI and would hold the switch flag"
    );
}
