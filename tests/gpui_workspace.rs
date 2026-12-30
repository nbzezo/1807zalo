//! Main screen of the GPUI window, on GPUI's test platform: no display, no network. The
//! conversations are made up and arrive as events; settings go to a temporary folder.
#![cfg(feature = "gpui-tests")]

use std::sync::OnceLock;

use gpui::{
    point, px, AppContext, ClipboardItem, Entity, EntityInputHandler, KeyUpEvent, Keystroke, Modifiers, MouseButton,
    ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
};
use gpui_component::Root;
use zalo_rust::account_manager::{account_epoch, AccountStamp};
use zalo_rust::app_core::events::{GuiEvent, GuiTx};
use zalo_rust::app_core::model::hidden_pin::PinTask;
use zalo_rust::app_core::model::inbox::ThreadFilter;
use zalo_rust::app_core::model::labels::LabelRow;
use zalo_rust::app_core::model::lock::LockModel;
use zalo_rust::app_core::model::own_names;
use zalo_rust::app_core::model::stickers::StickerTab;
use zalo_rust::app_core::model::stored_list::{Account, StoredList};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_lock::{create_hidden_pin_digest, AppLockConfig, PasscodeMode};
use zalo_rust::chat::{
    ArchivedChatItem, ChatMessage, MediaGroupLayout, MuteControlEvent, SeenEvent, SidebarMember, StickerItem, Thread,
    TypingEvent,
};
use zalo_rust::gpui_ui::bridge::event_channel;
use zalo_rust::gpui_ui::shell::{Shell, Start};
use zalo_rust::gpui_ui::shortcuts::{
    COPY_KEYS, LOCK_KEYS, NEXT_THREAD_KEYS, NEXT_UNREAD_KEYS, PAGE_KEYS, PREVIOUS_THREAD_KEYS, PRIVACY_KEYS,
    QUICK_SWITCH_KEYS, SEARCH_CHAT_KEYS, SHORTCUT_SHEET_KEYS,
};
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::gpui_ui::views::profile_sheet::ProfileWindow;
use zalo_rust::gpui_ui::views::settings::{SettingsEvent, SettingsWindow};
use zalo_rust::gpui_ui::views::workspace::{Workspace, WorkspaceEvent};
use zalo_rust::labels::LabelTarget;
use zalo_rust::login::unix_now;
use zalo_rust::message_model::DeliveryState;
use zalo_rust::reactions::ReactionEvent;
use zalo_rust::store::{db_path_for_account, MessageStore};
use zalo_rust::store_jobs;
use zalo_rust::thread_draft::LoadedDrafts;
use zalo_rust::ui_core::appearance::ThemeStyle;
use zalo_rust::ui_core::navigation::Page;
use zalo_rust::ui_core::overlay::Overlay;
use zalo_rust::ui_core::settings_search::SettingsTab;
use zalo_rust::ui_core::toast::TOAST_DISMISS_TOOLTIP;

const UIN: &str = "1000000000001";
const CLOUD: &str = "900";

/// Let the window handle what was sent. A slow computer spends its time for one pass on the first
/// event and takes the next after a pause, for which the clock of the test has to move.
fn take_events(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    for _ in 0..3 {
        cx.executor().advance_clock(std::time::Duration::from_millis(1));
        cx.run_until_parked();
    }
}

struct App<'a> {
    shell: Entity<Shell>,
    events: GuiTx,
    cx: &'a mut VisualTestContext,
}

impl App<'_> {
    fn send(&mut self, event: GuiEvent) {
        assert!(self.events.send(event).is_ok());
        take_events(self.cx);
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

    /// Whose sheet is open.
    fn person(&self) -> Option<String> {
        self.cx.read(|cx| {
            let sheet = self.shell.read(cx).about_message::<ProfileWindow>()?;
            Some(sheet.read(cx).sheet().name.clone())
        })
    }

    /// How many photos the viewer steps through and which one it shows.
    fn viewed(&self) -> Option<(usize, usize)> {
        self.cx.read(|cx| self.shell.read(cx).photo_viewer().map(|viewer| viewer.read(cx).place()))
    }

    fn keys(&mut self, keys: &str) {
        let os = self.cx.read(|cx| cx.platform_info().os);
        for key in keys.split(' ') {
            self.cx.simulate_keystrokes(key);
            let keystroke = Keystroke::parse_with_os(key, os).unwrap();
            self.cx.simulate_event(KeyUpEvent { keystroke });
        }
        self.cx.run_until_parked();
    }

    fn click(&mut self, x: f32, y: f32) {
        self.cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        self.cx.run_until_parked();
    }

    /// Click the control `name` where it is, which differs between systems.
    fn press(&mut self, name: &'static str) {
        let place = self.cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not drawn")).center();
        self.cx.simulate_click(place, Modifiers::none());
        self.cx.run_until_parked();
    }

    /// Errors stay until dismissed, and on Windows they sit lower, over other controls.
    fn dismiss_toasts(&mut self) {
        while !self.toasts().is_empty() {
            let shown = self.toasts().len();
            self.press(TOAST_DISMISS_TOOLTIP);
            assert!(self.toasts().len() < shown);
        }
    }

    fn right_click(&mut self, x: f32, y: f32) {
        self.cx.simulate_mouse_down(point(px(x), px(y)), MouseButton::Right, Modifiers::none());
        self.cx.simulate_mouse_up(point(px(x), px(y)), MouseButton::Right, Modifiers::none());
        self.cx.run_until_parked();
    }

    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    fn top(&self) -> Option<Overlay> {
        self.cx.read(|cx| self.shell.read(cx).top_overlay())
    }

    fn found(&self) -> Vec<String> {
        self.cx.read(|cx| {
            let switch = self.shell.read(cx).quick_switch().expect("open").read(cx);
            switch.names().map(str::to_owned).collect()
        })
    }

    /// Points between the reader and the newest message, how many rows there are, and how many
    /// messages came below.
    fn reading(&mut self) -> (f32, usize, usize) {
        let workspace = self.workspace().expect("signed in");
        self.cx.update(|window, cx| workspace.read(cx).reading_place(window))
    }

    /// Text in the search of the conversation and how many messages match, while it is open.
    fn chat_search(&self) -> Option<(String, usize)> {
        self.read(|workspace, cx| workspace.chat_search_state(cx).map(|(text, found)| (text.to_string(), found)))
    }

    fn scroll_messages(&mut self, points: f32) {
        let position = point(px(800.0), px(350.0));
        let delta = ScrollDelta::Pixels(point(px(0.0), px(points)));
        self.cx.simulate_event(ScrollEvent { position, delta, ..Default::default() });
        self.settle();
    }

    /// Let motions end.
    fn settle(&mut self) {
        for _ in 0..40 {
            self.cx.executor().advance_clock(std::time::Duration::from_millis(16));
            self.cx.update(|window, cx| window.simulate_next_frame(cx));
            self.cx.run_until_parked();
        }
    }

    fn send_messages(&mut self, thread_id: &str, messages: Vec<ChatMessage>) {
        let mut page = thread(thread_id, "", 0);
        page.messages = messages;
        self.send(GuiEvent::HistoryThreadsLoaded {
            threads: vec![page],
            account_uin: UIN.into(),
            epoch: account_epoch(),
            user_initiated: false,
            window_edge_ts: None,
        });
        self.settle();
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
    let expired = account.is_none().then(|| UIN.to_owned());
    let start = Start { settings, account, expired, lock, has_accounts: true };
    let mut shell = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(start, source, window, cx));
        shell = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.update(|window, _| window.activate_window());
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

/// "Bình" opens only with the PIN 1357.
fn with_hidden_thread() -> AppSettings {
    let (salt, hash) = create_hidden_pin_digest("1357").unwrap();
    settings(serde_json::json!({
        "hidden_threads": ["102"], "hidden_chat_pin_enabled": true,
        "hidden_chat_pin_salt": salt, "hidden_chat_pin_hash": hash,
    }))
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
fn plain_arrows_step_through_the_list_unless_something_else_takes_them(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let names = app.listed();
    app.keys("down");
    assert_eq!(app.selected(), names[1]);
    app.keys("up");
    app.keys("up");
    assert_eq!(app.selected(), names[0]);
    app.keys("shift-down");
    assert_eq!(app.selected(), names[0], "only the bare key");

    app.click(BOX.0, BOX.1);
    app.type_text("một");
    app.keys("down up down");
    assert_eq!(app.selected(), names[0], "the message box keeps them");
    app.right_click(330.0, 206.0);
    assert!(app.cx.debug_bounds("Ghim hội thoại").is_some(), "the menu is open");
    let chosen = app.selected();
    app.keys("down down");
    assert_eq!(app.selected(), chosen, "a menu keeps them");
    app.keys("escape");
    app.keys(QUICK_SWITCH_KEYS);
    app.keys("down");
    assert_eq!(app.selected(), chosen, "and so does the switcher");
    app.keys("escape");

    app.keys(SHORTCUT_SHEET_KEYS);
    app.keys("down");
    assert_eq!(app.selected(), names[0], "nothing moves behind a window");
    app.keys("escape");
    app.keys(PAGE_KEYS[4]);
    app.keys("down");
    app.keys(PAGE_KEYS[0]);
    assert_eq!(app.selected(), names[0], "only on the page of the messages");
}

#[gpui::test]
fn arrows_in_the_search_box_step_through_what_it_found(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.type_search("n");
    let found = app.listed();
    assert!(found.len() >= 2, "{found:?}");
    let first = app.selected();
    app.keys("down");
    app.keys("down");
    assert_ne!(app.selected(), first);
    assert!(app.listed().contains(&app.selected()));
    app.cx.simulate_input("h");
    app.cx.run_until_parked();
    assert_eq!(app.read(|view, cx| view.search_text(cx)), "nh", "the field still has the keys");
    assert_eq!(app.listed().len(), 2);
}

/// Zalo sends a group its own name of a person.
#[gpui::test]
fn a_group_calls_people_what_the_user_does(cx: &mut TestAppContext) {
    let own = serde_json::json!({ UIN: { "102": { "name": "Chị Bình kho", "from_zalo": "Bình" } } });
    let said = |number, name: &str, id: &str| ChatMessage {
        is_outgoing: false,
        sender: name.into(),
        stored_sender_id: Some(id.into()),
        ..message(number)
    };
    let answer = ChatMessage {
        reply_to_id: Some("1001".into()),
        reply_to_sender: Some("Thanh Bình".into()),
        reply_to_text: Some("Tin số 1".into()),
        ..said(2, "Người Lạ", "999")
    };
    let messages = vec![said(1, "Thanh Bình", "102"), answer];
    let app = open_group(messages, settings(serde_json::json!({ "own_names_by_uin": own })), cx);
    let mut shows = |name| app.cx.debug_bounds(name).is_some();
    assert!(shows("Xem thông tin Chị Bình kho"));
    assert!(shows("Xem thông tin Người Lạ"), "others keep their name");
    assert!(!shows("Xem thông tin Thanh Bình"));
}

/// A hint under the name would cover the message and its bar of reactions.
#[gpui::test]
fn resting_on_the_name_of_a_sender_covers_nothing(cx: &mut TestAppContext) {
    const NAME: &str = "Xem thông tin Lê An";
    let app = open_group_with(vec![from_an(0, "nhé")], cx);
    let place = app.cx.debug_bounds(NAME).expect("the name is drawn").center();
    app.cx.simulate_mouse_move(place, None, Modifiers::default());
    app.cx.executor().advance_clock(std::time::Duration::from_secs(2));
    app.cx.run_until_parked();
    assert!(app.cx.debug_bounds("hint: Xem thông tin Lê An").is_none());
    app.cx.simulate_click(place, Modifiers::default());
    assert!(app.person().is_some(), "a click still tells about them");
}

#[gpui::test]
fn a_group_renamed_elsewhere_changes_its_name_but_not_the_one_given_here(cx: &mut TestAppContext) {
    let renamed = |group: &str, name: &str, turns: u64| GuiEvent::GroupNamesSynced {
        account: UIN.into(),
        epoch: account_epoch().wrapping_add(turns),
        names: vec![(group.into(), name.into())],
    };
    let own = serde_json::json!({ UIN: { "202": { "name": "Nhóm của tôi", "from_zalo": "Lớp cũ" } } });
    let mut app = open(Some(account(UIN)), settings(serde_json::json!({ "own_names_by_uin": own })), cx);
    let GuiEvent::StoredListLoaded(mut stored) = list(UIN) else { unreachable!() };
    stored.threads.push(thread("202", "Lớp cũ", 50));
    for group in stored.threads.iter_mut().filter(|thread| thread.id.starts_with('2')) {
        group.is_group = true;
    }
    app.send(GuiEvent::StoredListLoaded(stored));
    assert!(app.listed().contains(&"Nhóm của tôi".to_owned()));

    app.send(renamed("201", "Kho hàng 2027", 0));
    assert!(app.listed().contains(&"Kho hàng 2027".to_owned()));
    app.send(renamed("201", "Của lượt cũ", 1));
    assert!(app.listed().contains(&"Kho hàng 2027".to_owned()), "another turn is not heard");

    app.send(renamed("202", "Lớp mới", 0));
    assert!(app.listed().contains(&"Nhóm của tôi".to_owned()), "the user's own name stays");
    let from_zalo = app.read(|view, cx| own_names::zalo_name(view.settings().read(cx), UIN, "202").map(str::to_owned));
    assert_eq!(from_zalo.as_deref(), Some("Lớp mới"), "with the new one to go back to");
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
fn the_whole_list_is_back_once_somebody_who_was_found_is_written_to(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.type_search("binh");
    app.keys("down");
    assert_eq!((app.listed(), app.selected().as_str()), (vec!["Bình".to_owned()], "Bình"), "opening keeps what was found");
    let field = app.read(|view, _| view.compose_field().clone());
    app.cx.update(|window, cx| field.update(cx, |field, cx| field.focus(window, cx)));
    app.keys("enter");
    assert_eq!(app.listed(), ["Bình"], "nothing was sent");
    app.type_text("Chào anh");
    app.keys("enter");
    assert_eq!(app.read(|view, cx| view.search_text(cx)), "");
    assert_eq!((app.listed().len(), app.selected().as_str()), (3, "Bình"));
    app.type_text("tiếp");
    assert_eq!(app.read(|view, _| view.compose_text().to_owned()), "tiếp", "the message box keeps the keys");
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
    let settings = with_hidden_thread();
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

    app.keys(QUICK_SWITCH_KEYS);
    app.keys(LOCK_KEYS);
    assert_eq!(app.top(), None, "nothing stays open under the lock");
    app.cx.simulate_input("2580");
    app.cx.run_until_parked();
    app.type_search("an");
    assert_eq!(app.listed(), ["An"], "the app is open again");
    app.keys("escape");
    app.type_search("binh");
    app.click(330.0, 206.0);
    assert_eq!(app.selected(), "An");
    assert_eq!(app.top(), Some(Overlay::HiddenPin));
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
fn the_header_calls_the_open_conversation(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let open = app.selected();
    app.click(920.0, 66.0);
    let call = app.cx.read(|cx| app.shell.read(cx).calls().read(cx).active().cloned()).expect("a call");
    assert_eq!((call.partner_name.as_str(), call.is_video), (open.as_str(), false));
    assert!(app.toasts().is_empty());
}

#[gpui::test]
fn the_row_menu_puts_a_conversation_in_a_folder_and_takes_it_out(cx: &mut TestAppContext) {
    let settings = settings(serde_json::json!({ "chat_folders": [{ "name": "Công việc" }] }));
    let mut app = open_with_list(settings, cx);
    let members =
        |app: &App| app.read(|workspace, cx| workspace.settings().read(cx).chat_folders[0].thread_ids.clone());
    for (expected, told) in [
        (vec!["101".to_owned()], "Đã thêm vào thư mục hội thoại “Công việc”"),
        (Vec::new(), "Đã bỏ khỏi thư mục hội thoại “Công việc”"),
    ] {
        app.right_click(330.0, 240.0);
        app.keys("down down down right down enter");
        assert_eq!(members(&app), expected);
        assert_eq!(app.toasts().last().map(String::as_str), Some(told));
    }
    app.keys(NEXT_THREAD_KEYS);
    assert_eq!(app.selected(), "Bình", "the menu closed and gave the keys back");
}

#[gpui::test]
fn escape_closes_the_second_menu_before_the_first(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.type_search("an");
    app.right_click(330.0, 206.0);
    app.keys("down down right escape up enter");
    assert_eq!(app.toasts(), ["📌 Đã ghim hội thoại"], "back on the first row of the menu");
    assert_eq!(app.listed(), ["An"], "the search is still there");
    app.right_click(330.0, 206.0);
    app.keys("escape");
    assert_eq!(app.listed(), ["An"]);
    app.keys("escape");
    assert_eq!(app.listed().len(), 3);
}

#[gpui::test]
fn leaving_a_second_menu_returns_to_the_row_that_opened_it(cx: &mut TestAppContext) {
    let settings = settings(serde_json::json!({ "chat_folders": [{ "name": "Công việc" }] }));
    let mut app = open_with_list(settings, cx);
    app.right_click(330.0, 240.0);
    app.keys("down down right down escape down right down enter");
    assert_eq!(app.toasts(), ["Đã thêm vào thư mục hội thoại “Công việc”"]);
}

#[gpui::test]
fn an_open_row_menu_keeps_the_page_and_gives_way_to_the_switcher(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.right_click(330.0, 206.0);
    app.keys(PAGE_KEYS[4]);
    assert_eq!(app.page(), Page::Messages);
    app.keys(QUICK_SWITCH_KEYS);
    app.click(700.0, 600.0);
    app.type_text("binh");
    assert_eq!(app.found(), ["Bình"], "the click outside left the keys to the switcher");
    app.keys("enter");
    app.keys(PAGE_KEYS[4]);
    assert_eq!((app.top(), app.page(), app.selected().as_str()), (None, Page::Notes, "Bình"), "no menu is left");
}

#[gpui::test]
fn the_switcher_and_the_pin_dialog_do_not_outlive_their_account(cx: &mut TestAppContext) {
    let mut app = open_with_list(with_hidden_thread(), cx);
    let sign_in =
        || GuiEvent::LoginSuccess { name: "Người khác".into(), uin: "1000000000002".into(), avatar: None };
    app.keys(QUICK_SWITCH_KEYS);
    app.send(sign_in());
    assert_eq!(app.top(), None);
    assert!(app.cx.read(|cx| app.shell.read(cx).quick_switch().is_none()));

    app.send(sign_in());
    app.keys(QUICK_SWITCH_KEYS);
    app.type_text("an");
    assert!(app.found().is_empty());
    app.send(list("1000000000002"));
    assert!(!app.found().is_empty(), "a list that comes later is searched too");
}

#[gpui::test]
fn the_quick_switcher_opens_a_conversation_from_any_page(cx: &mut TestAppContext) {
    let mut app = open_with_list(with_hidden_thread(), cx);
    app.keys(PAGE_KEYS[4]);
    app.keys(SHORTCUT_SHEET_KEYS);
    app.keys(QUICK_SWITCH_KEYS);
    assert_eq!(app.top(), Some(Overlay::QuickSwitch));
    app.type_text("binh");
    assert!(app.found().is_empty(), "hidden conversations are not offered");
    app.keys("backspace backspace backspace backspace");
    app.type_text("n");
    let found = app.found();
    assert!(found.len() > 1, "{found:?}");
    app.keys("down enter");
    assert_eq!((app.page(), app.selected()), (Page::Messages, found[1].clone()));
    assert_eq!(app.top(), None);
    app.keys(QUICK_SWITCH_KEYS);
    app.keys(QUICK_SWITCH_KEYS);
    assert_eq!(app.top(), None, "the same keys close it");
    app.keys(QUICK_SWITCH_KEYS);
    app.keys(SHORTCUT_SHEET_KEYS);
    assert_eq!(app.top(), Some(Overlay::ShortcutSheet), "one replaces the other");
    app.keys("escape");
    assert_eq!(app.top(), None);
}

#[gpui::test]
fn a_hidden_conversation_opens_with_its_pin(cx: &mut TestAppContext) {
    let mut app = open_with_list(with_hidden_thread(), cx);
    app.type_search("binh");
    app.click(330.0, 206.0);
    assert_eq!(app.top(), Some(Overlay::HiddenPin));
    app.keys(QUICK_SWITCH_KEYS);
    assert_eq!(app.top(), Some(Overlay::HiddenPin), "nothing opens over it");
    app.type_text("12a34");
    app.keys("enter");
    let error = |app: &App| {
        app.cx.read(|cx| app.shell.read(cx).hidden_pin().and_then(|pin| pin.read(cx).error().map(str::to_owned)))
    };
    assert_eq!(error(&app).as_deref(), Some("Mã PIN không đúng"));
    app.keys("backspace backspace backspace backspace");
    assert_eq!(error(&app), None);
    app.type_text("1357");
    app.keys("enter");
    assert_eq!((app.top(), app.selected().as_str()), (None, "Bình"));
}

#[gpui::test]
fn stored_messages_can_be_read_after_the_login_ended(cx: &mut TestAppContext) {
    let mut app = open(None, AppSettings::default(), cx);
    // Window buttons, which Windows always has, move the button of the test to the left.
    let window = app.cx.update(|window, _| window.window_handle());
    let decorations = gpui::Decorations::Client { tiling: gpui::Tiling::tiled() };
    app.cx.simulate_window_decorations_change(window, decorations);
    let GuiEvent::StoredListLoaded(mut stored) = list(UIN) else { unreachable!() };
    stored.epoch = stored.epoch.wrapping_sub(1);
    app.send(GuiEvent::StoredListLoaded(stored));
    let history = |app: &mut App| {
        let button = app.cx.debug_bounds("Xem lịch sử đã lưu").map_or(point(px(715.0), px(16.0)), |area| area.center());
        app.click(button.x.as_f32(), button.y.as_f32());
    };
    history(&mut app);
    assert_eq!(app.listed().len(), 3);
    assert!(app.cx.read(|cx| app.shell.read(cx).login().is_none()));

    app.send(GuiEvent::ForgotLockSignedOut);
    app.send(list(UIN));
    history(&mut app);
    assert!(app.workspace().is_none(), "nothing is left to read after signing out");
}

#[gpui::test]
fn scrolling_follows_the_speeds_of_the_settings(cx: &mut TestAppContext) {
    let GuiEvent::StoredListLoaded(mut long) = list(UIN) else { unreachable!() };
    long.threads.extend((0..60).map(|i| thread(&format!("4{i:02}"), &format!("Bạn {i}"), 50 - i)));
    let mut app = open(Some(account(UIN)), AppSettings::default(), cx);
    app.send(GuiEvent::StoredListLoaded(long));
    let speeds = AppSettings::default().scroll_speeds();
    let top = |app: &App| app.read(|workspace, _| workspace.scrolled());
    let scroll = |app: &mut App, delta, modifiers| {
        let position = point(px(330.0), px(400.0));
        app.cx.simulate_event(ScrollEvent { position, delta, modifiers, ..Default::default() });
        app.cx.run_until_parked();
    };
    let points = ScrollDelta::Pixels(point(px(0.0), px(-100.5)));
    scroll(&mut app, points, Modifiers::none());
    let after_touchpad = top(&app);
    assert!((after_touchpad - 100.5 * speeds.trackpad).abs() < 1.0, "{after_touchpad}");

    scroll(&mut app, ScrollDelta::Lines(point(0.0, -3.0)), Modifiers::none());
    let first = top(&app) - after_touchpad;
    let notch = 40.0 * speeds.wheel;
    assert!(first > 0.0 && first < notch * 0.9, "the notch is eased, not a jump: {first}");
    for _ in 0..60 {
        app.cx.executor().advance_clock(std::time::Duration::from_millis(16));
        app.cx.update(|window, cx| window.simulate_next_frame(cx));
        app.cx.run_until_parked();
    }
    let whole = top(&app) - after_touchpad;
    assert!((whole - notch).abs() < 1.5, "{whole} instead of {notch}");
}

fn message(number: i64) -> ChatMessage {
    ChatMessage {
        id: format!("{}", 1000 + number),
        text: format!("Tin số {number}"),
        time: "09:00".into(),
        ts: 1_700_000_000_000 + number * 60_000,
        is_outgoing: number % 5 == 0,
        ..ChatMessage::default()
    }
}

/// The list with messages `from..to` in "An", which is open first.
fn open_with_messages<'a>(from: i64, to: i64, cx: &'a mut TestAppContext) -> App<'a> {
    let GuiEvent::StoredListLoaded(mut stored) = list(UIN) else { unreachable!() };
    stored.threads[0].messages = (from..to).map(message).collect();
    let mut app = open(Some(account(UIN)), AppSettings::default(), cx);
    app.send(GuiEvent::StoredListLoaded(stored));
    app.settle();
    app
}

#[gpui::test]
fn a_conversation_opens_at_its_newest_message(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 60, cx);
    assert_eq!(app.reading(), (0.0, 60, 0));
    app.scroll_messages(300.0);
    let (below, ..) = app.reading();
    assert!(below > 180.0, "{below}");
    app.keys(NEXT_THREAD_KEYS);
    assert_eq!(app.reading(), (0.0, 0, 0), "another one has its own messages");
    app.keys(PREVIOUS_THREAD_KEYS);
    app.settle();
    assert_eq!(app.reading(), (0.0, 60, 0));
}

#[gpui::test]
fn new_messages_do_not_move_the_reader(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 60, cx);
    app.send_messages("101", vec![message(60)]);
    assert_eq!(app.reading(), (0.0, 61, 0), "at the end, the list follows");

    app.scroll_messages(400.0);
    let (before, ..) = app.reading();
    app.send_messages("101", vec![message(61), message(62)]);
    let (after, rows, news) = app.reading();
    assert_eq!((rows, news), (63, 2));
    assert!(after > before + 20.0, "{before} {after}");

    // The button in the corner.
    app.click(972.0, 548.0);
    app.settle();
    assert_eq!(app.reading(), (0.0, 63, 0));
}

