//! A shared phone number must show as a contact card, not as a photo captioned with raw JSON.

use serde_json::{json, Value};
use zalo_rust::chat::{can_edit_message, merge_group_history, merge_thread_into, ChatMessage, Thread};
use zalo_rust::contact_card::{is_phone_number, normalize, CONTACT_LINK_SRC};
use zalo_rust::message_model::MessageKind;
use zalo_rust::store::{MessageStore, StoredMessage, StoredThread};
use zalo_rust::ui_core::message_text::ContactCard;

const AVATAR: &str = "https://s120-ava-talk.zadn.vn/a/b/c/1/120/0123456789abcdef.jpg";
const PAYLOAD: &str = r#"{"phone":"0900000000","qrCodeUrl":"https:\/\/qr-talk.zdn.vn\/25\/1\/abc.jpg","gUid":"TESTGUID"}"#;

fn thread(id: &str) -> Thread {
    serde_json::from_value(json!({
        "id": id, "name": "Nhóm thử", "preview": "", "time": "",
        "avatar": null, "is_group": true, "messages": []
    }))
    .expect("thread")
}

fn receive(msg_type: &str, content: Value) -> ChatMessage {
    let mut t = thread("3226508141940973766");
    let resp = json!({"data": {"groupMsgs": [{
        "msgId": "7000000000001", "cliMsgId": "1796926851027", "msgType": msg_type,
        "uidFrom": "1234567890", "dName": "Người gửi", "ts": "1796926851027",
        "idTo": "3226508141940973766", "content": content
    }]}});
    merge_group_history(&mut t, &resp);
    assert_eq!(t.messages.len(), 1);
    t.messages.remove(0)
}

fn assert_card(m: &ChatMessage) {
    assert_eq!(m.kind, MessageKind::Contact);
    assert_eq!(m.text, "[Danh thiếp] Tâm · 0900000000");
    assert_eq!(m.link_title.as_deref(), Some("Tâm"));
    assert_eq!(m.link_desc.as_deref(), Some("0900000000"));
    assert_eq!(m.link_thumb.as_deref(), Some(AVATAR));
    assert_eq!(m.link_url, None);
    assert_eq!(m.link_src.as_deref(), Some(CONTACT_LINK_SRC));
}

#[test]
fn received_contact_becomes_a_card() {
    let content = json!({
        "action": "recommened.user", "title": "Tâm", "description": PAYLOAD,
        "href": "", "thumb": AVATAR, "params": "1234567890", "type": ""
    });
    assert_card(&receive("chat.recommended", content.clone()));
    assert_card(&receive("chat.recommended", Value::String(content.to_string())));
}

