//! The sheet of a person met in a conversation, and what is told about friendships.

use serde_json::json;
use zalo_rust::app_core::model::friendship::{checked, FriendStep};
use zalo_rust::app_core::model::profile_sheet::{
    card_width, new_chat, LeaderBadge, Met, People, ProfileSheet, SheetAction,
};
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::chat::{ChatMessage, FriendshipStatus, SidebarMember, Thread, VanishSetting};
use zalo_rust::feed::SocialUserProfile;
use zalo_rust::ui_core::media::caption_source;

const ME: &str = "100";

fn member(id: &str, name: &str, role: &str) -> SidebarMember {
    SidebarMember { id: id.into(), name: name.into(), avatar: Some(format!("a{id}")), role: role.into() }
}

fn data() -> ThreadDataState {
    let group = Thread { id: "g".into(), is_group: true, ..Default::default() };
    let peer = Thread { id: "3".into(), name: "Chi".into(), avatar: Some("c".into()), ..Default::default() };
    let mut data = ThreadDataState { threads: vec![group, peer], ..Default::default() };
    data.group_members_map.insert("g".into(), vec![member("1", "An", "creator"), member("2", "Bình", "admin")]);
    data
}

fn find(data: &ThreadDataState, thread_id: &str, message: &ChatMessage, name: &str, uid: Option<&str>) -> ProfileSheet {
    let friend =
        SocialUserProfile::from_json("5", &json!({ "displayName": "Dũng", "zaloName": "dung", "avatar": "d" }));
    let friends = [friend.unwrap()];
    let people = People { data, friends: &friends, uin: ME, name: "Tôi đây", avatar: Some("me") };
    let uid = uid.map(str::to_owned);
    people.find(Met { thread_id, is_group: thread_id == "g", message, name, uid })
}

fn tagging(text: &str, mentions: serde_json::Value) -> ChatMessage {
    let mut message = ChatMessage { text: text.into(), sender: "Bình".into(), ..Default::default() };
    message.wire_ref.fields.insert("mentions".into(), mentions);
    message
}

#[test]
fn a_member_shows_the_role_in_the_group() {
    let data = data();
    let message = ChatMessage::default();
    let an = find(&data, "g", &message, "@An", None);
    assert_eq!((an.uid.as_str(), an.name.as_str(), an.avatar.as_deref()), ("1", "An", Some("a1")));
    assert_eq!((an.role_label, an.badge), ("Trưởng nhóm", Some(LeaderBadge::Creator)));
    let binh = find(&data, "g", &message, "tên cũ", Some("2"));
    assert_eq!((binh.name.as_str(), binh.role_label), ("Bình", "Phó nhóm"), "the account counts, not the name shown");
}

#[test]
fn a_tag_names_its_account() {
    let data = data();
    let tags = json!([{ "uid": "8", "pos": 5, "len": 3 }, { "uid": 9, "pos": "10", "len": 6 }]);
    let message = tagging("Chào @An và 😀 @Hà My", tags.clone());
    assert_eq!(find(&data, "g", &message, "An", None).uid, "8", "not the member who has the same name");
    let message = tagging("Chào @An, @Hà My", json!(tags.to_string()));
    assert_eq!(find(&data, "g", &message, "Hà My", None).uid, "9", "stored as text");
    let photo = tagging("[Hình ảnh] Chào @An nhé", json!([{ "uid": "8", "pos": 5, "len": 3 }]));
    assert_eq!(find(&data, "g", &photo, "An", None).uid, "8", "the place counts from the caption");
    let broken = tagging("ngắn", json!([{ "uid": "8", "pos": 90, "len": 3 }]));
    assert_eq!(find(&data, "g", &broken, "An", None).uid, "1");
}

#[test]
fn namesakes_are_not_mistaken_for_each_other() {
    let data = data();
    let tags = json!([{ "uid": "8", "pos": 0, "len": 3 }, { "uid": "9", "pos": 4, "len": 3 }]);
    let message = tagging("@An @An", tags);
    let unclear = find(&data, "g", &message, "An", None);
    assert_eq!((unclear.uid.as_str(), unclear.name.as_str()), ("", "An"));
    assert_eq!(find(&data, "g", &message, "An", Some("9")).uid, "9", "the click tells which one");
}

#[test]
fn tags_of_a_caption_keep_their_places() {
    let of = |text: &str| ChatMessage { text: text.into(), ..Default::default() };
    for text in ["Chào @An nhé", "[Hình ảnh] Chào @An nhé"] {
        assert_eq!(caption_source(&of(text), "Chào @An nhé"), "Chào @An nhé");
    }
    assert_eq!(caption_source(&of("[Hình ảnh]"), "Chào"), "Chào");
}

