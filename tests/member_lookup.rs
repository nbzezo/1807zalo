use std::collections::HashMap;

use zalo_rust::chat::{SidebarMember, Thread};
use zalo_rust::member_lookup::{build_member_maps, MemberLookup};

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
    let maps = build_member_maps(&threads, &members);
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
    lookup.ensure("acc", "g1", &threads, &members);
    lookup.ensure("acc", "g1", &threads, &members);
    assert_eq!(lookup.builds(), 1);
    assert_eq!(lookup.avatar("u1"), Some("https://a/1b.jpg"));
    assert_eq!(lookup.avatar("An (nhóm)"), Some("https://a/1b.jpg"));
    assert_eq!(lookup.name("u5"), Some("Châu"));

    members[2].name = "Châu Mới".into();
    lookup.ensure("acc", "g1", &threads, &members);
    assert_eq!(lookup.builds(), 2);
    assert_eq!(lookup.name("u5"), Some("Châu Mới"));

    threads[2].avatar = Some("https://a/3.jpg".into());
    lookup.ensure("acc", "g1", &threads, &members);
    assert_eq!(lookup.builds(), 3);
    assert_eq!(lookup.avatar("u3"), Some("https://a/3.jpg"));

    threads[3].name = "Nhóm đổi tên".into();
    lookup.ensure("acc", "g1", &threads, &members);
    assert_eq!(lookup.builds(), 3, "a group's own name is not a source");

    members.clear();
    lookup.ensure("acc", "g1", &threads, &members);
    assert_eq!(lookup.name("u1"), Some("An"));
    let (avatars, names) = legacy_maps(&threads, &members);
    assert_eq!(lookup.maps().avatars, avatars);
    assert_eq!(lookup.names(), &names);
}

#[test]
fn another_account_or_group_rebuilds_and_clear_forgets() {
    let (threads, members) = sources();
    let mut lookup = MemberLookup::default();
    lookup.ensure("acc", "g1", &threads, &members);
    lookup.ensure("acc", "g2", &threads, &members);
    lookup.ensure("acc2", "g2", &threads, &members);
    assert_eq!(lookup.builds(), 3);
    lookup.clear();
    assert_eq!(lookup.name("u1"), None);
    assert!(lookup.names().is_empty());
    lookup.ensure("acc2", "g2", &threads, &members);
    assert_eq!(lookup.builds(), 4);
    assert_eq!(lookup.name("u1"), Some("An (nhóm)"));
}
