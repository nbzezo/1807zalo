//! T1 part 2, point (c): the "switch in progress" flag is lowered by the GUI when it applies
//! `AccountSwitched`. That is only safe while the GUI keeps running frames when the window is
//! minimized or parked in the Windows tray. Measured with winit 0.30.13 on Windows 11 (bursts of
//! repaint requests): a minimized window got 30 of 31 redraws, a parked one (tool-window style,
//! empty region, `SW_SHOWMINNOACTIVE`) 31 of 35, a hidden one none; missing ones are consistent
//! with redraw coalescing. Every worker event also requests a repaint, so the flag release does
//! not depend on a single isolated wake-up. These checks keep those conditions.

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
    let events = src("src/app_core/events.rs");
    let send = between(&events, "    pub fn send(&self, ev: GuiEvent)", "\n    }\n");
    let sent = send.find("self.tx.send(ev)").expect("send");
    let wake = send.find("self.waker.wake()").expect("every send must wake the GUI");
    assert!(sent < wake, "wake after the event is queued: {send}");
}

#[test]
fn events_are_handled_before_any_parked_or_hidden_early_return() {
    let gui = src("src/gui.rs");
    let frame = between(&gui, "    fn update_frame(&mut self, root: &mut egui::Ui", "\n    }\n");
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

/// eframe 0.38 runs only `App::logic` while the window is minimized or covered. `logic` has to
/// ask for the UI pass, or worker events, reminders and the corner notification would all stop.
#[test]
fn a_hidden_window_still_gets_its_ui_pass() {
    let gui = src("src/gui.rs");
    let logic = between(&gui, "    fn logic(&mut self, ctx: &egui::Context", "\n    }\n");
    assert!(logic.contains("viewport.visible() == Some(false)"), "{logic}");
    let guard = logic.find("if !hidden || time > self.ui_clock_secs {").expect("full passes ask for nothing");
    let ask = logic
        .find("ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden)")
        .expect("a hidden window asks for a pass");
    assert!(guard < ask, "asking on every pass would repaint for ever: {logic}");
    let echo = logic
        .find("if std::mem::take(&mut self.hidden_pass_asked) && !close_requested {")
        .expect("the wake-up caused by asking is not answered at once, but a close is");
    assert!(guard < echo && echo < ask, "{logic}");
}

/// A close request reaches only `logic` while the window is hidden: it is held for the UI pass,
/// which parks, minimizes or saves and quits, unless the app is already quitting.
#[test]
fn a_close_while_hidden_is_decided_by_the_ui_pass() {
    let gui = src("src/gui.rs");
    let logic = between(&gui, "    fn logic(&mut self, ctx: &egui::Context", "\n    }\n");
    let held = between(logic, "if close_requested && !quitting {", "\n        }\n");
    assert!(held.contains("self.close_requested_while_hidden = true;"), "{held}");
    assert!(held.contains("ViewportCommand::CancelClose"), "{held}");
    assert_eq!(gui.matches("std::mem::take(&mut self.close_requested_while_hidden)").count(), 2);
}

#[test]
fn the_windows_tray_keeps_the_window_iconic_not_hidden() {
    let tray = src("src/app_core/windows_tray.rs");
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

// A switch whose AccountSwitched arrives stale (the identity moved on through add-account,
// sign-out or expiry) must still end, or every send stays refused (local API 409) until the
// next successful switch. Only a newer queued switch may keep the flag up.

#[test]
fn only_the_latest_switch_lowers_the_flag() {
    use std::sync::atomic::Ordering::SeqCst;
    use zalo_rust::account_bind::{finish_switch, raise_switch, SWITCH_IN_PROGRESS};

    let first = raise_switch();
    assert!(SWITCH_IN_PROGRESS.load(SeqCst));
    let second = raise_switch();
    assert!(second > first);
    assert!(!finish_switch(first), "an older switch ending does not end the newer one");
    assert!(SWITCH_IN_PROGRESS.load(SeqCst));
    assert!(finish_switch(second));
    assert!(!SWITCH_IN_PROGRESS.load(SeqCst));
    assert!(!finish_switch(second), "ending twice is harmless");
    assert!(!SWITCH_IN_PROGRESS.load(SeqCst));

    let third = raise_switch();
    assert!(!finish_switch(second), "a late end of an old switch cannot lower a new one");
    assert!(SWITCH_IN_PROGRESS.load(SeqCst));
    assert!(finish_switch(third));
}

#[test]
fn every_switch_outcome_ends_its_own_switch() {
    let gui = src("src/gui.rs");
    let queue = between(&gui, "    fn queue_switch(&mut self", "\n    }\n");
    let raise = queue.find("let seq = crate::account_bind::raise_switch();").expect("raise");
    let send = queue.find("WorkerCmd::SwitchAccount { target_uin, seq }").expect("send with seq");
    assert!(raise < send, "producers stop before the switch is queued");
    assert!(queue.contains("crate::account_bind::finish_switch(seq);"), "a switch that was never queued ends");

    let applied = between(&gui, "GuiEvent::AccountSwitched {\n                uin,", "let switch_now = crate::login::unix_now();");
    assert!(applied.contains("mut threads,\n                seq,"), "{applied}");
    let stale = between(applied, "if epoch < self.active_account_epoch", "return EventFlow::Next;");
    assert!(stale.contains("crate::account_bind::finish_switch(seq);"), "a stale event still ends its switch: {stale}");
    let rest = &applied[applied.find("return EventFlow::Next;").expect("stale branch")..];
    let install = rest.find("set_active_uin(&self.user_uin)").expect("install");
    let release = rest.find("crate::account_bind::finish_switch(seq);").expect("release");
    assert!(install < release, "the flag drops only after the identity is installed");
    assert_eq!(applied.matches("finish_switch(").count(), 2, "exactly one release per outcome: stale branch and after install");
    assert_eq!(stale.matches("finish_switch(").count(), 1);
    assert!(!gui.contains("SWITCH_IN_PROGRESS.store(false"), "lower only through finish_switch");

    let worker = src("src/app_core/worker.rs");
    let arm = between(&worker, "WorkerCmd::SwitchAccount { target_uin, seq } => {", "WorkerCmd::WipeLocalData => {");
    let failed = between(arm, "Err(e) => {\n                    crate::account_bind::finish_switch(seq);", "GuiEvent::AccountSwitchFailed {");
    assert!(!failed.is_empty());
    assert_eq!(arm.matches("finish_switch(").count(), 1, "the worker releases only on failure");
    assert!(arm.contains("GuiEvent::AccountSwitched {"), "{arm}");
    assert!(between(arm, "GuiEvent::AccountSwitched {", "});").contains("seq,"), "the worker echoes the switch");
    assert!(!worker.contains("SWITCH_IN_PROGRESS.store("), "only the GUI raises and finish_switch lowers");
}
