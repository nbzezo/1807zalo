//! Optimistic pin / unpin with one board call per message: repeated toggles while a call runs
//! never leave the bubble in a state the server does not have. Pure state machine plus source
//! scans of the GUI wiring; no network.

use zalo_rust::pin_pending::{PinSend, PinState, PinTracker, Settle};

fn st(pinned: bool, topic: &str) -> PinState {
    PinState { pinned, topic_id: topic.into() }
}

fn ok(pinned: bool, topic: &str) -> Result<PinState, ()> {
    Ok(st(pinned, topic))
}

#[test]
fn unpin_then_pin_both_refused_restores_the_pinned_topic() {
    let mut t = PinTracker::default();
    let unpin = t.toggle("g1", "m1", st(true, "X")).expect("first toggle sends");
    assert_eq!((unpin.pin, unpin.topic_id.as_str()), (false, "X"));
    assert_eq!(t.toggle("g1", "m1", st(false, "X")), None, "second toggle waits for the first");
    assert_eq!(t.desired("g1", "m1"), Some(true));
    assert_eq!(t.settle("g1", "m1", unpin.seq, Err(())), Settle::Apply(st(true, "X")));
    assert_eq!(t.desired("g1", "m1"), None, "nothing left in flight");
}

#[test]
fn a_successful_pin_feeds_its_topic_to_the_queued_unpin() {
    let mut t = PinTracker::default();
    let pin = t.toggle("g1", "m1", st(false, "")).unwrap();
    assert!(pin.pin);
    assert_eq!(t.toggle("g1", "m1", st(true, "")), None);
    let Settle::Next(PinSend { seq, pin: false, topic_id }) = t.settle("g1", "m1", pin.seq, ok(true, "Y")) else {
        panic!("the queued unpin is sent next");
    };
    assert_eq!(topic_id, "Y", "unpin addresses the topic the pin created");
    assert_eq!(t.settle("g1", "m1", seq, Err(())), Settle::Apply(st(true, "Y")), "refused unpin keeps the confirmed pin");
}

#[test]
fn unpin_ok_then_refused_pin_ends_unpinned() {
    let mut t = PinTracker::default();
    let unpin = t.toggle("g1", "m1", st(true, "X")).unwrap();
    t.toggle("g1", "m1", st(false, "X"));
    let Settle::Next(next) = t.settle("g1", "m1", unpin.seq, ok(false, "")) else { panic!("pin queued") };
    assert!(next.pin);
    assert_eq!(t.settle("g1", "m1", next.seq, Err(())), Settle::Apply(st(false, "")));
}

#[test]
fn toggling_back_before_the_answer_needs_no_second_call() {
    let mut t = PinTracker::default();
    let pin = t.toggle("g1", "m1", st(false, "")).unwrap();
    t.toggle("g1", "m1", st(true, ""));
    t.toggle("g1", "m1", st(false, ""));
    assert_eq!(t.desired("g1", "m1"), Some(true));
    assert_eq!(t.settle("g1", "m1", pin.seq, ok(true, "Z")), Settle::Apply(st(true, "Z")));
}

#[test]
fn a_single_call_applies_its_answer_or_rolls_back() {
    let mut t = PinTracker::default();
    let pin = t.toggle("g1", "m1", st(false, "")).unwrap();
    assert_eq!(t.settle("g1", "m1", pin.seq, ok(true, "Y")), Settle::Apply(st(true, "Y")));
    let unpin = t.toggle("g1", "m1", st(true, "Y")).unwrap();
    assert_eq!(t.settle("g1", "m1", unpin.seq, Err(())), Settle::Apply(st(true, "Y")));
}

#[test]
fn stale_duplicate_and_forgotten_answers_are_ignored() {
    let mut t = PinTracker::default();
    let first = t.toggle("g1", "m1", st(false, "")).unwrap();
    assert_eq!(t.settle("g1", "m1", first.seq, ok(true, "Y")), Settle::Apply(st(true, "Y")));
    assert_eq!(t.settle("g1", "m1", first.seq, ok(true, "Y")), Settle::Ignore, "duplicate");
    let second = t.toggle("g1", "m1", st(true, "Y")).unwrap();
    t.clear();
    let third = t.toggle("g1", "m1", st(true, "Y")).unwrap();
    assert_ne!(second.seq, third.seq);
    assert_eq!(t.settle("g1", "m1", second.seq, Err(())), Settle::Ignore, "answer from before the reset");
    assert_eq!(t.desired("g1", "m1"), Some(false), "the new call is still tracked");
    t.forget("g1", "m1");
    assert_eq!(t.settle("g1", "m1", third.seq, ok(false, "")), Settle::Ignore, "pin changed outside the board call");
}

#[test]
fn two_successful_calls_in_a_row_end_on_the_second_answer() {
    let mut t = PinTracker::default();
    let unpin = t.toggle("g1", "m1", st(true, "X")).unwrap();
    t.toggle("g1", "m1", st(false, "X"));
    let Settle::Next(pin) = t.settle("g1", "m1", unpin.seq, ok(false, "")) else { panic!("pin queued") };
    assert_eq!(pin.topic_id, "", "a re-pin never reuses the removed topic");
    assert_eq!(t.settle("g1", "m1", unpin.seq, ok(false, "")), Settle::Ignore, "duplicate of the first answer");
    assert_eq!(t.settle("g1", "m1", pin.seq, ok(true, "W")), Settle::Apply(st(true, "W")));
}

