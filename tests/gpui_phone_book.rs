//! The imported address book in the GPUI window: its page, its buttons and its names elsewhere. The
//! people are made up, and nothing is asked of a server: the worker is the receiving end of a channel.
#![cfg(feature = "gpui-tests")]

#[path = "support/gpui_app.rs"]
mod gpui_app;

use std::collections::BTreeMap;
use std::time::Duration;

use gpui::{point, px, Entity, Modifiers, TestAppContext};
use gpui_app::{incoming, open, worker, App, UIN};
use rusqlite::Connection;
use zalo_rust::account_manager::{account_epoch, AccountStamp};
use zalo_rust::app_core::events::GuiEvent;
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::app_lock::create_hidden_pin_digest;
use zalo_rust::contact_book::{self, BookGroup, BookSource, Imported, Outcome, PhoneBookEvent};
use zalo_rust::gpui_ui::views::workspace::Workspace;
use zalo_rust::store::{db_path_for_account, MessageStore};
use zalo_rust::store_jobs;
use zalo_rust::ui_core::navigation::Page;
use zalo_rust::ui_core::settings_search::SettingsTab;

const TAB: &str = "Danh bạ của bạn";
const NOW: i64 = 1_800_000_000;

fn database() -> Connection {
    let path = db_path_for_account(UIN);
    drop(MessageStore::open(&path).unwrap());
    Connection::open(path).unwrap()
}

fn found(id: &str, zalo_name: &str) -> Outcome {
    Outcome::Found { user_id: id.into(), zalo_name: zalo_name.into(), avatar: String::new() }
}

/// A friend, someone who uses Zalo, someone who does not and one number still to be asked about.
fn store_book() {
    let mut conn = database();
    contact_book::clear(&mut conn).unwrap();
    let names = [
        ("84900000001", "Anh An thợ điện"),
        ("84900000002", "Chị Hoa kho"),
        ("84900000003", "Bác Ba"),
        ("84900000004", "Cô Tư"),
    ];
    let names: BTreeMap<String, String> = names.map(|(phone, name)| (phone.into(), name.into())).into();
    contact_book::import(&mut conn, &names, NOW).unwrap();
    contact_book::finish_lookup(&mut conn, "84900000001", &found("101", "An"), NOW).unwrap();
    contact_book::finish_lookup(&mut conn, "84900000002", &found("555", "Hoa Lê"), NOW).unwrap();
    contact_book::finish_lookup(&mut conn, "84900000003", &Outcome::NotFound, NOW).unwrap();
}

fn start(cx: &mut TestAppContext) -> App<'_> {
    start_with(AppSettings::default(), cx)
}

fn start_with(settings: AppSettings, cx: &mut TestAppContext) -> App<'_> {
    let commands = worker();
    store_book();
    let mut app = open(commands, settings, vec![incoming("1001")], cx);
    stored(&mut app);
    app
}

/// Let the writer of the store finish and the window hear of it.
fn stored(app: &mut App) {
    for _ in 0..3 {
        assert!(store_jobs::shared().flush(Duration::from_secs(20)));
        std::thread::sleep(Duration::from_millis(20));
        app.settle();
    }
}

fn workspace(app: &App) -> Entity<Workspace> {
    app.cx.read(|cx| app.shell.read(cx).workspace().cloned()).expect("signed in")
}

fn open_book(app: &mut App) {
    let view = workspace(app);
    app.cx.update(|_, cx| view.update(cx, |view, cx| view.open_page(Page::Contacts, cx)));
    app.settle();
    app.press(TAB);
}

fn listed(app: &App) -> Vec<(BookGroup, String, String)> {
    let view = workspace(app);
    app.cx.read(|cx| view.read(cx).listed_phone_book(cx))
}

fn friend_requests(command: WorkerCmd) -> Option<String> {
    match command {
        WorkerCmd::AddFriend { user_id, .. } => Some(user_id),
        _ => None,
    }
}

#[gpui::test]
fn the_page_groups_the_people_and_asks_for_friendship_only_on_a_click(cx: &mut TestAppContext) {
    let mut app = start(cx);
    open_book(&mut app);
    let rows = listed(&app);
    let names: Vec<_> = rows.iter().map(|(group, name, _)| (*group, name.as_str())).collect();
    assert_eq!(
        names,
        [
            (BookGroup::Friend, "An"),
            (BookGroup::OnZalo, "Hoa Lê"),
            (BookGroup::Waiting, "Cô Tư"),
            (BookGroup::NotOnZalo, "Bác Ba"),
        ]
    );
    assert!(rows.iter().any(|(_, _, detail)| detail.contains("Danh bạ: Chị Hoa kho")), "{rows:?}");
    assert!(app.sent(friend_requests).is_empty());
    app.press("Kết bạn");
    assert_eq!(app.sent(friend_requests), ["555"]);
}

#[gpui::test]
fn a_message_can_be_written_to_someone_from_the_page(cx: &mut TestAppContext) {
    let mut app = start(cx);
    open_book(&mut app);
    app.press("Nhắn tin");
    stored(&mut app);
    let view = workspace(&app);
    let shown = app.cx.read(|cx| (view.read(cx).page(), view.read(cx).selected().map(str::to_owned)));
    assert_eq!(shown.0, Page::Messages);
    assert!(matches!(shown.1.as_deref(), Some("An" | "Hoa Lê")), "{shown:?}");
}

