//! What a contact card offers, and the search for the account behind its number.

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::app_core::model::contact_cards::{shown_name, without_number, Asked, CardButton, ContactCards};
use zalo_rust::app_core::model::profile_sheet::SheetAction;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::chat::{ChatMessage, FriendshipStatus, PhoneLookupResult};
use zalo_rust::ui_core::message_text::ContactCard;

const ME: &str = "100200300";
const HOA: &str = "777888999";
const PHONE: &str = "0900000000";
const PHOTO: &str = "https://s120-ava-talk.zadn.vn/hoa.jpg";

fn card(name: &str, phone: Option<&str>, uid: Option<&str>) -> ContactCard {
    ContactCard::of(&ChatMessage {
        link_title: Some(name.into()),
        link_desc: phone.map(str::to_owned),
        contact_uid: uid.map(str::to_owned),
        ..ChatMessage::default()
    })
}

fn found() -> PhoneLookupResult {
    PhoneLookupResult {
        user_id: HOA.into(),
        display_name: "Hoà".into(),
        zalo_name: "Hoà".into(),
        phone: PHONE.into(),
        avatar: PHOTO.into(),
        status: String::new(),
        friendship: FriendshipStatus::Stranger,
    }
}

fn asked(action: SheetAction, card: &ContactCard) -> Asked {
    Asked { action, card: card.clone(), thread_id: "g".into() }
}

fn buttons(cards: &ContactCards, card: &ContactCard, friendship: FriendshipStatus) -> Vec<&'static str> {
    cards.offer(card, ME, friendship).buttons.into_iter().map(CardButton::label).collect()
}

#[test]
fn the_buttons_follow_how_the_two_accounts_stand_to_each_other() {
    let cards = ContactCards::default();
    let hoa = card("Hoà", Some(PHONE), Some(HOA));
    let offered = |friendship| buttons(&cards, &hoa, friendship);
    assert_eq!(offered(FriendshipStatus::Friend), ["Nhắn tin", "Gọi"]);
    assert_eq!(offered(FriendshipStatus::Stranger), ["Nhắn tin", "Kết bạn"]);
    assert_eq!(offered(FriendshipStatus::IncomingPending), ["Nhắn tin", "Đồng ý"]);
    assert_eq!(offered(FriendshipStatus::OutgoingPending), ["Nhắn tin", "Đã mời"]);
    assert_eq!(offered(FriendshipStatus::Unknown), ["Nhắn tin"], "still being asked");
    assert_eq!(CardButton::Invited.action(), None, "it only tells");
}

#[test]
fn the_own_card_opens_the_profile_and_offers_nothing_else() {
    let offer = ContactCards::default().offer(&card("Tôi", Some(PHONE), Some(ME)), ME, FriendshipStatus::Unknown);
    assert!(offer.own && offer.opens && offer.buttons.is_empty());
}

#[test]
fn a_card_without_account_and_number_answers_no_press() {
    let cards = ContactCards::default();
    let nobody = card("Thu Hà", None, None);
    let offer = cards.offer(&nobody, ME, FriendshipStatus::Unknown);
    assert!(!offer.opens && offer.buttons.is_empty());
    assert_eq!(without_number(&nobody), "Không có số điện thoại");
    assert_eq!(without_number(&card("Thu Hà", None, Some(HOA))), "Số điện thoại đang ẩn");
    assert_eq!(without_number(&card("Thu Hà", Some("Bạn học"), None)), "Bạn học");
    assert!(cards.person(&nobody, "g").is_none());
}

#[test]
fn an_old_card_finds_the_account_by_its_number_and_then_does_what_was_asked_last() {
    let mut cards = ContactCards::default();
    let old = card("Hoà bán hoa", Some(PHONE), None);
    assert_eq!(buttons(&cards, &old, FriendshipStatus::Unknown), ["Nhắn tin"]);
    assert!(cards.answered(PHONE, &Ok(found())).is_none(), "no card asked: the answer is for the dialog");
    assert!(cards.person(&old, "g").is_none());

    let stamp = AccountStamp::new(ME.to_owned(), 1);
    let command = cards.search(PHONE, asked(SheetAction::Chat, &old), stamp.clone());
    assert!(matches!(command, Some(WorkerCmd::LookupPhone { phone, .. }) if phone == PHONE));
    assert_eq!(buttons(&cards, &old, FriendshipStatus::Unknown), ["Đang tìm…"]);
    assert!(cards.search(PHONE, asked(SheetAction::Profile, &old), stamp).is_none(), "asked once");
    assert_eq!(cards.answered("0911111111", &Ok(found())), None, "another number");

    assert_eq!(cards.answered(PHONE, &Ok(found())), Some(asked(SheetAction::Profile, &old)));
    assert_eq!(cards.answered(PHONE, &Ok(found())), None, "done once");
    assert_eq!(buttons(&cards, &old, FriendshipStatus::Stranger), ["Nhắn tin", "Kết bạn"]);
    let person = cards.person(&old, "g").expect("known now");
    assert_eq!((person.uid.as_str(), person.name.as_str()), (HOA, "Hoà bán hoa"), "the name on the card stays");
    assert_eq!(person.avatar.as_deref(), Some(PHOTO), "the card came without a picture");
}

#[test]
fn a_failed_search_says_why_and_can_be_repeated() {
    let mut cards = ContactCards::default();
    let old = card("Hoà", Some(PHONE), None);
    let stamp = AccountStamp::new(ME.to_owned(), 1);
    assert!(cards.search(PHONE, asked(SheetAction::Profile, &old), stamp.clone()).is_some());
    assert_eq!(cards.answered(PHONE, &Err("Không tìm thấy".into())), None);
    let offer = cards.offer(&old, ME, FriendshipStatus::Unknown);
    assert_eq!(offer.failed.as_deref(), Some("Không tìm thấy"));
    assert_eq!(offer.buttons, [CardButton::Again(SheetAction::Profile)]);
    assert_eq!(offer.buttons[0].action(), Some(SheetAction::Profile), "the same is asked again");
    assert!(offer.opens);
    assert!(cards.search(PHONE, asked(SheetAction::Profile, &old), stamp).is_some());
}

#[test]
fn a_card_without_a_name_does_not_repeat_the_number() {
    let mut cards = ContactCards::default();
    let unnamed = card("", Some("0912345678"), None);
    assert_eq!(shown_name(&unnamed, None), "Người dùng Zalo");
    let stamp = AccountStamp::new(ME.to_owned(), 1);
    assert!(cards.search("0912345678", asked(SheetAction::Chat, &unnamed), stamp).is_some());
    assert!(cards.answered("0912345678", &Ok(found())).is_some());
    assert_eq!(shown_name(&unnamed, cards.person(&unnamed, "g").as_ref()), "Hoà");
}

#[test]
fn the_stock_picture_of_zalo_does_not_hide_a_real_one() {
    let mut cards = ContactCards::default();
    let picture = Some("https://s120-ava-talk.zadn.vn/default".into());
    let stock = ContactCard { picture, ..card("Hoà", Some(PHONE), None) };
    let stamp = AccountStamp::new(ME.to_owned(), 1);
    assert!(cards.search(PHONE, asked(SheetAction::Chat, &stock), stamp).is_some());
    assert!(cards.answered(PHONE, &Ok(found())).is_some());
    assert_eq!(cards.person(&stock, "g").unwrap().avatar.as_deref(), Some(PHOTO));
}

#[test]
fn each_account_is_asked_about_once() {
    let mut cards = ContactCards::default();
    assert!(cards.is_new(HOA));
    assert!(!cards.is_new(HOA));
}
