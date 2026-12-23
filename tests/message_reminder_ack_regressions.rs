//! E7/W3: a due message reminder stays stored until the GUI has really drawn it, carries the
//! account it belongs to, and comes back when it was never acknowledged. `:memory:` SQLite.

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::message_reminder_ack::ReminderAcks;
use zalo_rust::store::{MessageStore, REMINDER_RECLAIM_SECS};

fn store_with_reminder() -> (MessageStore, i64) {
    let mut s = MessageStore::open(":memory:").expect("store");
    let r = s.add_reminder("t1", "m1", 1_000, "họp lúc 3 giờ", 900).expect("add");
    (s, r.id)
}

#[test]
fn claiming_does_not_delete_and_acknowledging_does() {
    let (mut s, id) = store_with_reminder();
    let due = s.claim_due_reminders(1_000).expect("claim");
    assert_eq!(due.len(), 1);
    assert_eq!(s.list_reminders().len(), 1, "a crash now loses nothing");
    assert!(s.claim_due_reminders(1_002).expect("claim").is_empty(), "not shown twice while the GUI acks");
    assert_eq!(s.acknowledge_reminders(&[id]).expect("ack"), 1);
    assert!(s.list_reminders().is_empty());
    assert!(s.claim_due_reminders(5_000).expect("claim").is_empty());
}

#[test]
fn an_unacknowledged_reminder_comes_back() {
    let (mut s, _) = store_with_reminder();
    assert_eq!(s.claim_due_reminders(1_000).expect("claim").len(), 1);
    assert!(s.claim_due_reminders(1_000 + REMINDER_RECLAIM_SECS - 1).expect("claim").is_empty());
    assert_eq!(s.claim_due_reminders(1_000 + REMINDER_RECLAIM_SECS).expect("claim").len(), 1);
}

#[test]
fn only_claimed_reminders_are_acknowledged_and_not_yet_due_stay_untouched() {
    let (mut s, id) = store_with_reminder();
    assert_eq!(s.acknowledge_reminders(&[id]).expect("ack"), 0, "never shown, never removed");
    assert!(s.claim_due_reminders(999).expect("claim").is_empty(), "not due yet");
    assert_eq!(s.list_reminders().len(), 1);
}

#[test]
fn claim_errors_are_reported_not_swallowed() {
    let (mut s, _) = store_with_reminder();
    s.conn.execute_batch("DROP TABLE message_reminders; CREATE VIEW message_reminders AS SELECT 1 AS id;").expect("break");
    assert!(s.claim_due_reminders(1_000).is_err());
}

fn stamp(uin: &str, epoch: u64) -> AccountStamp {
    AccountStamp::new(uin, epoch)
}

#[test]
fn nothing_is_acknowledged_until_a_frame_really_draws_the_banner() {
    let mut acks = ReminderAcks::default();
    acks.claimed(stamp("111", 3), &[7, 8]);
    for _ in 0..3 {
        assert_eq!(acks.take_drawn(false, &[7, 8], "111", 3), None, "locked, parked, minimized or discarded");
    }
    assert!(!acks.is_empty());
    assert_eq!(acks.take_drawn(true, &[7, 8], "111", 3), Some((stamp("111", 3), vec![7, 8])));
    assert!(acks.is_empty());
    assert_eq!(acks.take_drawn(true, &[7, 8], "111", 3), None, "acknowledged once");
}

#[test]
fn only_the_reminders_on_the_banner_are_acknowledged() {
    let mut acks = ReminderAcks::default();
    acks.claimed(stamp("111", 3), &[7, 8]);
    assert_eq!(acks.take_drawn(true, &[8], "111", 3), Some((stamp("111", 3), vec![8])));
    assert_eq!(acks.take_drawn(true, &[7], "111", 3), Some((stamp("111", 3), vec![7])));
}

#[test]
fn a_reclaim_while_hidden_adds_nothing_twice() {
    let mut acks = ReminderAcks::default();
    acks.claimed(stamp("111", 3), &[7]);
    acks.claimed(stamp("111", 3), &[7]);
    assert_eq!(acks.take_drawn(true, &[7], "111", 3), Some((stamp("111", 3), vec![7])));
}

#[test]
fn a_switched_account_or_a_new_sign_in_of_the_same_uin_acknowledges_nothing() {
    let mut acks = ReminderAcks::default();
    acks.claimed(stamp("111", 3), &[7]);
    assert_eq!(acks.take_drawn(true, &[7], "222", 4), None, "another account is on screen");
    assert!(acks.is_empty(), "dropped; the database keeps them claimed for a later reclaim");

    acks.claimed(stamp("111", 3), &[7]);
    assert_eq!(acks.take_drawn(true, &[7], "111", 5), None, "same UIN signed in again");
    assert!(acks.is_empty());

    acks.claimed(stamp("111", 3), &[7]);
    acks.claimed(stamp("111", 5), &[9]);
    assert_eq!(acks.take_drawn(true, &[7, 9], "111", 5), Some((stamp("111", 5), vec![9])), "the older claim is gone");
}

#[test]
fn a_reminder_dropped_before_drawing_is_shown_again_after_the_reclaim_delay() {
    let (mut s, id) = store_with_reminder();
    let mut acks = ReminderAcks::default();
    let due = s.claim_due_reminders(1_000).expect("claim");
    acks.claimed(stamp("111", 3), &due.iter().map(|r| r.id).collect::<Vec<_>>());
    acks.clear();
    let again = s.claim_due_reminders(1_000 + REMINDER_RECLAIM_SECS).expect("reclaim");
    assert_eq!(again.iter().map(|r| r.id).collect::<Vec<_>>(), vec![id]);
}

#[test]
fn the_banner_counts_as_drawn_only_after_its_sizing_pass() {
    use eframe::egui;
    let ctx = egui::Context::default();
    let frame = |ctx: &egui::Context| {
        let mut painted = false;
        ctx.run_pass(egui::RawInput::default(), |ctx| {
            painted = zalo_rust::message_reminder_ack::show_banner_area(
                ctx,
                egui::Id::unique("reminder_due_banner"),
                egui::pos2(100.0, 100.0),
                |ui| {
                    ui.label("⏰ Nhắc tin");
                },
            );
        })
            .drop_without_applying_deltas();
        painted
    };
    assert!(!frame(&ctx), "the first frame of a new area is an invisible sizing pass");
    assert!(frame(&ctx), "the next frame paints it");

    let mut acks = ReminderAcks::default();
    acks.claimed(stamp("111", 3), &[7]);
    let fresh = egui::Context::default();
    assert_eq!(acks.take_drawn(frame(&fresh), &[7], "111", 3), None);
    assert_eq!(acks.take_drawn(frame(&fresh), &[7], "111", 3), Some((stamp("111", 3), vec![7])));
}