#[gpui::test]
fn the_wheel_scrolls_while_messages_are_picked(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 60, cx);
    let picked = |app: &App| app.read(|workspace, _| workspace.picked().map(|picked| picked.len()));
    for y in (300..500).step_by(10) {
        let at = point(px(690.0), px(y as f32));
        app.cx.simulate_mouse_down(at, gpui::MouseButton::Right, Modifiers::none());
        app.cx.simulate_mouse_up(at, gpui::MouseButton::Right, Modifiers::none());
        app.cx.run_until_parked();
        for key in ["up", "up", "enter"] {
            app.keys(key);
        }
        if picked(&app).is_some() {
            break;
        }
    }
    assert_eq!(picked(&app), Some(1), "picking started from the menu of a message");
    app.settle();
    let (before, ..) = app.reading();
    app.scroll_messages(300.0);
    let (after, ..) = app.reading();
    assert!(after > before + 180.0, "{before} {after}");
    assert_eq!(picked(&app), Some(1), "scrolling picks nothing");
}

#[gpui::test]
fn older_messages_come_above_the_reader(cx: &mut TestAppContext) {
    let mut app = open_with_messages(100, 160, cx);
    for _ in 0..10 {
        app.scroll_messages(900.0);
    }
    let (before, ..) = app.reading();
    app.send_messages("101", (60..100).map(message).collect());
    let (after, rows, _) = app.reading();
    assert_eq!(rows, 100);
    assert!((after - before).abs() < 90.0, "the reader stays at the same message: {before} {after}");
    for _ in 0..10 {
        app.scroll_messages(900.0);
    }
    assert!(app.reading().0 > after + 900.0, "and can go on to the older ones");
}

/// Photos of one album, which starts among the older messages.
#[gpui::test]
fn an_album_that_grows_upwards_does_not_move_the_reader(cx: &mut TestAppContext) {
    let photo = |number| ChatMessage {
        text: "[Hình ảnh]".into(),
        is_outgoing: false,
        media_group: Some(MediaGroupLayout::new("7", 0, 4)),
        ..message(number)
    };
    let with_album = |range: std::ops::Range<i64>| -> Vec<ChatMessage> {
        range.map(|number| if (99..103).contains(&number) { photo(number) } else { message(number) }).collect()
    };
    for back in [0.0, -70.0] {
        let mut app = open_with_messages(0, 0, cx);
        app.send_messages("101", with_album(101..160));
        assert_eq!(app.reading().1, 58, "two photos in one row");
        for _ in 0..10 {
            app.scroll_messages(900.0);
        }
        app.scroll_messages(back);
        let (before, ..) = app.reading();
        app.send_messages("101", with_album(61..101));
        let (after, rows, _) = app.reading();
        assert_eq!(rows, 96);
        assert!((after - before).abs() < 130.0, "{before} {after}");
    }
}

#[gpui::test]
fn long_conversations_are_drawn_in_steps(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 400, cx);
    assert_eq!(app.reading().1, 150);
    for _ in 0..30 {
        app.scroll_messages(900.0);
    }
    assert_eq!(app.reading().1, 400);
}

#[gpui::test]
fn an_open_conversation_is_read(cx: &mut TestAppContext) {
    let GuiEvent::StoredListLoaded(mut stored) = list(UIN) else { unreachable!() };
    for (thread, end) in stored.threads.iter_mut().zip([5, 4]) {
        thread.messages = (1..end).map(message).collect();
        thread.unread.last_seen_id = Some("1001".into());
    }
    let mut app = open(Some(account(UIN)), AppSettings::default(), cx);
    app.send(GuiEvent::StoredListLoaded(stored));
    assert_eq!(app.read(|workspace, _| workspace.unread()), 2, "only the open one is read");
    app.keys(NEXT_UNREAD_KEYS);
    assert_eq!((app.selected().as_str(), app.read(|workspace, _| workspace.unread())), ("Bình", 0));
}

#[gpui::test]
fn history_of_another_account_or_turn_is_dropped(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 10, cx);
    for (account_uin, epoch) in [("1000000000002", account_epoch()), (UIN, account_epoch().wrapping_add(1))] {
        let mut page = thread("101", "", 0);
        page.messages = vec![message(20)];
        app.send(GuiEvent::HistoryThreadsLoaded {
            threads: vec![page],
            account_uin: account_uin.into(),
            epoch,
            user_initiated: true,
            window_edge_ts: None,
        });
    }
    assert_eq!(app.reading().1, 10);
    app.send(GuiEvent::HistoryReachedStart { thread_id: "101".into(), account_uin: "1000000000002".into() });
    assert!(app.toasts().is_empty());
    app.send(GuiEvent::HistoryReachedStart { thread_id: "101".into(), account_uin: UIN.into() });
    assert_eq!(app.toasts(), ["Đã hiển thị toàn bộ lịch sử tin nhắn của cuộc trò chuyện này"]);
}

#[gpui::test]
fn an_open_hidden_conversation_is_covered_until_its_pin(cx: &mut TestAppContext) {
    let lock =
        AppLockConfig { idle_timeout_secs: 0, ..AppLockConfig::create_enabled(PasscodeMode::Pin4, "2580").unwrap() };
    let mut app = open_with_lock(Some(account(UIN)), with_hidden_thread(), lock, cx);
    let GuiEvent::StoredListLoaded(mut stored) = list(UIN) else { unreachable!() };
    stored.threads[1].messages = (0..5).map(message).collect();
    app.send(GuiEvent::StoredListLoaded(stored));
    app.type_search("1357");
    app.click(330.0, 206.0);
    assert_eq!((app.selected().as_str(), app.reading().1), ("Bình", 5));
    app.keys("escape");
    app.keys(LOCK_KEYS);
    app.cx.simulate_input("2580");
    app.cx.run_until_parked();
    assert_eq!((app.selected().as_str(), app.top()), ("Bình", None));
    app.click(762.0, 285.0);
    assert_eq!(app.top(), Some(Overlay::HiddenPin), "the button of the cover");
}

/// The group is open with `messages`, the newest at the bottom.
fn open_group_with(messages: Vec<ChatMessage>, cx: &mut TestAppContext) -> App<'_> {
    open_group(messages, AppSettings::default(), cx)
}

fn open_group(messages: Vec<ChatMessage>, settings: AppSettings, cx: &mut TestAppContext) -> App<'_> {
    let GuiEvent::StoredListLoaded(mut stored) = list(UIN) else { unreachable!() };
    let group = stored.threads.iter_mut().find(|thread| thread.id == "201").expect("the group");
    group.messages = messages;
    let mut app = open(Some(account(UIN)), settings, cx);
    app.send(GuiEvent::StoredListLoaded(stored));
    app.click(364.0, 100.0);
    app.settle();
    assert_eq!(app.selected(), "Nhóm Kỹ thuật");
    app
}

fn from_an(number: i64, text: &str) -> ChatMessage {
    let sender = "Lê An".to_owned();
    ChatMessage { sender, text: text.into(), is_outgoing: false, ..message(number) }
}

#[gpui::test]
fn every_kind_of_message_is_drawn(cx: &mut TestAppContext) {
    use zalo_rust::message_model::{DeliveryState, MessageKind};
    let marks = "# Lớn\n- một\n1. hai\n> ba\n**đậm** `mã` ~~bỏ~~ @An https://example.com 👍🏽\n\nhết";
    let code = "```rust\nfn main() {}\n```\n| a | b |\n| --- | --- |\n| 1 | 2 |\nxong";
    let linked = ChatMessage {
        link_url: Some("https://example.com/a".into()),
        link_title: Some("Bài".into()),
        link_desc: Some("Nói về bài".into()),
        ..from_an(4, "")
    };
    let contact = ChatMessage {
        kind: MessageKind::Contact,
        link_title: Some("Mai".into()),
        link_desc: Some("0901234567".into()),
        ..from_an(5, "")
    };
    let answer = ChatMessage {
        reply_to_id: Some("1000".into()),
        reply_to_sender: Some("Lê An".into()),
        reply_to_text: Some("Câu hỏi".into()),
        reactions: vec!["❤️".into(), "🤔".into()],
        is_starred: true,
        ..from_an(6, "Trả lời")
    };
    let failed = ChatMessage { delivery: DeliveryState::Failed, is_outgoing: true, ..message(7) };
    let messages = vec![
        from_an(0, marks),
        from_an(1, code),
        from_an(2, "📞 Cuộc gọi nhỡ"),
        from_an(3, "[Đã thu hồi] Còn giữ"),
        linked,
        contact,
        answer,
        failed,
        from_an(8, "[Tin nhắn đã thu hồi]"),
    ];
    let count = messages.len();
    let mut app = open_group_with(messages, cx);
    assert_eq!(app.reading(), (0.0, count, 0));
    app.scroll_messages(4000.0);
    let (below, rows, _) = app.reading();
    assert!(below > 300.0 && rows == count, "{below} points, {rows} rows");
}

