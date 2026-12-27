//! The conversation list shared by the frontends: which rows it shows, their order and text, the
//! search hits, and what marking a conversation as read changes.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use zalo_rust::app_core::model::inbox::{
    self, is_phone_query, matches_hidden_pin, stranger_box_place, Inbox, Labels, ListCache, ListQuery, ThreadFilter,
};
use zalo_rust::app_core::model::stored_list::{apply_settings, friend_ids};
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::app_core::settings::{AppSettings, ChatFolder};
use zalo_rust::chat::{ArchivedMembershipState, ChatMessage, Thread};
use zalo_rust::contact_book::{AddressBook, BookEntry, LookupState, QueueState};
use zalo_rust::message_search::{DbHit, MAX_HITS};
use zalo_rust::ui_core::thread_row::{row_preview, row_time, window_title};

/// Everything an [`Inbox`] borrows.
struct Fixture {
    threads: Vec<Thread>,
    selected: usize,
    unread: HashMap<String, usize>,
    settings: AppSettings,
    archived: ArchivedMembershipState,
    labels_ready: bool,
    thread_labels: HashMap<String, Vec<i64>>,
    folder_labels: HashMap<String, Vec<i64>>,
    picked_labels: Vec<i64>,
    friends: HashSet<String>,
    unlocked: HashSet<String>,
    filter: ThreadFilter,
    book: AddressBook,
}

fn message(id: &str, text: &str, ts: i64) -> ChatMessage {
    ChatMessage { id: id.into(), text: text.into(), ts, ..Default::default() }
}

/// A conversation whose only message was sent at `ts` seconds; `ts == 0` is a bare contact.
fn thread(id: &str, name: &str, is_group: bool, ts: i64) -> Thread {
    let mut thread = Thread { id: id.into(), name: name.into(), is_group, ..Default::default() };
    if ts > 0 {
        thread.preview = format!("tin của {name}");
        thread.messages = vec![message(&format!("{ts}"), &thread.preview, ts)];
    }
    thread
}

impl Fixture {
    /// Two friends, two groups and one stranger, oldest first. The first one is open.
    fn new() -> Self {
        let threads = vec![
            thread("an", "Nguyễn An", false, 1_700_000_100),
            thread("binh", "Trần Bình", false, 1_700_000_200),
            thread("g1", "Nhóm Kế toán", true, 1_700_000_300),
            thread("g2", "Nhóm Bóng đá", true, 1_700_000_400),
            thread("la", "Người Lạ Mặt", false, 1_700_000_500),
        ];
        Self {
            threads,
            selected: 0,
            unread: HashMap::from([("binh".into(), 2), ("g1".into(), 3), ("la".into(), 4)]),
            settings: AppSettings::default(),
            archived: ArchivedMembershipState::default(),
            labels_ready: true,
            thread_labels: HashMap::from([("an".into(), vec![1]), ("g1".into(), vec![1, 2])]),
            folder_labels: HashMap::new(),
            picked_labels: Vec::new(),
            friends: HashSet::from(["an".into(), "binh".into()]),
            unlocked: HashSet::new(),
            filter: ThreadFilter::All,
            book: AddressBook::default(),
        }
    }

