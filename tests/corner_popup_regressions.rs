//! Corner popup for new messages: a reply being typed is never lost or sent to another chat, and
//! the preview, badge and time texts. Pure functions only.

use zalo_rust::ui_core::popup_state::{
    age_label, badge_label, collapsed_preview, deliver, next_after_close, IncomingPopupState,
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