#[gpui::test]
fn an_ended_call_is_an_event_and_a_missed_one_keeps_its_card(cx: &mut TestAppContext) {
    let again = |text: &str, starred: bool, cx: &mut TestAppContext| {
        let call = ChatMessage { is_starred: starred, ..from_an(0, text) };
        let app = open_group_with(vec![call], cx);
        app.cx.debug_bounds("Gọi lại").is_some()
    };
    assert!(!again("📞 Cuộc gọi đến (204s)", false, cx));
    assert!(again("📞 Cuộc gọi đến (204s)", true, cx), "a marked call shows its star");
    assert!(again("📞 Cuộc gọi nhỡ", false, cx));
}

#[gpui::test]
fn the_name_of_a_sender_answers_a_click(cx: &mut TestAppContext) {
    let mut app = open_group_with(vec![from_an(0, "Chào")], cx);
    for row in 0..85 {
        if app.person().is_none() {
            app.click(655.0, 90.0 + row as f32 * 6.0);
        }
    }
    assert_eq!(app.person().as_deref(), Some("Lê An"));
    app.keys("escape");
    assert_eq!(app.person(), None);
}

#[gpui::test]
fn only_the_main_button_opens_what_a_text_points_to(cx: &mut TestAppContext) {
    // A tag as wide as the bubble, so that every point of its line is on it.
    let tagged = "@Nguyễn_Thị_Thanh_Mai";
    let sweep = |app: &mut App, press: fn(&mut App, f32, f32)| {
        // Below the name of the sender, which answers clicks too.
        let mut y = 228.0;
        while app.person().is_none() && y < 600.0 {
            press(app, 670.0, y);
            y += 6.0;
        }
        app.person()
    };
    let own = ChatMessage { is_outgoing: false, sender: "Lê An".into(), ..message(0) };
    let next = ChatMessage { text: tagged.into(), ..message(1) };
    let next = ChatMessage { is_outgoing: false, sender: "Lê An".into(), ..next };
    let mut app = open_group_with(vec![own, next], cx);
    assert_eq!(sweep(&mut app, |app, x, y| app.right_click(x, y)), None, "the other button opens nothing");
    app.keys("escape");
    assert_eq!(sweep(&mut app, |app, x, y| app.click(x, y)).as_deref(), Some(&tagged[1..]));
}

/// A photo sent by someone else.
fn photo_of(number: i64) -> ChatMessage {
    ChatMessage {
        kind: zalo_rust::message_model::MessageKind::Photo,
        link_thumb: Some(format!("https://photo-stal-1.zdn.vn/{number}.jpg")),
        ..from_an(number, "[Hình ảnh]")
    }
}

/// Height of the only message of a conversation, from the end of the messages above it.
fn height_of(message: ChatMessage, cx: &mut TestAppContext) -> f32 {
    let filler = (0..30).map(|number| from_an(number, "Chào"));
    let reach = |app: &mut App| {
        app.scroll_messages(9000.0);
        app.reading().0
    };
    let mut app = open_group_with(filler.clone().collect(), cx);
    let before = reach(&mut app);
    let mut app = open_group_with(filler.chain([message]).collect(), cx);
    reach(&mut app) - before
}

#[gpui::test]
fn a_photo_keeps_its_place_while_it_loads(cx: &mut TestAppContext) {
    let sized = |size| ChatMessage { media_size: Some(size), ..photo_of(40) };
    let (wide, tall) = (height_of(sized([600, 300]), cx), height_of(sized([300, 600]), cx));
    assert!(tall > wide + 100.0, "{wide} {tall}");
    let mut app = open_group_with(vec![sized([600, 300])], cx);
    let loading = app.reading();
    let picture = image::RgbaImage::new(120, 60);
    let key = zalo_rust::app_core::thumb_cache_key("https://photo-stal-1.zdn.vn/40.jpg");
    app.send(GuiEvent::StickerImageReady { key, image: picture });
    app.settle();
    assert_eq!(app.reading(), loading);
}

#[gpui::test]
fn photos_and_files_answer_a_click(cx: &mut TestAppContext) {
    use zalo_rust::message_model::MessageKind;
    let album = |number, index| ChatMessage {
        media_group: Some(MediaGroupLayout::new("7", index, 2)),
        ts: photo_of(1).ts,
        ..photo_of(number)
    };
    let file = |kind, name: &str| ChatMessage {
        kind,
        link_url: Some("https://files.zdn.vn/renewmedia/1".into()),
        link_title: Some(name.into()),
        ..from_an(1, "[Tập tin]")
    };
    // An address that is not on the web: nothing is fetched.
    let voice = ChatMessage {
        text: "[Tin nhắn thoại]".into(),
        link_url: Some("backup-media:1".into()),
        ..file(MessageKind::File, "")
    };
    let photo = Ok((1, 0));
    // Below the name of the sender, which answers clicks too.
    let cases = [
        (vec![photo_of(1)], 660.0, photo),
        (vec![album(1, 0), album(2, 1)], 660.0, Ok((2, 0))),
        (vec![album(1, 0), album(2, 1)], 880.0, Ok((2, 1))),
        (vec![file(MessageKind::File, "Bảng.xlsx")], 670.0, Err("⏳ Đang tải tập tin \"Bảng.xlsx\"…")),
        (vec![file(MessageKind::File, "ảnh.png")], 670.0, Err("⏳ Đang tải tập tin \"ảnh.png\"…")),
        (vec![voice], 675.0, Err("⏳ Đang tải thoại")),
    ];
    for (case, (messages, x, answer)) in cases.into_iter().enumerate() {
        let mut app = open_group_with(messages, cx);
        assert_eq!(app.reading().1, 1, "case {case}: one row");
        for row in 0..50 {
            if app.toasts().is_empty() && app.top().is_none() {
                app.click(x, 215.0 + row as f32 * 5.0);
            }
        }
        match answer {
            Ok((count, at)) => assert_eq!(app.viewed(), Some((count, at)), "case {case}"),
            Err(text) => assert!(
                app.toasts().first().is_some_and(|told| told.starts_with(text)),
                "case {case}: {:?}",
                app.toasts()
            ),
        }
    }
}

/// Click down the column at `x` until `done`.
fn click_down(app: &mut App, x: f32, done: impl Fn(&mut App) -> bool) -> bool {
    (0..95).any(|step| {
        app.click(x, 90.0 + step as f32 * 6.0);
        done(app)
    })
}

/// Long enough for the highlight of a jump to end.
fn let_highlight_end(app: &mut App) {
    for _ in 0..8 {
        app.settle();
    }
}

#[gpui::test]
fn a_quote_leads_to_its_message_and_back(cx: &mut TestAppContext) {
    let quoting = ChatMessage {
        reply_to_id: Some(message(20).id),
        reply_to_sender: Some("Lê An".into()),
        reply_to_text: Some("Câu hỏi khá dài để rộng bằng bong bóng".into()),
        ..from_an(400, "Trả lời")
    };
    let messages = (0..400).map(|number| from_an(number, "Chào")).chain([quoting]);
    let mut app = open_group_with(messages.collect(), cx);
    let (_, drawn, _) = app.reading();
    assert!(drawn < 380, "the message quoted is not among the {drawn} drawn");
    assert!(click_down(&mut app, 680.0, |app| app.reading().1 > drawn));
    app.settle();
    let (below, rows, _) = app.reading();
    assert!(rows >= 380 && below > 3000.0, "{below} points, {rows} rows");
    let per_row = {
        app.scroll_messages(-300.0);
        let_highlight_end(&mut app);
        app.reading().0
    };
    assert!(below > per_row, "scrolling away is not undone");
    // The bar above the messages leads back.
    app.click(620.0, 118.0);
    let_highlight_end(&mut app);
    assert!(app.reading().0 < 1.0, "{:?}", app.reading());
    app.send_messages("201", vec![from_an(401, "Mới")]);
    let_highlight_end(&mut app);
    assert!(app.reading().0 < 1.0, "the newest message is followed again");
    assert!(app.toasts().is_empty());
}

#[gpui::test]
fn a_poll_stands_under_its_event_and_takes_a_vote(cx: &mut TestAppContext) {
    use zalo_rust::account_manager::AccountStamp;
    use zalo_rust::poll::{PollDetail, PollOption};
    let wire = serde_json::json!({ "original_type": "group.poll", "fields": {
        "content": { "action": "create", "params": { "pollId": 11, "question": "Ăn gì?" } } } });
    let event = ChatMessage {
        kind: zalo_rust::message_model::MessageKind::System,
        wire_ref: serde_json::from_value(wire).unwrap(),
        ..from_an(31, "Lê An đã tạo bình chọn")
    };
    let filler = (0..30).map(|number| from_an(number, "Chào"));
    let mut app = open_group_with(filler.chain([event]).collect(), cx);
    let reach = |app: &mut App| {
        app.scroll_messages(9000.0);
        let (below, ..) = app.reading();
        app.scroll_messages(-9000.0);
        below
    };
    let option = |id, text: &str| PollOption { id, content: text.into(), ..PollOption::default() };
    let options = (1..6).map(|id| option(id, "Bún chả")).collect();
    let loaded = |uin: &str, options| {
        let detail = PollDetail { poll_id: "11".into(), options, ..PollDetail::default() };
        let origin = AccountStamp::new(uin, account_epoch());
        GuiEvent::PollDetailLoaded { origin, poll_id: "11".into(), result: Ok(detail) }
    };
    let waiting = reach(&mut app);
    app.send(loaded("1000000000002", Vec::clone(&options)));
    assert_eq!(reach(&mut app), waiting, "the poll of another account is not shown");
    app.send(loaded(UIN, options));
    let shown = reach(&mut app);
    assert!(shown > waiting + 150.0, "{waiting} {shown}");
    let origin = AccountStamp::new(UIN, account_epoch());
    app.send(GuiEvent::PollVoted { origin, poll_id: "11".into(), result: Err("đã đóng".into()) });
    assert_eq!(app.toasts().len(), 1);
    assert!(app.toasts()[0].contains("đã đóng"));
}

#[gpui::test]
fn places_and_official_cards_are_drawn(cx: &mut TestAppContext) {
    use zalo_rust::chat::{OaCardButton, OaCardItem, OaRichCard};
    let place = serde_json::json!({ "lat": 21.02, "lon": 105.85, "label": "Hồ Tây" });
    let place = ChatMessage { location: serde_json::from_value(place).unwrap(), ..from_an(40, "[Vị trí]") };
    let items = (0..3).map(|n| OaCardItem { title: format!("Tin {n}"), ..OaCardItem::default() }).collect();
    let buttons = (0..3).map(|n| OaCardButton { label: format!("Nút {n}"), ..OaCardButton::default() }).collect();
    let card = OaRichCard {
        title: Some("Bản tin".into()),
        description: Some("Sáng nay".into()),
        banner_thumb: Some("https://photo-stal-1.zdn.vn/1.jpg".into()),
        items,
        buttons,
        ..OaRichCard::default()
    };
    let official = ChatMessage { oa_card: Some(card), ..from_an(40, "") };
    let plain = height_of(from_an(40, "Chào"), cx);
    let (place, mark) = (height_of(place, cx), height_of(from_an(40, "[Khảo sát] Ăn gì?"), cx));
    assert!(place > plain + 150.0, "{place}");
    assert!(mark > plain + 20.0, "{mark}");
    assert!(height_of(official, cx) > 300.0);
}

/// Tries `press` down the middle of the group's messages until `done`.
fn sweep(app: &mut App, press: fn(&mut App, f32, f32), done: fn(&App) -> bool) -> bool {
    (0..100).any(|row| {
        press(app, 675.0, 90.0 + row as f32 * 5.0);
        done(app)
    })
}

fn has_menu(app: &App) -> bool {
    app.read(|workspace, cx| workspace.message_menu_is_open(cx))
}

#[gpui::test]
fn a_right_click_on_a_message_opens_its_menu(cx: &mut TestAppContext) {
    let mut app = open_group_with(vec![from_an(0, "Chào cả nhà, hôm nay họp lúc mấy giờ?")], cx);
    app.right_click(900.0, 120.0);
    assert!(!has_menu(&app), "there is no message");
    assert!(sweep(&mut app, |app, x, y| app.right_click(x, y), has_menu));
    app.keys("escape");
    assert!(!has_menu(&app));

    // The row that copies comes after six reactions and two rows.
    menu_at_row(&mut app, 9);
    app.keys("enter");
    assert!(!has_menu(&app), "a choice closes the menu");
    let copied = app.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("Chào cả nhà, hôm nay họp lúc mấy giờ?"));
}

#[gpui::test]
fn the_menu_of_a_message_goes_with_its_conversation(cx: &mut TestAppContext) {
    let mut app = open_with_messages(1, 4, cx);
    assert!(sweep(&mut app, |app, x, y| app.right_click(x, y), has_menu));
    app.keys(NEXT_THREAD_KEYS);
    app.settle();
    assert!(!has_menu(&app), "another conversation has no menu open");
}

/// Two quick clicks at one place.
fn double_click(app: &mut App, x: f32, y: f32) {
    let (position, modifiers, button) = (point(px(x), px(y)), Modifiers::none(), MouseButton::Left);
    for click_count in [1, 2] {
        let down = gpui::MouseDownEvent { position, modifiers, button, click_count, first_mouse: false };
        app.cx.simulate_event(down);
        app.cx.simulate_event(gpui::MouseUpEvent { position, modifiers, button, click_count });
    }
    app.cx.run_until_parked();
}

/// The menu of the only message is open with the keys on row `row`, counting the reactions.
fn menu_at_row(app: &mut App, row: usize) {
    assert!(sweep(app, |app, x, y| app.right_click(x, y), has_menu));
    app.settle();
    for _ in 0..row {
        app.keys("down");
    }
}

/// The box starts with the name of who is answered.
fn answers_an(app: &App) -> bool {
    app.read(|view, _| view.compose_text().starts_with("@Lê An"))
}

/// Double click upwards from the bottom, to keep away from the name of the sender.
fn double_click_below(app: &mut App, x: f32, y: f32) {
    double_click(app, x, 650.0 - y);
}

#[gpui::test]
fn a_double_click_answers_a_text(cx: &mut TestAppContext) {
    let own = ChatMessage { is_outgoing: false, sender: "Lê An".into(), ..message(0) };
    let mut app = open_group_with(vec![own], cx);
    assert!(sweep(&mut app, double_click_below, answers_an));
    assert_eq!(app.person(), None);
}

#[gpui::test]
fn the_message_being_answered_is_in_the_box_until_esc(cx: &mut TestAppContext) {
    const JUMP: &str = "Đi tới tin nhắn đang trả lời";
    let messages = (0..40).map(|number| from_an(number, "Chào")).collect();
    let mut app = open_group_with(messages, cx);
    assert!(sweep(&mut app, double_click_below, answers_an));
    app.settle();
    let block = app.cx.debug_bounds(JUMP).expect("the message answered is shown");
    let cross = app.cx.debug_bounds("Hủy trả lời").expect("and can be let go");
    assert!(block.right() <= cross.left() && cross.right() < px(1020.0));

    app.scroll_messages(900.0);
    let away = app.reading().0;
    assert!(away > 500.0, "{away}");
    app.press(JUMP);
    let_highlight_end(&mut app);
    assert!(app.reading().0 < away - 300.0, "the block leads to the message");
    assert!(app.toasts().is_empty());

    app.click(BOX.0, BOX.1);
    app.keys("escape");
    assert!(app.cx.debug_bounds(JUMP).is_none(), "Esc lets go of the message");
    assert!(answers_an(&app), "what was typed stays");
}

#[gpui::test]
fn a_double_click_does_nothing_when_turned_off(cx: &mut TestAppContext) {
    let own = ChatMessage { is_outgoing: false, sender: "Lê An".into(), ..message(0) };
    let off = settings(serde_json::json!({ "double_click_to_reply": false }));
    let mut app = open_group(vec![own], off, cx);
    assert!(!sweep(&mut app, double_click_below, answers_an));
}

#[gpui::test]
fn a_translation_that_fails_says_so_once(cx: &mut TestAppContext) {
    let mut app = open_group_with(vec![from_an(0, "Hello everyone")], cx);
    let answer =
        |result| GuiEvent::MessageTranslated { thread_id: "201".into(), msg_id: "1000".into(), result, generation: 1 };
    app.send(answer(Err("⚠️ Lỗi dịch: mất mạng".into())));
    assert!(app.toasts().is_empty(), "nobody asked");
    menu_at_row(&mut app, 10);
    app.keys("enter");
    assert_eq!(app.toasts(), ["🌐 Đang dịch…"]);
    app.send(answer(Err("⚠️ Lỗi dịch: mất mạng".into())));
    app.send(answer(Ok("Chào mọi người".into())));
    assert_eq!(app.toasts().last().map(String::as_str), Some("⚠️ Lỗi dịch: mất mạng"));
    assert_eq!(app.toasts().len(), 2);
}

#[gpui::test]
fn the_menu_of_a_message_does_not_outlive_a_lock(cx: &mut TestAppContext) {
    let mut app = open_group_with(vec![from_an(0, "Chào cả nhà")], cx);
    menu_at_row(&mut app, 0);
    let workspace = app.workspace().expect("signed in");
    app.cx.update(|_, cx| workspace.update(cx, |workspace, cx| workspace.lock(cx)));
    assert!(!has_menu(&app));
}

#[gpui::test]
fn control_opens_the_menu_with_a_click_and_not_after_dragging(cx: &mut TestAppContext) {
    fn drag(app: &mut App, from: (f32, f32), to: (f32, f32)) {
        let (from, to) = (point(px(from.0), px(from.1)), point(px(to.0), px(to.1)));
        app.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::control());
        app.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::control());
        app.cx.run_until_parked();
    }
    let mut app = open_group_with(vec![from_an(0, "Chào cả nhà")], cx);
    assert!(!sweep(&mut app, |app, x, y| drag(app, (950.0, y), (x, y)), has_menu));
    assert!(sweep(&mut app, |app, x, y| drag(app, (x, y), (x, y)), has_menu));
}