    fn inbox(&self) -> Inbox<'_> {
        Inbox {
            threads: &self.threads,
            selected: self.selected,
            unread: &self.unread,
            settings: &self.settings,
            archived: &self.archived,
            labels: Labels {
                ready: self.labels_ready,
                threads: &self.thread_labels,
                folders: &self.folder_labels,
                selected: &self.picked_labels,
            },
            friend_ids: &self.friends,
            send2me_id: "cloud",
            own_uin: "me",
            unlocked: &self.unlocked,
            filter: self.filter,
            book: &self.book,
        }
    }

    fn list(&self, query: &str, pin_entered: bool) -> Vec<&str> {
        let rows = self.inbox().rows(&ListQuery::new(query), pin_entered);
        rows.into_iter().map(|i| self.threads[i].id.as_str()).collect()
    }

    fn rows(&self, query: &str) -> Vec<&str> {
        self.list(query, false)
    }

    fn filtered(&mut self, filter: ThreadFilter) -> Vec<&str> {
        self.filter = filter;
        self.rows("")
    }

    fn archive(&mut self, id: &str, is_group: bool) {
        let _ = self.archived.begin_toggle(id, is_group, true);
    }

    fn set_pin(&mut self, pin: &str) {
        let (salt, hash) = zalo_rust::app_lock::create_hidden_pin_digest(pin).unwrap();
        self.settings.hidden_chat_pin_enabled = true;
        self.settings.hidden_chat_pin_salt = salt;
        self.settings.hidden_chat_pin_hash = hash;
    }
}

#[test]
fn newest_first_with_pinned_on_top_and_strangers_in_their_box() {
    let mut f = Fixture::new();
    assert_eq!(f.rows(""), ["g2", "g1", "binh", "an"]);
    f.settings.pinned_threads = vec!["an".into()];
    assert_eq!(f.rows(""), ["an", "g2", "g1", "binh"]);
    f.threads[1].presentation.pinned = true;
    assert_eq!(f.rows(""), ["binh", "an", "g2", "g1"]);
    assert_eq!(f.inbox().pinned_count(), 2);
}

#[test]
fn tabs_narrow_the_list_and_show_their_unread() {
    let mut f = Fixture::new();
    assert_eq!(f.filtered(ThreadFilter::Direct), ["binh", "an"]);
    assert_eq!(f.filtered(ThreadFilter::Groups), ["g2", "g1"]);
    assert_eq!(f.filtered(ThreadFilter::Strangers), ["la"]);
    let tabs = f.inbox().tabs();
    assert_eq!(tabs.iter().map(|t| t.1).collect::<Vec<_>>(), ["Tất cả", "Cá nhân", "Nhóm", "Người lạ"]);
    assert_eq!(tabs[3].2, 4);

    f.settings.split_priority_inbox = true;
    f.archive("g1", true);
    assert_eq!(f.filtered(ThreadFilter::All), ["g2", "binh", "an"]);
    assert_eq!(f.filtered(ThreadFilter::Other), ["g1"]);
    assert_eq!(f.filtered(ThreadFilter::Groups), ["g2"]);
    let tabs = f.inbox().tabs();
    assert_eq!(tabs.iter().map(|t| t.1).collect::<Vec<_>>(), ["Ưu tiên", "Khác", "Cá nhân", "Nhóm", "Người lạ"]);
    assert_eq!((tabs[1].2, tabs[4].2), (3, 4));
}

#[test]
fn the_group_tab_opens_a_group_it_lists() {
    let mut f = Fixture::new();
    assert_eq!(f.inbox().first_group(), Some(2));
    f.settings.hidden_threads.insert("g1".into());
    assert_eq!(f.inbox().first_group(), Some(3));
    f.settings.split_priority_inbox = true;
    f.archive("g2", true);
    assert_eq!(f.inbox().first_group(), None);
}

#[test]
fn contacts_without_messages_stay_out_unless_asked_for() {
    let mut f = Fixture::new();
    f.threads.push(thread("cuong", "Lê Cường", false, 0));
    f.friends.insert("cuong".into());
    assert!(!f.rows("").contains(&"cuong"));
    assert_eq!(f.rows("cuong"), ["cuong"]);
    f.selected = 5;
    assert!(f.rows("").contains(&"cuong"));
    f.selected = 0;
    f.settings.show_all_contacts = true;
    assert!(f.rows("").contains(&"cuong"));
}

#[test]
fn cloud_has_no_row_but_is_found_by_searching() {
    let mut f = Fixture::new();
    f.threads.push(thread("cloud", "Cloud của tôi", false, 1_700_000_900));
    assert!(!f.rows("").contains(&"cloud"));
    assert_eq!(f.rows("cloud"), ["cloud"]);
}

