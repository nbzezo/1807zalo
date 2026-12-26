//! "Kho": folders over the Cloud conversation. Folder storage, following a message through its
//! id change, what counts as an item, and the filtered list.

use zalo_rust::app_core::cloud_items::{ItemKind, OpenTarget};
use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::cloud_library::{CloudFolders, FolderState, ItemRef, DUPLICATE_NAME};
use zalo_rust::app_core::model::cloud_library::{
    classify, collect_items, day_heading, visible_items, Scope, Sort, ViewQuery,
};
use zalo_rust::message_model::MessageKind;
use zalo_rust::store::{MessageStore, StoredMessage};

const ME: &str = "111";
const CLOUD: &str = "555";

fn store() -> MessageStore {
    MessageStore::open(":memory:").unwrap()
}

fn item(id: &str) -> ItemRef {
    ItemRef::new(id, "")
}

fn msg(id: &str, text: &str, ts: i64) -> ChatMessage {
    ChatMessage { id: id.into(), text: text.into(), ts, is_outgoing: true, ..Default::default() }
}

fn stored(id: &str, text: &str, ts: i64, raw: &str) -> StoredMessage {
    StoredMessage {
        msg_id: id.into(),
        thread_id: CLOUD.into(),
        sender_id: ME.into(),
        sender_name: "Tôi".into(),
        text: text.into(),
        msg_type: "webchat".into(),
        ts,
        is_outgoing: true,
        raw_json: raw.into(),
    }
}

fn message_count(st: &MessageStore) -> i64 {
    st.conn.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0)).unwrap()
}

#[test]
fn a_message_is_in_one_folder_and_moving_replaces_it() {
    let st = store();
    let f = CloudFolders::new(&st.conn, ME).unwrap();
    let (work, legal) = (f.create("Công việc").unwrap(), f.create("Pháp lý").unwrap());
    f.move_items(&[item("1"), item("2")], Some(work.id)).unwrap();
    f.move_items(&[item("1")], Some(legal.id)).unwrap();
    let s = f.state().unwrap();
    assert_eq!(s.folders, vec![work.clone(), legal.clone()], "creation order");
    assert_eq!(s.links.folder_of(&item("1")), Some(legal.id));
    assert_eq!(s.links.folder_of(&item("2")), Some(work.id));
    f.move_items(&[item("1")], None).unwrap();
    assert_eq!(f.state().unwrap().links.folder_of(&item("1")), None);
}

#[test]
fn names_are_trimmed_and_unique_without_letter_case() {
    let st = store();
    let f = CloudFolders::new(&st.conn, ME).unwrap();
    let a = f.create("  Pháp   lý ").unwrap();
    assert_eq!(a.name, "Pháp lý");
    assert_eq!(f.create("PHÁP LÝ").unwrap_err().to_string(), DUPLICATE_NAME);
    assert!(f.create("   ").is_err());
    assert!(f.create(&"a".repeat(61)).is_err());
    f.rename(a.id, "pháp LÝ").unwrap();
    let b = f.create("Hosting").unwrap();
    assert!(f.rename(b.id, "Pháp lý").is_err());
    assert!(f.rename(9999, "Khác").is_err());
}

#[test]
fn deleting_a_folder_keeps_the_messages() {
    let mut st = store();
    st.upsert_message(&stored("7001", "ghi chú", 1_700_000_000_000, "")).unwrap();
    let f = CloudFolders::new(&st.conn, ME).unwrap();
    let id = f.create("Tạm").unwrap().id;
    f.move_items(&[item("7001")], Some(id)).unwrap();
    f.delete(id).unwrap();
    assert_eq!(f.state().unwrap(), FolderState::default());
    assert_eq!(message_count(&st), 1);
}

#[test]
fn a_failed_change_moves_nothing() {
    let st = store();
    let f = CloudFolders::new(&st.conn, ME).unwrap();
    let id = f.create("A").unwrap().id;
    f.move_items(&[item("1")], Some(id)).unwrap();
    assert!(f.move_items(&[item("1")], Some(id + 1)).is_err());
    assert!(f.create_with("a", &[item("1")]).is_err());
    assert_eq!(f.state().unwrap().links.folder_of(&item("1")), Some(id));
    let b = f.create_with("B", &[item("1")]).unwrap();
    assert_eq!(f.state().unwrap().links.folder_of(&item("1")), Some(b.id));
}