/// Drag with the main button from one place to another.
fn drag_text(app: &mut App, from: (f32, f32), to: (f32, f32)) {
    let (from, to) = (point(px(from.0), px(from.1)), point(px(to.0), px(to.1)));
    app.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    app.cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    app.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    app.cx.run_until_parked();
}

fn selected_text(app: &mut App) -> String {
    let workspace = app.workspace().expect("signed in");
    app.cx.update(|window, cx| workspace.read(cx).selected_text(window))
}

/// Selects a whole message by dragging down over it from its first letter.
fn select_first_text(app: &mut App) -> String {
    let found = (0..100).any(|row| {
        let y = 90.0 + row as f32 * 5.0;
        drag_text(app, (649.0, y), (700.0, y + 200.0));
        !selected_text(app).is_empty()
    });
    assert!(found, "no text was selected");
    selected_text(app)
}

#[gpui::test]
fn text_is_selected_with_the_mouse_and_copied(cx: &mut TestAppContext) {
    let mut app = open_group_with(vec![from_an(0, "Chào cả nhà"), from_an(1, "họp lúc **10h** nhé")], cx);
    let text = select_first_text(&mut app);
    assert!(text.ends_with("họp lúc 10h nhé"), "{text}");
    app.keys(COPY_KEYS);
    assert_eq!(app.cx.read_from_clipboard().and_then(|item| item.text()), Some(text));

    app.keys("escape");
    assert_eq!(selected_text(&mut app), "");
    select_first_text(&mut app);
    app.keys(PAGE_KEYS[4]);
    assert_eq!(selected_text(&mut app), "", "the messages are not shown");
    app.keys(PAGE_KEYS[0]);
    app.settle();
    assert_eq!(selected_text(&mut app), "");
    select_first_text(&mut app);
    app.click(900.0, 120.0);
    assert_eq!(selected_text(&mut app), "", "a click beside the texts");
}

#[gpui::test]
fn another_conversation_has_nothing_selected(cx: &mut TestAppContext) {
    let mut app = open_with_messages(1, 4, cx);
    select_first_text(&mut app);
    app.keys(NEXT_THREAD_KEYS);
    app.settle();
    assert_eq!(selected_text(&mut app), "");
}

#[gpui::test]
fn a_double_click_selects_a_word(cx: &mut TestAppContext) {
    let mut app = open_group_with(vec![from_an(0, "Chào")], cx);
    let found = (0..100).any(|row| {
        double_click(&mut app, 660.0, 90.0 + row as f32 * 5.0);
        !selected_text(&mut app).is_empty()
    });
    assert!(found);
    assert_eq!(selected_text(&mut app), "Chào");
}

#[gpui::test]
fn selecting_the_name_of_a_person_does_not_open_it(cx: &mut TestAppContext) {
    let mut app = open_group_with(vec![from_an(0, "@Bình họp nhé")], cx);
    let found = (0..100).map(|row| 90.0 + row as f32 * 5.0).find(|y| {
        drag_text(&mut app, (700.0, *y), (720.0, *y));
        !selected_text(&mut app).is_empty()
    });
    let y = found.expect("the text is on screen");
    drag_text(&mut app, (651.0, y), (680.0, y));
    assert!(selected_text(&mut app).starts_with('@'));
    assert_eq!(app.person(), None);
    app.click(660.0, y);
    assert_eq!(app.person().as_deref(), Some("Bình"), "a click still does");
}

#[gpui::test]
fn a_link_is_selected_from_its_icon_and_copied_whole(cx: &mut TestAppContext) {
    const URL: &str = "https://example.com/bai/viet?id=5";
    let mut app = open_group_with(vec![from_an(0, URL), from_an(1, "nhé")], cx);
    let area = app.cx.debug_bounds(URL).expect("the address is drawn");
    let (left, right) = (f32::from(area.left()), f32::from(area.right()));
    let y = f32::from(area.center().y);
    drag_text(&mut app, (left + 2.0, y), (right - 1.0, y));
    assert_eq!(selected_text(&mut app), URL);
    app.keys(COPY_KEYS);
    assert_eq!(app.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(URL));
    drag_text(&mut app, (left + 2.0, y), (right - 40.0, y));
    let part = selected_text(&mut app);
    assert!(!part.is_empty() && "example.com/bai/viet".starts_with(&part), "only what is marked: {part}");
    drag_text(&mut app, (left + 2.0, y), (right, y + 200.0));
    let all = selected_text(&mut app);
    assert!(all.starts_with(URL) && all.contains("nhé"), "{all}");
    drag_text(&mut app, (left - 20.0, y), (right - 1.0, y));
    assert_eq!(selected_text(&mut app), "", "the frame of the message is no text");
}

#[gpui::test]
fn text_is_copied_after_a_search(cx: &mut TestAppContext) {
    let mut app = open_group_with(vec![from_an(0, "Chào cả nhà")], cx);
    app.click(364.0, 60.0);
    app.cx.simulate_input("Nhóm");
    let text = select_first_text(&mut app);
    app.keys(COPY_KEYS);
    assert_eq!(app.cx.read_from_clipboard().and_then(|item| item.text()), Some(text));
}

#[gpui::test]
fn a_selected_message_may_change(cx: &mut TestAppContext) {
    let mut app = open_group_with(vec![from_an(0, "ok nhé"), from_an(1, "ok nhé")], cx);
    assert!(select_first_text(&mut app).contains("ok nhé"));
    let GuiEvent::StoredListLoaded(mut stored) = list(UIN) else { unreachable!() };
    let group = stored.threads.iter_mut().find(|thread| thread.id == "201").expect("the group");
    group.messages = vec![from_an(0, "ok nhắn"), from_an(1, "ok nhắn")];
    app.send(GuiEvent::StoredListLoaded(stored));
    app.settle();
    assert_eq!(selected_text(&mut app), "");
    assert!(select_first_text(&mut app).contains("ok nhắn"), "the new words are shown");
}

#[gpui::test]
fn both_halves_of_the_only_letter_can_be_pressed(cx: &mut TestAppContext) {
    let mut app = open_group_with(vec![from_an(0, "Ừ")], cx);
    let found = (0..100).any(|row| {
        let y = 90.0 + row as f32 * 5.0;
        drag_text(&mut app, (649.0, y), (656.0, y));
        selected_text(&mut app) == "Ừ"
    });
    assert!(found);
}

#[gpui::test]
fn the_search_of_a_conversation_shows_only_what_matches(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 40, cx);
    app.keys(SEARCH_CHAT_KEYS);
    assert_eq!(app.chat_search(), Some((String::new(), 0)));
    assert_eq!(app.reading().1, 40, "nothing is left out before something is typed");
    app.type_text("TIN SO 3");
    app.settle();
    assert_eq!(app.chat_search(), Some(("TIN SO 3".into(), 11)), "3 and 30 to 39, without accents");
    assert_eq!(app.reading().1, 11);
    app.send_messages("101", vec![message(43), message(300)]);
    assert_eq!(app.chat_search().map(|(_, found)| found), Some(12), "a new message is looked at as well");
    app.keys("escape");
    app.settle();
    assert_eq!(app.chat_search(), None);
    assert_eq!(app.reading().1, 42);
    app.keys(NEXT_THREAD_KEYS);
    assert_eq!(app.selected(), "Bình", "the keys work again");
    app.keys(SEARCH_CHAT_KEYS);
    assert_eq!(app.chat_search(), Some((String::new(), 0)), "the text is gone");
    app.keys(SEARCH_CHAT_KEYS);
    assert_eq!(app.chat_search(), None);
}

#[gpui::test]
fn the_search_of_a_conversation_stays_for_the_next_one(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 10, cx);
    app.keys(SEARCH_CHAT_KEYS);
    app.type_text("không có");
    app.settle();
    assert_eq!((app.chat_search(), app.reading().1), (Some(("không có".into(), 0)), 0));
    app.keys(NEXT_THREAD_KEYS);
    app.send_messages("102", vec![ChatMessage { text: "Không có gì".into(), ..message(1) }, message(2)]);
    assert_eq!((app.chat_search(), app.reading().1), (Some(("không có".into(), 1)), 1));
}

#[gpui::test]
fn escape_empties_the_search_of_the_list_first(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 10, cx);
    app.keys(SEARCH_CHAT_KEYS);
    app.type_text("tin");
    app.type_search("binh");
    app.keys("escape");
    assert_eq!((app.listed().len(), app.chat_search().is_some()), (3, true));
    app.keys("escape");
    assert_eq!(app.chat_search(), None);
}

#[gpui::test]
fn the_search_of_a_conversation_needs_its_messages_on_screen(cx: &mut TestAppContext) {
    let mut app = open_with_list(with_hidden_thread(), cx);
    app.keys(PAGE_KEYS[4]);
    app.keys(SEARCH_CHAT_KEYS);
    app.keys(PAGE_KEYS[0]);
    assert_eq!(app.chat_search(), None, "another page is not searched");
    app.keys(QUICK_SWITCH_KEYS);
    app.keys(SEARCH_CHAT_KEYS);
    app.keys("escape");
    assert_eq!(app.chat_search(), None, "a window on top keeps the key");
}

#[gpui::test]
fn the_button_in_the_header_opens_the_search_with_the_keys_in_it(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 10, cx);
    app.click(880.0, 66.0);
    assert_eq!(app.chat_search(), Some((String::new(), 0)), "the button of the header");
    app.type_text("số 7");
    assert_eq!(app.chat_search(), Some(("số 7".into(), 1)), "the field has the keys");
}

#[gpui::test]
fn locking_the_app_ends_the_search_of_the_conversation(cx: &mut TestAppContext) {
    let lock =
        AppLockConfig { idle_timeout_secs: 0, ..AppLockConfig::create_enabled(PasscodeMode::Pin4, "2580").unwrap() };
    let mut app = open_with_lock(Some(account(UIN)), AppSettings::default(), lock, cx);
    app.send(list(UIN));
    app.send_messages("101", (0..10).map(message).collect());
    app.keys(SEARCH_CHAT_KEYS);
    app.type_text("số 7");
    assert_eq!(app.chat_search(), Some(("số 7".into(), 1)));
    app.keys(LOCK_KEYS);
    app.type_text("2580");
    app.settle();
    assert_eq!((app.chat_search(), app.reading().1), (None, 10));
    app.keys(SEARCH_CHAT_KEYS);
    assert_eq!(app.chat_search(), Some((String::new(), 0)));
}

/// Events of the signed-in account's present turn.
fn live(thread_id: &str, name: &str, messages: Vec<ChatMessage>) -> GuiEvent {
    let mut update = thread(thread_id, name, 500);
    update.messages = messages;
    GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads: vec![update] }
}

fn origin() -> AccountStamp {
    AccountStamp::new(UIN, account_epoch())
}

/// A message that comes now, from someone else.
fn arriving(id: &str) -> ChatMessage {
    ChatMessage { id: id.into(), text: format!("Tin mới {id}"), ts: unix_now() * 1000, ..ChatMessage::default() }
}

impl App<'_> {
    fn message(&self, thread_id: &str, id: &str) -> Option<ChatMessage> {
        self.read(|workspace, _| {
            let messages = &workspace.thread(thread_id).expect("listed").messages;
            messages.iter().find(|message| message.id == id).cloned()
        })
    }
}

#[gpui::test]
fn new_messages_reach_the_open_conversation_and_count_in_the_others(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 6, cx);
    app.send(live("101", "An", vec![arriving("9001")]));
    app.settle();
    assert_eq!((app.reading().1, app.read(|view, _| view.unread())), (7, 0), "the user is reading it");
    app.send(live("102", "Bình", vec![arriving("9002")]));
    assert_eq!(app.read(|view, _| view.unread()), 0, "the first messages of a conversation are history");
    app.send(live("102", "Bình", vec![ChatMessage { ts: unix_now() * 1000 + 1000, ..arriving("9004") }]));
    assert_eq!(app.read(|view, _| view.unread()), 1);
    assert_eq!(app.selected(), "An");
    app.send(live("103", "Chi", vec![arriving("9003")]));
    assert!(app.listed().contains(&"Chi".to_owned()), "a new conversation is listed");
}

#[gpui::test]
fn messages_of_another_account_or_turn_are_ignored(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 6, cx);
    for (account, epoch) in [("1000000000002", account_epoch()), (UIN, account_epoch() + 1)] {
        let mut update = thread("101", "An", 500);
        update.messages = vec![arriving("9001")];
        app.send(GuiEvent::LiveThreadsUpdated { account: account.into(), epoch, threads: vec![update] });
    }
    let stranger = AccountStamp::new("1000000000002", account_epoch());
    app.send(GuiEvent::MessageDeleted { origin: stranger, thread_id: "101".into(), msg_id: "1001".into(), ts: 0 });
    app.settle();
    assert_eq!(app.reading().1, 6);
}

#[gpui::test]
fn a_deleted_message_does_not_come_back_with_a_later_batch(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 6, cx);
    let deleted = message(3);
    app.send(GuiEvent::MessageDeleted {
        origin: origin(),
        thread_id: "101".into(),
        msg_id: deleted.id.clone(),
        ts: deleted.ts,
    });
    assert!(app.message("101", "1003").is_none());
    app.send(live("101", "An", vec![deleted, arriving("9001")]));
    app.settle();
    assert!(app.message("101", "1003").is_none());
    assert_eq!(app.reading().1, 6, "one went and one came");
}

#[gpui::test]
fn recalls_edits_receipts_and_reactions_change_loaded_messages(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 6, cx);
    let (origin, thread_id) = (origin(), "101".to_owned());
    app.send(GuiEvent::MessageRecalled {
        origin: origin.clone(),
        thread_id: thread_id.clone(),
        msg_id: "1005".into(),
        ts: 0,
    });
    assert!(app.message("101", "1005").unwrap().text.contains("thu hồi"));
    assert_eq!(app.toasts(), ["Đã thu hồi tin nhắn với mọi người"], "it was one of the user");

    app.send(GuiEvent::MessageEdited {
        origin: origin.clone(),
        thread_id: thread_id.clone(),
        old_msg_id: "1000".into(),
        old_text: "Tin số 0".into(),
        new_text: "Đã sửa".into(),
        new_msg_id: "2000".into(),
        new_ts: message(0).ts,
        mentions: Vec::new(),
    });
    let edited = app.message("101", "2000").unwrap();
    assert!(edited.edited && edited.text == "Đã sửa");

    let seen = SeenEvent { thread_id: thread_id.clone(), uid: "101".into(), seen_ts: 0 };
    app.send(GuiEvent::SeenEventsReceived { origin, events: vec![seen] });
    assert_eq!(app.message("101", "2000").unwrap().delivery, DeliveryState::Read);

    app.send(GuiEvent::ReactionEventsReceived(vec![ReactionEvent {
        message_id: "1001".into(),
        thread_id,
        sender_id: "101".into(),
        event_id: "r1".into(),
        r_type: 5,
        emoji: "❤️".into(),
        ts: unix_now() * 1000,
        ..ReactionEvent::default()
    }]));
    assert!(!app.message("101", "1001").unwrap().reactions.is_empty());
}

#[gpui::test]
fn mutes_pins_and_friends_follow_the_server(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let (account, epoch) = (UIN.to_owned(), account_epoch());
    let presentation = |app: &App, id: &str| app.read(|view, _| view.thread(id).unwrap().presentation.clone());
    app.send(GuiEvent::MuteSnapshotSynced {
        account: account.clone(),
        epoch,
        mute_map: [("102".to_owned(), -1)].into(),
    });
    assert!(presentation(&app, "102").muted && !presentation(&app, "101").muted);
    app.send(GuiEvent::MuteEventsReceived {
        account: account.clone(),
        epoch,
        events: vec![MuteControlEvent {
            thread_id: "102".into(),
            is_group: false,
            muted: false,
            muted_until: None,
            settings_until: None,
        }],
    });
    assert!(!presentation(&app, "102").muted, "unmuted on another device");
    app.send(GuiEvent::PinnedSnapshotSynced { account: account.clone(), epoch, pinned_ids: vec!["102".into()] });
    assert_eq!(app.listed().first().map(String::as_str), Some("Bình"));
    app.send(GuiEvent::FriendsLoaded { account, epoch, ids: ["101".to_owned()].into() });
    assert_eq!(presentation(&app, "102").is_friend, Some(false));
    assert_eq!(presentation(&app, "101").is_friend, Some(true));
}

#[gpui::test]
fn archived_conversations_move_to_their_own_tab(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let (uin, activation_gen) = (UIN.to_owned(), account_epoch());
    app.send(GuiEvent::ArchivedChatStatusSynced { uin: uin.clone(), activation_gen, enabled: true });
    let items = Some(vec![ArchivedChatItem { id: "102".into(), item_type: 0 }]);
    app.send(GuiEvent::ArchivedChatListSynced { uin: uin.clone(), activation_gen, items, version: 7 });
    assert!(!app.listed().contains(&"Bình".to_owned()), "{:?}", app.listed());
    app.send(GuiEvent::ArchivedChatStatusSynced { uin, activation_gen, enabled: false });
    assert!(app.listed().contains(&"Bình".to_owned()));
}

#[gpui::test]
fn what_comes_before_the_stored_list_is_added_to_it(cx: &mut TestAppContext) {
    let mut app = open(Some(account(UIN)), AppSettings::default(), cx);
    app.send(live("103", "Chi", vec![arriving("9003")]));
    assert!(app.listed().is_empty(), "a list with one conversation would replace the stored one");
    app.send(list(UIN));
    let listed = app.listed();
    assert!(listed.contains(&"Chi".to_owned()) && listed.contains(&"An".to_owned()), "{listed:?}");
}