#[test]
fn search_ignores_accents_and_finds_strangers_and_hidden_ones() {
    let mut f = Fixture::new();
    f.settings.hidden_threads.insert("binh".into());
    assert!(!f.rows("").contains(&"binh"));
    assert_eq!(f.rows("tran binh"), ["binh"]);
    assert_eq!(f.rows("  Lạ Mặt "), ["la"]);
    assert_eq!(f.rows("không có ai"), [""; 0]);
}

#[test]
fn the_pin_lists_hidden_conversations_only() {
    let mut f = Fixture::new();
    f.settings.hidden_threads.insert("binh".into());
    let mut checked = (String::new(), false);
    assert!(!matches_hidden_pin(&f.settings, &mut checked, "2468"), "no PIN was set");
    f.set_pin("2468");
    for wrong in ["246", "24680", "24a8", "1357"] {
        assert!(!matches_hidden_pin(&f.settings, &mut checked, wrong), "{wrong}");
    }
    assert!(matches_hidden_pin(&f.settings, &mut checked, "2468"));
    assert!(matches_hidden_pin(&f.settings, &mut checked, "2468"), "the kept answer");
    assert_eq!(f.list("2468", true), ["binh"]);
}

#[test]
fn hidden_is_locked_until_the_pin_was_entered() {
    let mut f = Fixture::new();
    f.settings.hidden_threads.insert("binh".into());
    assert!(!inbox::is_hidden_locked(&f.settings, &f.unlocked, "binh", false), "without a PIN nothing is locked");
    f.set_pin("2468");
    assert!(inbox::is_hidden_locked(&f.settings, &f.unlocked, "binh", false));
    assert!(inbox::is_hidden_locked(&f.settings, &f.unlocked, "an", true), "hidden by the server");
    assert!(!inbox::is_hidden_locked(&f.settings, &f.unlocked, "an", false));
    f.unlocked.insert("binh".into());
    assert!(!inbox::is_hidden_locked(&f.settings, &f.unlocked, "binh", false));
}

#[test]
fn labels_and_folders_narrow_the_list() {
    let mut f = Fixture::new();
    f.picked_labels = vec![1];
    assert_eq!(f.rows(""), ["g1", "an"]);
    f.picked_labels.clear();

    let folder = |name: &str| ChatFolder { name: name.into(), ..Default::default() };
    let everything = folder("Tất");
    let listed = ChatFolder { thread_ids: vec!["g2".into()], ..folder("Chọn") };
    let unread = ChatFolder { only_unread: true, only_direct: true, ..folder("Chưa đọc") };
    let by_label = folder("Khách");
    f.folder_labels.insert("Khách".into(), vec![2]);
    f.settings.chat_folders = vec![everything.clone(), listed.clone(), unread.clone(), by_label.clone()];
    for (name, want) in [
        ("Tất", &["g2", "g1", "binh", "an"][..]),
        ("Chọn", &["g2"]),
        ("Chưa đọc", &["binh"]),
        ("Khách", &["g1"]),
        ("đã xoá", &["g2", "g1", "binh", "an"]),
    ] {
        f.settings.active_chat_folder = name.into();
        assert_eq!(f.rows(""), want, "{name}");
    }
    let inbox = f.inbox();
    let counts = [&everything, &listed, &unread, &by_label].map(|folder| inbox.folder_unread(folder));
    assert_eq!(counts, [9, 0, 6, 3]);
}

#[test]
fn folders_use_the_local_labels_until_the_shared_ones_are_read() {
    let mut f = Fixture::new();
    f.labels_ready = false;
    f.settings.thread_labels.insert("binh".into(), "Khách".into());
    let folder = ChatFolder { name: "F".into(), labels: vec!["Khách".into()], ..Default::default() };
    let matching = |f: &Fixture| f.threads.iter().filter(|t| f.inbox().matches_folder(t, &folder)).count();
    assert_eq!(matching(&f), 1);
    f.labels_ready = true;
    assert_eq!(matching(&f), 5, "a folder without shared labels has no rule left");
}

