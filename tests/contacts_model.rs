//! What the contacts page lists and how an account is found by its phone number.

use std::collections::HashSet;

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::app_core::model::contacts::{initial, Contacts, ContactsTab};
use zalo_rust::app_core::model::phone_lookup::{new_conversation, PhoneLookup};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::chat::{FriendshipStatus, PhoneLookupResult, Thread, VanishSetting};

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
}

impl Page {
    fn new(threads: Vec<Thread>) -> Self {
        Self { threads, settings: AppSettings::default(), unlocked: HashSet::new(), friends: HashSet::new() }
    }

    fn contacts(&self) -> Contacts<'_> {
        Contacts {
            threads: &self.threads,
            settings: &self.settings,
            unlocked: &self.unlocked,
            friend_ids: &self.friends,
            send2me_id: CLOUD,
            own_uin: OWN,
        }
    }

    fn names(&self, tab: ContactsTab, query: &str) -> Vec<&str> {
        self.contacts().rows(tab, query).into_iter().map(|row| self.threads[row].name.as_str()).collect()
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
    assert!(page.names(ContactsTab::FriendRequests, "").is_empty());
    assert_eq!(page.contacts().page_name(), "Danh bạ (5 bạn bè · 1 nhóm)");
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