#[gpui::test]
fn messages_nobody_sees_stay_unread(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 6, cx);
    app.keys(PAGE_KEYS[4]);
    app.send(live("101", "An", vec![arriving("9001")]));
    assert_eq!(app.read(|view, _| view.unread()), 1, "another page is open");
    app.keys(PAGE_KEYS[0]);
    app.settle();
    assert_eq!(app.read(|view, _| view.unread()), 0);
}

#[gpui::test]
fn messages_behind_the_pin_stay_unread(cx: &mut TestAppContext) {
    let lock =
        AppLockConfig { idle_timeout_secs: 0, ..AppLockConfig::create_enabled(PasscodeMode::Pin4, "2580").unwrap() };
    let mut app = open_with_lock(Some(account(UIN)), with_hidden_thread(), lock, cx);
    let GuiEvent::StoredListLoaded(mut stored) = list(UIN) else { unreachable!() };
    stored.threads[1].messages = (0..5).map(message).collect();
    app.send(GuiEvent::StoredListLoaded(stored));
    app.type_search("1357");
    app.click(330.0, 206.0);
    app.keys("escape");
    app.keys(LOCK_KEYS);
    app.type_text("2580");
    assert_eq!(app.selected(), "Bình");
    app.send(live("102", "Bình", vec![arriving("9001")]));
    app.settle();
    assert_eq!(app.read(|view, _| view.unread()), 1);
}

#[gpui::test]
fn the_end_of_the_stored_messages_says_where_older_ones_are(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 3, cx);
    let above = |app: &mut App| app.reading().0;
    app.send(GuiEvent::HistoryLocalEnd { thread_id: "101".into(), account_uin: "1000000000002".into() });
    assert!(!app.read(|view, _| view.at_local_end()));
    app.send(GuiEvent::HistoryLocalEnd { thread_id: "101".into(), account_uin: UIN.into() });
    app.settle();
    assert!(app.read(|view, _| view.at_local_end()));
    assert_eq!(above(&mut app), 0.0);
    app.press("Lấy tin cũ hơn từ điện thoại hoặc Zalo PC");
    assert_eq!(app.settings_tab(), Some(SettingsTab::Sync), "the page that brings them");
}

#[gpui::test]
fn an_ended_login_leads_to_the_login_screen_and_keeps_the_history(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 6, cx);
    let expired = |origin| GuiEvent::SessionExpired { origin, reason: "Phiên đã hết hạn".into() };
    app.send(expired(AccountStamp::new("1000000000002", account_epoch())));
    app.send(expired(AccountStamp::new(UIN, account_epoch() + 1)));
    assert!(app.workspace().is_some(), "that was another account or turn");
    app.send(expired(origin()));
    assert!(app.workspace().is_none());
    let status = app.cx.read(|cx| app.shell.read(cx).login().unwrap().read(cx).model().qr.status.clone());
    assert_eq!(status, "Phiên đã hết hạn — Quét mã QR bên dưới để khôi phục phiên trực tuyến.");
    app.cx.update(|window, cx| app.shell.update(cx, |shell, cx| shell.show_history(window, cx)));
    app.cx.run_until_parked();
    assert_eq!(app.listed().len(), 3);
    assert!(app.read(|view, _| view.is_stored_only()));
    app.send(expired(origin()));
    assert!(app.workspace().is_some(), "reading the history goes on");
}

#[gpui::test]
fn messages_sent_in_the_background_are_shown(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 6, cx);
    app.send(GuiEvent::MessageSent {
        origin: origin(),
        client_message_id: "77".into(),
        thread_id: "101".into(),
        text: "Hẹn giờ gửi".into(),
        msg_id: "9100".into(),
        mentions: Vec::new(),
    });
    let sent = app.message("101", "9100").expect("shown");
    assert!(sent.is_outgoing && sent.text == "Hẹn giờ gửi");
}

#[gpui::test]
fn new_messages_are_announced_as_the_settings_allow(cx: &mut TestAppContext) {
    for (enabled, expected) in [(true, 1), (false, 0)] {
        let changes = serde_json::json!({ "enable_notifications": enabled, "play_notification_sound": false });
        let mut app = open_with_list(settings(changes), cx);
        let alerts = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let (seen, workspace) = (alerts.clone(), app.workspace().unwrap());
        app.cx.update(|_, cx| {
            let told = cx.subscribe(&workspace, move |_, event, _| {
                if let WorkspaceEvent::Alert(alert) = event {
                    seen.borrow_mut().push((alert.sound, alert.banners.clone()));
                }
            });
            told.detach();
        });
        // The first messages of a conversation without history are not news.
        app.send(live("102", "Bình", vec![arriving("9001")]));
        app.send(live("102", "Bình", vec![arriving("9002")]));
        let alerts = alerts.borrow();
        assert_eq!(alerts.len(), expected, "enabled: {enabled}");
        assert!(alerts.iter().all(|(sound, banners)| !sound && banners.len() == 1));
    }
}

#[gpui::test]
fn hidden_conversations_stay_hidden_in_the_history_of_an_ended_login(cx: &mut TestAppContext) {
    let mut app = open_with_list(with_hidden_thread(), cx);
    let before = app.listed();
    app.send(GuiEvent::SessionExpired { origin: origin(), reason: "Phiên đã hết hạn".into() });
    app.cx.update(|window, cx| app.shell.update(cx, |shell, cx| shell.show_history(window, cx)));
    app.cx.run_until_parked();
    assert_eq!(app.listed(), before);
    let kept = app.read(|view, cx| serde_json::to_value(view.settings().read(cx)).unwrap());
    assert_eq!(kept["hidden_threads_by_uin"][UIN], serde_json::json!(["102"]));
}

#[gpui::test]
fn a_login_that_ends_before_the_list_came_leads_to_the_login_screen(cx: &mut TestAppContext) {
    let mut app = open(Some(account(UIN)), settings(serde_json::json!({})), cx);
    let turn = account_epoch() + 7;
    let GuiEvent::StoredListLoaded(mut stored) = list(UIN) else { unreachable!() };
    stored.epoch = turn;
    app.send(GuiEvent::StoredListLoaded(stored));
    app.send(GuiEvent::SessionExpired {
        origin: AccountStamp::new(UIN, turn), reason: "Phiên đã hết hạn".into()
    });
    assert!(app.workspace().is_none());
    app.cx.update(|window, cx| app.shell.update(cx, |shell, cx| shell.show_history(window, cx)));
    app.cx.run_until_parked();
    assert_eq!(app.listed().len(), 3, "the list that came for that login can still be read");
}

#[gpui::test]
fn who_types_shows_below_the_messages_until_the_message_comes(cx: &mut TestAppContext) {
    let mut app = open(Some(account(UIN)), AppSettings::default(), cx);
    app.send(list(UIN));
    app.send_messages("101", (0..30).map(message).collect());
    let typing = |app: &App| app.read(|workspace, _| workspace.typing());
    assert_eq!(typing(&app), None);
    let event = TypingEvent { thread_id: "101".into(), uid: "101".into(), is_typing: true };
    app.send(GuiEvent::TypingEventsReceived {
        origin: AccountStamp::new(UIN.to_owned(), account_epoch()),
        events: vec![event],
    });
    app.settle();
    assert_eq!(typing(&app).as_deref(), Some("An"));
    assert!(app.reading().0 <= 1.0, "the end stays in view");
    let mut update = thread("101", "An", 500);
    update.messages = vec![message(101)];
    app.send(GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads: vec![update] });
    assert_eq!(typing(&app), None);
    assert!(app.reading().0 > 1.0, "the list is on its way to the new message");
    app.settle();
    assert_eq!(app.reading(), (0.0, 31, 0));
}

#[gpui::test]
fn turning_the_wheel_down_does_not_stop_the_way_to_a_new_message(cx: &mut TestAppContext) {
    let mut app = open(Some(account(UIN)), AppSettings::default(), cx);
    app.send(list(UIN));
    app.send_messages("101", (0..30).map(message).collect());
    app.settle();
    let news = |app: &mut App, id| {
        let mut update = thread("101", "An", 500);
        update.messages = vec![message(id)];
        app.send(GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads: vec![update] });
        assert!(app.reading().0 > 1.0, "the list is on its way");
    };
    news(&mut app, 101);
    app.scroll_messages(-3.0);
    app.settle();
    assert_eq!(app.reading(), (0.0, 31, 0));
    news(&mut app, 103);
    app.scroll_messages(200.0);
    app.settle();
    assert!(app.reading().0 > 1.0, "turning it up does");
}

#[gpui::test]
fn who_types_is_forgotten_in_time_without_animations(cx: &mut TestAppContext) {
    let mut app = open(Some(account(UIN)), settings(serde_json::json!({ "animations_enabled": false })), cx);
    app.send(list(UIN));
    app.send_messages("101", (0..3).map(message).collect());
    let types = |app: &mut App, id: &str| {
        let event = TypingEvent { thread_id: id.into(), uid: id.into(), is_typing: true };
        let origin = AccountStamp::new(UIN.to_owned(), account_epoch());
        app.send(GuiEvent::TypingEventsReceived { origin, events: vec![event] });
    };
    let typing = |app: &App| app.read(|workspace, _| workspace.typing());
    types(&mut app, "101");
    app.cx.executor().advance_clock(std::time::Duration::from_secs(3));
    types(&mut app, "102");
    assert_eq!(typing(&app).as_deref(), Some("An"));
    app.cx.executor().advance_clock(std::time::Duration::from_millis(3100));
    app.cx.run_until_parked();
    assert_eq!(typing(&app), None, "another conversation does not make it stay");
}

/// Where the text of the message box is.
const BOX: (f32, f32) = (800.0, 664.0);

#[gpui::test]
fn what_is_typed_stays_with_its_conversation(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let typed = |app: &App| app.read(|workspace, _| workspace.compose_text().to_owned());
    let first = app.selected();
    app.click(BOX.0, BOX.1);
    app.type_text("Đang viết");
    assert_eq!(typed(&app), "Đang viết");
    app.keys(NEXT_THREAD_KEYS);
    assert_ne!(app.selected(), first);
    assert_eq!(typed(&app), "");
    app.click(BOX.0, BOX.1);
    app.type_text("Khác");
    app.keys(PREVIOUS_THREAD_KEYS);
    assert_eq!(typed(&app), "Đang viết");
    let shown = app.read(|workspace, cx| workspace.compose_field().read(cx).value().to_string());
    assert_eq!(shown, "Đang viết");

    app.send(GuiEvent::LoginSuccess { name: "Người dùng thử".into(), uin: UIN.into(), avatar: None });
    app.send(list(UIN));
    assert_eq!(typed(&app), "Đang viết", "signing in again builds a new screen");
    app.keys(NEXT_THREAD_KEYS);
    assert_eq!(typed(&app), "Khác");

    app.send(GuiEvent::LoginSuccess { name: "Khác".into(), uin: "1000000000002".into(), avatar: None });
    app.send(list("1000000000002"));
    assert_eq!(typed(&app), "", "nothing goes to another account");
}

#[gpui::test]
fn the_box_gives_up_the_keys_when_another_conversation_opens(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let has_keys = |app: &mut App| {
        let field = app.read(|view, _| view.compose_field().clone());
        app.cx.update(|window, cx| gpui::Focusable::focus_handle(&field, cx).is_focused(window))
    };
    let typed = |app: &App| app.read(|view, _| view.compose_text().to_owned());
    let names = app.listed();

    app.click(BOX.0, BOX.1);
    app.type_text("một");
    app.click(330.0, 206.0);
    assert_eq!(app.selected(), names[0]);
    assert!(has_keys(&mut app), "the open conversation was clicked again");

    app.keys(NEXT_THREAD_KEYS);
    assert_eq!(app.selected(), names[1]);
    assert!(!has_keys(&mut app), "stepped with the keys");
    app.type_text("lạc");
    assert_eq!(typed(&app), "");
    app.keys("up");
    assert_eq!(app.selected(), names[0], "the keys of the page work at once");

    app.keys(NEXT_THREAD_KEYS);
    app.click(BOX.0, BOX.1);
    assert!(has_keys(&mut app));
    app.click(330.0, 206.0);
    assert_eq!((app.selected(), typed(&app).as_str()), (names[0].clone(), "một"));
    assert!(!has_keys(&mut app), "opened with the mouse");

    app.click(BOX.0, BOX.1);
    app.keys(QUICK_SWITCH_KEYS);
    app.type_text(&names[1]);
    app.keys("enter");
    assert_eq!(app.selected(), names[1]);
    assert!(!has_keys(&mut app), "opened from the switcher");
}

#[gpui::test]
fn a_member_is_tagged_by_the_name_the_user_gave(cx: &mut TestAppContext) {
    let own = serde_json::json!({ UIN: { "102": { "name": "Chị Kho", "from_zalo": "Bình" } } });
    let mut app = open_group(vec![message(1)], settings(serde_json::json!({ "own_names_by_uin": own })), cx);
    let member = |id: &str, name: &str| SidebarMember { id: id.into(), name: name.into(), ..Default::default() };
    let members = vec![member("102", "Thanh Bình"), member("8", "Lan")];
    app.send(GuiEvent::GroupMembersLoaded { group_id: "201".into(), members });
    app.click(BOX.0, BOX.1);
    app.type_text("@chị k");
    app.keys("enter");
    app.type_text("xem nhé");
    assert_eq!(app.read(|view, _| view.compose_text().to_owned()), "@Chị Kho xem nhé");
    app.keys("enter");
    let sent = app.read(|view, _| view.thread("201").and_then(|open| open.messages.last()).map(|m| m.text.clone()));
    assert_eq!(sent.as_deref(), Some("@Thanh Bình xem nhé"), "the group sees the name from Zalo");
}

#[gpui::test]
fn a_member_is_tagged_with_the_keyboard(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let member = |id: &str, name: &str| SidebarMember { id: id.into(), name: name.into(), ..Default::default() };
    let members = vec![member("7", "Bình"), member("8", "Bích")];
    app.send(GuiEvent::GroupMembersLoaded { group_id: "201".into(), members });
    app.keys(NEXT_THREAD_KEYS);
    app.keys(NEXT_THREAD_KEYS);
    assert_eq!(app.selected(), "Nhóm Kỹ thuật");
    let typed = |app: &App| app.read(|workspace, _| workspace.compose_text().to_owned());
    app.click(BOX.0, BOX.1);
    app.type_text("Chào @B");
    app.keys("down");
    app.keys("tab");
    app.type_text("nhé");
    assert_eq!(typed(&app), "Chào @Bích nhé");
    app.type_text(" @B");
    app.keys("escape");
    app.keys("tab");
    assert_eq!(typed(&app), "Chào @Bích nhé @B", "Esc closed the names");
}

#[gpui::test]
fn somebody_who_joined_can_be_tagged_once_the_members_came_again(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let member = |id: &str, name: &str| SidebarMember { id: id.into(), name: name.into(), ..Default::default() };
    let loaded = |members| GuiEvent::GroupMembersLoaded { group_id: "201".into(), members };
    app.send(loaded(vec![member("7", "Bình")]));
    app.keys(NEXT_THREAD_KEYS);
    app.keys(NEXT_THREAD_KEYS);
    app.click(BOX.0, BOX.1);
    app.type_text("@Ma");
    app.send(loaded(vec![member("7", "Bình"), member("8", "Mai")]));
    app.keys("tab");
    app.type_text("ơi");
    assert_eq!(app.read(|workspace, _| workspace.compose_text().to_owned()), "@Mai ơi");
}

/// The text goes on right after the name, wherever it was tagged and however it was picked.
#[gpui::test]
fn writing_goes_on_after_a_tagged_name(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let member = |id: &str, name: &str| SidebarMember { id: id.into(), name: name.into(), ..Default::default() };
    let members = vec![member("7", "Hồng Phúc"), member("8", "Bích")];
    app.send(GuiEvent::GroupMembersLoaded { group_id: "201".into(), members });
    app.keys(NEXT_THREAD_KEYS);
    app.keys(NEXT_THREAD_KEYS);
    app.click(BOX.0, BOX.1);
    let typed = |app: &App| app.read(|workspace, _| workspace.compose_text().to_owned());
    let clear = |app: &mut App| {
        app.keys("ctrl-a");
        app.keys("backspace");
    };
    for pick in ["enter", "tab", "mouse"] {
        for (before, after) in [("@Hồ", "@Hồng Phúc xem nhé"), ("Chào @Hồ", "Chào @Hồng Phúc xem nhé")] {
            app.type_text(before);
            if pick == "mouse" {
                app.press("Hồng Phúc");
            } else {
                app.keys(pick);
            }
            app.type_text("xem nhé");
            assert_eq!(typed(&app), after, "{pick}");
            clear(&mut app);
        }
    }
    app.type_text("mai họp");
    app.keys("home");
    app.type_text("@Bí");
    app.keys("enter");
    app.type_text("ơi ");
    assert_eq!(typed(&app), "@Bích ơi mai họp");
    clear(&mut app);

    app.type_text("Chào @");
    let field = app.read(|workspace, _| workspace.compose_field().clone());
    app.cx.update(|window, cx| {
        field.update(cx, |field, cx| field.replace_and_mark_text_in_range(None, "Hồ", None, window, cx));
    });
    app.cx.run_until_parked();
    app.press("Hồng Phúc");
    app.type_text("nhé");
    assert_eq!(typed(&app), "Chào @Hồng Phúc nhé", "a word still being put together is part of the name");
}

