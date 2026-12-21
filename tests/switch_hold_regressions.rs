//! F-T7-3: thread batches of the shown account that arrive during an account switch are held;
//! a failed switch replays them, a completed one discards them. Pure logic plus a source scan.

use zalo_rust::switch_hold::{holds, SwitchHold, MAX_HELD};

#[test]
fn only_batches_of_the_shown_activation_are_held() {
    assert!(holds("111", 4, "111", 4, 4));
    assert!(!holds("222", 4, "111", 4, 4), "another account is stale");
    assert!(!holds("111", 3, "111", 4, 4), "an older activation is stale");
    assert!(!holds("111", 4, "111", 4, 5), "the worker already moved on");
    assert!(!holds("", 4, "", 4, 4));
}

#[test]
fn held_batches_replay_in_order_and_overflow_drops_the_oldest() {
    let mut hold = SwitchHold::default();
    for i in 0..MAX_HELD + 3 {
        hold.push(i);
    }
    assert_eq!(hold.len(), MAX_HELD);
    let (items, dropped) = hold.take();
    assert_eq!(dropped, 3);
    assert_eq!(items.first(), Some(&3));
    assert_eq!(items.last(), Some(&(MAX_HELD + 2)));
    assert!(hold.is_empty());
    assert_eq!(hold.take().1, 0, "the drop count resets");
}

#[test]
fn clear_forgets_everything() {
    let mut hold = SwitchHold::default();
    hold.push("a");
    hold.clear();
    assert_eq!(hold.take(), (Vec::new(), 0));
}

fn gui() -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/gui.rs"))
        .unwrap_or_default()
        .replace("\r\n", "\n")
}

#[test]
fn gui_holds_during_switch_and_replays_only_when_the_switch_did_not_happen() {
    let g = gui();
    let hold_at = g.find("self.acct.thread_data.switch_held.push(event);").expect("batches are held");
    let match_at = g.find("let event_matches_active = !self.account_switch_in_flight").expect("drop check");
    assert!(hold_at < match_at, "held before the in-flight check drops them");
    let failed = g.split("GuiEvent::AccountSwitchFailed { message, current } => {").nth(1).expect("failed arm");
    let failed = &failed[..failed.find("GuiEvent::AccountSwitched {\n                uin,").expect("next arm")];
    assert!(failed.contains("if !self.account_switch_in_flight {\n                    self.replay_switch_held();"));
    let switched = g.split("GuiEvent::AccountSwitched {\n                uin,").nth(1).expect("switched arm");
    let stale_end = switched.find("return EventFlow::Next;\n                }").expect("stale branch");
    assert!(switched[..stale_end].contains("self.replay_switch_held();"), "a stale success keeps the shown account");
    assert!(switched[stale_end..stale_end + 120].contains("self.acct.thread_data.switch_held.clear();"), "a real switch discards them");
    assert!(g.contains("fn held_batch_owner(event: &GuiEvent)"));
}
