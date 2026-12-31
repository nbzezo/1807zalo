//! Reminders a whole conversation shares: the requests, the lists, the card in a chat, the word
//! that one is due, and the small window that tells of it.

use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone};
use serde_json::{json, Value};
use zalo_rust::app_core::model::chat_tools::{list_line, made_by, moments, near_moment, repeat_line, ReminderForm};
use zalo_rust::app_core::model::shared_due::{SharedDue, SharedDues, SECRET_TITLE};
use zalo_rust::shared_reminder::{card_of, extract_due, listed, made, Board, ReminderDraft, Repeat, SharedReminder};
use zalo_rust::ui_core::task_board::Snooze;

fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2027, 1, day).and_then(|day| day.and_hms_opt(hour, minute, 0)).expect("moment")
}

fn ms(moment: NaiveDateTime) -> i64 {
    Local.from_local_datetime(&moment).earliest().expect("local time").timestamp_millis()
}

fn draft() -> ReminderDraft {
    ReminderDraft { title: " Nộp báo cáo ".into(), start_ms: 1_799_000_000_000, repeat: Repeat::Weekly }
}

fn inner(body: &Value) -> Value {
    serde_json::from_str(body["objectData"].as_str().expect("objectData")).expect("json in json")
}

const GROUP: Board = Board { id: "900", is_group: true, own_id: "1", imei: "imei" };
const FRIEND: Board = Board { id: "42", is_group: false, own_id: "1", imei: "imei" };