#[test]
fn others_are_known_from_elsewhere() {
    let mut data = data();
    let message = ChatMessage::default();
    let chi = find(&data, "g", &message, "Chi", None);
    assert_eq!((chi.uid.as_str(), chi.avatar.as_deref(), chi.role_label), ("3", Some("c"), "Thành viên nhóm"));
    data.friend_status_map.insert("3".into(), FriendshipStatus::Friend);
    assert_eq!(find(&data, "3", &message, "Chi", None).role_label, "Bạn bè");
    assert_eq!(find(&data, "3", &message, "dung", None).uid, "5");
    let me = find(&data, "3", &message, "tôi đây", None);
    assert_eq!((me.uid.as_str(), me.avatar.as_deref(), me.role_label), (ME, Some("me"), "Tài khoản của bạn"));
    let nobody = find(&data, "3", &message, "Không ai", None);
    assert_eq!((nobody.uid.as_str(), nobody.role_label), ("", "Người dùng Zalo"));
    assert!(nobody.actions(ME, true, None).is_empty());

    let mine = ChatMessage { sender: "Biệt danh".into(), is_outgoing: true, ..Default::default() };
    assert_eq!(find(&data, "g", &mine, "Biệt danh", None).uid, ME);
}

#[test]
fn only_what_makes_sense_is_offered() {
    use FriendshipStatus::{Friend, IncomingPending, OutgoingPending, Stranger};
    use SheetAction::{Accept, Befriend, Call, Chat, Profile, Tag, VideoCall};
    let data = data();
    let message = ChatMessage::default();
    let an = find(&data, "g", &message, "An", None);
    assert_eq!(an.actions(ME, true, None), [Chat, Call, VideoCall, Tag, Profile]);
    assert_eq!(an.actions(ME, false, Some(Friend)), [Chat, Call, VideoCall, Tag], "the feed is off");
    assert_eq!(an.actions("1", true, Some(Stranger)), [Tag, Profile], "the user");
    let chi = find(&data, "3", &message, "Chi", None);
    assert_eq!(chi.actions(ME, true, Some(OutgoingPending)), [Chat, Call, VideoCall, Profile]);
    assert_eq!(chi.actions(ME, false, Some(Stranger)), [Chat, Call, VideoCall, Befriend]);
    assert_eq!(chi.actions(ME, false, Some(IncomingPending)), [Chat, Call, VideoCall, Accept]);
    assert_eq!(chi.about(ME, Some(Stranger)), "Người dùng Zalo · Chưa kết bạn");
    assert_eq!((chi.about(ME, None), chi.about("3", Some(Stranger))), (chi.role_label.into(), chi.role_label.into()));
    assert!(an.belongs_to(Some("g")) && !an.belongs_to(Some("3")) && !an.belongs_to(None));
}

#[test]
fn a_chat_with_a_person_is_found_or_made() {
    let mut data = data();
    let vanish = VanishSetting { duration_sec: 60, started_at_sec: 1 };
    let chat = new_chat(&member("1", "An", "creator"), Some(vanish));
    assert_eq!((chat.name.as_str(), chat.is_group, chat.vanish.is_some()), ("An", false, true));
    data.threads.push(chat);
}

#[test]
fn the_card_fits_narrow_windows() {
    assert_eq!([1000.0, 300.0, 100.0].map(card_width), [312.0, 268.0, 240.0]);
}

#[test]
fn a_refused_friend_step_is_a_failure() {
    assert_eq!(checked(Ok(json!({ "error_code": 0 }))), Ok(()));
    assert_eq!(checked(Ok(json!(null))), Ok(()));
    assert_eq!(checked(Ok(json!({ "error_code": "216", "error_message": " " }))), Err("mã 216".into()));
    assert_eq!(checked(Ok(json!({ "error_code": 1, "error_message": "bị chặn" }))), Err("bị chặn".into()));
    assert_eq!(checked(Err(anyhow::anyhow!("mất mạng"))), Err("mất mạng".into()));
    assert_eq!(FriendStep::Undo.failed("An", "mã 1"), "Không thể hủy lời mời kết bạn tới An: mã 1");
    assert_eq!(FriendStep::Ask.done("An"), "Đã gửi lời mời kết bạn tới An.", "without the account id");
    assert_eq!(FriendStep::Reject.leads_to(), FriendshipStatus::Stranger);
}
