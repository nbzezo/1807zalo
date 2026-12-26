//! Corner popup for new messages: a reply being typed is never lost or sent to another chat, and
//! the preview, badge and time texts. Pure functions only.

use serde_json::json;
use zalo_rust::app_core::model::corner_popup::{announce_other_account, announce_reactions, QuickReply};
use zalo_rust::app_core::model::messages::ReactionNotice;
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::ui_core::corner_popup::{button_label, corner, reply_hint, CardPlaces, AVATAR, PAD_TOP};
use zalo_rust::ui_core::popup_state::{
    age_label, badge_label, collapsed_preview, deliver, next_after_close, put_away, return_kept, IncomingPopupState,
    MAX_FULL_CHARS,
};

fn popup(thread: &str, sender: &str, text: &str) -> IncomingPopupState {
    let mut p = IncomingPopupState::new(
        thread.into(),
        format!("Chat {thread}"),
        text.into(),
        None,
        !sender.is_empty(),
        1,
    );
    p.sender = sender.into();
    p
}

fn shown(slot: &Option<IncomingPopupState>) -> &IncomingPopupState {
    slot.as_ref().expect("a popup is shown")
}

#[test]
fn an_idle_popup_is_replaced_by_the_next_message() {
    let mut slot = None;
    deliver(&mut slot, popup("a", "", "một"));
    deliver(&mut slot, popup("b", "", "hai"));
    assert_eq!(shown(&slot).thread_id, "b");
    assert!(shown(&slot).waiting.is_none());
}

#[test]
fn a_reply_being_typed_keeps_its_recipient_when_another_chat_writes() {
    let mut slot = Some(popup("a", "", "một"));
    slot.as_mut().unwrap().reply_draft = "đang trả lời A".into();
    deliver(&mut slot, popup("b", "", "hai"));
    assert_eq!(shown(&slot).thread_id, "a");
    assert_eq!(shown(&slot).reply_draft, "đang trả lời A");
    assert_eq!(shown(&slot).waiting_line().unwrap(), ("Chat b vừa nhắn tin".to_string(), "Xem"));

    deliver(&mut slot, popup("c", "Nga", "ba"));
    assert_eq!(shown(&slot).waiting_line().unwrap().0, "Nga vừa nhắn trong Chat c");
}

#[test]
fn a_focused_or_expanded_popup_is_not_replaced() {
    for hold in [
        (|p: &mut IncomingPopupState| p.reply_focused = true) as fn(&mut IncomingPopupState),
        |p| p.expanded = true,
    ] {
        let mut slot = Some(popup("a", "Nga", "một"));
        hold(slot.as_mut().unwrap());
        deliver(&mut slot, popup("a", "Nga", "hai"));
        assert_eq!(shown(&slot).text, "một");
        assert_eq!(shown(&slot).waiting_line().unwrap().0, "Nga vừa nhắn thêm");
    }
}

#[test]
fn viewing_another_chat_parks_the_draft_and_returns_to_it() {
    let mut p = popup("a", "", "một");
    p.reply_draft = "nháp A".into();
    let mut slot = Some(p);
    deliver(&mut slot, popup("b", "", "hai"));
    slot.as_mut().unwrap().show_waiting();
    assert_eq!(shown(&slot).thread_id, "b");
    assert!(shown(&slot).reply_draft.is_empty(), "the draft must not move to another chat");
    assert_eq!(shown(&slot).waiting_line().unwrap(), ("Đang trả lời dở Chat a".to_string(), "Quay lại"));

    // A third chat takes the idle popup's place, the draft still waits behind it.
    deliver(&mut slot, popup("c", "", "ba"));
    assert_eq!(shown(&slot).thread_id, "c");
    // While C is in use, D may not push the parked draft out.
    slot.as_mut().unwrap().expanded = true;
    deliver(&mut slot, popup("d", "", "bốn"));
    slot.as_mut().unwrap().show_waiting();
    assert_eq!(shown(&slot).thread_id, "a");
    assert_eq!(shown(&slot).reply_draft, "nháp A");
}

#[test]
fn a_draft_follows_newer_messages_of_its_own_chat() {
    let mut p = popup("a", "", "một");
    p.reply_draft = "nháp".into();
    let mut slot = Some(p);
    deliver(&mut slot, popup("a", "", "hai"));
    slot.as_mut().unwrap().show_waiting();
    assert_eq!((shown(&slot).text.as_str(), shown(&slot).reply_draft.as_str()), ("hai", "nháp"));
    assert!(shown(&slot).waiting.is_none());

    // Same when the draft was parked behind another chat.
    deliver(&mut slot, popup("b", "", "ba"));
    slot.as_mut().unwrap().show_waiting();
    deliver(&mut slot, popup("a", "", "bốn"));
    assert_eq!((shown(&slot).text.as_str(), shown(&slot).reply_draft.as_str()), ("bốn", "nháp"));
}

