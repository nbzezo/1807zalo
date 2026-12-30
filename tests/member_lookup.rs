use std::collections::{HashMap, HashSet};

use zalo_rust::chat::{ChatMessage, SidebarMember, Thread};
use zalo_rust::member_lookup::{build_member_maps, preview_as_saved, saved_name, MemberLookup};
use zalo_rust::message_model::WireMessageRef;

/// The maps as `workspace.rs` built them every frame before `MemberLookup`.
fn legacy_maps(threads: &[Thread], members: &[SidebarMember]) -> (HashMap<String, String>, HashMap<String, String>) {
    let mut avas = HashMap::new();
    let mut names = HashMap::new();
    for th in threads.iter().filter(|th| !th.is_group) {
        if let Some(ref ava) = th.avatar {
            if !ava.is_empty() {
                avas.insert(th.id.clone(), ava.clone());
                avas.insert(th.name.clone(), ava.clone());
            }
        }
        names.insert(th.id.clone(), th.name.clone());
    }
    for m in members {
        if let Some(ref ava) = m.avatar {
            if !ava.is_empty() {
                avas.insert(m.id.clone(), ava.clone());
                avas.insert(m.name.clone(), ava.clone());
            }
        }
        if !m.name.is_empty() {
            names.insert(m.id.clone(), m.name.clone());
        }
    }
    (avas, names)
}

fn contact(id: &str, name: &str, avatar: Option<&str>) -> Thread {
    Thread {
        id: id.into(),
        name: name.into(),
        avatar: avatar.map(Into::into),
        ..Default::default()
    }
}

fn member(id: &str, name: &str, avatar: Option<&str>) -> SidebarMember {
    SidebarMember {
        id: id.into(),
        name: name.into(),
        avatar: avatar.map(Into::into),
        role: String::new(),
    }
}

fn sources() -> (Vec<Thread>, Vec<SidebarMember>) {
    let mut group = contact("g1", "Nhóm", Some("https://a/g.jpg"));
    group.is_group = true;
    let threads = vec![
        contact("u1", "An", Some("https://a/1.jpg")),
        contact("u2", "Bình", Some("")),
        contact("u3", "", None),
        group,
    ];
    let members = vec![
        member("u1", "An (nhóm)", Some("https://a/1b.jpg")),
        member("u4", "", Some("https://a/4.jpg")),
        member("u5", "Châu", None),
    ];
    (threads, members)
}

#[test]
fn maps_equal_the_per_frame_build_they_replace() {
    let (threads, members) = sources();
    let maps = build_member_maps(&threads, &members, &HashSet::new());
    let (avatars, names) = legacy_maps(&threads, &members);
    assert_eq!(maps.avatars, avatars);
    assert_eq!(maps.names, names);
    assert_eq!(maps.names.get("u1").map(String::as_str), Some("An (nhóm)"));
    assert_eq!(maps.names.get("u3").map(String::as_str), Some(""));
    assert!(!maps.avatars.contains_key("u2"));
    assert!(!maps.names.contains_key("g1"));
}

#[test]
fn lookup_is_reused_until_a_contact_or_member_changes() {
    let (mut threads, mut members) = sources();
    let mut lookup = MemberLookup::default();
    lookup.ensure("acc", "g1", &threads, &members, &HashSet::new());
    lookup.ensure("acc", "g1", &threads, &members, &HashSet::new());
    assert_eq!(lookup.builds(), 1);
    assert_eq!(lookup.avatar("u1"), Some("https://a/1b.jpg"));
    assert_eq!(lookup.avatar("An (nhóm)"), Some("https://a/1b.jpg"));
    assert_eq!(lookup.name("u5"), Some("Châu"));

    members[2].name = "Châu Mới".into();
    lookup.ensure("acc", "g1", &threads, &members, &HashSet::new());
    assert_eq!(lookup.builds(), 2);
    assert_eq!(lookup.name("u5"), Some("Châu Mới"));

    threads[2].avatar = Some("https://a/3.jpg".into());
    lookup.ensure("acc", "g1", &threads, &members, &HashSet::new());
    assert_eq!(lookup.builds(), 3);
    assert_eq!(lookup.avatar("u3"), Some("https://a/3.jpg"));

    threads[3].name = "Nhóm đổi tên".into();
    lookup.ensure("acc", "g1", &threads, &members, &HashSet::new());
    assert_eq!(lookup.builds(), 3, "a group's own name is not a source");

    members.clear();
    lookup.ensure("acc", "g1", &threads, &members, &HashSet::new());
    assert_eq!(lookup.name("u1"), Some("An"));
    let (avatars, names) = legacy_maps(&threads, &members);
    assert_eq!(lookup.maps().avatars, avatars);
    assert_eq!(lookup.names(), &names);
}

#[test]
fn another_account_or_group_rebuilds_and_clear_forgets() {
    let (threads, members) = sources();
    let mut lookup = MemberLookup::default();
    lookup.ensure("acc", "g1", &threads, &members, &HashSet::new());
    lookup.ensure("acc", "g2", &threads, &members, &HashSet::new());
    lookup.ensure("acc2", "g2", &threads, &members, &HashSet::new());
    assert_eq!(lookup.builds(), 3);
    lookup.clear();
    assert_eq!(lookup.name("u1"), None);
    assert!(lookup.names().is_empty());
    lookup.ensure("acc2", "g2", &threads, &members, &HashSet::new());
    assert_eq!(lookup.builds(), 4);
    assert_eq!(lookup.name("u1"), Some("An (nhóm)"));
}

