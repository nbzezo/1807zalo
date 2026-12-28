//! Rules of the open conversation that both frontends draw by: its header, its rows and the notes
//! under its bubbles.

use zalo_rust::chat::{ChatMessage, FriendshipStatus, Thread};
use zalo_rust::in_chat_filter::VisibleRows;
use zalo_rust::member_lookup::MemberLookup;
use zalo_rust::message_model::{DeliveryState, MessageKind};
use zalo_rust::ui_core::palette::ThemePalette;
use zalo_rust::ui_core::bubble::{has_card, shows_time, spoken_label, time_note, Receipt};
use zalo_rust::ui_core::chat_header::{HeaderTone, Members, Peer};
use zalo_rust::ui_core::chat_rows::{chat_row_specs, new_below, sender_fallback, sender_is_name};

fn thread(id: &str, name: &str, is_group: bool) -> Thread {
    Thread { id: id.into(), name: name.into(), is_group, ..Thread::default() }
}

fn message(id: &str, sender: &str, ts: i64) -> ChatMessage {
    let (text, time) = ("Chào".into(), "09:00".into());
    ChatMessage { id: id.into(), sender: sender.into(), text, time, ts, ..ChatMessage::default() }
}

#[test]
fn the_header_names_who_is_on_the_other_side() {
    let friend = Some(FriendshipStatus::Friend);
    assert_eq!(Peer::of(&thread("9", "Cloud của tôi", false), "1", friend), Peer::Cloud);
    assert_eq!(Peer::of(&thread("9", "Lớp 5A", true), "1", friend), Peer::Group);
    assert_eq!(Peer::of(&thread("1", "Tôi", false), "1", friend), Peer::Own);
    assert_eq!(Peer::of(&thread("9", "An", false), "1", None), Peer::Person(FriendshipStatus::Unknown));
    let mut official = thread("9", "Ngân hàng", false);
    official.presentation.is_oa = Some(true);
    assert_eq!(Peer::of(&official, "1", friend), Peer::System);
}

#[test]
fn a_friend_without_room_for_the_tag_is_named_in_the_status() {
    let (friend, online) = (Peer::Person(FriendshipStatus::Friend), (true, "Đang hoạt động".to_owned()));
    let status = |online, tagged| friend.status(Members::Unknown, online, tagged);
    assert_eq!(status(Some(&online), true), ("Đang hoạt động".into(), HeaderTone::Online));
    assert_eq!(status(Some(&online), false), ("Đã kết bạn · Đang hoạt động".into(), HeaderTone::Online));
    assert_eq!(status(None, false), ("Đã kết bạn".into(), HeaderTone::Secondary));
    let group = |count, loading| Peer::Group.status(Members::new(count, loading), None, true).0;
    assert!(group(12, true).ends_with("12 thành viên"));
    assert!(group(0, true).ends_with("Đang tải thành viên…"));
    assert_eq!(group(0, false), "Nhóm trò chuyện");
}

#[test]
fn a_sender_known_only_by_id_gets_the_name_and_picture_of_the_member() {
    let contacts = [Thread { avatar: Some("https://a/1.jpg".into()), ..thread("55", "Mai", false) }];
    let mut members = MemberLookup::default();
    members.ensure("1", "g1", &contacts, &[], &Default::default());
    let group = thread("g1", "Gia đình", true);
    let by_id = message("1", "55", 1);
    assert!(!sender_is_name(&by_id));
    assert_eq!(sender_fallback(&by_id, &group, &members), ("Mai", Some("https://a/1.jpg")));
    let by_name = message("1", "Mai", 1);
    assert!(sender_is_name(&by_name));
    assert_eq!(sender_fallback(&by_name, &group, &members).1, Some("https://a/1.jpg"));
    assert_eq!(sender_fallback(&message("1", "77", 1), &group, &members), ("Gia đình", None));
}

#[test]
fn a_row_changes_its_signature_with_its_neighbors_but_keeps_its_key() {
    let day = 1_700_000_000_000;
    let mut messages = vec![message("1", "An", day), message("2", "An", day + 1000)];
    let rows = |messages: &[ChatMessage]| chat_row_specs(messages, VisibleRows::tail(messages.len(), 150), true);
    let before = rows(&messages);
    assert_eq!(before.iter().map(|row| row.divider).collect::<Vec<_>>(), [true, false]);
    messages.push(message("3", "An", day + 2000));
    let after = rows(&messages);
    assert_eq!((&before[1].key, &before[0]), (&after[1].key, &after[0]));
    assert_ne!(before[1].signature, after[1].signature, "it no longer ends its group");
    assert_eq!(new_below(&messages, &before[1].key), 1);
    messages[2].is_outgoing = true;
    assert_eq!(new_below(&messages, &before[1].key), 0, "one sent from the phone is not new");
}

#[test]
fn the_time_stands_at_the_end_of_a_group_and_under_what_needs_it() {
    let mut msg = message("1", "An", 1);
    assert!(shows_time(&msg, false, false));
    assert!(!shows_time(&msg, true, false));
    assert!(shows_time(&msg, true, true));
    msg.is_outgoing = true;
    assert!(shows_time(&msg, true, false), "what became of it is told on every message sent from here");
    msg.is_outgoing = false;
    msg.is_starred = true;
    assert!(shows_time(&msg, true, false));
    msg.time.clear();
    assert!(!shows_time(&msg, false, true), "nothing to show");
    assert!(!has_card(&msg));
    msg.kind = MessageKind::Text;
    msg.link_title = Some("Bản đồ".into());
    assert!(has_card(&msg));
}

#[test]
fn a_mark_tells_what_became_of_a_sent_message() {
    let mut msg = ChatMessage { is_outgoing: true, ..message("1", "1", 1) };
    let pal = ThemePalette::light().on_outgoing_bubble();
    let told = [
        (DeliveryState::Pending, "Đang gửi", pal.bubble_out_meta),
        (DeliveryState::Unknown, "Đã gửi", pal.bubble_out_meta),
        (DeliveryState::ServerAccepted, "Đã gửi", pal.bubble_out_meta),
        (DeliveryState::Read, "Đã xem", pal.bubble_out_read),
        (DeliveryState::Failed, "Lỗi gửi", pal.danger_text),
        (DeliveryState::DeliveryUnknown, "Chưa rõ đã gửi", pal.danger_text),
    ];
    for (state, words, color) in told {
        msg.delivery = state;
        let mark = Receipt::of(&msg).expect("sent from here");
        assert_eq!((mark.words(), mark.color(&pal)), (words, color));
        assert_eq!(time_note(&msg, &pal).0, "09:00", "the state is not written beside the time");
        let edges = mark.lines().iter().flat_map(|line| line.iter());
        assert!(edges.clone().count() > 1);
        assert!(edges.into_iter().all(|(x, y)| *x > 0.0 && *x < mark.width() && *y > 0.0 && *y < Receipt::HEIGHT));
    }
    msg.edited = true;
    assert_eq!(time_note(&msg, &pal).0, "09:00 · (đã sửa)");
    assert_eq!(Receipt::of(&message("2", "0", 1)), None);
}

#[test]
fn a_screen_reader_hears_the_status_of_what_was_sent() {
    let msg = ChatMessage { is_outgoing: true, ..message("1", "1", 1) };
    assert_eq!(spoken_label(&msg, false, "An", Some("Đã xem")), "Bạn, 09:00: Chào, Đã xem");
    assert_eq!(spoken_label(&message("2", "0", 1), false, "An", None), "An, 09:00: Chào");
}
