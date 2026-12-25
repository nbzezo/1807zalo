//! Main screen of the GPUI window, on GPUI's test platform: no display, no network. The
//! conversations are made up and arrive as events; settings go to a temporary folder.
#![cfg(feature = "gpui-tests")]

use std::sync::OnceLock;

use gpui::{point, px, AppContext, Entity, Modifiers, TestAppContext, VisualTestContext};
use gpui_component::Root;
use zalo_rust::account_manager::account_epoch;
use zalo_rust::app_core::events::{GuiEvent, GuiTx};
use zalo_rust::app_core::model::inbox::ThreadFilter;
use zalo_rust::app_core::model::lock::LockModel;
use zalo_rust::app_core::model::stored_list::{Account, StoredList};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_lock::{create_hidden_pin_digest, AppLockConfig, PasscodeMode};
use zalo_rust::chat::Thread;
use zalo_rust::gpui_ui::bridge::event_channel;
use zalo_rust::gpui_ui::shell::{Shell, Start};
use zalo_rust::gpui_ui::shortcuts::{
    LOCK_KEYS, NEXT_THREAD_KEYS, NEXT_UNREAD_KEYS, PAGE_KEYS, PREVIOUS_THREAD_KEYS, SHORTCUT_SHEET_KEYS,
};
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::gpui_ui::views::workspace::Workspace;
use zalo_rust::login::unix_now;
use zalo_rust::ui_core::navigation::Page;

const UIN: &str = "1000000000001";
const CLOUD: &str = "900";

struct App<'a> {
    shell: Entity<Shell>,
    events: GuiTx,
    cx: &'a mut VisualTestContext,
}

impl App<'_> {
    fn send(&mut self, event: GuiEvent) {
        assert!(self.events.send(event).is_ok());
        self.cx.run_until_parked();
    }

    fn workspace(&self) -> Option<Entity<Workspace>> {
        self.cx.read(|cx| self.shell.read(cx).workspace().cloned())
    }

    fn read<R>(&self, read: impl FnOnce(&Workspace, &gpui::App) -> R) -> R {
        let workspace = self.workspace().expect("signed in");
        self.cx.read(|cx| read(workspace.read(cx), cx))
    }

    fn listed(&self) -> Vec<String> {
        self.read(|workspace, _| workspace.listed().map(str::to_owned).collect())
    }

    fn selected(&self) -> String {
        self.read(|workspace, _| workspace.selected().unwrap_or_default().to_owned())
    }

    fn page(&self) -> Page {
        self.read(|workspace, _| workspace.page())
    }

    fn toasts(&self) -> Vec<String> {
        self.cx.read(|cx| self.shell.read(cx).toasts().read(cx).texts().map(str::to_owned).collect())
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn click(&mut self, x: f32, y: f32) {
        self.cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn type_search(&mut self, text: &str) {
        self.click(330.0, 60.0);
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }
}

fn account(uin: &str) -> Account {
    Account { uin: uin.into(), name: "Người dùng thử".into(), send2me_id: CLOUD.into(), avatar: None }
}

fn open<'a>(account: Option<Account>, settings: AppSettings, cx: &'a mut TestAppContext) -> App<'a> {
    open_with_lock(account, settings, AppLockConfig::default(), cx)
}

fn open_with_lock<'a>(
    account: Option<Account>,
    settings: AppSettings,
    lock: AppLockConfig,
    cx: &'a mut TestAppContext,
) -> App<'a> {
    static DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_current_dir(dir.path()).unwrap();
        std::fs::create_dir_all("accounts").unwrap();
        std::fs::write(format!("accounts/{UIN}.json"), b"{}").unwrap();
        dir
    });
    cx.update(|cx| zalo_rust::gpui_ui::init(Palette::built_in(true), "", cx).unwrap());
    let (events, source) = event_channel();
    let lock = LockModel::new(lock, false, false, unix_now());
    let start = Start { settings, account, lock, has_accounts: true };
    let mut shell = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(start, source, window, cx));
        shell = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.simulate_resize(gpui::size(px(1020.0), px(700.0)));
    cx.run_until_parked();
    App { shell: shell.unwrap(), events, cx }
}