#[gpui::test]
fn a_group_where_only_its_owners_write_has_no_box(cx: &mut TestAppContext) {
    let mut app = open(Some(account(UIN)), AppSettings::default(), cx);
    let mut group = thread("201", "Nhóm Kỹ thuật", 200);
    group.presentation.posting_restricted = Some(true);
    let GuiEvent::StoredListLoaded(mut stored) = list(UIN) else { unreachable!() };
    stored.threads = vec![group];
    app.send(GuiEvent::StoredListLoaded(stored));
    app.click(BOX.0, 670.0);
    app.type_text("Chào");
    assert_eq!(app.read(|workspace, _| workspace.compose_text().to_owned()), "");
}

fn mark(app: &mut App, text: &str) {
    let field = app.read(|workspace, _| workspace.compose_field().clone());
    mark_in(app, &field, text);
}

fn mark_in<F: EntityInputHandler>(app: &mut App, field: &Entity<F>, text: &str) {
    app.cx.update(|window, cx| {
        field.update(cx, |field, cx| field.replace_and_mark_text_in_range(None, text, None, window, cx));
    });
    app.cx.run_until_parked();
}

#[gpui::test]
fn a_word_still_being_composed_stays_in_the_draft(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.click(BOX.0, BOX.1);
    app.type_text("xin ");
    mark(&mut app, "chào");
    app.keys(NEXT_THREAD_KEYS);
    app.keys(PREVIOUS_THREAD_KEYS);
    assert_eq!(app.read(|workspace, _| workspace.compose_text().to_owned()), "xin chào");
}

#[gpui::test]
fn pasting_goes_to_the_field_that_has_the_keys(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let paste = if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" };
    let all = if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" };
    let typed = |app: &App| app.read(|workspace, _| workspace.compose_text().to_owned());
    app.cx.write_to_clipboard(ClipboardItem::new_string("An".into()));
    app.type_search("B");
    app.keys(paste);
    assert_eq!(typed(&app), "");
    app.click(BOX.0, BOX.1);
    app.type_text("Cũ");
    app.keys(all);
    app.keys(paste);
    assert_eq!(typed(&app), "An", "it replaces the selection");
}

#[gpui::test]
fn closing_the_window_stores_what_is_typed(cx: &mut TestAppContext) {
    let uin = "1000000000009";
    let mut app = open(Some(account(uin)), AppSettings::default(), cx);
    app.send(list(uin));
    app.keys(NEXT_THREAD_KEYS);
    app.click(BOX.0, BOX.1);
    app.type_text("Đóng giữa chừng");
    let App { shell, cx, .. } = app;
    drop(shell);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(store_jobs::shared().flush(std::time::Duration::from_secs(5)));
    let store = MessageStore::open(&db_path_for_account(uin)).unwrap();
    let texts: Vec<_> = LoadedDrafts::read(&store).drafts.into_iter().map(|draft| draft.text).collect();
    assert!(texts.iter().any(|text| text == "Đóng giữa chừng"), "{texts:?}");
}

/// Open the sticker panel with its button in the tool row.
fn open_stickers(app: &mut App) {
    let is_open = |app: &App| app.read(|workspace, _| workspace.stickers().open);
    app.click(724.0, 624.0);
    assert!(is_open(app));
    app.settle();
}

#[gpui::test]
fn emoji_are_added_while_the_panel_stays_open(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let typed = |app: &App| app.read(|workspace, _| workspace.compose_text().to_owned());
    let state = |app: &App| app.read(|workspace, _| (workspace.stickers().open, workspace.stickers().tab));
    app.click(BOX.0, BOX.1);
    app.type_text("Chào ");
    open_stickers(&mut app);
    assert_eq!(state(&app).1, StickerTab::Popular);
    app.click(704.0, 199.0);
    assert_eq!(state(&app).1, StickerTab::Emoji);
    app.click(609.0, 282.0);
    app.click(609.0, 282.0);
    assert_eq!(typed(&app), "Chào 😀😀");
    app.type_text("!");
    assert_eq!(typed(&app), "Chào 😀😀!", "the box has the keys");
    assert!(state(&app).0);
    app.keys("escape");
    assert!(!state(&app).0);
    open_stickers(&mut app);
    app.click(724.0, 624.0);
    assert!(!state(&app).0, "its button closes it");
    open_stickers(&mut app);
    app.click(BOX.0, BOX.1);
    assert!(!state(&app).0, "so does a click elsewhere");
}

#[gpui::test]
fn suggested_stickers_give_way_to_the_text(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let shown = |app: &App| app.read(|workspace, _| workspace.suggested_stickers().len());
    let typed = |app: &App| app.read(|workspace, _| workspace.compose_text().to_owned());
    app.click(BOX.0, BOX.1);
    app.type_text("haha");
    assert_eq!(shown(&app), 0, "typing goes on");
    app.settle();
    assert!(shown(&app) > 0);
    app.keys("escape");
    assert_eq!(shown(&app), 0);
    app.settle();
    assert_eq!((shown(&app), typed(&app).as_str()), (0, "haha"));
    app.keys("backspace");
    app.type_text("a");
    app.keys("backspace");
    app.type_text("a :)");
    app.settle();
    app.click(BOX.0, BOX.1);
    open_stickers(&mut app);
    assert_eq!(shown(&app), 0, "the panel covers them");
}

#[gpui::test]
fn sticker_packs_outlive_the_screen_of_the_account(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let item = StickerItem { sticker_id: 1, cate_id: 7_000, sticker_type: 7, label: "Mẫu".into() };
    app.send(GuiEvent::StickerPackItemsLoaded { cate_id: 7_000, name: "Tết vui".into(), items: vec![item] });
    open_stickers(&mut app);
    app.send(GuiEvent::LoginSuccess { name: "Người dùng thử".into(), uin: UIN.into(), avatar: None });
    app.send(list(UIN));
    app.read(|workspace, _| {
        assert_eq!(workspace.stickers().pack_name(7_000), "Tết vui");
        assert!(!workspace.stickers().open);
    });
}

impl App<'_> {
    fn setting(&self, name: &str) -> serde_json::Value {
        self.read(|workspace, cx| serde_json::to_value(workspace.settings().read(cx)).unwrap()[name].clone())
    }

    fn settings_window(&self) -> Option<Entity<SettingsWindow>> {
        self.cx.read(|cx| self.shell.read(cx).settings_window().cloned())
    }

    /// Scroll the page of the settings until the control called `name` is in sight.
    fn scroll_settings_to(&mut self, name: &'static str) {
        for _ in 0..10 {
            if self.cx.debug_bounds(name).is_some_and(|place| place.bottom() < px(600.0)) {
                return;
            }
            self.cx.simulate_event(ScrollEvent {
                position: point(px(640.0), px(400.0)),
                delta: ScrollDelta::Pixels(point(px(0.0), px(-120.0))),
                ..Default::default()
            });
            self.settle();
        }
        panic!("{name} is out of sight");
    }

    fn settings_tab(&self) -> Option<SettingsTab> {
        self.settings_window().map(|view| self.cx.read(|cx| view.read(cx).tab()))
    }
}

/// On Windows the rows above it push this switch below the lower edge of the window.
const CLOSE_TO_TRAY: &str = "Thu nhỏ xuống khay hệ thống khi đóng cửa sổ";

#[gpui::test]
fn the_settings_window_changes_and_stores_what_is_clicked(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.click(24.0, 680.0);
    assert_eq!((app.top(), app.settings_tab()), (Some(Overlay::Settings), Some(SettingsTab::General)));
    assert_eq!(app.setting("close_to_tray"), true);
    let view = app.settings_window().unwrap();
    app.scroll_settings_to(CLOSE_TO_TRAY);
    app.press(CLOSE_TO_TRAY);
    assert_eq!(app.setting("close_to_tray"), false);
    assert!(!app.cx.read(|cx| view.read(cx).is_saved()));
    app.cx.executor().advance_clock(std::time::Duration::from_secs(5));
    app.cx.run_until_parked();
    assert!(app.cx.read(|cx| view.read(cx).is_saved()), "stored without closing the window");

    app.click(150.0, 275.0);
    assert_eq!(app.settings_tab(), Some(SettingsTab::Appearance));
    app.click(449.0, 305.0);
    assert_eq!(app.setting("theme_mode"), "light");
    assert_eq!(app.toasts(), ["Đã chuyển sang giao diện Sáng"]);

    app.click(150.0, 275.0);
    app.click(40.0, 400.0);
    assert_eq!((app.top(), app.settings_tab()), (None, None), "a click beside the window closes it");
}

#[gpui::test]
fn the_depth_style_holds_every_page_in_a_sheet_inside_the_window(cx: &mut TestAppContext) {
    let mut app = open_with_list(settings(serde_json::json!({ "theme_style": "depth" })), cx);
    let workspace = app.workspace().unwrap();
    for page in [Page::Messages, Page::Cloud, Page::Contacts, Page::Feed, Page::Notes, Page::Tasks] {
        app.cx.update(|_, cx| workspace.update(cx, |view, cx| view.open_page(page, cx)));
        for width in [1400.0, 1020.0, 640.0] {
            resize(&mut app, width);
            let sheet = app.cx.debug_bounds("sheet").unwrap_or_else(|| panic!("{page:?} at {width}: no sheet"));
            let corner = sheet.bottom_right();
            assert_eq!((f32::from(corner.x), f32::from(corner.y)), (width - 8.0, 692.0), "{page:?} at {width}");
            assert!(f32::from(sheet.size.width) >= 200.0, "{page:?} at {width}: {sheet:?}");
        }
        resize(&mut app, 480.0);
        assert!(app.cx.debug_bounds("sheet").is_none(), "{page:?} fills a narrow window");
    }
}

#[gpui::test]
fn the_style_changes_the_colors_at_once_and_keeps_the_mode(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let colors = |app: &App| app.cx.read(zalo_rust::gpui_ui::theme::palette);
    let built_in = |dark, style| Palette::built_in_styled(dark, style);
    assert_eq!(colors(&app), built_in(true, ThemeStyle::Classic));
    app.click(24.0, 680.0);
    app.click(150.0, 275.0);
    app.press("Chiều sâu");
    assert_eq!((app.setting("theme_style"), app.setting("theme_mode")), ("depth".into(), "dark".into()));
    assert_eq!(colors(&app), built_in(true, ThemeStyle::Depth));
    assert_eq!(app.toasts(), ["Đã chuyển sang kiểu Chiều sâu"]);
    app.click(449.0, 305.0);
    assert_eq!((app.setting("theme_style"), app.setting("theme_mode")), ("depth".into(), "light".into()));
    assert_eq!(colors(&app), built_in(false, ThemeStyle::Depth));
}

#[gpui::test]
fn a_setting_is_found_by_its_name(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.keys(PRIVACY_KEYS);
    assert_eq!(app.settings_tab(), Some(SettingsTab::Privacy));
    app.click(150.0, 117.0);
    app.type_text("phím tắt gửi");
    app.click(150.0, 165.0);
    assert_eq!(app.settings_tab(), Some(SettingsTab::Messages));
    app.keys(SEARCH_CHAT_KEYS);
    assert_eq!(app.chat_search(), None, "nothing opens below the window");
    app.keys("escape");
    assert_eq!(app.top(), None);
}

#[gpui::test]
fn a_word_still_being_composed_in_the_settings_is_stored(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.click(24.0, 680.0);
    let view = app.settings_window().unwrap();
    let field = app.cx.read(|cx| view.read(cx).language_field().unwrap().clone());
    app.cx.update(|window, cx| {
        field.update(cx, |field, cx| {
            field.set_value("", window, cx);
            field.focus(window, cx);
        });
    });
    mark_in(&mut app, &field, " EN ");
    app.click(40.0, 400.0);
    assert_eq!(app.settings_tab(), None);
    assert_eq!(app.setting("translate_target"), "en");
}

#[gpui::test]
fn the_keys_stay_in_the_settings_when_a_field_goes(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.click(24.0, 680.0);
    let view = app.settings_window().unwrap();
    let field = app.cx.read(|cx| view.read(cx).language_field().unwrap().clone());
    app.cx.update(|window, cx| field.update(cx, |field, cx| field.focus(window, cx)));
    app.click(150.0, 347.0);
    assert_eq!(app.settings_tab(), Some(SettingsTab::Messages));
    app.settle();
    let inside = app.cx.update(|window, cx| view.read(cx).focus_handle().contains_focused(window, cx));
    assert!(inside, "the next key would reach what is behind the window");
}

#[gpui::test]
fn changes_not_stored_yet_are_stored_when_the_window_closes(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.click(24.0, 680.0);
    assert_eq!(app.setting("close_to_tray"), true);
    let view = app.settings_window().unwrap();
    app.scroll_settings_to(CLOSE_TO_TRAY);
    app.press(CLOSE_TO_TRAY);
    app.keys("escape");
    assert_eq!(app.setting("close_to_tray"), false);
    assert!(app.cx.read(|cx| view.read(cx).is_saved()));
}

impl App<'_> {
    /// Open the settings and act as if a control there was used.
    fn press_in_settings(&mut self, event: SettingsEvent) {
        if self.settings_window().is_none() {
            self.click(24.0, 680.0);
        }
        let view = self.settings_window().unwrap();
        self.cx.update(|_, cx| view.update(cx, |_, cx| cx.emit(event)));
        self.cx.run_until_parked();
    }

    fn has_lock(&self) -> bool {
        self.cx.read(|cx| self.shell.read(cx).lock().read(cx).model().config.enabled)
    }
}

#[gpui::test]
fn the_lock_is_set_up_from_the_settings(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.keys(LOCK_KEYS);
    assert_eq!(app.top(), None, "the keys need a passcode");
    app.press_in_settings(SettingsEvent::SetUpLock);
    assert_eq!(app.top(), Some(Overlay::LockSetup));
    for keys in [SEARCH_CHAT_KEYS, QUICK_SWITCH_KEYS] {
        app.keys(keys);
        assert_eq!(app.top(), Some(Overlay::LockSetup), "{keys}");
    }
    app.type_text("13a57");
    app.type_text("1358");
    app.keys("enter");
    let error = |app: &App| {
        app.cx.read(|cx| app.shell.read(cx).lock_setup().and_then(|form| form.read(cx).error().map(str::to_owned)))
    };
    assert!(error(&app).is_some() && !app.has_lock());
    app.keys("backspace");
    assert_eq!(error(&app), None);
    app.type_text("7");
    app.keys("enter");
    assert_eq!((app.top(), app.has_lock()), (Some(Overlay::Settings), true));
    assert_eq!(app.toasts(), ["Đã bật khoá bảo mật ứng dụng"]);
    app.keys(LOCK_KEYS);
    assert!(app.cx.read(|cx| app.shell.read(cx).lock().read(cx).model().locked), "the keys lock from now on");
}

#[gpui::test]
fn the_pin_of_hidden_conversations_is_managed_from_the_settings(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.press_in_settings(SettingsEvent::ManagePin(PinTask::Set));
    assert_eq!(app.top(), Some(Overlay::HiddenPin));
    app.type_text("1357");
    app.keys("tab");
    app.type_text("1357");
    app.keys("enter");
    assert_eq!(app.top(), Some(Overlay::Settings), "back in the settings");
    assert_eq!(app.setting("hidden_chat_pin_enabled"), true);
    let inside = app.settings_window().unwrap();
    let inside = app.cx.update(|window, cx| inside.read(cx).focus_handle().contains_focused(window, cx));
    assert!(inside, "the keys go on in the settings");

    app.press_in_settings(SettingsEvent::ManagePin(PinTask::Remove));
    app.type_text("0000");
    app.keys("enter");
    assert_eq!((app.top(), app.setting("hidden_chat_pin_enabled")), (Some(Overlay::HiddenPin), true.into()));
    app.keys("backspace backspace backspace backspace");
    app.type_text("1357");
    app.keys("enter");
    assert_eq!((app.top(), app.setting("hidden_chat_pin_enabled")), (Some(Overlay::Settings), false.into()));
}

#[gpui::test]
fn a_forgotten_pin_brings_hidden_conversations_back(cx: &mut TestAppContext) {
    let mut app = open_with_list(with_hidden_thread(), cx);
    assert!(!app.listed().contains(&"Bình".to_owned()));
    app.press_in_settings(SettingsEvent::ManagePin(PinTask::Forget));
    app.keys("enter");
    assert_eq!(app.setting("hidden_chat_pin_enabled"), true, "nothing is done without the button");
    app.click(422.0, 401.0);
    assert_eq!((app.top(), app.setting("hidden_chat_pin_enabled")), (Some(Overlay::Settings), false.into()));
    assert!(app.listed().contains(&"Bình".to_owned()));
}

#[gpui::test]
fn leaving_the_account_is_asked_first(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.click(24.0, 680.0);
    app.click(150.0, 634.0);
    assert_eq!((app.top(), app.settings_tab()), (Some(Overlay::LogoutConfirm), None));
    app.keys("escape");
    assert_eq!(app.top(), None);
    assert!(app.workspace().is_some());
}

#[gpui::test]
fn conversations_that_come_while_another_account_opens_are_taken_when_it_fails(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 6, cx);
    let count = |app: &App| app.read(|workspace, _| workspace.stored_counts().1);
    let before = count(&app);
    let workspace = app.workspace().unwrap();
    app.cx.update(|_, cx| workspace.update(cx, |workspace, cx| workspace.begin_switch(cx)));
    app.send(live("101", "An", vec![arriving("9001")]));
    assert_eq!(count(&app), before, "held back");
    app.send(GuiEvent::AccountSwitchFailed { message: "Không mở được".into(), current: origin() });
    assert_eq!(count(&app), before + 1);
    app.send(live("101", "An", vec![arriving("9002")]));
    assert_eq!(count(&app), before + 2, "and later ones come as always");
}