#[test]
fn closing_shows_the_waiting_message_only_when_it_is_still_news() {
    let with_waiting = |draft: &str| {
        let mut p = popup("a", "", "một");
        let mut next = popup("b", "", "hai");
        next.reply_draft = draft.into();
        p.waiting = Some(Box::new(next));
        p
    };
    assert_eq!(next_after_close(with_waiting(""), false, |t| t == "b").unwrap().thread_id, "b");
    assert!(next_after_close(with_waiting(""), false, |_| false).is_none(), "already read");
    assert!(next_after_close(with_waiting(""), true, |_| true).is_none(), "dismissed");
    assert!(next_after_close(with_waiting("nháp"), true, |_| false).is_some(), "draft kept");
    assert!(next_after_close(popup("a", "", "một"), false, |_| true).is_none());
}

#[test]
fn a_masked_waiting_message_reveals_nobody() {
    let mut p = popup("a", "", "một");
    p.expanded = true;
    let mut slot = Some(p);
    let mut secret = popup("b", "Nga", "bí mật");
    secret.private = true;
    deliver(&mut slot, secret);
    assert_eq!(shown(&slot).waiting_line().unwrap().0, "Có tin nhắn mới");
}

#[test]
fn background_account_popups_cannot_be_replied_to() {
    assert!(!popup("", "", "một").can_reply());
    let source = include_str!("../src/gui/corner_popup.rs");
    assert!(source.contains("if popup.can_reply() {"));
}

#[test]
fn preview_joins_lines_and_the_full_text_keeps_them() {
    let text = "YÊU CẦU MỚI\n\n  Đề nghị  -  hỗ trợ!  ";
    assert_eq!(collapsed_preview(text), ("YÊU CẦU MỚI · Đề nghị - hỗ trợ!".to_string(), false));
    assert_eq!(popup("a", "", text).text, "YÊU CẦU MỚI\n\n  Đề nghị  -  hỗ trợ!");

    let long = "ế".repeat(MAX_FULL_CHARS + 10);
    let (preview, cut) = collapsed_preview(&long);
    assert!(cut && preview.ends_with('…'));
    assert_eq!(popup("a", "", &long).text.chars().count(), MAX_FULL_CHARS + 1);
}

#[test]
fn badge_and_age_labels() {
    assert_eq!(badge_label(1), None);
    assert_eq!(badge_label(31).as_deref(), Some("31"));
    assert_eq!(badge_label(250).as_deref(), Some("99+"));
    assert_eq!(age_label(59), "vừa xong");
    assert_eq!(age_label(60), "1 phút");
    assert_eq!(age_label(7300), "2 giờ");
}

#[test]
fn the_card_is_as_high_as_its_parts() {
    let short = CardPlaces::new(15.0, false, false, true);
    assert_eq!((short.toggle, short.waiting), (None, None));
    assert_eq!(short.footer, Some(PAD_TOP + AVATAR + 10.0), "never over the picture");
    let full = CardPlaces::new(30.4, true, true, true);
    assert_eq!((full.text_h, full.toggle), (31.0, Some(65.0)));
    assert_eq!((full.waiting, full.footer), (Some(97.0), Some(135.0)));
    assert_eq!(full.height, 181.0);
    assert_eq!(CardPlaces::new(900.0, true, false, true).text_h, 204.0, "the rest is scrolled to");
    assert_eq!(CardPlaces::new(15.0, false, false, false).footer, None);
}

#[test]
fn the_popup_stays_in_the_corner_of_its_screen() {
    assert_eq!(corner((0.0, 0.0, 1920.0, 1040.0), (376.0, 150.0)), (1530.0, 876.0));
    assert_eq!(corner((-1280.0, 100.0, 0.0, 1000.0), (376.0, 150.0)), (-390.0, 836.0), "a screen on the left");
    assert_eq!(corner((0.0, 0.0, 200.0, 100.0), (376.0, 150.0)), (14.0, 14.0));
}

#[test]
fn the_button_and_the_box_say_what_they_do() {
    let mut p = popup("a", "", "một");
    assert_eq!((button_label(&p), reply_hint(&p).as_str()), ("Mở chat", "Trả lời Chat a…"));
    p.reply_draft = " x ".into();
    assert!(p.can_send());
    assert_eq!(button_label(&p), "Gửi");
    assert_eq!(QuickReply::of(&p), QuickReply { thread_id: "a".into(), is_group: false, text: "x".into() });
    p.private = true;
    assert_eq!(reply_hint(&p), "Trả lời nhanh…", "no name");
    let other = popup("", "", "một");
    assert_eq!(button_label(&other), "Mở 1807zalo");
    assert!(!other.can_send());
}