fn thread(id: &str, name: &str, ts: i64) -> Thread {
    let mut thread = Thread { id: id.into(), name: name.into(), preview: "Chào".into(), ..Thread::default() };
    thread.is_group = name.starts_with("Nhóm");
    thread.presentation.is_friend = Some(!thread.is_group);
    thread.presentation.last_message_ts = ts;
    thread
}

fn list(uin: &str) -> GuiEvent {
    let threads = vec![
        thread("101", "An", 400),
        thread("102", "Bình", 300),
        thread("201", "Nhóm Kỹ thuật", 200),
        thread(CLOUD, "Cloud của tôi", 100),
    ];
    let list = StoredList {
        account: account(uin),
        epoch: account_epoch(),
        threads,
        labels: Some(Default::default()),
        ..StoredList::default()
    };
    GuiEvent::StoredListLoaded(Box::new(list))
}

fn settings(changes: serde_json::Value) -> AppSettings {
    serde_json::from_value(changes).unwrap()
}

fn open_with_list<'a>(settings: AppSettings, cx: &'a mut TestAppContext) -> App<'a> {
    let mut app = open(Some(account(UIN)), settings, cx);
    app.send(list(UIN));
    app
}

#[gpui::test]
fn the_stored_list_is_shown_with_its_pins(cx: &mut TestAppContext) {
    let settings = settings(serde_json::json!({ "pinned_threads": ["102"] }));
    let app = open_with_list(settings, cx);
    assert_eq!(app.listed().first().map(String::as_str), Some("Bình"), "the pinned one comes first");
    assert_eq!(app.listed().len(), 3);
}

#[gpui::test]
fn a_list_of_another_account_or_an_older_turn_is_not_shown(cx: &mut TestAppContext) {
    let mut app = open(Some(account(UIN)), AppSettings::default(), cx);
    app.send(list("1000000000002"));
    assert!(app.listed().is_empty());
    let GuiEvent::StoredListLoaded(mut old) = list(UIN) else { unreachable!() };
    old.epoch = old.epoch.wrapping_add(1);
    app.send(GuiEvent::StoredListLoaded(old));
    assert!(app.listed().is_empty());
}

#[gpui::test]
fn a_list_that_comes_before_the_login_is_kept_for_it(cx: &mut TestAppContext) {
    let mut app = open(None, AppSettings::default(), cx);
    app.send(list(UIN));
    assert!(app.workspace().is_none());
    app.send(GuiEvent::LoginSuccess { name: "Người dùng thử".into(), uin: UIN.into(), avatar: None });
    assert_eq!(app.listed().len(), 3);
    app.send(GuiEvent::ForgotLockSignedOut);
    assert!(app.workspace().is_none(), "nothing of the account stays after signing out");
}

#[gpui::test]
fn keys_step_through_the_list_and_stop_at_its_ends(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let names = app.listed();
    app.click(330.0, 206.0);
    assert_eq!(app.selected(), names[0], "a click opens the row under the pointer");
    app.keys(NEXT_THREAD_KEYS);
    assert_eq!(app.selected(), names[1]);
    app.keys(PREVIOUS_THREAD_KEYS);
    app.keys(PREVIOUS_THREAD_KEYS);
    assert_eq!(app.selected(), names[0]);
    app.keys(NEXT_UNREAD_KEYS);
    assert_eq!(app.selected(), names[0], "nothing is unread");
}

#[gpui::test]
fn the_search_filters_names_and_escape_ends_it(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.type_search("binh");
    assert_eq!(app.listed(), ["Bình"]);
    app.keys(SHORTCUT_SHEET_KEYS);
    app.keys("escape");
    assert_eq!(app.listed(), ["Bình"], "Escape closes what is on top first");
    app.keys("escape");
    assert_eq!(app.listed().len(), 3);
}

#[gpui::test]
fn page_keys_open_pages_and_leave_an_open_window_alone(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.keys(PAGE_KEYS[1]);
    assert_eq!((app.page(), app.selected().as_str()), (Page::Cloud, "Cloud của tôi"));
    app.keys(PREVIOUS_THREAD_KEYS);
    assert_eq!(app.page(), Page::Messages, "another conversation is not the cloud");
    app.keys(SHORTCUT_SHEET_KEYS);
    app.keys(PAGE_KEYS[4]);
    assert_eq!(app.page(), Page::Messages);
    app.keys("escape");
    app.keys(PAGE_KEYS[4]);
    assert_eq!(app.page(), Page::Notes);
    let before = app.selected();
    app.keys(NEXT_THREAD_KEYS);
    assert_eq!(app.selected(), before, "the list is not on screen");
}