/// The popup is as high as it is drawn above the button, so its numbers are this far up.
const COLOR_NUMBERS: f32 = 367.0;

#[gpui::test]
fn a_color_low_in_the_window_opens_above_and_its_numbers_can_be_dragged(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.click(24.0, 680.0);
    app.click(150.0, 275.0);
    app.scroll_messages(-600.0);
    let settings = |app: &App| app.read(|view, cx| serde_json::to_value(view.settings().read(cx)).unwrap());
    let before = settings(&app);
    let changed = (70..108).map(|step| step as f32 * 6.0).any(|y| {
        app.click(809.0, y);
        let red = point(px(617.0), px(y - COLOR_NUMBERS));
        app.cx.simulate_mouse_down(red, MouseButton::Left, Modifiers::none());
        for step in [10.0, 40.0] {
            app.cx.simulate_mouse_move(red + point(px(step), px(0.0)), MouseButton::Left, Modifiers::none());
        }
        app.cx.simulate_mouse_up(red + point(px(40.0), px(0.0)), MouseButton::Left, Modifiers::none());
        app.cx.run_until_parked();
        ["custom_primary_color", "custom_accent_color"].iter().any(|key| settings(&app)[key] != before[key])
    });
    assert!(changed);
}

#[gpui::test]
fn the_contacts_page_lists_and_filters_who_is_not_hidden(cx: &mut TestAppContext) {
    let mut app = open_with_list(with_hidden_thread(), cx);
    app.click(70.0, 228.0);
    let listed = |app: &App| app.read(|view, _| view.listed_contacts().join(" "));
    assert_eq!(listed(&app), "An");
    app.click(620.0, 174.0);
    app.type_text("x");
    assert_eq!(listed(&app), "");
    app.keys("backspace");
    assert_eq!(listed(&app), "An");
    app.click(330.0, 172.0);
    assert_eq!(listed(&app), "Nhóm Kỹ thuật");
    app.click(330.0, 118.0);
    app.press("An");
    assert_eq!((app.page(), app.selected().as_str()), (Page::Messages, "An"));
}

/// The list of an account that no other test labels things of, in an app with a passcode. The
/// store answers from its own thread.
fn open_to_label<'a>(uin: &str, settings: AppSettings, cx: &'a mut TestAppContext) -> App<'a> {
    let GuiEvent::StoredListLoaded(mut stored) = list(uin) else { unreachable!() };
    stored.labels = None;
    let lock =
        AppLockConfig { idle_timeout_secs: 0, ..AppLockConfig::create_enabled(PasscodeMode::Pin4, "2580").unwrap() };
    cx.executor().allow_parking();
    let mut app = open_with_lock(Some(account(uin)), settings, lock, cx);
    app.send(GuiEvent::StoredListLoaded(stored));
    app
}

/// Let the store do what it was asked for and the window take the answer.
fn let_store_answer(app: &mut App) {
    assert!(store_jobs::shared().flush(std::time::Duration::from_secs(5)));
    take_events(app.cx);
}

fn label_names(app: &App) -> String {
    app.read(|view, _| view.label_catalog().iter().map(|label| label.name.clone()).collect::<Vec<_>>().join(", "))
}

const LABEL_FILTER: (f32, f32) = (272.0, 154.0);

#[gpui::test]
fn labels_are_added_edited_moved_and_deleted_in_their_window(cx: &mut TestAppContext) {
    let mut app = open_to_label("1000000000021", AppSettings::default(), cx);
    app.click(LABEL_FILTER.0, LABEL_FILTER.1);
    assert!((200..260).step_by(6).any(|y| {
        app.click(280.0, y as f32);
        app.top() == Some(Overlay::LabelManager)
    }));
    let_store_answer(&mut app);
    assert_eq!(label_names(&app), "Khách hàng, Gia đình, Công việc, Bạn bè, Trả lời sau, Đồng nghiệp");

    app.click(658.0, 272.0);
    let_store_answer(&mut app);
    assert!(label_names(&app).starts_with("Gia đình, Khách hàng, Công việc"), "one down");
    let (from, to) = (point(px(294.0), px(380.0)), point(px(400.0), px(275.0)));
    app.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    app.cx.simulate_mouse_move(from + point(px(6.0), px(-6.0)), MouseButton::Left, Modifiers::none());
    app.cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    app.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    let_store_answer(&mut app);
    assert_eq!(label_names(&app), "Bạn bè, Gia đình, Khách hàng, Công việc, Trả lời sau, Đồng nghiệp");

    app.click(688.0, 272.0);
    assert!(app.read(|view, _| matches!(view.label_manager().row(), Some(LabelRow::Of(_)))));
    app.type_text(" cũ");
    app.keys("enter");
    let_store_answer(&mut app);
    assert!(label_names(&app).starts_with("Bạn bè cũ, Gia đình"));
    assert_eq!(app.read(|view, _| view.label_manager().row()), None);

    app.click(345.0, 497.0);
    assert_eq!(app.read(|view, _| view.label_manager().row()), Some(LabelRow::New));
    app.keys("enter");
    assert_eq!(app.read(|view, _| view.label_manager().row()), Some(LabelRow::New), "it needs a name");
    app.type_text("gia đình");
    app.keys("enter");
    let_store_answer(&mut app);
    assert!(app.read(|view, _| view.label_manager().error.starts_with("Không thể lưu phân loại")));
    assert!(app.toasts().last().is_some_and(|text| text.contains("đã tồn tại")));
    app.type_text(" 2");
    app.keys("enter");
    let_store_answer(&mut app);
    assert!(label_names(&app).ends_with("Đồng nghiệp, gia đình 2"));
    assert_eq!(app.read(|view, _| view.label_manager().error.clone()), "");

    let asks = |app: &App| app.read(|view, _| view.label_manager().deleting().is_some());
    app.click(718.0, 254.0);
    assert!(asks(&app));
    app.keys("escape");
    assert_eq!((asks(&app), app.top()), (false, Some(Overlay::LabelManager)), "only the question closes");
    app.click(718.0, 254.0);
    app.keys("tab");
    let confirmed = (330..440).step_by(6).any(|y| {
        app.click(600.0, y as f32);
        let_store_answer(&mut app);
        !label_names(&app).contains("cũ")
    });
    assert!(confirmed && !asks(&app));
    app.keys("escape");
    assert_eq!(app.top(), None);
    app.click(LABEL_FILTER.0, LABEL_FILTER.1);
    app.press("Quản lý phân loại");
    assert_eq!(app.top(), Some(Overlay::LabelManager));
    app.dismiss_toasts();
    app.press("Đóng (Esc)");
    assert_eq!(app.top(), None);
    app.click(LABEL_FILTER.0, LABEL_FILTER.1);
    app.press("Quản lý phân loại");
    app.press("Xóa phân loại Gia đình");
    assert!(asks(&app));
    app.keys(LOCK_KEYS);
    assert_eq!((app.top(), asks(&app)), (None, false));
}

#[gpui::test]
fn a_conversation_is_labeled_from_its_menu(cx: &mut TestAppContext) {
    let mut app = open_to_label("1000000000022", AppSettings::default(), cx);
    app.click(LABEL_FILTER.0, LABEL_FILTER.1);
    app.click(280.0, 219.0);
    let_store_answer(&mut app);
    app.keys("escape");
    assert_eq!(app.top(), None);
    let own = |app: &App| app.read(|view, _| view.label_ids(LabelTarget::Thread, "101").len());
    let pick = |app: &mut App, step: usize| {
        app.right_click(400.0, 206.0);
        app.cx.simulate_mouse_move(point(px(450.0), px(263.0)), None, Modifiers::none());
        app.cx.executor().advance_clock(std::time::Duration::from_millis(500));
        app.cx.run_until_parked();
        app.click(700.0, 212.0 + step as f32 * 6.0);
        let_store_answer(app);
    };
    let row = (0..60).find(|step| {
        pick(&mut app, *step);
        let labeled = own(&app) == 1;
        app.keys("escape");
        labeled
    });
    let row = row.expect("a label in the menu");
    let mut opened = Vec::new();
    for step in row..70 {
        pick(&mut app, step);
        if app.top() == Some(Overlay::LabelManager) {
            opened.push(app.read(|view, _| view.label_manager().row()));
            app.keys("escape");
            app.read(|view, _| assert_eq!(view.label_catalog().len(), 6));
        }
        if app.read(|view, _| view.label_manager().row()).is_some() && opened.len() > 3 {
            break;
        }
        app.keys("escape");
    }
    assert_eq!(opened.first(), Some(&Some(LabelRow::New)), "a new one is typed at once");
    assert_eq!(own(&app), 0, "and the item before them takes all labels off");
}

#[gpui::test]
fn folders_are_managed_in_their_window(cx: &mut TestAppContext) {
    let folders = settings(serde_json::json!({
        "chat_folders": [{ "name": "Công việc" }, { "name": "Bạn bè" }], "active_chat_folder": "Công việc",
    }));
    let mut app = open_to_label("1000000000023", folders, cx);
    let opens = |app: &mut App| {
        (440..476).rev().step_by(6).any(|x| {
            app.click(x as f32, 137.0);
            app.top() == Some(Overlay::FolderManager)
        })
    };
    assert!(opens(&mut app));
    app.keys("escape");
    assert_eq!(app.top(), None);
    assert!(opens(&mut app));
    let kept = |app: &App| {
        app.read(|view, cx| {
            let settings = view.settings().read(cx);
            let names: Vec<_> = settings.chat_folders.iter().map(|folder| folder.name.clone()).collect();
            (names.join(", "), settings.active_chat_folder.clone(), settings.chat_folders[0].only_direct)
        })
    };
    app.click(130.0, 100.0);
    app.type_text("Bạn bè");
    app.click(287.0, 100.0);
    assert_eq!(kept(&app).0, "Công việc, Bạn bè", "the name is taken");
    app.type_text(" cũ");
    app.click(287.0, 100.0);
    assert_eq!(kept(&app).0, "Công việc, Bạn bè, Bạn bè cũ");

    app.click(70.0, 185.0);
    assert!(kept(&app).2);
    app.click(396.0, 156.0);
    assert_eq!(kept(&app).0, "Công việc, Bạn bè, Bạn bè cũ", "the labels are not read yet");
    assert!(app.toasts().last().is_some_and(|text| text.contains("chưa xóa được thư mục")));

    let workspace = app.workspace().unwrap();
    app.cx.update(|_, cx| workspace.update(cx, |view, cx| view.start_managing_labels(false, cx)));
    let_store_answer(&mut app);
    app.click(100.0, 236.0);
    let_store_answer(&mut app);
    assert_eq!(app.read(|view, _| view.label_ids(LabelTarget::Folder, "Công việc").len()), 1);
    app.click(396.0, 156.0);
    let_store_answer(&mut app);
    assert_eq!(kept(&app), ("Bạn bè, Bạn bè cũ".into(), String::new(), false));
    assert_eq!(app.read(|view, _| view.label_ids(LabelTarget::Folder, "Công việc").len()), 0);

    assert_eq!(app.top(), Some(Overlay::FolderManager));
    app.keys(LOCK_KEYS);
    assert_eq!(app.top(), None);
}

#[gpui::test]
fn signing_out_closes_the_window_of_labels(cx: &mut TestAppContext) {
    let mut app = open_to_label("1000000000024", AppSettings::default(), cx);
    app.click(LABEL_FILTER.0, LABEL_FILTER.1);
    app.click(280.0, 219.0);
    let_store_answer(&mut app);
    assert_eq!(app.top(), Some(Overlay::LabelManager));
    app.send(GuiEvent::SessionExpired {
        origin: AccountStamp { uin: "1000000000024".into(), epoch: account_epoch() },
        reason: "Phiên đã hết hạn".into(),
    });
    assert_eq!(app.top(), None);
}

/// Ask for "An" to be deleted.
fn ask_to_delete(app: &mut App) {
    app.right_click(330.0, 206.0);
    app.keys("up enter");
    assert_eq!(app.top(), Some(Overlay::DeleteThreadConfirm));
}

#[gpui::test]
fn a_delete_that_no_worker_takes_changes_nothing(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let before = app.listed();
    ask_to_delete(&mut app);
    app.keys("tab enter");
    assert_eq!((app.top(), app.toasts().len()), (None, 0), "\"Huỷ\" comes first");
    ask_to_delete(&mut app);
    app.keys("tab tab enter");
    assert_eq!(app.top(), None);
    assert_eq!((app.listed(), app.selected()), (before, "An".to_owned()));
    assert_eq!(app.toasts(), [zalo_rust::thread_delete::local_fail_text("chưa sẵn sàng lưu dữ liệu")]);
}

#[gpui::test]
fn locking_the_app_closes_the_question(cx: &mut TestAppContext) {
    let lock =
        AppLockConfig { idle_timeout_secs: 0, ..AppLockConfig::create_enabled(PasscodeMode::Pin4, "2580").unwrap() };
    let mut app = open_with_lock(Some(account(UIN)), AppSettings::default(), lock, cx);
    app.send(list(UIN));
    ask_to_delete(&mut app);
    app.keys(LOCK_KEYS);
    assert_eq!(app.top(), None);
    app.cx.simulate_input("2580");
    app.cx.run_until_parked();
    assert_eq!((app.top(), app.listed().len()), (None, 3), "and it does not come back");
}

/// Whether the panel with the details is open, and whether it lies over the chat.
fn details(app: &App) -> (bool, bool) {
    app.read(|view, cx| (view.shows_info(), view.info_covers_chat(cx)))
}

/// The button of the header that opens the details.
const INFO: (f32, f32) = (985.0, 66.0);

fn resize(app: &mut App, width: f32) {
    app.cx.simulate_resize(gpui::size(px(width), px(700.0)));
    app.cx.run_until_parked();
}

#[gpui::test]
fn the_details_cover_a_narrow_chat_until_escape(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 10, cx);
    assert_eq!(details(&app), (false, false));
    app.click(INFO.0, INFO.1);
    assert_eq!(details(&app), (true, true));
    let page = app.page();
    app.keys(PAGE_KEYS[1]);
    assert_eq!(app.page(), page, "the page stays below the panel");
    app.keys("escape");
    assert_eq!(details(&app), (false, false));
    app.click(INFO.0, INFO.1);
    app.click(300.0, 400.0);
    assert_eq!(details(&app), (false, false), "a click beside it closes it");
    app.click(INFO.0, INFO.1);
    let workspace = app.workspace().unwrap();
    app.cx.update(|_, cx| workspace.update(cx, |view, cx| view.open_page(Page::Contacts, cx)));
    app.cx.run_until_parked();
    assert_eq!(details(&app), (true, false), "a page without it is not kept");
    app.keys(PAGE_KEYS[0]);
    assert_eq!(app.page(), Page::Messages);
}

#[gpui::test]
fn the_details_beside_the_chat_are_remembered(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 10, cx);
    resize(&mut app, 1400.0);
    let saved = |app: &App| {
        let settings = app.read(|view, cx| serde_json::to_value(view.settings().read(cx)).unwrap());
        settings["info_drawer_open"].as_bool().unwrap()
    };
    let before = details(&app).0;
    let workspace = app.workspace().unwrap();
    for open in [!before, before, true] {
        app.cx.update(|_, cx| workspace.update(cx, |view, cx| view.show_info(open, cx)));
        app.cx.run_until_parked();
        assert_eq!((details(&app), saved(&app)), ((open, false), open));
    }
    resize(&mut app, 1000.0);
    assert_eq!((details(&app), saved(&app)), ((false, false), true), "it does not cover the chat by itself");
    resize(&mut app, 1400.0);
    assert_eq!(details(&app), (true, false));
}

/// Right-click the first thing called `name` in the panel, and take the way to its message.
fn go_to_message_of(app: &mut App, name: &'static str) {
    let place = app.cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not listed")).center();
    app.right_click(place.x.into(), place.y.into());
    app.press("Đi đến tin nhắn");
    app.settle();
}

#[gpui::test]
fn what_was_shared_leads_to_its_message(cx: &mut TestAppContext) {
    let shared = |number: i64, kind: &str, title: &str, url: &str| ChatMessage {
        link_src: (!kind.is_empty()).then(|| kind.to_owned()),
        link_title: Some(title.into()),
        link_url: Some(url.into()),
        text: if kind == "Hình ảnh Zalo" { "[Hình ảnh]".into() } else { format!("[Tập tin] {title}") },
        ..message(number)
    };
    let GuiEvent::StoredListLoaded(mut stored) = list(UIN) else { unreachable!() };
    let mut messages: Vec<_> = (0..80).map(message).collect();
    messages[3] = shared(3, "Hình ảnh Zalo", "Ảnh lớp", "https://f1.zdn.vn/a.jpg");
    messages[5] = shared(5, "Tập tin Zalo", "Bảng.xlsx", "https://f1.zdn.vn/file");
    messages[7].text = "xem https://example.com/a nhé".into();
    stored.threads[0].messages = messages;
    let mut app = open(Some(account(UIN)), AppSettings::default(), cx);
    app.send(GuiEvent::StoredListLoaded(stored));
    app.cx.simulate_resize(gpui::size(px(1400.0), px(1500.0)));
    let workspace = app.workspace().unwrap();
    app.cx.update(|_, cx| workspace.update(cx, |view, cx| view.show_info(true, cx)));
    app.settle();
    for name in ["Xem ảnh phóng to", "Tải tập tin: Bảng.xlsx", "https://example.com/a"] {
        assert_eq!(app.reading().0, 0.0, "at the newest message");
        go_to_message_of(&mut app, name);
        assert!(app.reading().0 > 1000.0, "{name} is far above: {:?}", app.reading());
        assert_eq!(app.top(), None, "{name} itself is not opened");
        app.keys(NEXT_THREAD_KEYS);
        app.keys(PREVIOUS_THREAD_KEYS);
        app.settle();
    }

    // Over a narrow conversation the panel makes way for the message.
    resize(&mut app, 1000.0);
    app.click(INFO.0, INFO.1);
    app.settle();
    assert_eq!(details(&app), (true, true));
    app.cx.update(|_, cx| workspace.update(cx, |view, cx| view.show_shared_message("1003", cx)));
    app.settle();
    assert_eq!(details(&app), (false, false));
    assert!(app.reading().0 > 1000.0);
}