#[test]
fn folders_belong_to_one_account() {
    let st = store();
    let mine = CloudFolders::new(&st.conn, ME).unwrap();
    let other = CloudFolders::new(&st.conn, "222").unwrap();
    let id = mine.create("Chung tên").unwrap().id;
    other.create("Chung tên").unwrap();
    assert!(other.move_items(&[item("1")], Some(id)).is_err());
    other.delete(id).unwrap();
    assert_eq!(mine.state().unwrap().folders.len(), 1);
    assert!(CloudFolders::new(&st.conn, "../x").is_err());
}

#[test]
fn the_folder_follows_a_sent_message_to_its_server_id() {
    let mut st = store();
    let ts = 1_760_000_000_000;
    st.upsert_message(&stored("out_1760000000000", "gửi từ máy này", ts, "")).unwrap();
    let id = {
        let f = CloudFolders::new(&st.conn, ME).unwrap();
        let id = f.create("Công việc").unwrap().id;
        f.move_items(&[item("out_1760000000000")], Some(id)).unwrap();
        id
    };
    // The echo carries no client id, so only the id trigger can keep the link.
    st.upsert_message(&stored("7123456789012", "gửi từ máy này", ts + 500, "")).unwrap();
    assert_eq!(message_count(&st), 1, "the echo replaced the local row");
    let links = CloudFolders::new(&st.conn, ME).unwrap().state().unwrap().links;
    assert_eq!(links.folder_of(&item("7123456789012")), Some(id));
}

#[test]
fn a_message_filed_before_it_was_stored_is_found_by_its_client_id() {
    let st = store();
    let f = CloudFolders::new(&st.conn, ME).unwrap();
    let id = f.create("A").unwrap().id;
    f.move_items(&[item("out_1760000000001")], Some(id)).unwrap();
    let server = ItemRef::new("7123456789013", "1760000000001");
    assert_eq!(f.state().unwrap().links.folder_of(&server), Some(id));
    f.move_items(std::slice::from_ref(&server), None).unwrap();
    assert_eq!(f.state().unwrap().links.folder_of(&server), None, "the old link is gone too");
    assert_eq!(ItemRef::new("5", "0"), ItemRef::new("5", ""), "a zero client id is no id");
}

#[test]
fn messages_are_sorted_into_the_four_kinds() {
    let kind = |m: &ChatMessage| classify(m).map(|i| i.kind);
    let photo = ChatMessage { link_src: Some("Hình ảnh Zalo".into()), link_url: Some("https://photo.zdn.vn/a.jpg".into()), ..msg("1", "[Hình ảnh]", 1) };
    let photo = classify(&photo).unwrap();
    assert_eq!((photo.kind, photo.title.as_str()), (ItemKind::Media, "Hình ảnh"));
    assert!(matches!(photo.open, OpenTarget::Photo { .. }));

    let file = |name: &str, kind| ChatMessage {
        kind,
        link_title: Some(name.into()),
        link_desc: Some("84 KB".into()),
        link_url: Some("https://files.example.invalid/x".into()),
        ..msg("2", &format!("[Tập tin] {name}"), 1)
    };
    let sheet = classify(&file("Bao gia.xlsx", MessageKind::File)).unwrap();
    assert_eq!((sheet.kind, sheet.title.as_str(), sheet.source.as_str()), (ItemKind::File, "Bao gia.xlsx", "Excel · 84 KB"));
    assert_eq!(kind(&file("phim.mp4", MessageKind::Video)), Some(ItemKind::Media));

    let link = classify(&msg("3", "xem https://www.lemem.dev/gia?x=1 nhé", 1)).unwrap();
    assert_eq!((link.kind, link.source.as_str()), (ItemKind::Link, "lemem.dev"));
    assert_eq!(link.open, OpenTarget::Url("https://www.lemem.dev/gia?x=1".into()));

    let text = classify(&msg("4", "gọi lại\ncho bên thuê", 1)).unwrap();
    assert_eq!((text.kind, text.title.as_str()), (ItemKind::Text, "gọi lại cho bên thuê"));
    assert_eq!(text.open, OpenTarget::Message);
}

