//! The worker loops for scheduled messages and reminders open the database only when something
//! can be due.

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::due_gate::{writes, DueGate, RECHECK_SECS};
use zalo_rust::scheduler::{claim_due_on, next_due_on, release_claimed, schedule_message_on};
use zalo_rust::store::{MessageStore, REMINDER_RECLAIM_SECS};
use zalo_rust::store_writes::{run, StoreWriteKind};

fn me() -> AccountStamp {
    AccountStamp::new("111", 3)
}

fn closed(next: Option<i64>) -> DueGate {
    let mut gate = DueGate::default();
    assert!(gate.is_open(&me(), 0, 1_000), "nothing is known at the start");
    gate.close(me(), 0, 1_000, next);
    gate
}

#[test]
fn the_gate_opens_at_the_next_due_time_and_not_before() {
    let gate = closed(Some(1_010));
    assert!(!gate.is_open(&me(), 0, 1_000) && !gate.is_open(&me(), 0, 1_009));
    assert!(gate.is_open(&me(), 0, 1_010));
    assert!(gate.is_open(&me(), 0, 9_999), "the computer slept past it");
    assert!(closed(Some(i64::MIN)).is_open(&me(), 0, 1_000), "already due");
}

#[test]
fn the_database_is_rechecked_after_a_minute_at_the_latest() {
    for next in [None, Some(i64::MAX)] {
        let gate = closed(next);
        assert!(!gate.is_open(&me(), 0, 1_000 + RECHECK_SECS - 1));
        assert!(gate.is_open(&me(), 0, 1_000 + RECHECK_SECS));
        assert!(gate.is_open(&me(), 0, 500), "the clock was set back");
    }
}

#[test]
fn a_write_another_account_or_a_released_message_opens_the_gate() {
    let mut gate = closed(None);
    assert!(gate.is_open(&me(), 1, 1_001));
    assert!(gate.is_open(&AccountStamp::new("222", 4), 0, 1_001));
    assert!(gate.is_open(&AccountStamp::new("111", 5), 0, 1_001));
    gate.reopen();
    assert!(gate.is_open(&me(), 0, 1_001));
}

#[test]
fn the_next_scheduled_message_is_the_earliest_one_waiting() {
    let store = MessageStore::open(":memory:").unwrap();
    assert_eq!(next_due_on(&store.conn).unwrap(), None);
    for at in [300, 200] {
        schedule_message_on(&store.conn, "t", "T", false, "hẹn", at, 100).unwrap();
    }
    assert_eq!(next_due_on(&store.conn).unwrap(), Some(200));
    let sending = claim_due_on(&store.conn, 200).unwrap();
    assert_eq!(next_due_on(&store.conn).unwrap(), Some(300), "one being sent does not wait");
    release_claimed(&store.conn, &[sending[0].id]).unwrap();
    assert_eq!(next_due_on(&store.conn).unwrap(), Some(200));
}

#[test]
fn the_next_reminder_is_when_a_claim_finds_one() {
    let mut store = MessageStore::open(":memory:").unwrap();
    assert_eq!(store.next_reminder_due().unwrap(), None);
    store.add_reminder("t", "m1", 1_000, "một", 900).unwrap();
    store.add_reminder("t", "m2", 5_000, "hai", 900).unwrap();
    assert_eq!(store.next_reminder_due().unwrap(), Some(1_000));
    assert_eq!(store.claim_due_reminders(1_000).unwrap().len(), 1);
    let again = store.next_reminder_due().unwrap().unwrap();
    assert_eq!(again, 1_000 + REMINDER_RECLAIM_SECS, "not acknowledged yet");
    assert!(store.claim_due_reminders(again - 1).unwrap().is_empty());
    assert_eq!(store.claim_due_reminders(again).unwrap().len(), 1);
}

#[test]
fn a_new_reminder_or_schedule_from_the_window_is_noticed() {
    let mut store = MessageStore::open(":memory:").unwrap();
    let kinds = [
        StoreWriteKind::ReminderAdd {
            thread_id: "t".into(), msg_id: "m".into(), due_at: 200, preview: "x".into(), now_sec: 100,
        },
        StoreWriteKind::ScheduleAdd {
            thread_id: "t".into(), thread_name: "T".into(), is_group: false, text: "hẹn".into(),
            mentions: Vec::new(), deliver_at: 200, now_ts: 100,
        },
        StoreWriteKind::ScheduleUpdate { id: 1, text: "hẹn".into(), mentions: Vec::new(), deliver_at: 150 },
    ];
    for kind in kinds {
        let before = writes();
        run(&kind, &mut store).unwrap();
        assert!(writes() > before, "{kind:?}");
    }
}