#[gpui::test]
fn a_conversation_is_renamed_in_its_details(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 10, cx);
    let workspace = app.workspace().unwrap();
    app.click(INFO.0, INFO.1);
    let field = app.read(|view, _| view.new_name_field().clone());
    app.cx.update(|window, cx| workspace.update(cx, |view, cx| view.toggle_renaming(window, cx)));
    app.cx.update(|window, cx| {
        assert_eq!(field.read(cx).value().as_ref(), "An");
        field.update(cx, |field, cx| {
            field.set_value("Anh An", window, cx);
            field.focus(window, cx);
        });
    });
    app.keys("enter");
    assert_eq!(app.selected(), "Anh An");
    assert_eq!(app.toasts(), ["Đã cập nhật tên hội thoại: Anh An"]);

    let refreshed = |id: &str, name: &str| {
        let mut an = thread(id, name, 400);
        an.presentation.contact_name = true;
        an.avatar = Some("https://s120-ava-talk.zadn.vn/an-0123456789ab.jpg".into());
        GuiEvent::ThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads: vec![an] }
    };
    app.send(refreshed("101", "An Zalo"));
    app.settle();
    assert_eq!(app.selected(), "Anh An", "the contact list does not take the name away");
    app.cx.update(|window, cx| workspace.update(cx, |view, cx| view.toggle_renaming(window, cx)));
    app.cx.run_until_parked();
    app.press("Dùng lại tên từ Zalo");
    assert_eq!(app.selected(), "An Zalo");
    assert!(app.toasts().contains(&"Đã dùng lại tên từ Zalo: An Zalo".to_owned()));
    app.cx.update(|window, cx| workspace.update(cx, |view, cx| view.toggle_renaming(window, cx)));
    app.cx.run_until_parked();
    assert!(app.cx.debug_bounds("Dùng lại tên từ Zalo").is_none(), "there is no other name to go back from");

    let text_box = app.read(|view, _| view.compose_field().clone());
    app.cx.update(|window, cx| text_box.update(cx, |field, cx| field.focus(window, cx)));
    app.cx.simulate_input("đang gõ");
    let listed = app.listed().len();
    app.send(refreshed("1010", "An Zalo"));
    app.settle();
    assert_eq!((app.listed().len(), app.selected()), (listed, "An Zalo".to_owned()), "An has a new id at Zalo");
    assert_eq!(app.read(|view, _| view.compose_text().to_owned()), "đang gõ");
}

#[gpui::test]
fn only_messages_with_a_star_are_shown(cx: &mut TestAppContext) {
    let GuiEvent::StoredListLoaded(mut stored) = list(UIN) else { unreachable!() };
    stored.threads[0].messages = (0..20).map(message).collect();
    stored.threads[0].messages[3].is_starred = true;
    let mut app = open(Some(account(UIN)), AppSettings::default(), cx);
    app.send(GuiEvent::StoredListLoaded(stored));
    app.settle();
    let workspace = app.workspace().unwrap();
    app.cx.update(|_, cx| workspace.update(cx, |view, cx| view.only_starred(true, cx)));
    app.cx.run_until_parked();
    assert_eq!(app.reading().1, 1);
    app.keys(NEXT_THREAD_KEYS);
    app.keys(PREVIOUS_THREAD_KEYS);
    app.settle();
    assert_eq!(app.reading().1, 20, "another conversation ends it");
}

#[gpui::test]
fn disappearing_messages_need_the_login(cx: &mut TestAppContext) {
    let app = open_with_messages(0, 10, cx);
    let workspace = app.workspace().unwrap();
    app.cx.update(|_, cx| workspace.update(cx, |view, cx| view.toggle_vanish(cx)));
    app.cx.run_until_parked();
    assert!(app.read(|view, _| view.picks_vanish()));
    app.cx.update(|_, cx| workspace.update(cx, |view, cx| view.set_vanish(86_400, cx)));
    app.cx.run_until_parked();
    assert!(!app.read(|view, _| view.picks_vanish()));
}

#[gpui::test]
fn a_history_that_no_worker_deletes_stays(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 10, cx);
    let workspace = app.workspace().unwrap();
    app.cx.update(|_, cx| workspace.update(cx, |view, cx| view.clear_history("101", cx)));
    app.settle();
    assert_eq!(app.reading().1, 10);
    assert_eq!(app.toasts(), ["Không xoá được lịch sử trò chuyện trên máy: chưa sẵn sàng lưu dữ liệu"]);
}

#[gpui::test]
fn contacts_are_sorted_narrowed_to_a_label_and_have_the_menu_of_their_conversation(cx: &mut TestAppContext) {
    let mut app = open_to_label("1000000000047", AppSettings::default(), cx);
    let listed = |app: &App| app.read(|view, _| view.listed_contacts().join(" "));
    app.click(70.0, 228.0);
    assert_eq!(listed(&app), "An Bình");
    app.press("Tên (A-Z)");
    app.press("Tên (Z-A)");
    assert_eq!(listed(&app), "Bình An");
    assert!(app.cx.debug_bounds("Tên (Z-A)  ✓").is_none(), "the menu closed");
    app.press("Tên (Z-A)");
    assert!(app.cx.debug_bounds("Tên (Z-A)  ✓").is_some());
    app.press("Tên (Z-A)");
    assert!(app.cx.debug_bounds("Tên (Z-A)  ✓").is_none(), "the button closes its menu again");

    let workspace = app.workspace().unwrap();
    app.cx.update(|_, cx| workspace.update(cx, |view, cx| view.start_managing_labels(false, cx)));
    let_store_answer(&mut app);
    app.keys("escape");
    assert_eq!(app.top(), None);
    app.press("Tuỳ chọn với An");
    assert!(app.cx.debug_bounds("Ghim hội thoại").is_some());
    app.press("Tuỳ chọn với An");
    assert!(app.cx.debug_bounds("Ghim hội thoại").is_none(), "so does the one of a contact");
    app.press("Tuỳ chọn với An");
    app.press("Phân loại");
    app.press("Gia đình");
    let_store_answer(&mut app);
    assert_eq!((app.page(), listed(&app).as_str()), (Page::Contacts, "Bình An"));
    app.press("Tất cả");
    app.press("Gia đình");
    assert_eq!(listed(&app), "An");
    app.press("Gia đình");
    app.press("Tất cả");
    assert_eq!(listed(&app), "Bình An");

    app.click(620.0, 174.0);
    app.keys("tab");
    app.keys("enter");
    assert!(app.cx.debug_bounds("Tên (A-Z)").is_some(), "a key opens the menu of the button in focus");
    assert!(app.cx.debug_bounds("Khách hàng").is_none(), "and of no other");
    app.keys("escape");

    app.press("Tuỳ chọn với Bình");
    app.press("Hẹn giờ gửi tin nhắn / Nhắc hẹn");
    assert_eq!((app.page(), app.selected()), (Page::Messages, "Bình".to_owned()));
}

#[gpui::test]
fn the_filter_of_the_contacts_keeps_the_caret_when_it_is_scrolled_away(cx: &mut TestAppContext) {
    let mut app = open(Some(account(UIN)), AppSettings::default(), cx);
    let GuiEvent::StoredListLoaded(mut stored) = list(UIN) else { unreachable!() };
    stored.threads = (0..60).map(|at| thread(&format!("1{at:02}"), &format!("An {at:02}"), at)).collect();
    app.send(GuiEvent::StoredListLoaded(stored));
    app.click(70.0, 228.0);
    app.click(620.0, 174.0);
    app.type_text("an");
    let listed = |app: &App| app.read(|view, _| view.listed_contacts().len());
    assert_eq!(listed(&app), 60);
    app.scroll_messages(-2000.0);
    app.cx.simulate_input(" 5");
    app.cx.run_until_parked();
    assert_eq!(listed(&app), 15, "it still takes what is typed: every name with a 5");
}

/// Where filled shapes of the size that `fits` are in the conversation list.
fn shapes(app: &mut App, fits: impl Fn(f32, f32) -> bool) -> Vec<(f32, f32)> {
    let quads = app.cx.update(|window, _| {
        let scale = window.scale_factor();
        let bounds = window.painted_quads().into_iter().map(move |quad| quad.bounds.map(|v| v.as_f32() / scale));
        bounds.collect::<Vec<_>>()
    });
    let fit = quads.into_iter().filter(|quad| fits(quad.size.width, quad.size.height));
    let mut places: Vec<_> = fit.map(|quad| (quad.origin.x, quad.origin.y)).collect();
    places.retain(|(x, _)| (200.0..570.0).contains(x));
    places.dedup();
    places
}

/// Fill of the open conversation, and the one of the open filter.
const ROW: fn(f32, f32) -> bool = |width, height| width > 200.0 && (50.0..90.0).contains(&height);
const TAB: fn(f32, f32) -> bool = |width, height| width > 15.0 && width < 120.0 && (25.5..26.5).contains(&height);

/// Draw the next frame, `ms` later. Returns whether one was asked for.
fn frame(app: &mut App, ms: u64) -> bool {
    app.cx.executor().advance_clock(std::time::Duration::from_millis(ms));
    let asked = app.cx.update(|window, cx| window.simulate_next_frame(cx));
    app.cx.run_until_parked();
    asked > 0
}

/// Run `act` and return the shapes right after it, in the middle of the motion and at its end.
/// The motion must end by itself.
fn motion_of(
    app: &mut App,
    fits: impl Fn(f32, f32) -> bool + Copy,
    act: impl FnOnce(&mut App),
) -> [Vec<(f32, f32)>; 3] {
    app.settle();
    assert!(!frame(app, 16), "nothing moves before");
    act(app);
    let first = shapes(app, fits);
    frame(app, 40);
    let middle = shapes(app, fits);
    app.settle();
    assert!(!frame(app, 16), "it ended and asks for no more frames");
    [first, middle, shapes(app, fits)]
}

#[gpui::test]
fn the_fill_of_the_open_conversation_moves_to_the_next_row_and_stops(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.settle();
    let old = shapes(&mut app, ROW);
    let [first, middle, last] = motion_of(&mut app, ROW, |app| app.keys(NEXT_THREAD_KEYS));
    assert!(old.len() == 1 && last.len() == 1 && last[0].1 > old[0].1, "{old:?} {last:?}");
    assert!((first[0].1 - old[0].1).abs() < 1.0, "it starts at the old row: {first:?}");
    assert!(middle[0].1 > old[0].1 && middle[0].1 < last[0].1, "{middle:?}");
}

#[gpui::test]
fn the_fill_of_the_open_filter_slides(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.settle();
    let old = shapes(&mut app, TAB);
    let [first, middle, last] = motion_of(&mut app, TAB, |app| app.press("Nhóm"));
    let new = *last.iter().find(|place| !old.contains(place)).expect("behind another filter");
    let from = *old.iter().find(|place| !last.contains(place)).expect("no longer there");
    assert!(first.iter().any(|place| (place.0 - from.0).abs() < 1.0), "{first:?}");
    assert!(middle.iter().any(|place| place.0 > from.0 + 1.0 && place.0 < new.0 - 1.0), "{middle:?}");
}

#[gpui::test]
fn nothing_slides_with_animations_off(cx: &mut TestAppContext) {
    let mut app = open_with_list(settings(serde_json::json!({ "animations_enabled": false })), cx);
    let [first, _, last] = motion_of(&mut app, ROW, |app| app.keys(NEXT_THREAD_KEYS));
    assert!(first == last && last.len() == 1, "{first:?} {last:?}");
    let [first, _, last] = motion_of(&mut app, TAB, |app| app.press("Nhóm"));
    assert!(first == last && !last.is_empty(), "{first:?} {last:?}");
}

#[gpui::test]
fn the_quick_switcher_grows_into_place(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    let widths = |app: &mut App| -> Vec<f32> {
        app.cx.update(|window, _| {
            let quads = window.painted_quads().into_iter().map(|quad| quad.bounds.size.width.as_f32());
            quads.map(|width| width / window.scale_factor()).filter(|width| (402.0..421.0).contains(width)).collect()
        })
    };
    app.settle();
    let page = widths(&mut app);
    let widest = |app: &mut App| {
        let of_page = |width: &f32| page.iter().any(|other| (other - width).abs() < 0.1);
        widths(app).into_iter().filter(|width| !of_page(width)).fold(0.0, f32::max)
    };
    app.keys(QUICK_SWITCH_KEYS);
    frame(&mut app, 16);
    let first = widest(&mut app);
    app.settle();
    let last = widest(&mut app);
    assert!(first > 403.0 && first < 412.0 && (last - 420.0).abs() < 1.0, "{first} {last}");
    assert!(!frame(&mut app, 16));
}

#[gpui::test]
fn a_reaction_that_arrives_swells_and_stops(cx: &mut TestAppContext) {
    let mut app = open_with_messages(0, 6, cx);
    assert!(!frame(&mut app, 16));
    app.send(GuiEvent::ReactionEventsReceived(vec![ReactionEvent {
        message_id: "1004".into(),
        thread_id: "101".into(),
        sender_id: "101".into(),
        event_id: "r1".into(),
        r_type: 5,
        emoji: "❤️".into(),
        ts: unix_now() * 1000,
        ..ReactionEvent::default()
    }]));
    assert!(frame(&mut app, 40), "it swells");
    app.settle();
    assert!(!frame(&mut app, 16), "and stops");
}

#[gpui::test]
fn the_knob_of_a_switch_slides_and_stops(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.click(24.0, 680.0);
    app.settle();
    let knobs = |app: &mut App| {
        app.cx.update(|window, _| {
            let scale = window.scale_factor();
            let bounds = window.painted_quads().into_iter().map(|quad| quad.bounds.map(|v| v.as_f32() / scale));
            let round = bounds.filter(|quad| quad.size.width == 14.0 && quad.size.height == 14.0);
            round.map(|quad| quad.origin.x).collect::<Vec<_>>()
        })
    };
    app.scroll_settings_to(CLOSE_TO_TRAY);
    let on = knobs(&mut app);
    app.press(CLOSE_TO_TRAY);
    assert_eq!(knobs(&mut app), on, "it starts where it was");
    assert!(frame(&mut app, 40));
    let way = |now: Vec<f32>| on.iter().zip(now).map(|(from, to)| from - to).fold(0.0, f32::max);
    let middle = way(knobs(&mut app));
    assert!(middle > 1.0 && middle < 16.0, "{middle}");
    app.settle();
    assert_eq!(way(knobs(&mut app)), 16.0);
    assert!(!frame(&mut app, 16));
}

#[gpui::test]
fn the_filter_of_labels_is_as_wide_as_its_text(cx: &mut TestAppContext) {
    let mut app = open_with_list(AppSettings::default(), cx);
    app.settle();
    let text = app.cx.update(|window, cx| {
        let mut run = window.text_style().to_run("Phân loại".len());
        run.font.family = gpui_component::Theme::global(cx).font_family.clone();
        window.text_system().shape_line("Phân loại".into(), px(13.5), &[run], None).width
    });
    let width = app.cx.debug_bounds("Phân loại: Phân loại").expect("drawn").size.width;
    assert!(width >= text + px(42.0), "{width} for a text of {text}");
}

/// Everybody who writes can be reached from their name and from their picture.
#[gpui::test]
fn the_name_and_the_picture_of_a_sender_open_the_same_person(cx: &mut TestAppContext) {
    let known = ChatMessage { stored_sender_id: Some("901".into()), ..from_an(0, "trước") };
    let other = ChatMessage { sender: "Bình".into(), stored_sender_id: Some("902".into()), ..from_an(3, "nhé") };
    let nobody = ChatMessage { sender: "Hoa".into(), ..from_an(1, "ơi") };
    // An's message was stored without the account of its sender, but an earlier one was not.
    let app = open_group_with(vec![known, nobody, other, from_an(6, "tiếp")], cx);
    let mut uid = |place: &'static str| {
        let at = app.cx.debug_bounds(place).unwrap_or_else(|| panic!("{place} is not drawn")).center();
        app.cx.simulate_click(at, Modifiers::default());
        app.cx.run_until_parked();
        let sheet = app.cx.read(|cx| app.shell.read(cx).about_message::<ProfileWindow>()).expect("a sheet opens");
        let uid = sheet.read_with(app.cx, |sheet, _| sheet.sheet().uid.clone());
        app.cx.simulate_keystrokes("escape");
        app.cx.run_until_parked();
        uid
    };
    assert_eq!(uid("Xem thông tin Lê An"), "901", "not only the first name on screen answers");
    assert_eq!(uid("Ảnh của Lê An"), "901");
    assert_eq!(uid("Xem thông tin Bình"), "902");
    assert_eq!(uid("Ảnh của Bình"), "902");
    assert_eq!(uid("Xem thông tin Hoa"), "", "nothing tells who that is");
}