#[test]
fn recalled_deleted_and_empty_messages_are_not_items() {
    for text in ["[Tin nhắn đã thu hồi]", "[Đã thu hồi] bí mật", "[Tin nhắn đã bị xóa]", "[Tin nhắn đã tự xóa]", "  "] {
        assert!(classify(&msg("1", text, 1)).is_none(), "{text}");
    }
    let system = ChatMessage { kind: MessageKind::System, ..msg("1", "đã đổi tên", 1) };
    assert!(classify(&system).is_none());
}

#[test]
fn a_live_message_replaces_its_stored_row() {
    let old = [msg("1", "còn", 10), msg("2", "sắp thu hồi", 20)];
    let live = [msg("2", "[Tin nhắn đã thu hồi]", 20), msg("3", "mới", 30)];
    let titles: Vec<String> = collect_items(&old, &live).into_iter().map(|i| i.title).collect();
    assert_eq!(titles, ["mới", "còn"]);
    let sent = msg("out_1760000000002", "một tin", 40);
    let echo = ChatMessage { client_message_id: "1760000000002".into(), ..msg("9", "một tin", 41) };
    assert_eq!(collect_items(&[sent], &[echo]).len(), 1);
}

#[test]
fn stored_history_reads_into_items() {
    let mut st = store();
    for i in 0..3 {
        st.upsert_message(&stored(&format!("70{i}"), &format!("tin {i}"), 1_700_000_000_000 + i * 1000, "")).unwrap();
    }
    let mut thread = Thread { id: CLOUD.into(), ..Default::default() };
    st.hydrate_history_page(&mut thread, None, 100).unwrap();
    let items = collect_items(&thread.messages, &[]);
    assert_eq!(items.iter().map(|i| i.item.msg_id.as_str()).collect::<Vec<_>>(), ["702", "701", "700"]);
}

#[test]
fn the_list_follows_folder_kind_search_and_order() {
    let st = store();
    let f = CloudFolders::new(&st.conn, ME).unwrap();
    let id = f.create("A").unwrap().id;
    f.move_items(&[item("1"), item("3")], Some(id)).unwrap();
    let folders = f.state().unwrap();
    let items = collect_items(&[msg("1", "Đà Lạt", 1000), msg("2", "biên bản", 2000), msg("3", "https://a.vn", 3000)], &[]);
    let ids = |q: ViewQuery| -> Vec<&str> { visible_items(&items, &folders, &q).into_iter().map(|i| items[i].message_id.as_str()).collect() };
    let q = ViewQuery::default;
    assert_eq!(ids(q()), ["3", "2", "1"]);
    assert_eq!(ids(ViewQuery { sort: Sort::Oldest, ..q() }), ["1", "2", "3"]);
    assert_eq!(ids(ViewQuery { sort: Sort::Name, ..q() }), ["2", "1", "3"]);
    assert_eq!(ids(ViewQuery { scope: Scope::Folder(id), ..q() }), ["3", "1"]);
    assert_eq!(ids(ViewQuery { scope: Scope::Unfiled, ..q() }), ["2"]);
    assert_eq!(ids(ViewQuery { kind: Some(ItemKind::Link), ..q() }), ["3"]);
    assert_eq!(ids(ViewQuery { text: "da lat".into(), ..q() }), ["1"], "search ignores accents");
}

#[test]
fn days_are_named_relative_to_today() {
    use chrono::{Duration, Local};
    let now = Local::now();
    let at = |days: i64| (now - Duration::days(days)).timestamp_millis();
    let today = now.date_naive();
    assert_eq!(day_heading(at(0), today), "Hôm nay");
    assert_eq!(day_heading(at(40), today), (now - Duration::days(40)).format("%d/%m/%Y").to_string());
    assert_eq!(day_heading(0, today), "Không rõ ngày");
}

#[test]
fn the_view_never_opens_sqlite_on_the_ui_thread_and_is_reset_with_the_account() {
    let read = |rel: &str| std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)).unwrap().replace("\r\n", "\n");
    assert!(!read("src/gui/cloud_library.rs").contains("MessageStore::open"));
    assert!(read("src/gui.rs").contains("self.acct.cloud_library = cloud_library::CloudLibraryState::default();"));
}
