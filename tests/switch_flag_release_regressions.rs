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
fn the_windows_tray_keeps_the_window_iconic_not_hidden() {
    let tray = src("src/app_core/windows_tray.rs");
    let park = between(&tray, "    fn park(&self) -> io::Result<()> {", "\n    }\n");
    let hide = park.find("ShowWindow(self.hwnd, SW_HIDE)").expect("hide first");
    let iconic = park
        .rfind("ShowWindow(self.hwnd, SW_SHOWMINNOACTIVE)")
        .expect("a parked window ends minimized, so it keeps receiving redraws");
    assert!(hide < iconic, "{park}");
    assert!(park.contains("IsIconic(self.hwnd) == 0"), "parking that is not iconic is undone");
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

    let worker = src("src/app_core/worker.rs");
    let arm = between(&worker, "WorkerCmd::SwitchAccount { target_uin, seq } => {", "WorkerCmd::WipeLocalData => {");
    let failed = between(arm, "Err(e) => {\n                    crate::account_bind::finish_switch(seq);", "GuiEvent::AccountSwitchFailed {");
    assert!(!failed.is_empty());
    assert_eq!(arm.matches("finish_switch(").count(), 1, "the worker releases only on failure");
    assert!(arm.contains("GuiEvent::AccountSwitched {"), "{arm}");
    assert!(between(arm, "GuiEvent::AccountSwitched {", "});").contains("seq,"), "the worker echoes the switch");
    assert!(!worker.contains("SWITCH_IN_PROGRESS.store("), "only the GUI raises and finish_switch lowers");
}