#[gpui::test]
fn the_queue_is_paused_and_the_book_deleted_after_a_question(cx: &mut TestAppContext) {
    let mut app = start(cx);
    open_book(&mut app);
    app.press("Tạm dừng dò");
    stored(&mut app);
    assert!(contact_book::load_queue(&database()).unwrap().paused);
    app.press("Tiếp tục dò");
    stored(&mut app);
    assert!(!contact_book::load_queue(&database()).unwrap().paused);

    app.press("Xóa danh bạ đã nhập");
    app.press("Hủy");
    stored(&mut app);
    assert_eq!(listed(&app).len(), 4);
    app.press("Xóa danh bạ đã nhập");
    app.press("Xóa");
    stored(&mut app);
    assert!(listed(&app).is_empty());
    assert!(contact_book::load(&database()).unwrap().is_empty());
}

#[gpui::test]
fn a_file_is_imported_once_at_a_time_and_the_outcome_is_told(cx: &mut TestAppContext) {
    let mut app = start(cx);
    open_book(&mut app);
    app.press("Nhập tệp .vcf / .csv");
    let imports = |command| match command {
        WorkerCmd::ImportPhoneBook { source, .. } => Some(source),
        _ => None,
    };
    assert_eq!(app.sent(imports), [BookSource::File]);
    assert!(!app.shows("Nhập tệp .vcf / .csv"), "one at a time");
    let origin = AccountStamp::new(UIN.to_owned(), account_epoch());
    let done = Imported { phones: 5, added: 1 };
    let event = PhoneBookEvent::Imported(Ok(Some(done)));
    app.tell(GuiEvent::PhoneBook { origin: AccountStamp::new("1000000000002", account_epoch()), event });
    assert!(!app.shows("Nhập tệp .vcf / .csv"), "the answer for another account is not heard");
    app.tell(GuiEvent::PhoneBook { origin, event: PhoneBookEvent::Imported(Ok(Some(done))) });
    assert_eq!(app.toasts(), [done.toast()]);
    assert!(app.shows("Nhập tệp .vcf / .csv"));
}

#[gpui::test]
fn the_list_is_searched_by_the_names_and_numbers_of_the_book(cx: &mut TestAppContext) {
    let mut app = start(cx);
    let view = workspace(&app);
    for (typed, count) in [("tho dien", 1), ("0900000001", 1), ("0900000009", 0)] {
        app.cx.simulate_click(point(px(330.0), px(60.0)), Modifiers::none());
        app.type_text(typed);
        assert_eq!(app.cx.read(|cx| view.read(cx).listed().count()), count, "{typed}");
        app.key("escape");
    }
}

#[gpui::test]
fn the_setting_puts_the_name_of_the_book_first(cx: &mut TestAppContext) {
    let mut app = start(cx);
    open_book(&mut app);
    app.settings(SettingsTab::General);
    app.press("Ưu tiên tên danh bạ");
    app.key("escape");
    let rows = listed(&app);
    let an = rows.iter().find(|(group, ..)| *group == BookGroup::Friend).unwrap();
    assert_eq!(an.1, "Anh An thợ điện");
    assert!(an.2.contains("Zalo: An"), "{an:?}");
}

/// The conversation with "An" and the one with "Hoa Lê", who has none yet, are hidden with a PIN.
fn with_hidden_people() -> AppSettings {
    let (salt, hash) = create_hidden_pin_digest("1357").unwrap();
    let settings = serde_json::json!({
        "hidden_threads": ["101", "555"], "hidden_chat_pin_enabled": true,
        "hidden_chat_pin_salt": salt, "hidden_chat_pin_hash": hash,
    });
    serde_json::from_value(settings).unwrap()
}

fn listed_names(app: &App) -> Vec<String> {
    listed(app).into_iter().map(|(_, name, _)| name).collect()
}

#[gpui::test]
fn people_of_hidden_conversations_are_listed_only_after_the_pin(cx: &mut TestAppContext) {
    let mut app = start_with(with_hidden_people(), cx);
    open_book(&mut app);
    assert_eq!(listed_names(&app), ["Cô Tư", "Bác Ba"]);
    assert!(!app.shows("Nhắn tin") && !app.shows("Kết bạn"), "nothing drawn leads to them");

    let view = workspace(&app);
    app.cx.update(|_, cx| view.update(cx, |view, cx| view.unlock_thread("101".into(), cx)));
    app.settle();
    open_book(&mut app);
    assert_eq!(listed_names(&app), ["An", "Cô Tư", "Bác Ba"], "each conversation has its own PIN prompt");
    assert!(app.shows("Nhắn tin"));

    app.cx.update(|_, cx| view.update(cx, |view, cx| view.lock_hidden(cx)));
    app.settle();
    assert_eq!(listed_names(&app), ["Cô Tư", "Bác Ba"]);
    assert!(!app.shows("Nhắn tin"), "the page that is open is drawn without them");
}

#[gpui::test]
fn the_book_does_not_lead_the_search_to_a_locked_conversation(cx: &mut TestAppContext) {
    let mut app = start_with(with_hidden_people(), cx);
    let view = workspace(&app);
    let found = |app: &mut App, typed: &str| {
        app.cx.simulate_click(point(px(330.0), px(60.0)), Modifiers::none());
        app.type_text(typed);
        let count = app.cx.read(|cx| view.read(cx).listed().count());
        app.key("escape");
        count
    };
    assert_eq!(found(&mut app, "tho dien"), 0);
    assert_eq!(found(&mut app, "0900000001"), 0);
    app.cx.update(|_, cx| view.update(cx, |view, cx| view.unlock_thread("101".into(), cx)));
    app.settle();
    assert_eq!(found(&mut app, "tho dien"), 1);
}
