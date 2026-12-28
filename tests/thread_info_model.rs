//! Rules of the panel with the details of a conversation.

use zalo_rust::app_core::model::thread_info::{
    self as info, matching, members, short_id, sync_again, vanish_line, FileBadge, GroupName, Section, Shared,
    ThreadInfo,
};
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::chat::{ChatMessage, FriendshipStatus, SidebarMember, Thread, VanishSetting};
use zalo_rust::ui_core::chat_header::{HeaderTone, Peer};
use zalo_rust::ui_core::media::attachment_badge;
use zalo_rust::ui_core::message_kind::AttachmentKind;

const UIN: &str = "1000000000001";

fn message(id: &str, text: &str) -> ChatMessage {
    ChatMessage { id: id.into(), text: text.into(), sender: "An".into(), time: "09:00".into(), ..Default::default() }
}

fn linked(id: &str, text: &str, title: &str, url: &str) -> ChatMessage {
    ChatMessage { link_title: Some(title.into()), link_url: Some(url.into()), ..message(id, text) }
}

fn member(id: &str, name: &str) -> SidebarMember {
    SidebarMember { id: id.into(), name: name.into(), ..Default::default() }
}

#[test]
fn a_narrow_window_closes_the_panel_and_a_wide_one_brings_it_back() {
    let mut panel = ThreadInfo::new(true);
    panel.place(true, true);
    assert!(!panel.open, "it never covers the chat by itself");
    assert_eq!(panel.show(true), None, "over the chat it is not remembered");
    assert!(panel.covers_chat());
    panel.place(false, true);
    assert!(panel.open && !panel.covers_chat());
    assert_eq!(panel.show(false), Some(false));
    panel.place(false, true);
    assert!(!panel.open, "the same place changes nothing");
}

#[test]
fn each_conversation_keeps_what_is_folded() {
    let mut panel = ThreadInfo::new(true);
    assert!(panel.is_open("1", Section::Media) && !panel.is_open("1", Section::Scripts));
    panel.fold("1", Section::Media);
    panel.fold("1", Section::Scripts);
    assert!(!panel.is_open("1", Section::Media) && panel.is_open("1", Section::Scripts));
    assert!(panel.is_open("2", Section::Media) && !panel.is_open("2", Section::Scripts));
    assert_eq!((panel.limit("1", Section::Media), panel.limit("1", Section::Files)), (4, 3));
    assert!(!panel.is_open("1", Section::Drive), "its title says what is chosen");
    panel.show_whole("1", Section::Media);
    assert_eq!((panel.limit("1", Section::Media), panel.limit("2", Section::Media)), (40, 4));
    assert!(panel.toggle_managed("1"), "scroll to the workspace");
    assert!(panel.shows_workspace("1") && !panel.toggle_managed("1"));
    panel.toggle_notes("1");
    assert!(panel.shows_workspace("1"));
    panel.forget_thread("1");
    assert!(panel.is_open("1", Section::Media) && !panel.shows_workspace("1"));
    assert_eq!(panel.limit("1", Section::Media), 4);
}

#[test]
fn an_empty_name_changes_nothing() {
    let mut panel = ThreadInfo::new(true);
    let mut settings = AppSettings::default();
    let mut threads = vec![Thread { id: "1".into(), name: "An".into(), ..Default::default() }];
    assert_eq!(panel.toggle_renaming(&threads[0], None).as_deref(), Some("An"));
    assert!(panel.new_name("2").is_none(), "another conversation is not being renamed");
    assert_eq!(panel.rename("2", &mut threads, &mut settings, UIN), None);
    *panel.new_name("1").unwrap() = "  ".into();
    assert_eq!(panel.rename("1", &mut threads, &mut settings, UIN), None);
    assert_eq!((threads[0].name.as_str(), panel.new_name("1")), ("An", None));
    assert!(panel.toggle_renaming(&threads[0], None).is_some());
    *panel.new_name("1").unwrap() = " Anh An ".into();
    assert_eq!(
        panel.rename("1", &mut threads, &mut settings, UIN).as_deref(),
        Some("Đã cập nhật tên hội thoại: Anh An")
    );
    assert_eq!(threads[0].name, "Anh An");
    assert!(threads[0].presentation.contact_name, "the server does not change it back");
    assert!(panel.toggle_renaming(&threads[0], None).is_some() && panel.toggle_renaming(&threads[0], None).is_none());
}

