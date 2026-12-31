//! What the windows behind the "+" of the message box make ready: polls, contact cards and codes.

use chrono::{NaiveDate, NaiveDateTime};
use serde_json::{json, Value};
use zalo_rust::app_core::model::chat_tools::{account_reach, banks_like, code_picture, CardPick, PollDraft, PollEnd};
use zalo_rust::bank_card::BANKS;
use zalo_rust::chat::ChatMessage;
use zalo_rust::contact_card::SharedPerson;
use zalo_rust::group_invite::Candidate;
use zalo_rust::message_model::MessageKind;
use zalo_rust::poll::{create_params, end_params, NewPoll, MOST_OPTIONS};

fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2027, 1, 4).and_then(|day| day.and_hms_opt(9, 0, 0)).expect("moment")
}

fn draft(options: &[&str]) -> PollDraft {
    let options = options.iter().map(|option| (*option).to_owned()).collect();
    PollDraft { question: " Ăn trưa ở đâu? ".into(), options, ..Default::default() }
}

#[test]
fn a_poll_needs_a_question_and_two_answers() {
    assert!(!PollDraft::default().is_ready());
    assert_eq!(draft(&["Quán A", " "]).poll(now()), Err("Cần ít nhất 2 phương án."));
    assert_eq!(draft(&["Quán A", "quán a "]).poll(now()), Err("Có hai phương án giống nhau."));
    assert_eq!(PollDraft { question: " ".into(), ..draft(&["A", "B"]) }.poll(now()), Err("Chưa có câu hỏi."));
    let poll = draft(&["Quán A", "", " Quán B "]).poll(now()).expect("poll");
    assert_eq!((poll.question.as_str(), poll.options), ("Ăn trưa ở đâu?", vec!["Quán A".to_owned(), "Quán B".to_owned()]));
    assert_eq!(poll.expired_time, 0);
    assert!(!PollDraft { options: vec![String::new(); MOST_OPTIONS], ..Default::default() }.takes_more());
}

#[test]
fn a_poll_ends_after_now() {
    let ending = |end, at: &str| PollDraft { end, at: at.into(), ..draft(&["A", "B"]) }.poll(now());
    let one = ending(PollEnd::OneDay, "").expect("one day").expired_time;
    let three = ending(PollEnd::ThreeDays, "").expect("three days").expired_time;
    assert_eq!(three - one, 2 * 86_400_000);
    assert_eq!(ending(PollEnd::Picked, "05/01/2027 09:00").map(|poll| poll.expired_time), Ok(one));
    assert_eq!(ending(PollEnd::Picked, "04/01/2027 08:59"), Err("Giờ kết thúc phải sau lúc này."));
    assert_eq!(ending(PollEnd::Picked, "mai"), Err("Chọn ngày giờ kết thúc."));
}

#[test]
fn poll_requests_say_what_zalo_web_says() {
    let poll = NewPoll {
        question: "Ở đâu?".into(),
        options: vec!["A".into(), "B".into()],
        expired_time: 5,
        allow_multi_choices: true,
        is_anonymous: true,
        ..Default::default()
    };
    let expected = json!({
        "group_id": "900", "question": "Ở đâu?", "options": ["A", "B"], "expired_time": 5, "pinAct": false,
        "allow_multi_choices": true, "allow_add_new_option": false, "is_hide_vote_preview": false,
        "is_anonymous": true, "poll_type": 0, "src": 1, "imei": "imei",
    });
    assert_eq!(create_params("900", &poll, "imei"), expected);
    assert_eq!(end_params("123", "imei"), json!({ "poll_id": 123, "imei": "imei" }));
}

fn person(id: &str, name: &str) -> Candidate {
    Candidate { id: id.into(), name: name.into(), ..Default::default() }
}

