//! Rules that both frontends follow for the cards in a conversation: polls, official accounts,
//! shared places, and messages known only by the mark their text starts with.

use serde_json::json;
use zalo_rust::account_manager::AccountStamp;
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::chat::{ChatMessage, OaRichCard, Thread};
use zalo_rust::location::LocationData;
use zalo_rust::message_model::MessageKind;
use zalo_rust::poll::{PollDetail, PollOption};
use zalo_rust::ui_core::location_card::{
    inline_map_size, location_width, location_words, text_beside_location, MarkCard,
};
use zalo_rust::ui_core::message_text::Content;
use zalo_rust::ui_core::poll_card::{poll_places, PollCardAction, PollPlace};

fn text(id: &str, text: &str) -> ChatMessage {
    ChatMessage { id: id.into(), text: text.into(), ..ChatMessage::default() }
}

fn poll_event(id: &str, poll: i64, question: &str, ts: i64) -> ChatMessage {
    let content = json!({ "action": "vote", "params": { "pollId": poll, "question": question } });
    let wire = json!({ "original_type": "group.poll", "fields": { "content": content } });
    ChatMessage {
        kind: MessageKind::System,
        ts,
        wire_ref: serde_json::from_value(wire).unwrap(),
        ..text(id, "Bình chọn")
    }
}

fn account() -> AccountStamp {
    AccountStamp::new("1", 7)
}

fn place(ts: i64) -> PollPlace {
    PollPlace { poll_id: "11".into(), question: "Ăn gì?".into(), ts }
}

fn detail(votes: &[(i64, bool)]) -> PollDetail {
    let options = votes.iter().map(|&(id, voted)| PollOption { id, voted, ..PollOption::default() }).collect();
    PollDetail { poll_id: "11".into(), options, ..PollDetail::default() }
}

#[test]
fn the_card_of_a_poll_stands_under_its_newest_event() {
    let base = 1_700_000_000_000;
    let messages = [
        poll_event("1", 11, "Ăn gì?", base),
        poll_event("2", 12, "Đi đâu?", base + 1),
        text("3", "Ừ"),
        poll_event("4", 11, "", base + 2),
    ];
    let places = poll_places(&messages, 0..messages.len());
    assert_eq!(places.len(), 2);
    assert_eq!(places[&3], place(base + 2), "the question of the older event is kept");
    assert_eq!(places[&1].question, "Đi đâu?");
    assert!(poll_places(&messages, 0..1).contains_key(&0), "only what is shown counts");
    assert!(poll_places(&messages, [9].into_iter()).is_empty());
}

#[test]
fn a_poll_is_loaded_once_and_again_after_a_newer_event() {
    let mut data = ThreadDataState::default();
    let for_account = |command| matches!(command, Some(WorkerCmd::FetchPoll { origin, .. }) if origin == account());
    assert!(for_account(data.poll_wanted(&place(5), &account())));
    assert!(data.poll_wanted(&place(5), &account()).is_none(), "it is on its way");
    data.poll_loaded("11".into(), Err("mất mạng".into()));
    assert!(data.poll_wanted(&place(5), &account()).is_none(), "a failure is not retried by itself");
    assert!(for_account(data.poll_action("11".into(), PollCardAction::Fetch, &account())));
    data.poll_loaded("11".into(), Ok(detail(&[(1, true)])));
    assert!(data.poll_wanted(&place(5), &account()).is_none());
    assert!(data.poll_wanted(&place(6), &account()).is_some());
    data.poll_loaded("11".into(), Err("mất mạng".into()));
    let state = &data.polls["11"];
    assert!(state.detail.is_some() && state.error.is_none(), "the known result stays");
}

#[test]
fn a_vote_is_sent_only_when_it_is_confirmed() {
    let mut data = ThreadDataState::default();
    let toggle = PollCardAction::Toggle(2);
    assert!(data.poll_action("11".into(), toggle.clone(), &account()).is_none());
    assert!(data.polls["11"].draft.is_none(), "there is nothing to choose from yet");
    data.poll_loaded("11".into(), Ok(detail(&[(1, false), (2, false)])));
    assert!(data.poll_action("11".into(), toggle, &account()).is_none());
    assert_eq!(data.polls["11"].draft, Some(vec![2]));
    let sent = data.poll_action("11".into(), PollCardAction::Submit(vec![2]), &account());
    assert!(matches!(sent, Some(WorkerCmd::VotePoll { origin, option_ids, .. })
        if option_ids == [2] && origin == account()));
    assert!(data.polls["11"].voting);
    let told = data.poll_voted("11".into(), Err("đã đóng".into()));
    assert!(told.contains("đã đóng"));
    assert_eq!(data.polls["11"].draft, Some(vec![2]), "the choice stays for another try");
    assert_eq!(data.poll_voted("11".into(), Ok(Vec::new())), "Đã lưu bình chọn");
    assert!(data.polls["11"].draft.is_none() && !data.polls["11"].voting);
}