#[test]
fn a_group_is_renamed_for_all_unless_the_user_says_otherwise() {
    let mut panel = ThreadInfo::new(true);
    let group = Thread { id: "g".into(), name: "Tên riêng".into(), is_group: true, ..Default::default() };
    assert_eq!(panel.toggle_renaming(&group, Some("Nhóm")).as_deref(), Some("Nhóm"), "not what only the user sees");
    assert!(panel.renaming.as_ref().is_some_and(|renaming| renaming.for_all));
    assert_eq!(panel.rename_for(false, &group, Some("Nhóm"), "Nhóm").as_deref(), Some("Tên riêng"));
    assert_eq!(panel.rename_for(true, &group, Some("Nhóm"), "Đang gõ"), None, "what is typed stays");

    *panel.new_name("g").unwrap() = " ".into();
    assert_eq!(panel.group_name("g", "Nhóm"), GroupName::Wait);
    *panel.new_name("g").unwrap() = " Nhóm mới ".into();
    assert_eq!(panel.group_name("x", "Nhóm"), GroupName::Wait, "another conversation");
    assert_eq!(panel.group_name("g", "Nhóm"), GroupName::Ask("g".into(), "Nhóm mới".into()));
    assert_eq!(panel.group_name("g", "Nhóm"), GroupName::Wait, "once while it is on its way");
    assert_eq!(panel.rename_for(false, &group, None, ""), None);
    panel.group_named("g", false);
    assert_eq!(panel.new_name("g").map(|name| name.as_str()), Some(" Nhóm mới "), "it can be tried again");
    assert!(matches!(panel.group_name("g", "Nhóm"), GroupName::Ask(..)));
    panel.group_named("g", true);
    assert!(panel.renaming.is_none());

    panel.toggle_renaming(&group, None);
    assert_eq!(panel.group_name("g", "Tên riêng"), GroupName::Same);
    assert!(panel.renaming.is_none());
}

#[test]
fn what_was_shared_is_listed_newest_first() {
    let photo = ChatMessage {
        link_src: Some("Hình ảnh Zalo".into()),
        ..linked("p", "[Hình ảnh]", "Ảnh lớp", "https://f1.zdn.vn/a.jpg")
    };
    let file = |id, name: &str| ChatMessage {
        link_src: Some("Tập tin Zalo".into()),
        ..linked(id, &format!("[Tập tin] {name}"), name, "https://f1.zdn.vn/file")
    };
    let pinned = ChatMessage { is_pinned: true, ..message("g", "Họp lúc 9 giờ") };
    let messages = [
        photo,
        file("f1", "Báo cáo.docx"),
        message("l1", "xem https://www.example.com/a nhé"),
        pinned,
        file("f2", "Bảng.xlsx"),
        linked("l2", "https://example.org/b", "Trang B", "https://example.org/b"),
        message("t", "không có gì"),
    ];
    let shared = Shared::of(&messages);
    assert_eq!(shared.photos.len(), 1);
    let files: Vec<_> = shared.files.iter().map(|file| (file.name.as_str(), file.badge)).collect();
    assert_eq!(files, [("Bảng.xlsx", FileBadge::Excel), ("Báo cáo.docx", FileBadge::Word)]);
    let links: Vec<_> =
        shared.links.iter().map(|link| (link.title.as_str(), link.url.as_str(), link.domain.as_str())).collect();
    assert_eq!(
        links,
        [
            ("Trang B", "https://example.org/b", "example.org"),
            ("https://www.example.com/a", "https://www.example.com/a", "example.com"),
        ]
    );
    let ids = [
        shared.photos.iter().map(|photo| photo.msg_id.as_str()).collect::<Vec<_>>(),
        shared.files.iter().map(|file| file.msg_id.as_str()).collect(),
        shared.links.iter().map(|link| link.msg_id.as_str()).collect(),
    ];
    assert_eq!(ids, [vec!["p"], vec!["f2", "f1"], vec!["l2", "l1"]], "each leads back to its message");
    let marks = [FileBadge::Excel, FileBadge::Word, FileBadge::PowerPoint, FileBadge::Pdf].map(FileBadge::mark);
    assert_eq!(marks, [Some("XLS"), Some("DOC"), Some("PPT"), Some("PDF")]);
    let kinds = [AttachmentKind::Excel, AttachmentKind::Word, AttachmentKind::PowerPoint, AttachmentKind::Pdf];
    assert_eq!(kinds.map(|kind| attachment_badge(kind).0), marks, "a message shows the same");
    assert_eq!(shared.pinned[0].text, "Họp lúc 9 giờ");
    assert_eq!(shared.notes_row(), "Ghi chú, ghim (1), bình chọn");
    assert_eq!(Shared::default().notes_row(), "Ghi chú, ghim, bình chọn");
}