#[gpui::test]
fn a_turned_off_feed_has_no_page(cx: &mut TestAppContext) {
    let settings = settings(serde_json::json!({ "feed_enabled_by_uin": { UIN: false } }));
    let mut app = open_with_list(settings, cx);
    app.keys(PAGE_KEYS[3]);
    assert_eq!(app.page(), Page::Messages);
}

#[gpui::test]
fn the_group_tab_lists_groups_and_opens_the_first(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.click(364.0, 100.0);
    assert_eq!(app.read(|workspace, _| workspace.filter()), ThreadFilter::Groups);
    assert_eq!(app.listed(), ["Nhóm Kỹ thuật"]);
    assert_eq!(app.selected(), "Nhóm Kỹ thuật");
    app.keys(PAGE_KEYS[4]);
    app.keys(PAGE_KEYS[0]);
    assert_eq!(app.listed().len(), 3, "coming back to the messages shows all of them");
}

#[gpui::test]
fn locking_the_app_asks_for_the_pin_of_hidden_conversations_again(cx: &mut TestAppContext) {
    let (salt, hash) = create_hidden_pin_digest("1357").unwrap();
    let settings = settings(serde_json::json!({
        "hidden_threads": ["102"], "hidden_chat_pin_enabled": true,
        "hidden_chat_pin_salt": salt, "hidden_chat_pin_hash": hash,
    }));
    let lock =
        AppLockConfig { idle_timeout_secs: 0, ..AppLockConfig::create_enabled(PasscodeMode::Pin4, "2580").unwrap() };
    let mut app = open_with_lock(Some(account(UIN)), settings, lock, cx);
    app.send(list(UIN));
    assert!(!app.listed().contains(&"Bình".to_owned()));
    app.type_search("1357");
    assert_eq!(app.listed(), ["Bình"], "the PIN shows them");
    app.click(330.0, 206.0);
    assert_eq!(app.selected(), "Bình");
    app.keys("escape");
    app.click(330.0, 206.0);
    assert_eq!(app.selected(), "An");
    app.type_search("binh");
    app.click(330.0, 206.0);
    assert_eq!(app.selected(), "Bình", "opened once, it stays open to this session");
    app.keys("escape");
    app.click(330.0, 206.0);

    app.keys(LOCK_KEYS);
    app.cx.simulate_input("2580");
    app.cx.run_until_parked();
    app.type_search("an");
    assert_eq!(app.listed(), ["An"], "the app is open again");
    app.keys("escape");
    app.type_search("binh");
    app.click(330.0, 206.0);
    assert_eq!(app.selected(), "An");
    assert_eq!(app.toasts(), ["Màn hình này chưa có trên giao diện mới"], "the PIN dialog is not here yet");
}

#[gpui::test]
fn an_open_menu_keeps_the_page_and_contacts_keep_the_filter(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.click(272.0, 153.0);
    app.keys(PAGE_KEYS[4]);
    assert_eq!(app.page(), Page::Messages);
    app.keys("escape");
    app.keys(PAGE_KEYS[4]);
    assert_eq!(app.page(), Page::Notes);
    app.keys(PAGE_KEYS[0]);
    app.click(364.0, 100.0);
    app.click(70.0, 228.0);
    assert_eq!(app.page(), Page::Contacts);
    app.click(70.0, 228.0);
    assert_eq!((app.page(), app.listed().len()), (Page::Messages, 1), "still only the groups");
}

#[gpui::test]
fn an_unreadable_database_is_reported(cx: &mut TestAppContext) {
    let mut app = open(Some(account(UIN)), AppSettings::default(), cx);
    let GuiEvent::StoredListLoaded(mut unread) = list(UIN) else { unreachable!() };
    unread.labels = None;
    app.send(GuiEvent::StoredListLoaded(unread));
    assert_eq!(app.toasts(), ["Không đọc được đầy đủ dữ liệu đã lưu trên máy."]);
}

#[gpui::test]
fn what_only_egui_has_says_so(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.click(66.0, 674.0);
    assert_eq!(app.toasts(), ["Màn hình này chưa có trên giao diện mới"]);
}