#[test]
fn a_loaded_oa_card_reaches_every_message_with_the_same_address() {
    let card = |title: Option<&str>, address: &str| OaRichCard {
        title: title.map(str::to_owned),
        zinstant_html_url: Some(address.into()),
        ..OaRichCard::default()
    };
    let with = |id: &str, address: &str| ChatMessage { oa_card: Some(card(None, address)), ..text(id, "") };
    let messages = vec![with("1", "https://a"), with("2", "https://a"), with("3", "https://b"), text("4", "Chào")];
    let threads = vec![Thread { messages, ..Thread::default() }];
    let mut data = ThreadDataState { threads, ..ThreadDataState::default() };
    let full = card(Some("Hoá đơn"), "https://a");
    assert_eq!(data.oa_card_loaded("1", &full), ["1", "2"]);
    assert_eq!(data.oa_card_loaded("1", &card(None, "https://a")), Vec::<String>::new(), "a poorer one is dropped");
    let messages = &data.threads[0].messages;
    assert_eq!(messages[1].oa_card, Some(full));
    assert_eq!(messages[2].oa_card, Some(card(None, "https://b")));
}

#[test]
fn a_place_says_its_name_and_what_the_sender_wrote() {
    let named = LocationData { label: Some("Hồ Tây".into()), address: Some("Hồ Tây".into()), ..point() };
    assert_eq!(location_words(&named), ("Hồ Tây", None), "nothing is said twice");
    assert_eq!(location_words(&point()), ("Vị trí được chia sẻ", None));
    let at = |label: Option<&str>, address: Option<&str>| LocationData {
        label: label.map(Into::into),
        address: address.map(Into::into),
        ..point()
    };
    let long = "T06/1905 Tổ 23F, Khu đô thị Times City, Vĩnh Tuy, Hà Nội, Vietnam";
    let cut = ("T06/1905 Tổ 23F, Khu đô thị Times City", Some("Vĩnh Tuy, Hà Nội, Vietnam"));
    for place in [at(None, Some(long)), at(Some(long), None), at(Some(long), Some(long)), at(Some(" "), Some(long))] {
        assert_eq!(location_words(&place), cut);
        assert_eq!(text_beside_location(&text("1", long), &place), None, "the address is not said twice");
    }
    assert_eq!(location_words(&at(Some("Nhà An"), Some(long))), ("Nhà An", Some(long)));
    assert_eq!(location_words(&at(None, Some("Hồ Tây, Hà Nội"))), ("Hồ Tây", Some("Hà Nội")));
    assert_eq!(location_words(&at(None, Some("Hồ Tây,"))), ("Hồ Tây,", None));
    let own = text("1", &point().summary_text());
    for own in [own, text("1", ""), text("1", "[Vị trí]"), text("1", "[Đã thu hồi] [Vị trí]")] {
        assert_eq!(text_beside_location(&own, &point()), None, "{}", own.text);
    }
    assert_eq!(text_beside_location(&text("1", "Gặp ở đây"), &point()), Some("Gặp ở đây"));
}

fn point() -> LocationData {
    serde_json::from_value(json!({ "lat": 21.02, "lon": 105.85 })).unwrap()
}

#[test]
fn a_map_fits_its_bubble() {
    assert_eq!(location_width(500.0, 12.0), 296.0);
    assert_eq!(location_width(180.0, 12.0), 180.0);
    assert_eq!(inline_map_size(320.0), [320.0, 180.0]);
    assert_eq!(inline_map_size(180.0)[0], 244.0);
}

#[test]
fn a_mark_becomes_a_card() {
    let card = |message: &ChatMessage| MarkCard::of(message).map(|card| (card.title, card.detail));
    let vote = Some(("Bình chọn nhóm", "Ăn gì?".to_owned()));
    assert_eq!(card(&text("1", "[Khảo sát] Ăn gì?")), vote);
    assert_eq!(card(&text("1", "[Bình chọn] Ăn gì?")), vote);
    assert_eq!(card(&text("1", "[Album]")), Some(("Album ảnh", String::new())));
    let place = ChatMessage { kind: MessageKind::Location, ..text("1", "Nhà tôi") };
    assert_eq!(card(&place), Some(("Vị trí đã chia sẻ", "Nhà tôi".to_owned())));
    assert_eq!(card(&text("1", "Xem [Album] nhé")), None);
}

#[test]
fn what_a_bubble_shows_follows_what_is_known_of_the_message() {
    let oa = OaRichCard { title: Some("Tin".into()), ..OaRichCard::default() };
    let shared = ChatMessage { location: Some(point()), ..text("1", "[Vị trí]") };
    assert!(matches!(Content::of(&shared), Content::Location(_)));
    assert!(matches!(Content::of(&text("1", "[Vị trí] Nhà")), Content::Mark(_)));
    let both = ChatMessage { text: "Quán mới".into(), oa_card: Some(oa.clone()), ..shared };
    assert!(matches!(Content::of(&both), Content::Oa(_)));
    let linked = ChatMessage { link_url: Some("https://example.com".into()), oa_card: Some(oa), ..text("1", "Tin") };
    assert!(matches!(Content::of(&linked), Content::Oa(_)), "the card says more than its link");
}