#[test]
fn a_group_keeps_reminders_as_topics_of_its_board() {
    let ask = GROUP.create(&draft());
    assert_eq!(ask.path, "/api/board/topic/createv2");
    assert_eq!(ask.body["grid"], "900");
    assert_eq!(ask.body["startTime"], 1_799_000_000_000_i64);
    assert_eq!(ask.body["repeat"], 2);
    assert_eq!(ask.body["params"], r#"{"title":"Nộp báo cáo"}"#, "text inside the text");

    let ask = GROUP.change("77", &draft());
    assert_eq!((ask.path, &ask.body["topicId"]), ("/api/board/topic/updatev2", &json!("77")));
    let ask = GROUP.remove("77");
    assert_eq!(ask.path, "/api/board/topic/remove");
    assert_eq!(ask.body, json!({ "grid": "900", "topicId": "77", "imei": "imei" }));
    let ask = GROUP.list();
    assert_eq!((ask.path, &inner(&ask.body)["group_id"]), ("/api/board/listReminder", &json!("900")));
}

#[test]
fn two_friends_keep_them_under_the_other_person() {
    let ask = FRIEND.create(&draft());
    assert_eq!(ask.path, "/api/board/oneone/create");
    let reminder = inner(&ask.body);
    assert_eq!((&reminder["toUid"], &reminder["creatorUid"]), (&json!("42"), &json!("1")));
    assert_eq!(reminder["params"]["title"], "Nộp báo cáo");
    let ask = FRIEND.change("r1", &draft());
    assert_eq!((ask.path, &inner(&ask.body)["reminderId"]), ("/api/board/oneone/update", &json!("r1")));
    let ask = FRIEND.remove("r1");
    assert_eq!((ask.path, ask.body), ("/api/board/oneone/remove", json!({ "uid": "42", "reminderId": "r1" })));
    let ask = FRIEND.list();
    assert_eq!((ask.path, &inner(&ask.body)["uid"]), ("/api/board/oneone/list", &json!("42")));
}

#[test]
fn answers_are_read_also_when_they_are_text_inside_text() {
    let late = json!({ "id": 8, "params": r#"{"title":"Muộn"}"#, "startTime": 1_799_000_100_000_i64, "creatorId": "5" });
    let soon = json!({ "reminderId": "7", "params": { "title": "Sớm" }, "startTime": 1_799_000_000_i64, "repeat": 1 });
    let timeless = json!({ "id": 9, "params": { "title": "Không giờ" } });
    let all = listed(&json!({ "data": json!([late, timeless, soon]).to_string() }));
    assert_eq!(all.iter().map(|one| one.title.as_str()).collect::<Vec<_>>(), ["Sớm", "Muộn"]);
    assert_eq!((all[0].start_ms, all[0].repeat), (1_799_000_000_000, Repeat::Daily), "seconds become milliseconds");
    assert_eq!((all[1].id.as_str(), all[1].creator.as_str()), ("8", "5"));
    assert_eq!(made(&json!({ "data": { "data": soon } })).map(|one| one.id), Some("7".to_owned()));
    assert!(listed(&json!({ "data": null })).is_empty());
}

#[test]
fn a_card_in_a_chat_names_the_reminder() {
    let data = json!({ "topicId": "77", "startTime": 1_799_000_000_000_i64, "params": r#"{"title":"Họp giao ban"}"# });
    let action = json!({ "actionId": "action.open.reminder", "data": data.to_string() });
    let content = |actions: Value| json!({ "title": "⏰ Họp", "params": json!({ "actions": actions }).to_string() });
    let card = card_of(&content(json!([{ "actionId": "other" }, action]))).expect("card");
    assert_eq!((card.id.as_str(), card.title.as_str()), ("77", "Họp giao ban"));
    assert_eq!(card.text(), "[Nhắc hẹn] Họp giao ban");
    assert_eq!(card_of(&content(json!([{ "actionId": "other", "data": data.to_string() }]))), None);
}

#[test]
fn a_reminder_that_repeats_comes_again() {
    let of = |repeat| SharedReminder { id: "1".into(), start_ms: ms(at(4, 8, 30)), repeat, ..Default::default() };
    let now = ms(at(20, 9, 0));
    assert_eq!(of(Repeat::Never).next_ms(now), ms(at(4, 8, 30)));
    assert_eq!(of(Repeat::Daily).next_ms(now), ms(at(21, 8, 30)));
    assert_eq!(of(Repeat::Weekly).next_ms(now), ms(at(25, 8, 30)));
    let february = NaiveDate::from_ymd_opt(2027, 2, 4).and_then(|day| day.and_hms_opt(8, 30, 0)).expect("moment");
    assert_eq!(of(Repeat::Monthly).next_ms(now), ms(february));
    assert_eq!(of(Repeat::Daily).next_ms(ms(at(1, 0, 0))), ms(at(4, 8, 30)), "its first time is still to come");
}

fn control(act: &str, data: &Value) -> Value {
    json!({ "controls": [{ "content": { "act_type": "group", "act": act, "data": data.to_string() } }] })
}

#[test]
fn zalo_tells_which_conversation_a_due_reminder_belongs_to() {
    let data = json!({
        "groupId": "g900", "params": { "title": "⏰ Họp giao ban" }, "startTime": 1_799_000_000_000_i64, "remindType": 0,
    });
    let due = extract_due(&control("remind_topic", &data));
    assert_eq!(due.len(), 1);
    assert_eq!((due[0].title.as_str(), due[0].ahead), ("Họp giao ban", "Còn 30 phút"));
    assert_eq!(due[0].place("1"), Some("900"));

    let data = json!({ "toUid": "1", "creatorUid": "42", "msg": "Gọi lại", "startTime": 1_799_000_000_i64, "remindType": 1 });
    let due = extract_due(&control("remind_reminder11", &data));
    assert_eq!((due[0].place("1"), due[0].place("42"), due[0].ahead), (Some("42"), Some("1"), ""));
    assert!(extract_due(&control("pin_topic", &data)).is_empty());
}

fn due(thread: &str) -> SharedDue {
    SharedDue {
        thread_id: thread.into(),
        place: "Kinh doanh".into(),
        title: "Họp giao ban".into(),
        start_ms: ms(at(4, 8, 30)),
        ahead: "",
    }
}

#[test]
fn the_corner_tells_what_and_where_unless_the_conversation_is_hidden() {
    let now = at(4, 8, 30);
    assert_eq!(due("a").about(false, now), "Nhắc hẹn chung · Kinh doanh · 08:30 hôm nay");
    assert_eq!(SharedDue { ahead: "Còn 30 phút", ..due("a") }.about(true, now), "Nhắc hẹn chung · 08:30 hôm nay (Còn 30 phút)");
    assert_eq!((due("a").title(false), due("a").title(true)), ("Họp giao ban", SECRET_TITLE));
    assert!(!due("a").notice(true).contains("Kinh doanh"));
}

#[test]
fn due_reminders_come_one_after_the_other() {
    let mut dues = SharedDues::default();
    assert!(dues.is_news(&due("a"), 0));
    assert!(!dues.is_news(&due("a"), 60_000), "Zalo says it over two ways");
    assert!(dues.is_news(&due("a"), 86_400_000), "the same one a day later is news");
    dues.show(due("a"), 0.0);
    dues.show(due("b"), 10.0);
    let on_screen = |dues: &SharedDues| dues.popup.as_ref().map(|popup| popup.due.thread_id.clone());
    assert_eq!(on_screen(&dues).as_deref(), Some("a"));
    assert!(!dues.is_over(59.0) && dues.is_over(60.0));
    assert_eq!(dues.close(60.0).map(|due| due.thread_id).as_deref(), Some("a"));
    assert_eq!(on_screen(&dues).as_deref(), Some("b"), "the next one waited");
    assert!(!dues.is_over(100.0), "and has all its time");
}

#[test]
fn a_due_reminder_can_be_put_off() {
    let mut dues = SharedDues::default();
    dues.show(due("a"), 0.0);
    let (choice, _) = Snooze::ALL[0];
    let now = at(4, 8, 30);
    let told = dues.snooze(choice, now, 1.0).expect("told");
    assert!(told.contains("08:40"), "{told}");
    assert!(dues.popup.is_none());
    dues.wake(ms(at(4, 8, 39)), 2.0);
    assert!(dues.popup.is_none());
    dues.wake(ms(at(4, 8, 40)), 3.0);
    assert!(dues.popup.is_some());
    dues.forget_thread("a");
    assert!(dues.popup.is_none(), "its conversation was deleted");
}

#[test]
fn the_form_takes_a_title_and_a_moment_to_come() {
    let now = at(4, 9, 0);
    let mut form = ReminderForm { title: "Họp".into(), at: "05/01/2027 08:30".into(), ..Default::default() };
    assert!(form.is_ready());
    assert_eq!(form.draft(now).map(|draft| draft.start_ms), Ok(ms(at(5, 8, 30))));
    form.at = "04/01/2027 08:30".into();
    assert_eq!(form.draft(now), Err("Giờ nhắc phải sau lúc này."));
    form.title = "  ".into();
    assert!(!form.is_ready());

    let weekly = SharedReminder { id: "7".into(), title: "Họp".into(), start_ms: ms(at(4, 8, 30)), repeat: Repeat::Weekly, creator: "1".into() };
    let form = ReminderForm::of(&weekly, ms(now));
    assert_eq!((form.id.as_deref(), form.at.as_str()), (Some("7"), "11/01/2027 08:30"), "its next time, not the one that is over");
}

#[test]
fn moments_and_days_are_said_shortly() {
    let names = |now| moments(now).into_iter().map(|(name, _)| name).collect::<Vec<_>>();
    assert_eq!(names(at(5, 9, 0)), ["Chiều nay 14:00", "Sáng mai 08:00", "Thứ Hai 08:30"]);
    assert_eq!(names(at(5, 15, 0)), ["Sáng mai 08:00", "Thứ Hai 08:30"]);
    let now = at(5, 9, 0);
    assert_eq!(near_moment(at(5, 15, 0), now), "15:00 hôm nay");
    assert_eq!(near_moment(at(6, 8, 0), now), "08:00 ngày mai");
    assert_eq!(near_moment(at(11, 8, 30), now), "08:30 Thứ Hai");
    assert_eq!(near_moment(at(12, 8, 30), now), "08:30 12/01/2027");
    let weekly = SharedReminder { start_ms: ms(at(11, 8, 30)), repeat: Repeat::Weekly, ..Default::default() };
    assert_eq!(list_line(&weekly, true, now, ms(now)), "Cả nhóm · 08:30 Thứ Hai · hằng tuần");
    assert_eq!(repeat_line(Repeat::Never), None);
    let name = |id: &str| (id == "5").then(|| "Hoàng Vy".to_owned());
    assert_eq!(made_by("1", "1", name).as_deref(), Some("Bạn tạo"));
    assert_eq!(made_by("5", "1", name).as_deref(), Some("Hoàng Vy tạo"));
    assert_eq!((made_by("6", "1", name), made_by("", "", name)), (None, None));
}
