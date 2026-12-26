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

fn body_of<'a>(src: &'a str, signature: &str) -> &'a str {
    let body = src.split(signature).nth(1).unwrap_or_default();
    &body[..body.find("\n    }\n").unwrap_or(body.len())]
}

#[test]
fn schedule_reminder_and_group_note_writes_do_not_open_sqlite_on_the_ui_thread() {
    let gui = include_str!("../src/gui.rs").replace("\r\n", "\n");
    let modals = include_str!("../src/gui/modals.rs").replace("\r\n", "\n");
    let workspace = include_str!("../src/gui/workspace.rs").replace("\r\n", "\n");

    let flush = body_of(&gui, "fn flush_group_note_pending(&mut self) {");
    assert!(!flush.contains("MessageStore::open"), "{flush}");
    assert!(flush.contains("groups.flush(") && flush.contains("self.request_store_write(note);"), "{flush}");

    let reminder = body_of(&workspace, "pub(super) fn save_reminder_at(");
    assert!(!reminder.contains("MessageStore::open"), "{reminder}");
    assert!(reminder.contains("StoreWriteKind::ReminderAdd"), "{reminder}");

    let schedule = modals
        .split("let sched_db = crate::store::db_path_for_account(&self.user_uin);")
        .nth(1)
        .unwrap_or_default();
    let schedule = &schedule[..schedule.find("if let Some(item) = action_edit {").unwrap_or(0)];
    assert!(!schedule.is_empty());
    for sync_call in ["update_scheduled_message(", "schedule_message(", "cancel_scheduled_message("] {
        assert!(!schedule.contains(&format!("crate::scheduler::{sync_call}")), "{sync_call}");
    }
    assert!(schedule.contains("StoreWriteKind::ScheduleAdd"));
    assert!(schedule.contains("StoreWriteKind::ScheduleUpdate"));
    assert!(schedule.contains("StoreWriteKind::ScheduleCancel"));

    let banner = workspace.split("if let Some(cid) = cancel_sched_id {").nth(1).unwrap_or_default();
    let banner = &banner[..banner.find("if open_sched_mgr {").unwrap_or(0)];
    assert!(banner.contains("StoreWriteKind::ScheduleCancel"), "{banner}");
    assert!(!banner.contains("cancel_scheduled_message("), "{banner}");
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

    let workspace = include_str!("../src/gui/workspace.rs").replace("\r\n", "\n");
    let arm = workspace.split("ThreadCtxAction::DeleteConv(tid, tname, is_group, last_msg_id) => {").nth(1).unwrap_or_default();
    let arm = &arm[..arm.find("ThreadCtxAction::LeaveGroup").unwrap_or(0)];
    assert!(arm.contains("StoreReadKind::DeleteThreadConfirm"), "{arm}");
    assert!(!arm.contains("MessageStore::open"), "{arm}");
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

#[test]
fn schedule_and_reminder_buttons_wait_for_the_previous_write() {
    let gui = include_str!("../src/gui.rs").replace("\r\n", "\n");
    let modals = include_str!("../src/gui/modals.rs").replace("\r\n", "\n");
    let workspace = include_str!("../src/gui/workspace.rs").replace("\r\n", "\n");
    let schedule = modals
        .split("let sched_db = crate::store::db_path_for_account(&self.user_uin);")
        .nth(1)
        .unwrap_or_default();
    let schedule = &schedule[..schedule.find("if !open {").unwrap_or(0)];
    assert!(schedule.contains("schedule_at.filter(|_| !self.dialog_write_busy())"));
    assert!(!schedule.contains("scheduled_edit"), "only the answer of the store ends the edit");
    assert!(!schedule.contains("self.request_store_write("), "schedule buttons count their writes");
    assert!(schedule.contains("self.dialog_write_busy()"), "Gửi ngay waits too");
    assert!(schedule.contains("crate::scheduler::take_scheduled_for_send(&sched_db"));
    assert!(!schedule.contains("cancel_scheduled_message("));
    let send = schedule.split("crate::scheduler::take_scheduled_for_send(&sched_db, shown.id) {").nth(1).unwrap_or_default();
    assert!(send.trim_start().starts_with("Ok(Some(item)) => item,"), "send the row as stored: {send}");
    assert!(schedule.contains("to_id: item.thread_id"));

    let banner = workspace.split("if let Some(cid) = cancel_sched_id {").nth(1).unwrap_or_default();
    assert!(banner[..banner.find("}").unwrap_or(0)].contains("self.queue_dialog_write("));
    let reminder = body_of(&workspace, "pub(super) fn save_reminder_at(");
    assert!(reminder.contains("self.queue_dialog_write(kind)"), "{reminder}");

    let apply = gui.split("fn apply_store_write(").nth(1).unwrap_or_default();
    let applies = apply.find("crate::store_reads::applies(").unwrap_or(usize::MAX);
    let settle = apply.find("store_writes_in_flight.saturating_sub(1)").unwrap_or(0);
    assert!(applies < settle, "a write of the previous account does not settle the new one's");
}