#[test]
fn a_conversation_hidden_afterwards_is_no_longer_named_but_keeps_its_answer() {
    let mut p = popup("a", "Nga", "bí mật");
    p.reply_draft = "nháp".into();
    p.expanded = true;
    p.waiting = Some(Box::new(popup("b", "Chi", "kín")));
    p.conceal_if(|id| id == "a");
    assert_eq!((p.title.as_str(), p.text.as_str(), p.sender.as_str()), ("1807zalo", "Bạn có 1 tin nhắn mới", ""));
    assert!(p.private && !p.expanded && p.reply_draft == "nháp");
    assert_eq!(p.waiting_line().unwrap().0, "Chi vừa nhắn trong Chat b");
    p.conceal_if(|_| true);
    assert_eq!(p.waiting_line().unwrap().0, "Có tin nhắn mới");
    let mut other = popup("", "", "của tài khoản khác");
    other.conceal_if(|_| true);
    assert!(!other.private, "it belongs to no conversation here");
}

#[test]
fn reactions_and_other_accounts_follow_the_settings() {
    let set = |mode: &str| -> AppSettings { serde_json::from_value(json!({ "tray_bubble_mode": mode })).unwrap() };
    let notice = |thread: &str| ReactionNotice {
        thread_id: thread.into(),
        title: "Bình".into(),
        avatar: Some("https://example.invalid/a.jpg".into()),
        is_group: false,
        body: "đã thả tim".into(),
        hidden: false,
    };
    let (notices, mut slot) = ([notice("a"), notice("b")], None);
    announce_reactions(&mut slot, &notices, &set("off"), |_| false);
    assert!(slot.is_none());
    announce_reactions(&mut slot, &notices, &set("simple"), |_| false);
    assert_eq!(shown(&slot).text, "Có 2 tin nhắn mới");
    announce_reactions(&mut slot, &notices, &set("full"), |_| false);
    assert!(shown(&slot).thread_id == "b" && shown(&slot).title == "Bình" && !shown(&slot).is_message);
    announce_reactions(&mut slot, &notices, &set("full"), |n| n.thread_id == "b");
    assert!(shown(&slot).private && shown(&slot).title == "1807zalo" && shown(&slot).avatar_url.is_none());

    let banners = [("Dũng → Hai".to_string(), "Mai họp".to_string())];
    let mut slot = None;
    announce_other_account(&mut slot, &banners, &set("off"), 3, 9, false);
    assert!(slot.is_none());
    announce_other_account(&mut slot, &banners, &set("simple"), 3, 9, false);
    assert_eq!(shown(&slot).text, "Có 9 tin nhắn mới");
    announce_other_account(&mut slot, &banners, &set("full"), 3, 9, false);
    assert!(shown(&slot).title == "Dũng → Hai" && shown(&slot).unread_total == 3 && !shown(&slot).can_reply());
}

#[test]
fn an_unfinished_reply_comes_back_after_the_lock_or_the_tray_and_nothing_else_does() {
    let (mut slot, mut kept) = (Some(popup("a", "", "một")), None);
    put_away(&mut slot, &mut kept);
    assert!(slot.is_none() && kept.is_none(), "news alone is not kept");
    let mut p = popup("a", "", "một");
    p.reply_draft = "nháp A".into();
    p.reply_focused = true;
    p.waiting = Some(Box::new(popup("b", "", "hai")));
    slot = Some(p.clone());
    put_away(&mut slot, &mut kept);
    assert!(slot.is_none() && shown(&kept).waiting.is_none() && !shown(&kept).reply_focused);
    slot = Some(popup("c", "", "đang ở khay"));
    put_away(&mut slot, &mut kept);
    assert_eq!(shown(&kept).reply_draft, "nháp A", "locked while in the tray");
    slot = Some(popup("c", "", "đến lúc khoá"));
    return_kept(&mut slot, &mut kept);
    assert!(kept.is_none());
    assert_eq!((shown(&slot).thread_id.as_str(), shown(&slot).reply_draft.as_str()), ("a", "nháp A"));
    assert_eq!(shown(&slot).waiting_line().unwrap().0, "Chat c vừa nhắn tin");

    p.reply_draft.clear();
    p.waiting.as_mut().unwrap().reply_draft = "nháp B".into();
    slot = Some(p);
    put_away(&mut slot, &mut kept);
    assert_eq!(shown(&kept).thread_id, "b", "the reply that waited");
    slot = Some(popup("c", "", "ba"));
    return_kept(&mut slot, &mut None);
    assert_eq!(shown(&slot).thread_id, "c");
}