#[test]
fn message_hits_skip_locked_conversations_and_add_stored_ones() {
    let mut f = Fixture::new();
    f.settings.hidden_threads.insert("g1".into());
    f.set_pin("2468");
    let query = ListQuery::new("tin cua");
    let stored = |thread: &str, id: &str| DbHit {
        thread_id: thread.into(),
        msg_id: id.into(),
        text: "tin của kho".into(),
        ts: 1_600_000_000_000,
    };
    let db = [stored("an", "old"), stored("g1", "locked"), stored("gone", "x"), stored("an", "1700000100")];
    let hits = f.inbox().message_hits(&query, &db);
    let found: Vec<_> = hits.iter().map(|h| (h.thread_id.as_str(), h.msg_id.as_str())).collect();
    assert_eq!(
        found,
        [("an", "1700000100"), ("binh", "1700000200"), ("g2", "1700000400"), ("la", "1700000500"), ("an", "old")]
    );

    f.threads[0].messages = (0..60).map(|i| message(&format!("{i}"), "tin của", i)).collect();
    let hits = f.inbox().message_hits(&query, &db);
    assert_eq!(hits.len(), MAX_HITS);
    assert_eq!(hits[0].msg_id, "59", "newest first");
}

#[test]
fn the_stranger_box_sits_by_its_newest_message_below_pinned_rows() {
    let mut f = Fixture::new();
    let place = |f: &Fixture, ts: i64| {
        let rows = f.inbox().rows(&ListQuery::new(""), false);
        stranger_box_place(&f.threads, &rows, &f.settings.pinned_threads, ts)
    };
    assert_eq!(place(&f, 1_700_000_500), 0);
    assert_eq!(place(&f, 1_700_000_250), 2);
    assert_eq!(place(&f, 1_600_000_000), 4, "after every row");
    f.settings.pinned_threads = vec!["an".into()];
    assert_eq!(place(&f, 1_700_000_500), 1);
    assert_eq!(place(&f, 0), 1);
    assert_eq!(f.inbox().stranger_box().count, 1);
}

#[test]
fn the_list_is_kept_for_half_a_second_while_nothing_changed() {
    let mut f = Fixture::new();
    let query = ListQuery::new("");
    let key = f.inbox().cache_key(&query, 0);
    let now = Instant::now();
    let made = |at| ListCache::new(key, vec![3, 1], Vec::new(), at);
    assert_eq!(made(now + Duration::from_secs(60)).get(key).unwrap().0, [3, 1]);
    assert!(made(now + Duration::from_secs(60)).get(!key).is_none());
    assert!(made(now - Duration::from_millis(500)).get(key).is_none());

    assert_ne!(key, f.inbox().cache_key(&ListQuery::new("a"), 0));
    assert_ne!(key, f.inbox().cache_key(&query, 1));
    f.filter = ThreadFilter::Groups;
    assert_ne!(key, f.inbox().cache_key(&query, 0));
    f.filter = ThreadFilter::All;
    f.threads[2].preview = "tin mới".into();
    assert_ne!(key, f.inbox().cache_key(&query, 0));
}

#[test]
fn phone_numbers_are_recognised_in_the_search_box() {
    for phone in ["0912345678", "+84 912-345-678", " 091.234.56 "] {
        assert!(is_phone_query(phone), "{phone}");
    }
    for other in ["", "0912", "0912345678a", "nhóm 12345678"] {
        assert!(!is_phone_query(other), "{other}");
    }
}

