//! Scheduled messages and reminders of messages, without a frontend.

use chrono::{Local, TimeZone};
use zalo_rust::account_manager::AccountStamp;
use zalo_rust::app_core::model::composer;
use zalo_rust::app_core::model::planned::{reminder_message, reminder_preview, written, AfterWrite, Planned};
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::chat::Thread;
use zalo_rust::message_edit::EditFailStage;
use zalo_rust::scheduler::ScheduledMessage;
use zalo_rust::store::ReminderItem;
use zalo_rust::store_reads::StoreReadKind;
use zalo_rust::store_writes::{StoreWriteKind, StoreWritten};
use zalo_rust::ui_core::schedule::{quick_times, reminder_times, strip_text, waiting_lines};
use zalo_rust::ui_core::toast::ToastKind;

fn item(id: i64, thread: &str, text: &str) -> ScheduledMessage {
    ScheduledMessage {
        id,
        thread_id: thread.into(),
        thread_name: "An".into(),
        is_group: false,
        text: text.into(),
        deliver_at: at(26, 18, 0),
        created_at: 0,
        status: "pending".into(),
        error_msg: String::new(),
        mentions: Vec::new(),
    }
}

/// A box with `text` in it.
fn typed(text: &str) -> composer::Composer<()> {
    composer::Composer { input_message: text.into(), ..Default::default() }
}

fn reminder(id: i64, msg: &str) -> ReminderItem {
    ReminderItem {
        id,
        thread_id: "101".into(),
        msg_id: msg.into(),
        due_at: 100,
        text_preview: "Họp nhóm".into(),
        created_at: 0,
    }
}

/// That time on a day of December 2026, here.
fn at(day: u32, hour: u32, minute: u32) -> i64 {
    Local.with_ymd_and_hms(2026, 12, day, hour, minute, 0).single().unwrap().timestamp()
}

#[test]
fn quick_times_say_which_evening_they_mean() {
    let labels = |now| quick_times(now).map(|quick| quick.label);
    assert_eq!(labels(at(26, 9, 0)), ["⚡ +15 phút", "⏱ +1 giờ", "🌆 Tối nay 18:00", "🌅 Mai 08:00"]);
    for now in [at(26, 9, 0), at(26, 19, 0), at(26, 22, 0)] {
        let evening = &quick_times(now)[2];
        let when = Local.timestamp_opt(evening.at, 0).single().unwrap();
        assert!(evening.at > now);
        assert!(evening.label.ends_with(&when.format("%H:%M").to_string()), "{}", evening.label);
        let today = when.date_naive() == Local.timestamp_opt(now, 0).single().unwrap().date_naive();
        assert_eq!(evening.label.contains("Tối nay"), today, "{}", evening.label);
    }
    assert!(quick_times(at(26, 22, 0))[2].label.contains("Tối mai"));
}

#[test]
fn tomorrow_morning_is_tomorrow_whatever_time_it_is() {
    for hour in [6, 9, 23] {
        let times = reminder_times(at(26, hour, 0));
        assert_eq!(times[3].1, at(27, 8, 0), "asked at {hour}");
        assert!(times.iter().all(|(_, due)| *due > at(26, hour, 0)));
    }
    assert!(reminder_times(at(26, 9, 0))[2].0.starts_with("Tối nay (21:00)"));
    let late = reminder_times(at(26, 22, 0));
    assert!(late[2].0.starts_with("Tối mai (21:00)"));
    assert_eq!(late[2].1, at(27, 21, 0));
}

#[test]
fn a_changed_scheduled_message_gives_the_typed_text_back() {
    let mut box_ = typed("đang gõ dở");
    box_.edit_scheduled(&item(7, "101", "chúc mừng"));
    assert_eq!((box_.input_message.as_str(), box_.scheduled_id()), ("chúc mừng", Some(7)));
    box_.edit_scheduled(&item(8, "101", "hẹn gặp"));
    assert_eq!((box_.input_message.as_str(), box_.scheduled_id()), ("hẹn gặp", Some(8)));
    assert!(box_.end_scheduled_edit());
    assert_eq!((box_.input_message.as_str(), box_.scheduled_id()), ("đang gõ dở", None));
    assert!(!box_.end_scheduled_edit());
}

#[test]
fn only_a_stored_change_ends_the_edit() {
    let mut box_ = typed("nháp");
    box_.edit_scheduled(&item(7, "101", "chúc mừng"));
    box_.scheduled_gone(8);
    assert_eq!(box_.scheduled_id(), Some(7), "that was another one");
    box_.scheduled_gone(7);
    assert_eq!((box_.input_message.as_str(), box_.scheduled_id()), ("chúc mừng", None), "saved as a new one next");
    box_.scheduled_stored(None, "chúc mừng");
    assert_eq!(box_.input_message, "nháp");

    box_.edit_scheduled(&item(7, "101", "chúc mừng"));
    box_.input_message = "chúc mừng năm mới".into();
    box_.scheduled_stored(Some(7), "chúc mừng");
    assert_eq!(box_.input_message, "chúc mừng năm mới", "typed since");
    assert_eq!(box_.scheduled_id(), Some(7), "saved again in the same place");

    let mut plain = typed(" chào ");
    plain.scheduled_stored(None, "chào");
    assert_eq!(plain.input_message, "");
}

/// An answer that comes after "Sửa" of another one made it a second message to send.
#[test]
fn the_answer_about_another_message_leaves_the_one_being_changed() {
    let mut box_ = typed("vừa hẹn");
    box_.edit_scheduled(&item(2, "101", "họp"));
    box_.scheduled_stored(Some(1), "khác");
    box_.scheduled_gone(1);
    box_.scheduled_stored(None, "vừa hẹn");
    assert_eq!((box_.input_message.as_str(), box_.scheduled_id()), ("họp", Some(2)));
    box_.end_scheduled_edit();
    assert_eq!(box_.input_message, "", "what was scheduled is not given back");
}

