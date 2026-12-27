//! P4d: schedule, reminder and group-note writes of the GUI run on the store writer thread.

use zalo_rust::scheduler::list_pending_scheduled_on;
use zalo_rust::store::MessageStore;
use zalo_rust::store_writes::{
    group_note_save_settles, reminder_save_closes_picker, run, schedule_save_clears_composer,
    StoreWriteKind, StoreWritten,
};

fn add(text: &str) -> StoreWriteKind {
    StoreWriteKind::ScheduleAdd {
        thread_id: "t1".into(),
        thread_name: "An".into(),
        is_group: false,
        text: text.into(),
        mentions: Vec::new(),
        deliver_at: 2_000,
        now_ts: 1_000,
    }
}

#[test]
fn schedule_add_update_and_cancel_report_their_outcome() {
    let mut store = MessageStore::open(":memory:").unwrap();
    assert_eq!(run(&add("  hẹn  "), &mut store).unwrap(), StoreWritten::ScheduleAdded);
    let rows = list_pending_scheduled_on(&store.conn, None).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].text, "hẹn");
    let id = rows[0].id;

    let update = StoreWriteKind::ScheduleUpdate { id, text: "mới".into(), mentions: Vec::new(), deliver_at: 3_000 };
    assert_eq!(run(&update, &mut store).unwrap(), StoreWritten::ScheduleUpdated(true));
    let rows = list_pending_scheduled_on(&store.conn, None).unwrap();
    assert_eq!((rows[0].text.as_str(), rows[0].deliver_at), ("mới", 3_000));

    let cancel = StoreWriteKind::ScheduleCancel { id };
    assert_eq!(run(&cancel, &mut store).unwrap(), StoreWritten::ScheduleCancelled(true));
    assert!(list_pending_scheduled_on(&store.conn, None).unwrap().is_empty());
    assert_eq!(run(&cancel, &mut store).unwrap(), StoreWritten::ScheduleCancelled(false));
    assert_eq!(run(&update, &mut store).unwrap(), StoreWritten::ScheduleUpdated(false));
}

#[test]
fn invalid_schedules_are_refused_with_the_old_messages() {
    let mut store = MessageStore::open(":memory:").unwrap();
    let blank = run(&add("   "), &mut store).unwrap_err().to_string();
    assert!(blank.contains("không được để trống"), "{blank}");
    let past = StoreWriteKind::ScheduleAdd {
        thread_id: "t1".into(),
        thread_name: "An".into(),
        is_group: false,
        text: "x".into(),
        mentions: Vec::new(),
        deliver_at: 1_000,
        now_ts: 1_000,
    };
    assert!(run(&past, &mut store).is_err());
    assert!(list_pending_scheduled_on(&store.conn, None).unwrap().is_empty());
}

#[test]
fn a_reminder_and_a_group_note_are_stored() {
    let mut store = MessageStore::open(":memory:").unwrap();
    let reminder = StoreWriteKind::ReminderAdd {
        thread_id: "t1".into(),
        msg_id: "m1".into(),
        due_at: 2_000,
        preview: "xem lại".into(),
        now_sec: 1_000,
    };
    assert_eq!(run(&reminder, &mut store).unwrap(), StoreWritten::ReminderAdded);
    let reminders = store.list_reminders();
    assert_eq!(reminders.len(), 1);
    assert_eq!(reminders[0].msg_id, "m1");

    let note = StoreWriteKind::GroupNote { thread_id: "g1".into(), text: "ghi chú".into(), updated_at: 5 };
    assert_eq!(run(&note, &mut store).unwrap(), StoreWritten::GroupNoteSaved);
    assert_eq!(store.get_group_note("g1"), "ghi chú");
}

#[test]
fn text_typed_after_a_group_note_save_keeps_it_pending() {
    assert!(group_note_save_settles("abc", Some("abc")));
    assert!(!group_note_save_settles("abc", Some("abcd")), "typed after the save was queued");
    assert!(group_note_save_settles("", None));
    assert!(!group_note_save_settles("abc", None));
}

#[test]
fn a_reminder_save_closes_only_its_own_picker() {
    assert!(reminder_save_closes_picker("t1", "m1", Some(("t1", "m1"))));
    assert!(!reminder_save_closes_picker("t1", "m1", Some(("t1", "m2"))), "another message picked");
    assert!(!reminder_save_closes_picker("t1", "m1", None));
}

#[test]
fn a_saved_schedule_clears_only_the_text_it_saved() {
    assert!(schedule_save_clears_composer("hẹn", "  hẹn \n"));
    assert!(!schedule_save_clears_composer("hẹn", "hẹn mai"), "typed after the save was queued");
    assert!(!schedule_save_clears_composer("hẹn", ""));
}

#[test]
fn the_delete_confirm_read_counts_messages_still_scheduled_for_the_thread() {
    use zalo_rust::store_reads::{StoreRead, StoreReadKind};
    let mut store = MessageStore::open(":memory:").unwrap();
    run(&add("một"), &mut store).unwrap();
    run(&add("hai"), &mut store).unwrap();
    let kind = StoreReadKind::DeleteThreadConfirm {
        thread_id: "t1".into(),
        thread_name: "An".into(),
        is_group: false,
        last_msg_id: "m9".into(),
    };
    let read = zalo_rust::store_reads::run(kind, &store, "111").unwrap();
    let StoreRead::DeleteThreadConfirm { thread_id, scheduled, .. } = read else {
        panic!("wrong read");
    };
    assert_eq!((thread_id.as_str(), scheduled), ("t1", 2));
    let other = StoreReadKind::DeleteThreadConfirm {
        thread_id: "t1".into(),
        thread_name: "Nhóm".into(),
        is_group: true,
        last_msg_id: String::new(),
    };
    let StoreRead::DeleteThreadConfirm { scheduled, .. } =
        zalo_rust::store_reads::run(other, &store, "111").unwrap()
    else {
        panic!("wrong read");
    };
    assert_eq!(scheduled, 0, "a group with the same id is another conversation");
}

#[test]
fn send_now_takes_the_stored_row_so_a_queued_edit_is_what_goes_out() {
    use zalo_rust::scheduler::take_scheduled_for_send_on;
    let mut store = MessageStore::open(":memory:").unwrap();
    run(&add("cũ"), &mut store).unwrap();
    let id = list_pending_scheduled_on(&store.conn, None).unwrap()[0].id;
    let update = StoreWriteKind::ScheduleUpdate { id, text: "mới".into(), mentions: Vec::new(), deliver_at: 3_000 };
    run(&update, &mut store).unwrap();
    let taken = take_scheduled_for_send_on(&store.conn, id).unwrap().unwrap();
    assert_eq!((taken.text.as_str(), taken.thread_id.as_str()), ("mới", "t1"));
    assert!(list_pending_scheduled_on(&store.conn, None).unwrap().is_empty());
    assert_eq!(take_scheduled_for_send_on(&store.conn, id).unwrap(), None, "already cancelled");
}