#[test]
fn contact_without_name_or_phone_never_shows_json() {
    let no_name = receive(
        "chat.recommended",
        json!({"action": "recommened.user", "title": "", "description": PAYLOAD, "thumb": AVATAR}),
    );
    assert_eq!(no_name.text, "[Danh thiếp] 0900000000");
    let hidden = receive(
        "chat.recommended",
        json!({"action": "recommened.user", "title": "Tâm", "thumb": AVATAR,
               "description": r#"{"phone":"","qrCodeUrl":"","gUid":"X"}"#}),
    );
    assert_eq!(hidden.text, "[Danh thiếp] Tâm");
    assert_eq!(hidden.link_desc, None);
}

#[test]
fn links_and_photos_are_left_alone() {
    let link = receive(
        "chat.recommended",
        json!({"action": "recommened.link", "title": "Trang", "description": "Mô tả",
               "href": "https://example.invalid/trang", "thumb": ""}),
    );
    assert_eq!(link.kind, MessageKind::Link);
    assert_eq!(link.link_url.as_deref(), Some("https://example.invalid/trang"));
    let photo = receive("chat.photo", json!({"href": AVATAR, "thumb": AVATAR, "description": "Ảnh"}));
    assert_eq!(photo.kind, MessageKind::Photo);
    // JSON with a phone alone may be ordinary text.
    let mut plain = ChatMessage {
        text: "x".into(),
        link_desc: Some(r#"{"phone":"0900000000"}"#.into()),
        ..Default::default()
    };
    assert!(!normalize(&mut plain, false));
}

#[test]
fn rows_saved_before_the_fix_load_as_cards_and_survive_a_save() {
    let mut store = MessageStore::open(":memory:").expect("memory store");
    let row = |id: &str, msg_type: &str, text: &str| StoredMessage {
        msg_id: id.into(),
        thread_id: "3226508141940973766".into(),
        sender_id: "1234567890".into(),
        sender_name: "Người gửi".into(),
        text: text.into(),
        msg_type: msg_type.into(),
        ts: 1_796_926_851_027,
        is_outgoing: false,
        raw_json: json!({"link_url": AVATAR, "link_thumb": AVATAR, "link_title": "Tâm",
                         "link_desc": PAYLOAD, "link_src": "s120-ava-talk.zadn.vn"})
        .to_string(),
    };
    let meta = StoredThread {
        thread_id: "3226508141940973766".into(),
        name: "Nhóm thử".into(),
        is_group: true,
        last_ts: 1_796_926_851_027,
        ..Default::default()
    };
    store
        .upsert_sync_batch(
            &[meta],
            &[
                row("7000000000001", "chat.text", "Tâm"),
                row("7000000000002", "chat.contact", &format!("[Danh thiếp] {PAYLOAD}")),
            ],
        )
        .expect("save");
    let mut t = thread("3226508141940973766");
    store.hydrate_single_thread(&mut t, 50).expect("hydrate");
    assert_eq!(t.messages.len(), 2);
    for m in &t.messages {
        assert_card(m);
        let saved = StoredMessage::from(m);
        assert!(!saved.raw_json.contains("gUid"));
    }
}

#[test]
fn normalize_is_idempotent_and_respects_recall() {
    let base = ChatMessage {
        text: "[Đã thu hồi] Tâm".into(),
        link_title: Some("Tâm".into()),
        link_desc: Some(PAYLOAD.into()),
        ..Default::default()
    };
    let mut once = base.clone();
    assert!(normalize(&mut once, false));
    assert_eq!(once.text, "[Đã thu hồi] [Danh thiếp] Tâm · 0900000000");
    let mut twice = once.clone();
    assert!(normalize(&mut twice, true));
    assert_eq!(serde_json::to_value(&once).unwrap(), serde_json::to_value(&twice).unwrap());

    let mut gone = ChatMessage { text: "[Tin nhắn đã thu hồi]".into(), ..base };
    assert!(!normalize(&mut gone, true));
    assert_eq!(gone.text, "[Tin nhắn đã thu hồi]");
}

#[test]
fn contact_card_cannot_be_edited_as_text() {
    let mut m = ChatMessage { text: "a".into(), is_outgoing: true, ts: 1_000, ..Default::default() };
    assert!(can_edit_message(&m, 2_000));
    m.kind = MessageKind::Contact;
    assert!(!can_edit_message(&m, 2_000));
}

#[test]
fn phone_number_shape() {
    assert!(is_phone_number("0900000000"));
    assert!(is_phone_number("+84 900 000 000"));
    assert!(!is_phone_number("Xin chào"));
    assert!(!is_phone_number("123"));
}

fn shared(params: Value) -> Value {
    json!({ "action": "recommened.user", "title": "Tâm", "description": PAYLOAD, "href": "", "thumb": AVATAR,
            "params": params, "type": "" })
}

#[test]
fn the_account_of_a_card_is_read_from_the_message() {
    let account = |content: Value| receive("chat.recommended", content).contact_uid;
    assert_eq!(account(shared(json!("1234567890"))).as_deref(), Some("1234567890"));
    assert_eq!(account(shared(json!(1_234_567_890_u64))).as_deref(), Some("1234567890"));
    assert_eq!(account(Value::String(shared(json!("1234567890")).to_string())).as_deref(), Some("1234567890"));
    // Anything but a bare id names nobody.
    for params in [json!(""), json!("0"), json!("{\"id\":1}"), json!("12345678901234567890123"), Value::Null] {
        assert_eq!(account(shared(params.clone())), None, "{params}");
    }
    let link = json!({ "action": "recommened.link", "title": "Trang", "href": "https://example.invalid/trang",
                       "params": "1234567890" });
    assert_eq!(account(link), None, "only a contact is about somebody");
}

#[test]
fn the_account_of_a_card_is_stored_and_a_later_copy_brings_it() {
    let mut store = MessageStore::open(":memory:").expect("memory store");
    let meta = StoredThread {
        thread_id: "3226508141940973766".into(),
        name: "Nhóm thử".into(),
        is_group: true,
        last_ts: 1_796_926_851_027,
        ..Default::default()
    };
    let mut save = |message: &ChatMessage| {
        let row = StoredMessage { thread_id: "3226508141940973766".into(), ..StoredMessage::from(message) };
        store.upsert_sync_batch(std::slice::from_ref(&meta), &[row]).expect("save");
        let mut read = thread("3226508141940973766");
        store.hydrate_single_thread(&mut read, 50).expect("hydrate");
        assert_card(&read.messages[0]);
        read
    };
    let card = receive("chat.recommended", shared(json!("1234567890")));
    let old = ChatMessage { contact_uid: None, wire_ref: Default::default(), ..card.clone() };
    // A card saved before accounts were kept.
    let mut read = save(&old);
    assert_eq!(read.messages[0].contact_uid, None);
    assert_eq!(ContactCard::of(&read.messages[0]).uid, None);
    // The server sends the message once more.
    let resp = json!({"data": {"groupMsgs": [{
        "msgId": card.id, "cliMsgId": "1796926851027", "msgType": "chat.recommended", "uidFrom": "1234567890",
        "dName": "Người gửi", "ts": "1796926851027", "idTo": "3226508141940973766",
        "content": shared(json!("1234567890"))
    }]}});
    merge_group_history(&mut read, &resp);
    assert_eq!(read.messages.len(), 1);
    assert_eq!(read.messages[0].contact_uid.as_deref(), Some("1234567890"));
    let read = save(&read.messages[0]);
    assert_eq!(ContactCard::of(&read.messages[0]).uid.as_deref(), Some("1234567890"));
    // A copy that does not tell it takes nothing away.
    assert_eq!(save(&old).messages[0].contact_uid.as_deref(), Some("1234567890"));
}

#[test]
fn what_the_phone_stored_as_the_account_is_checked() {
    for (stored, account) in [("1234567890", Some("1234567890")), ("0", None), ("{}", None)] {
        let mut card = ChatMessage {
            link_title: Some("Tâm".into()),
            contact_uid: Some(stored.into()),
            ..Default::default()
        };
        assert!(normalize(&mut card, true));
        assert_eq!(card.contact_uid.as_deref(), account, "{stored}");
        assert!(normalize(&mut card, true));
        assert_eq!(card.contact_uid.as_deref(), account, "the same after another pass");
    }
}

#[test]
fn an_own_card_taken_back_names_nobody() {
    let sent = receive("chat.recommended", shared(json!("1234567890")));
    let sent = ChatMessage { is_outgoing: true, ..sent };
    let gone = ChatMessage {
        id: sent.id.clone(),
        client_message_id: sent.client_message_id.clone(),
        text: "[Tin nhắn đã thu hồi]".into(),
        is_outgoing: true,
        ts: sent.ts,
        ..Default::default()
    };
    let with = |message| Thread { messages: vec![message], ..thread("3226508141940973766") };
    let mut shown = with(sent.clone());
    merge_thread_into(&mut shown, with(gone), true);
    assert_eq!(shown.messages.len(), 1);
    assert_eq!(shown.messages[0].contact_uid, None);
    // The card arriving late does not bring the account back.
    merge_thread_into(&mut shown, with(sent), true);
    assert_eq!((shown.messages.len(), shown.messages[0].contact_uid.as_deref()), (1, None));
}