/// A text that comes back from a failed send joins what was typed, not the scheduled message.
#[test]
fn a_returned_text_waits_behind_a_scheduled_message() {
    let threads = vec![Thread { id: "101".into(), ..Thread::default() }];
    let data = ThreadDataState { threads, ..ThreadDataState::default() };
    let (mut box_, mut drafts) = (composer::Composer::<()>::default(), composer::Drafts::default());
    box_.edit_scheduled(&item(7, "101", "họp"));
    assert!(box_.is_free_for(&data, &drafts, "101"));
    let row = box_.show_recovered(&data, &mut drafts, "101", "chưa gửi");
    assert_eq!((row.text.as_str(), box_.input_message.as_str()), ("chưa gửi", "họp"));
    assert!(!box_.is_free_for(&data, &drafts, "101"));
    let failed = composer::FailedEdit {
        thread_id: "101",
        old_id: "m1",
        text: "đã sửa",
        mentions: &[],
        stage: EditFailStage::ResendFailed,
    };
    assert!(box_.return_edit("1", &data, &mut drafts, failed).is_none());
    assert_eq!(box_.input_message, "họp");
    box_.end_scheduled_edit();
    assert!(box_.input_message.contains("chưa gửi") && box_.input_message.contains("đã sửa"));
}

#[test]
fn a_shorter_list_after_a_send_is_announced() {
    let mut planned = Planned::default();
    let (asked, sent) =
        (StoreReadKind::Scheduled { announce_sent: false }, StoreReadKind::Scheduled { announce_sent: true });
    assert!(!planned.scheduled_came(&asked, vec![item(1, "101", "a"), item(2, "102", "b"), item(3, "101", "c")]));
    let (count, next) = planned.waiting_for("101").unwrap();
    assert_eq!((count, next.id), (2, 1));
    assert_eq!(strip_text(count, next), "🕒 Hẹn giờ gửi (2) · Tiếp theo lúc 18:00 · 26/12/2026: \"a\"");
    assert_eq!(waiting_lines(next).1, "a");
    let late = ScheduledMessage { status: "failed".into(), ..next.clone() };
    assert_eq!(strip_text(1, &late), "⚠️ Hẹn giờ gửi (1) · Chưa gửi được: \"a\"");
    assert!(planned.scheduled_came(&sent, vec![item(2, "102", "b")]));
    assert!(planned.waiting_for("101").is_none());
    assert!(!planned.scheduled_came(&asked, Vec::new()), "cancelled by the user");
}

#[test]
fn a_due_reminder_is_told_once_and_acknowledged_once_drawn() {
    let origin = AccountStamp::new("1".to_owned(), 3);
    let mut planned = Planned::default();
    let told = planned.came_due(origin.clone(), vec![reminder(1, "m1"), reminder(2, "m2")]).unwrap();
    assert_eq!(told, "⏰ Nhắc tin: Họp nhóm (+1 nhắc khác) — bấm vào đây để xem");
    assert!(planned.came_due(origin, vec![reminder(1, "m1")]).is_none(), "claimed again before it was drawn");
    assert_eq!(planned.due_notice().unwrap().1, "Xem ngay (2 nhắc)");
    assert!(planned.notice_drawn(false, "1", 3).is_none());
    let Some(WorkerCmd::AckReminders { ids, .. }) = planned.notice_drawn(true, "1", 3) else { panic!("no ack") };
    assert_eq!(ids, [1, 2]);
    assert!(planned.notice_drawn(true, "1", 3).is_none(), "once is enough");
    planned.looked_at("101", "m1");
    assert_eq!(planned.due_notice().unwrap().1, "Xem ngay");
    planned.forget_thread("101");
    assert!(planned.due_notice().is_none());
}

#[test]
fn a_finished_write_is_told_and_says_what_is_next() {
    let update =
        || StoreWriteKind::ScheduleUpdate { id: 1, text: "a".into(), mentions: Vec::new(), deliver_at: at(26, 18, 0) };
    let (told, tone, after) = written(update(), Ok(StoreWritten::ScheduleUpdated(true))).unwrap();
    assert_eq!((told.as_str(), tone), ("✅ Đã cập nhật lịch gửi lúc 18:00 · 26/12/2026", ToastKind::Info));
    assert_eq!(after, AfterWrite::ScheduleStored { id: Some(1), text: "a".into() });
    let (_, tone, after) = written(update(), Ok(StoreWritten::ScheduleUpdated(false))).unwrap();
    assert_eq!((tone, after), (ToastKind::Warning, AfterWrite::ScheduleGone(1)));
    let (told, tone, after) = written(update(), Err("đĩa đầy".into())).unwrap();
    assert_eq!((told.as_str(), tone), ("⚠️ Lỗi cập nhật lịch hẹn: đĩa đầy", ToastKind::Error));
    assert_eq!(after, AfterWrite::Nothing, "the edit goes on");
    let note = StoreWriteKind::GroupNote { thread_id: "g".into(), text: String::new(), updated_at: 0 };
    assert!(written(note, Ok(StoreWritten::GroupNoteSaved)).is_none());
}

#[test]
fn a_message_without_text_still_makes_a_reminder() {
    assert_eq!(reminder_message("  "), "⏰ [Nhắc hẹn] Kiểm tra lại tin nhắn");
    assert_eq!(reminder_message(" họp "), "⏰ [Nhắc hẹn] họp");
    assert_eq!(reminder_preview(" "), "[Tin nhắn không có text]");
    assert_eq!(reminder_preview(&"ă".repeat(200)).chars().count(), 140);
}