#[test]
fn members_are_found_by_name_without_marks_or_by_id() {
    let own = [member("7", "Cũ")];
    let thread = Thread { id: "g".into(), is_group: true, presentation: Default::default(), ..Default::default() };
    let mut data = ThreadDataState::default();
    assert!(members(&data, &thread).is_empty());
    data.group_members_map.insert("g".into(), vec![member("12", "Nguyễn Ánh"), member("34", "Bình")]);
    let all = members(&data, &thread);
    let ids = |query: &str| matching(all, query).iter().map(|member| member.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(""), ["12", "34"]);
    assert_eq!(ids(" anh "), ["12"]);
    assert_eq!(ids("34"), ["34"]);
    assert!(ids("khác").is_empty());
    assert_eq!(matching(&own, "cu").len(), 1);
}

#[test]
fn members_that_could_not_be_read_again_stay() {
    let mut data = ThreadDataState::default();
    data.threads.push(Thread { id: "g".into(), is_group: true, ..Default::default() });
    data.set_members("g".into(), vec![member("12", "Ánh")]);
    data.set_members("g".into(), Vec::new());
    assert_eq!(members(&data, &data.threads[0]), [member("12", "Ánh")]);
}

#[test]
fn those_who_lead_a_group_come_first() {
    let with = |id: &str, role: &str| SidebarMember { role: role.into(), ..member(id, id) };
    let mut all = [with("1", ""), with("2", "admin"), with("3", "member"), with("4", "creator"), with("5", "admin")];
    info::leaders_first(&mut all);
    assert_eq!(all.map(|member| member.id), ["4", "2", "5", "1", "3"]);
}

#[test]
fn the_page_of_members_belongs_to_one_group_and_goes_with_the_panel() {
    let mut panel = ThreadInfo::new(true);
    panel.member_query = "an".into();
    panel.show_members(Some("g"));
    assert!(panel.shows_members("g") && !panel.shows_members("h") && panel.member_query.is_empty());
    panel.show(false);
    panel.show(true);
    assert!(!panel.shows_members("g"));
    panel.show_members(Some("g"));
    panel.forget_thread("g");
    assert!(!panel.shows_members("g"));
}

#[test]
fn only_a_longer_list_offers_the_rest() {
    let links = |count: usize| {
        let all: Vec<_> = (0..count).map(|n| message(&n.to_string(), "https://example.org/a")).collect();
        Shared::of(&all)
    };
    assert!(!links(3).has_more(Section::Links) && links(4).has_more(Section::Links));
    assert!(!links(4).has_more(Section::Files));
}

#[test]
fn reading_a_conversation_over_starts_from_scratch() {
    let mut data = ThreadDataState::default();
    assert!(sync_again(&mut data, "1").is_none());
    let messages = vec![message("a", "x")];
    data.threads = vec![Thread { id: "1".into(), messages, ..Default::default() }];
    data.history_reached_start.insert("1".into());
    data.hydrated_threads.insert("1".into());
    let asked = sync_again(&mut data, "1").unwrap();
    assert!(!data.history_reached_start.contains("1") && !data.hydrated_threads.contains("1"));
    assert!(matches!(&asked[0], WorkerCmd::RefreshThreads));
    assert!(matches!(
        &asked[1],
        WorkerCmd::LoadGroupHistory { group_id, is_group: false, have: 1, user_initiated: true } if group_id == "1"
    ));
}

#[test]
fn turning_off_disappearing_messages_is_remembered() {
    let mut data = ThreadDataState::default();
    data.choose_vanish("1", 0);
    assert!(data.vanish_user_disabled.contains("1"));
    data.choose_vanish("1", 86_400);
    assert!(!data.vanish_user_disabled.contains("1"));
}

#[test]
fn the_rows_say_what_is_on() {
    let lasts = |duration_sec| VanishSetting { duration_sec, started_at_sec: 0 };
    assert_eq!(vanish_line(None), "Đang tắt · Chỉ ẩn phía bạn");
    assert_eq!(vanish_line(Some(&lasts(0))), "Đang tắt · Chỉ ẩn phía bạn");
    assert_eq!(vanish_line(Some(&lasts(77))), "Đang bật (77 giây) · Chỉ ẩn phía bạn");
    assert_eq!((short_id("1234567890").as_str(), short_id("12345678901").as_str()), ("1234567890", "1234...8901"));
    let friend = Peer::Person(FriendshipStatus::Friend);
    let (text, tone) = info::about(friend, Some(&(true, "Vừa truy cập".into())));
    assert!(text.ends_with("Đã kết bạn · Vừa truy cập") && tone == HeaderTone::Online);
    assert!(info::about(friend, Some(&(true, String::new()))).0.ends_with("Đã kết bạn"));
    assert_eq!(
        info::role_name(&SidebarMember { role: "creator".into(), ..member("1", "A") }),
        Some(("Trưởng nhóm", true))
    );
    assert_eq!(info::role_name(&member("1", "A")), None);
}