#[test]
fn row_text() {
    let mut t = thread("an", "An", false, 0);
    assert_eq!(row_preview(&t, false).1, "Chưa có tin nhắn");
    t.is_group = true;
    assert_eq!(row_preview(&t, false).1, "Nhóm trò chuyện");
    t.preview = "[Hình ảnh] IMG_1.JPG".into();
    assert_eq!(row_preview(&t, false).1, "Hình ảnh");
    t.preview = "chào".into();
    t.messages = vec![ChatMessage { is_outgoing: true, ..message("1", "chào", 1) }];
    assert_eq!(row_preview(&t, false), (None, "Bạn: chào".into()));
    assert_eq!(row_preview(&t, true).1, "Cuộc trò chuyện đã ẩn · Nhập PIN để mở");
    t.preview = "📹 Cuộc gọi video đến".into();
    t.messages.clear();
    assert_eq!(row_preview(&t, false), (Some(true), "Cuộc gọi video đến".into()));

    assert_eq!(row_time(0, 1_700_000_000, "09:15:30"), "09:15");
    assert_eq!(row_time(1_700_000_000, 1_700_000_000, "").len(), 5);
    assert_eq!(window_title(0), "1807zalo");
    assert_eq!(window_title(7), "(7) 1807zalo");
}

#[test]
fn reading_a_conversation_drops_its_marks_and_reports_it_once() {
    let mut data = ThreadDataState { threads: Fixture::new().threads, ..Default::default() };
    data.unread_counts = HashMap::from([("an".into(), 1), ("binh".into(), 2)]);
    data.reaction_unread_counts.insert("an".into(), 1);
    assert_eq!(data.drop_unread("an").as_deref(), Some("1700000100"));
    assert_eq!(data.total_unread(), 2);
    assert!(data.reaction_unread_counts.is_empty());
    assert!(data.notified_msg_ids.contains("1700000100"));
    assert_eq!(data.drop_unread("gone"), None);

    let report = data.seen_report("an").expect("not reported yet");
    assert_eq!((report.is_group, report.newest.as_str()), (false, "1700000100"));
    data.seen_sent.insert("an".into(), report.newest);
    assert!(data.seen_report("an").is_none());
}

#[test]
fn a_stored_list_takes_the_pins_and_mutes_of_the_settings_once() {
    let thread = |id: &str, friend| {
        let mut thread = Thread { id: id.into(), name: format!("Tên {id}"), ..Thread::default() };
        thread.presentation.is_friend = friend;
        thread
    };
    let mut threads = vec![thread("1", Some(true)), thread("2", None), thread("2", None), thread("3", Some(false))];
    let settings = serde_json::json!({ "pinned_threads": ["3"], "muted_threads": { "2": -1 } });
    apply_settings(&mut threads, &serde_json::from_value(settings).unwrap(), "u", 1000);
    let pinned: Vec<_> = threads.iter().filter(|t| t.presentation.pinned).map(|t| t.id.as_str()).collect();
    let muted: Vec<_> = threads.iter().filter(|t| t.unread.muted).map(|t| t.id.as_str()).collect();
    assert_eq!((threads.len(), pinned, muted), (3, vec!["3"], vec!["2"]));
    assert_eq!(friend_ids(&threads), HashSet::from(["1".to_owned()]));
}

/// "an" is Zalo's "Hoa Lê" and "Chị Hoa kho" with 0912 345 678 in the address book.
fn hoa(id: &str) -> AddressBook {
    let entry = BookEntry {
        phone: "84912345678".into(),
        name: "Chị Hoa kho".into(),
        state: LookupState::Found,
        user_id: id.into(),
        zalo_name: "Hoa Lê".into(),
        ..BookEntry::default()
    };
    AddressBook::new(vec![entry], QueueState::default())
}

#[test]
fn the_search_finds_people_by_the_address_book_too() {
    let mut page = Fixture::new();
    assert!(page.rows("kho").is_empty() && page.rows("0912345").is_empty());
    page.book = hoa("an");
    assert_eq!(page.rows("chi hoa kho"), ["an"]);
    assert_eq!(page.rows("0912 345"), ["an"]);
    assert!(page.rows("0913").is_empty());
}
