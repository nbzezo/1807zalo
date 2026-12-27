//! What the contacts page lists and how an account is found by its phone number.

use std::collections::{HashMap, HashSet};

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::app_core::model::contacts::{initial, Contacts, ContactsOrder, ContactsTab, ContactsView};
use zalo_rust::app_core::model::phone_lookup::{new_conversation, PhoneLookup};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::chat::{FriendshipStatus, PhoneLookupResult, Thread, VanishSetting};
use zalo_rust::contact_book::{AddressBook, BookEntry, LookupState, QueueState};
use zalo_rust::labels::Label;

const OWN: &str = "1000000000001";
const CLOUD: &str = "900";

fn thread(id: &str, name: &str) -> Thread {
    let mut thread = Thread { id: id.into(), name: name.into(), ..Thread::default() };
    thread.is_group = name.starts_with("Nhóm");
    thread.presentation.is_friend = Some(!thread.is_group);
    thread
}

struct Page {
    threads: Vec<Thread>,
    settings: AppSettings,
    unlocked: HashSet<String>,
    friends: HashSet<String>,
    labels: Vec<Label>,
    labelled: HashMap<String, Vec<i64>>,
    view: ContactsView,
    book: AddressBook,
}

impl Page {
    fn new(threads: Vec<Thread>) -> Self {
        Self {
            threads,
            settings: AppSettings::default(),
            unlocked: HashSet::new(),
            friends: HashSet::new(),
            labels: Vec::new(),
            labelled: HashMap::new(),
            view: ContactsView::default(),
            book: AddressBook::default(),
        }
    }

    fn contacts(&self) -> Contacts<'_> {
        Contacts {
            threads: &self.threads,
            settings: &self.settings,
            unlocked: &self.unlocked,
            friend_ids: &self.friends,
            labels: &self.labels,
            labelled: Some(&self.labelled),
            send2me_id: CLOUD,
            own_uin: OWN,
            book: &self.book,
        }
    }

    fn names(&self, tab: ContactsTab, query: &str) -> Vec<&str> {
        self.contacts().rows(tab, query, self.view).into_iter().map(|row| self.threads[row].name.as_str()).collect()
    }
}

#[test]
fn friends_come_by_name_without_regard_to_accents() {
    let page = Page::new(vec![
        thread("1", "7 Sắc"),
        thread("2", "Ân"),
        thread("3", "Đức"),
        thread("4", "an"),
        thread("5", "Bình"),
        thread("6", "Nhóm A"),
    ]);
    assert_eq!(page.names(ContactsTab::Friends, ""), ["an", "Ân", "Bình", "Đức", "7 Sắc"]);
    assert_eq!(page.names(ContactsTab::Friends, "duc"), ["Đức"]);
    assert_eq!(page.names(ContactsTab::Groups, ""), ["Nhóm A"]);
    assert_eq!(page.contacts().page_name(), "Danh bạ (5 bạn bè · 1 nhóm)");
}

#[test]
fn from_the_last_letter_names_without_one_still_come_last() {
    let names = ["7 Sắc", "Ân", "Đức", "an", "Bình", "9 Sắc"];
    let mut page = Page::new(names.iter().enumerate().map(|(id, name)| thread(&id.to_string(), name)).collect());
    page.view.order = ContactsOrder::NameDown;
    assert_eq!(page.names(ContactsTab::Friends, ""), ["Đức", "Bình", "Ân", "an", "9 Sắc", "7 Sắc"]);
}

#[test]
fn a_label_narrows_both_lists_until_it_is_deleted() {
    let mut page =
        Page::new(vec![thread("1", "An"), thread("2", "Bình"), thread("3", "Nhóm A"), thread("4", "Nhóm B")]);
    let label = |id, name: &str| Label { id, name: name.into(), color: [0; 3], position: id };
    page.labels = vec![label(1, "Gia đình"), label(2, "Khách hàng ở tỉnh xa")];
    page.labelled = [("1", vec![2]), ("2", vec![1, 2]), ("4", vec![1])].map(|(id, own)| (id.into(), own)).into();
    assert_eq!(page.view.shown(&page.labels), "Tất cả");
    page.view.label = Some(1);
    assert_eq!(page.names(ContactsTab::Friends, ""), ["Bình"]);
    assert_eq!(page.names(ContactsTab::Friends, "an"), [""; 0]);
    assert_eq!(page.names(ContactsTab::Groups, ""), ["Nhóm B"]);
    page.view.label = Some(2);
    assert_eq!(page.names(ContactsTab::Friends, ""), ["An", "Bình"]);
    assert_eq!(page.view.shown(&page.labels), "Khách hàng ở…");
    assert_eq!(page.contacts().page_name(), "Danh bạ (2 bạn bè · 2 nhóm)", "the count is of all");
    page.labels.pop();
    assert_eq!((page.names(ContactsTab::Friends, "").len(), page.view.shown(&page.labels)), (2, "Tất cả".into()));
}

#[test]
fn names_with_and_without_accents_share_a_letter() {
    let letters: String = ["Ân", "an", "Đức", " ứng", "7 Sắc", "", "🙂"].into_iter().map(initial).collect();
    assert_eq!(letters, "AADU###");
}