/// Zalo sends the group its own name of a person; the user knows them by the one of the contacts.
#[test]
fn the_saved_name_wins_in_a_group_unless_the_conversation_is_locked() {
    let (mut threads, members) = sources();
    threads[0].presentation.contact_name = true;
    let sent = ChatMessage {
        sender: "An (nhóm)".into(),
        wire_ref: WireMessageRef { sender: Some("7".into()), ..Default::default() },
        ..Default::default()
    };
    threads[0].id = "7".into();
    let mut lookup = MemberLookup::default();
    lookup.ensure("acc", "g1", &threads, &members, &HashSet::new());
    assert_eq!(lookup.saved("7"), Some("An"));
    assert_eq!(lookup.name("7"), Some("An"));
    assert_eq!(lookup.as_saved(&sent).sender, "An");
    let own = ChatMessage { is_outgoing: true, ..sent.clone() };
    assert_eq!(lookup.as_saved(&own).sender, "An (nhóm)");

    let locked = HashSet::from(["7".to_owned()]);
    lookup.ensure("acc", "g1", &threads, &members, &locked);
    assert_eq!(lookup.as_saved(&sent).sender, "An (nhóm)");
    assert_eq!(saved_name(&threads, "7", &locked), None);
    assert_eq!(saved_name(&threads, "7", &HashSet::new()), Some("An"));
    assert_eq!(saved_name(&threads, "u2", &HashSet::new()), None);
}

/// A message that tags people, each with the place and length of the tag and the account.
fn tagging(text: &str, tags: &[(usize, usize, &str)]) -> ChatMessage {
    let tags = tags.iter().map(|(pos, len, uid)| serde_json::json!({ "pos": pos, "len": len, "uid": uid }));
    let mut message = ChatMessage { text: text.into(), is_outgoing: true, ..ChatMessage::default() };
    message.wire_ref.fields.insert("mentions".into(), tags.collect());
    message
}

/// The group knows a person as "Andy"; the user reads the name they saved.
#[test]
fn tags_show_the_names_the_user_saved() {
    let mut andy = contact("7", "MPT Anh ThắngND", None);
    andy.presentation.contact_name = true;
    let threads = [andy, contact("8", "Lạ", None)];
    let mut lookup = MemberLookup::default();
    lookup.ensure("me", "g", &threads, &[member("7", "Andy", None), member("8", "Bình", None)], &HashSet::new());

    let sent = tagging("😀 @Andy và @Bình, @Andy ơi", &[(3, 5, "7"), (12, 5, "8"), (19, 5, "7")]);
    let shown = lookup.as_saved(&sent);
    assert_eq!(shown.text, "😀 @MPT Anh ThắngND và @Bình, @MPT Anh ThắngND ơi");
    let names = zalo_rust::ui_core::markdown::mention_names(&shown, &shown.text);
    assert_eq!(names, Some(vec!["MPT Anh ThắngND".to_owned(), "Bình".to_owned()]), "the tags are still tags");
    let clicked = zalo_rust::ui_core::markdown::clicked_mention_uid(&shown, &shown.text, "MPT Anh ThắngND", 1, 2);
    assert_eq!(clicked.as_deref(), Some("7"));
    assert_eq!(sent.text, "😀 @Andy và @Bình, @Andy ơi", "what was sent stays as it is");

    let kept = tagging("[Đã thu hồi] @Andy ơi", &[(0, 5, "7")]);
    assert_eq!(lookup.as_saved(&kept).text, "[Đã thu hồi] @MPT Anh ThắngND ơi");
    for same in [
        tagging("@Bình ơi", &[(0, 5, "8")]),
        tagging("@Andy ơi", &[(0, 50, "7")]),
        tagging("@Andy ơi", &[(0, 5, "7"), (2, 4, "7")]),
        ChatMessage { text: "@Andy ơi".into(), ..ChatMessage::default() },
    ] {
        assert_eq!(lookup.as_saved(&same).text, same.text);
    }
    let stored = ChatMessage {
        history_source: Some(serde_json::json!({ "meta": { "mentionsList": "[{\"pos\":\"0\",\"len\":\"5\",\"uid\":7}]" } })),
        text: "@Andy ơi".into(),
        ..ChatMessage::default()
    };
    assert_eq!(lookup.as_saved(&stored).text, "@MPT Anh ThắngND ơi");
}

#[test]
fn a_preview_shows_the_same_names() {
    let saved = |id: &str| (id == "7").then_some("Anh Thắng");
    let sent = tagging("@An và @An Bình", &[(0, 3, "7"), (7, 8, "8")]);
    assert_eq!(preview_as_saved("Bạn: @An và @An Bình, a@An", &sent, saved), "Bạn: @Anh Thắng và @An Bình, a@Anh Thắng");
    assert_eq!(preview_as_saved("@Anh ơi", &sent, saved), "@Anh ơi", "that is another word");
    let twins = tagging("@An @An", &[(0, 3, "7"), (4, 3, "8")]);
    assert_eq!(preview_as_saved("@An @An", &twins, saved), "@An @An", "one of them is somebody else");
}