#[test]
fn messages_and_threads_are_independent() {
    let mut t = PinTracker::default();
    let a = t.toggle("g1", "m1", st(false, "")).unwrap();
    let b = t.toggle("g1", "m2", st(false, "")).unwrap();
    let c = t.toggle("g2", "m1", st(true, "Q")).unwrap();
    assert!(a.pin && b.pin && !c.pin);
    assert_eq!(t.settle("g1", "m2", b.seq, Err(())), Settle::Apply(st(false, "")));
    assert_eq!(t.desired("g1", "m1"), Some(true));
    assert_eq!(t.desired("g2", "m1"), Some(false));
}

// ── wiring (source scans) ──────────────────────────────────────────────

fn src(path: &str) -> String {
    std::fs::read_to_string(path).unwrap().replace("\r\n", "\n")
}

fn after<'a>(s: &'a str, start: &str, len: usize) -> &'a str {
    let i = s.find(start).unwrap_or_else(|| panic!("missing {start}"));
    &s[i..(i + len).min(s.len())]
}

#[test]
fn the_gui_routes_pin_answers_through_the_tracker() {
    let gui = src("src/gui.rs");
    let handler = after(&gui, "GuiEvent::MessagePinResult {\n                origin: _,", 1500);
    assert!(handler.contains("self.pin_tracker.settle("), "answers settle through the tracker");
    assert!(!handler.contains("m.is_pinned = !pin;"), "no blind flip-back");
    assert!(handler.contains("error.filter(|_| !stale)"), "an ignored answer shows no error");
    assert!(!handler.contains("board_topic_id.clone()"), "a pin answer without topic never reuses the old one");
    let reset = after(&gui, "fn reset_account_scoped_state(", 3000);
    assert!(reset.contains("self.pin_tracker.clear();"));
    let ws = src("src/gui/workspace.rs");
    let toggle = after(&ws, "BubbleAction::TogglePin | BubbleAction::ToggleStar => {", 4000);
    assert!(toggle.contains("self.pin_tracker.toggle("), "a toggle asks the tracker before sending");
    assert!(toggle.contains(".desired(&thread_id, &real.id)"), "the bubble shows the wanted state");
    assert!(toggle.contains("self.send_pin_call("), "sending goes through the helper that settles a failed send");
    let bar = after(&ws, "if let Some(uidx) = unpin_idx {", 800);
    assert!(bar.contains("self.pin_tracker.want_unpinned("), "the pin bar unpin joins a running call");
    assert!(!bar.contains("self.pin_tracker.forget("), "forgetting a running call lets a second one start");
}

#[test]
fn the_pin_bar_unpin_during_a_running_pin_never_starts_a_second_call() {
    let mut t = PinTracker::default();
    let pin = t.toggle("g1", "m1", st(false, "")).expect("first toggle sends");
    t.want_unpinned("g1", "m1");
    assert_eq!(t.desired("g1", "m1"), Some(false), "the bubble shows the unpin at once");
    assert_eq!(t.toggle("g1", "m1", st(false, "")), None, "a toggle while the pin runs only queues");
    t.want_unpinned("g1", "m1");
    let Settle::Next(PinSend { pin: false, topic_id, seq }) = t.settle("g1", "m1", pin.seq, ok(true, "Z")) else {
        panic!("the server pinned it, so the queued unpin follows");
    };
    assert_eq!(topic_id, "Z");
    assert_eq!(t.settle("g1", "m1", seq, ok(false, "")), Settle::Apply(st(false, "")));
}

#[test]
fn the_pin_bar_unpin_during_a_running_pin_that_ended_unpinned_sends_nothing_more() {
    let mut t = PinTracker::default();
    let pin = t.toggle("g1", "m1", st(false, "")).unwrap();
    t.want_unpinned("g1", "m1");
    assert_eq!(t.settle("g1", "m1", pin.seq, Err(())), Settle::Apply(st(false, "")));
    assert_eq!(t.desired("g1", "m1"), None);
}

#[test]
fn the_pin_bar_unpin_with_nothing_running_tracks_nothing() {
    let mut t = PinTracker::default();
    t.want_unpinned("g1", "m1");
    assert_eq!(t.desired("g1", "m1"), None);
    assert!(t.toggle("g1", "m1", st(false, "")).is_some(), "the next toggle sends normally");
}

#[test]
fn every_pin_answer_carries_the_call_number() {
    let worker = src("src/app_core/worker.rs");
    assert_eq!(worker.matches("GuiEvent::MessagePinResult {").count(), 4, "dropped, refused, ok, error");
    for (i, _) in worker.match_indices("GuiEvent::MessagePinResult {") {
        let lit = &worker[i..i + worker[i..].find("})").expect("end of literal")];
        assert!(lit.contains("seq"), "answer without seq: {lit}");
    }
}