#[test]
fn strangers_official_accounts_the_cloud_and_the_user_are_no_friends() {
    let mut stranger = thread("1", "Người lạ");
    stranger.presentation.is_friend = Some(false);
    let mut official = thread("2", "Cửa hàng");
    official.presentation.is_oa = Some(true);
    let mut unknown = thread("3", "Chưa rõ");
    unknown.presentation.is_friend = None;
    let mut page = Page::new(vec![
        stranger,
        official,
        unknown,
        thread(CLOUD, "Cloud của tôi"),
        thread(OWN, "Tôi"),
        thread("4", "An"),
    ]);
    assert_eq!(page.names(ContactsTab::Friends, ""), ["An"]);
    page.friends.insert("3".into());
    assert_eq!(page.names(ContactsTab::Friends, ""), ["An", "Chưa rõ"], "the server knows better");
}

#[test]
fn hidden_conversations_are_listed_only_after_their_pin() {
    let mut page = Page::new(vec![thread("1", "An"), thread("2", "Bình"), thread("3", "Nhóm kín")]);
    page.settings = serde_json::from_value(serde_json::json!({ "hidden_threads": ["2", "3"] })).unwrap();
    assert_eq!(page.names(ContactsTab::Friends, ""), ["An"]);
    assert!(page.names(ContactsTab::Groups, "").is_empty());
    assert_eq!(page.contacts().page_name(), "Danh bạ (1 bạn bè · 0 nhóm)", "not even counted");
    page.unlocked.insert("2".into());
    assert_eq!(page.names(ContactsTab::Friends, ""), ["An", "Bình"]);
}

fn found(status: FriendshipStatus) -> PhoneLookupResult {
    PhoneLookupResult {
        user_id: "777".into(),
        display_name: "Hoà".into(),
        zalo_name: "Hoà".into(),
        phone: "0900000000".into(),
        avatar: String::new(),
        status: String::new(),
        friendship: status,
    }
}

fn origin() -> AccountStamp {
    AccountStamp { uin: OWN.into(), epoch: 3 }
}

#[test]
fn the_search_box_gives_the_number_unless_one_was_typed() {
    let mut lookup = PhoneLookup::default();
    lookup.open_with("An 123");
    assert_eq!((lookup.open, lookup.text.as_str()), (true, ""));
    lookup.open_with(" 0900 000 000 ");
    assert_eq!(lookup.text, "0900 000 000");
    lookup.open_with("0911111111");
    assert_eq!(lookup.text, "0900 000 000");
}

#[test]
fn only_the_answer_for_the_last_number_counts() {
    let mut lookup = PhoneLookup::default();
    assert!(lookup.ask(origin()).is_none() && !lookup.is_busy(), "nothing was typed");
    lookup.text = " 0911111111 ".into();
    let _ = lookup.ask(origin());
    lookup.text = "0900000000".into();
    let Some(WorkerCmd::LookupPhone { origin: stamp, phone }) = lookup.ask(origin()) else { panic!("asked") };
    assert_eq!((stamp, phone.as_str()), (origin(), "0900000000"));
    lookup.open = false;
    assert_eq!(lookup.answered("0911111111", Ok(found(FriendshipStatus::Friend))), None);
    assert!(lookup.is_busy() && lookup.found.is_none() && !lookup.open);
    let told = lookup.answered("0900000000", Ok(found(FriendshipStatus::Stranger)));
    assert_eq!(told.as_deref(), Some("Đã tìm thấy tài khoản: Hoà"));
    assert!(lookup.open && !lookup.is_busy());

    lookup.set_friendship("1", FriendshipStatus::Friend);
    assert_eq!(lookup.found.as_ref().unwrap().friendship, FriendshipStatus::Stranger);
    lookup.set_friendship("777", FriendshipStatus::OutgoingPending);
    assert_eq!(lookup.found.as_ref().unwrap().friendship, FriendshipStatus::OutgoingPending);

    let _ = lookup.ask(origin());
    assert!(lookup.found.is_none(), "the old answer is gone while asking");
    assert_eq!(lookup.answered("0900000000", Err("không có".into())), None);
    assert_eq!(lookup.error.as_deref(), Some("không có"));
}

#[test]
fn a_new_conversation_keeps_when_messages_delete_themselves() {
    let vanish = VanishSetting { duration_sec: 60, started_at_sec: 5 };
    let thread = new_conversation(found(FriendshipStatus::Stranger), Some(vanish));
    assert_eq!((thread.id.as_str(), thread.name.as_str()), ("777", "Hoà"));
    assert_eq!(thread.preview, "SĐT: 0900000000");
    assert!(thread.avatar.is_none() && !thread.is_group);
    assert_eq!(thread.vanish.map(|v| v.duration_sec), Some(60));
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
fn friends_are_found_and_sorted_by_the_address_book_name() {
    let mut page = Page::new(vec![thread("1", "Hoa Lê"), thread("2", "Dũng"), thread("3", "Mai")]);
    page.book = hoa("1");
    assert_eq!(page.names(ContactsTab::Friends, ""), ["Dũng", "Hoa Lê", "Mai"]);
    assert_eq!(page.names(ContactsTab::Friends, "kho"), ["Hoa Lê"]);
    assert_eq!(page.names(ContactsTab::Friends, "0912345678"), ["Hoa Lê"]);
    page.settings.prefer_phone_book_names = true;
    assert_eq!(page.names(ContactsTab::Friends, ""), ["Hoa Lê", "Dũng", "Mai"], "listed as Chị Hoa kho");
    assert_eq!(page.contacts().name_of(&page.threads[0]), "Chị Hoa kho");
}