#[test]
fn numbers_go_along_only_when_they_are_wanted_and_known() {
    let mut pick = CardPick { own: person("1", "Tôi"), ..Default::default() };
    pick.toggle(&person("5", "Hoàng Vy"));
    assert_eq!(pick.button(), "Gửi danh thiếp");
    pick.toggle(&person("6", "Minh"));
    assert_eq!(pick.button(), "Gửi 2 danh thiếp");
    let phone = |id: &str| (id == "5").then(|| "0901234567".to_owned());
    assert!(pick.cards(phone).iter().all(|card| card.phone.is_none()));
    assert_eq!(pick.unknown_numbers(phone), None);
    pick.with_phone = true;
    let phones: Vec<_> = pick.cards(phone).into_iter().map(|card| card.phone).collect();
    assert_eq!(phones, [Some("0901234567".to_owned()), None]);
    assert!(pick.unknown_numbers(phone).is_some_and(|text| text.contains("Minh")));
    pick.toggle(&person("6", "Minh"));
    assert_eq!((pick.picked.len(), pick.unknown_numbers(phone)), (1, None));

    pick.query = "danh thiep cua toi".into();
    assert!(pick.own_row().is_some());
    pick.query = "vy".into();
    assert!(pick.own_row().is_none());
}

#[test]
fn a_card_is_forwarded_with_the_code_of_the_person() {
    let card = SharedPerson { id: "5".into(), name: "Hoàng Vy".into(), avatar: None, phone: Some("0901".into()) };
    let (path, body) = card.request("900", true, 77, "https://qr.zalo.me/5", "imei");
    assert_eq!(path, "/api/group/forward");
    let expected = r#"{"contactUid":"5","phone":"0901","qrCodeUrl":"https://qr.zalo.me/5"}"#;
    let info: Value = serde_json::from_str(body["msgInfo"].as_str().expect("msgInfo")).expect("json");
    assert_eq!(info, serde_json::from_str::<Value>(expected).expect("json"));
    assert_eq!((&body["grid"], &body["msgType"], &body["clientId"]), (&json!("900"), &json!(6), &json!("77")));
    assert!(body.get("toId").is_none());
    let (path, body) = SharedPerson { phone: None, ..card }.request("42", false, 77, "", "imei");
    assert_eq!((path, &body["toId"], &body["imei"]), ("/api/message/forward", &json!("42"), &json!("imei")));
    assert!(!body["msgInfo"].as_str().expect("msgInfo").contains("phone"));
}

#[test]
fn a_sent_card_can_be_sent_again_from_its_message() {
    let card = SharedPerson { id: "5".into(), name: "Hoàng Vy".into(), avatar: Some("https://a".into()), phone: None };
    let mut message = ChatMessage::default();
    assert_eq!(SharedPerson::on(&message), None);
    card.show_in(&mut message);
    assert_eq!((message.kind, message.text.as_str()), (MessageKind::Contact, "[Danh thiếp] Hoàng Vy"));
    assert_eq!(SharedPerson::on(&message), Some(card));
}

#[test]
fn banks_are_found_by_what_people_type() {
    let names = |query: &str| banks_like(query).into_iter().map(|place| BANKS[place].name).collect::<Vec<_>>();
    assert_eq!(names("").len(), BANKS.len());
    assert!(names("vietcom").contains(&"Vietcombank"));
    assert!(names("quan doi").is_empty() || names("quan doi").contains(&"MB Bank"));
    assert!(names("không có").is_empty());
    assert!(account_reach("Nhà", true, Some(12)).contains("12 thành viên"));
    assert_eq!(account_reach("Minh", false, None), "Gửi tới Minh.");
}

#[test]
fn a_code_is_drawn_with_a_white_edge() {
    let picture = code_picture("https://zalo.me", 3).expect("code");
    assert_eq!(picture.width(), picture.height());
    let is_white = |x: u32, y: u32| picture.get_pixel(x, y).0 == [255; 4];
    assert!((0..12).all(|at| is_white(at, at) && is_white(picture.width() - 1 - at, at)), "four squares of edge");
    assert!(!is_white(12, 12), "the corner of the code is dark");
}
