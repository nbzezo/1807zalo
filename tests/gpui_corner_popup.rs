//! The window in the corner of the screen for new messages in the GPUI frontend: when it opens,
//! what it tells and what its buttons do. The accounts are made up, the data is in a temporary
//! folder and the worker is only the receiving end of a channel.
#![cfg(feature = "gpui-tests")]

use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use gpui::{
    point, px, AnyWindowHandle, AppContext, Entity, Modifiers, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext,
};
use gpui_component::Root;
use serde_json::json;
use tokio::sync::mpsc::UnboundedReceiver;
use zalo_rust::account_manager::{account_epoch, AccountStamp};
use zalo_rust::app_core::events::{GuiEvent, GuiTx};
use zalo_rust::app_core::model::lock::LockModel;
use zalo_rust::app_core::model::stored_list::{Account, StoredList};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::{WorkerCmd, WORKER_TX};
use zalo_rust::app_lock::{create_hidden_pin_digest, AppLockConfig, PasscodeMode};
use zalo_rust::background_accounts::{BackgroundActivity, BackgroundBanner};
use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::gpui_ui::bridge::event_channel;
use zalo_rust::gpui_ui::shell::{Shell, Start};
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::gpui_ui::views::settings::SettingsEvent;
use zalo_rust::gpui_ui::views::workspace::Workspace;
use zalo_rust::login::unix_now;
use zalo_rust::note_reminder_work::{ReminderJob, ReminderPreview, ReminderReply, ReminderWork};
use zalo_rust::note_reminders::{NoteReminderClaim, ReminderTarget};
use zalo_rust::reactions::ReactionEvent;
use zalo_rust::ui_core::corner_popup::{CLOSE_HINT, REPLY_NAME};
use zalo_rust::ui_core::popup_state::IncomingPopupState;
use zalo_rust::unread::ReadPoint;

const UIN: &str = "1000000000001";
const OPEN: &str = "popup-open";

/// The commands of one test at a time, as the program has a single worker.
fn worker() -> MutexGuard<'static, UnboundedReceiver<WorkerCmd>> {
    static COMMANDS: OnceLock<Mutex<UnboundedReceiver<WorkerCmd>>> = OnceLock::new();
    let commands = COMMANDS.get_or_init(|| {
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        std::env::set_current_dir(dir.path()).unwrap();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        assert!(WORKER_TX.set(tx).is_ok());
        Mutex::new(rx)
    });
    let mut commands = commands.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    while commands.try_recv().is_ok() {}
    commands
}

fn message(id: &str, sender: &str, text: &str) -> ChatMessage {
    ChatMessage {
        id: id.into(),
        client_message_id: format!("5{id}"),
        sender: sender.into(),
        text: text.into(),
        ts: unix_now() * 1000,
        ..ChatMessage::default()
    }
}

fn old(id: &str, sender: &str) -> ChatMessage {
    ChatMessage { ts: (unix_now() - 3600) * 1000, ..message(id, sender, "Chào") }
}

/// A conversation read up to the first of its messages.
fn thread(id: &str, name: &str, is_group: bool, messages: Vec<ChatMessage>) -> Thread {
    let mut thread = Thread { id: id.into(), name: name.into(), is_group, messages, ..Thread::default() };
    thread.presentation.is_friend = Some(true);
    thread.unread.last_seen_id = Some(format!("{id}0"));
    thread
}

struct Screen<'a> {
    shell: Entity<Shell>,
    events: GuiTx,
    cx: &'a mut VisualTestContext,
}

fn settings(change: serde_json::Value) -> AppSettings {
    serde_json::from_value(change).unwrap()
}

fn pin_lock(hides: bool) -> AppLockConfig {
    AppLockConfig {
        idle_timeout_secs: 0,
        hide_notifications_when_locked: hides,
        ..AppLockConfig::create_enabled(PasscodeMode::Pin4, "2580").unwrap()
    }
}

/// The app without anybody signed in, or on the conversation with An. Bình and a group wrote nothing new.
fn open(signed_in: bool, settings: AppSettings, lock: AppLockConfig, cx: &mut TestAppContext) -> Screen<'_> {
    cx.update(|cx| zalo_rust::gpui_ui::init(Palette::built_in(true), "", cx).unwrap());
    let (events, source) = event_channel();
    let account = Account { uin: UIN.into(), name: "Người dùng thử".into(), ..Account::default() };
    let start = Start {
        settings,
        account: signed_in.then(|| account.clone()),
        expired: None,
        lock: LockModel::new(lock, false, false, unix_now()),
        has_accounts: true,
    };
    let mut shell = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(start, source, window, cx));
        shell = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(gpui::size(px(1020.0), px(700.0)));
    let shell = shell.unwrap();
    let corner = shell.read_with(cx, |shell, _| shell.corner_popup().clone());
    corner.update(cx, |corner, _| corner.enable());
    let mut screen = Screen { shell, events, cx };
    if signed_in {
        let threads = vec![
            thread("101", "An", false, vec![message("1010", "An", "Chào")]),
            thread("102", "Bình", false, vec![old("1020", "Bình")]),
            thread("103", "Nhóm lớp", true, vec![old("1030", "Chi")]),
        ];
        let list = StoredList {
            account,
            epoch: account_epoch(),
            threads,
            labels: Some(Default::default()),
            ..Default::default()
        };
        screen.event(GuiEvent::StoredListLoaded(Box::new(list)));
        assert_eq!(screen.selected().as_deref(), Some("An"));
    }
    screen
}

impl Screen<'_> {
    fn settle(&mut self) {
        for _ in 0..4 {
            self.cx.run_until_parked();
            self.cx.executor().advance_clock(Duration::from_millis(1));
        }
        self.cx.run_until_parked();
    }

    fn event(&mut self, event: GuiEvent) {
        assert!(self.events.send(event).is_ok());
        self.settle();
    }

    /// `sender` writes in a conversation while the app is online.
    fn writes(&mut self, thread_id: &str, id: &str, sender: &str, text: &str) {
        let (name, is_group) = match thread_id {
            "101" => ("An", false),
            "102" => ("Bình", false),
            _ => ("Nhóm lớp", true),
        };
        let mut update = thread(thread_id, name, is_group, vec![message(id, sender, text)]);
        update.unread.last_seen_id = None;
        self.event(GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads: vec![update] });
    }

    fn other_account_writes(&mut self, incoming: usize) {
        let banner = BackgroundBanner {
            thread_id: "202".into(),
            title: "Dũng".into(),
            body: "Mai họp nhé".into(),
            hidden: false,
        };
        self.event(GuiEvent::BackgroundAccountActivity(BackgroundActivity {
            uin: "2000000000002".into(),
            account_name: "Tài khoản hai".into(),
            banners: vec![banner],
            incoming,
        }));
    }

    fn pass(&mut self, ms: u64) {
        for _ in 0..ms / 50 {
            self.cx.executor().advance_clock(Duration::from_millis(50));
            self.cx.run_until_parked();
        }
    }

    fn popup(&self) -> Option<IncomingPopupState> {
        self.cx.read(|cx| self.shell.read(cx).corner_popup().read(cx).popup().cloned())
    }

    fn window(&self) -> Option<AnyWindowHandle> {
        self.cx.read(|cx| self.shell.read(cx).corner_popup().read(cx).window())
    }

    /// The window of the popup, drawn as it is now.
    fn card(&mut self) -> VisualTestContext {
        let window = self.window().expect("a window of its own");
        let mut card = VisualTestContext::from_window(window, self.cx);
        card.update(|window, _| window.refresh());
        card.run_until_parked();
        // The window of a test takes a new size without telling, unlike a real one.
        let size = card.update(|window, _| window.bounds().size);
        card.simulate_resize(size);
        card.run_until_parked();
        card
    }

    fn shows(&mut self, name: &'static str) -> bool {
        self.card().debug_bounds(name).is_some()
    }

    fn click(&mut self, name: &'static str) {
        let mut card = self.card();
        let place = card.debug_bounds(name).unwrap_or_else(|| panic!("no {name}")).center();
        card.simulate_click(place, Modifiers::none());
        self.settle();
    }

    fn lock(&mut self) {
        std::fs::write("session.json", "{}").unwrap();
        self.cx.simulate_keystrokes("secondary-l");
        self.settle();
        std::fs::remove_file("session.json").unwrap();
    }

    fn is_locked(&self) -> bool {
        self.cx.read(|cx| self.shell.read(cx).lock().read(cx).model().locked)
    }

    fn typed(&mut self, text: &str) {
        self.card().simulate_input(text);
        self.settle();
    }

    fn keys(&mut self, keys: &str) {
        self.card().simulate_keystrokes(keys);
        self.settle();
    }

    fn height(&mut self) -> f32 {
        self.card().update(|window, _| window.bounds().size.height.as_f32())
    }

    fn workspace(&self) -> Entity<Workspace> {
        self.cx.read(|cx| self.shell.read(cx).workspace().unwrap().clone())
    }

    fn selected(&self) -> Option<String> {
        self.cx.read(|cx| self.shell.read(cx).workspace()?.read(cx).selected().map(str::to_owned))
    }

    fn unread(&self) -> usize {
        self.cx.read(|cx| self.workspace().read(cx).unread())
    }

    fn toasts(&self) -> Vec<String> {
        self.cx.read(|cx| {
            let toasts = self.shell.read(cx).toasts().read(cx);
            toasts.texts().map(str::to_owned).collect()
        })
    }
}

fn sent(commands: &mut UnboundedReceiver<WorkerCmd>) -> Vec<(String, String, bool)> {
    let texts = std::iter::from_fn(|| commands.try_recv().ok()).filter_map(|command| match command {
        WorkerCmd::SendMessage { origin, to_id, text, is_group, client_id, .. } => {
            assert_eq!(origin, AccountStamp::new(UIN.to_owned(), account_epoch()));
            assert!(client_id.is_some(), "so that the answer finds the message that is shown already");
            Some((to_id, text, is_group))
        }
        _ => None,
    });
    texts.collect()
}

#[gpui::test]
fn a_message_elsewhere_opens_a_window_that_goes_by_itself(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open(true, AppSettings::default(), AppLockConfig::default(), cx);
    screen.writes("101", "1011", "An", "Đang đọc đây");
    assert!(screen.window().is_none(), "the open conversation is in front of the user");
    screen.writes("102", "1021", "Bình", "Mai họp lúc 9 giờ");
    let popup = screen.popup().unwrap();
    assert_eq!((popup.title.as_str(), popup.text.as_str()), ("Bình", "Mai họp lúc 9 giờ"));
    assert!(screen.window().is_some());
    for name in [OPEN, CLOSE_HINT, REPLY_NAME, "Mở chat"] {
        assert!(screen.shows(name), "{name}");
    }
    screen.pass(6000);
    assert!(screen.window().is_some());
    screen.pass(1000);
    assert!(screen.window().is_none() && screen.popup().is_none());
    assert_eq!(screen.unread(), 1, "not read, only told");
}

#[gpui::test]
fn what_is_read_on_another_device_leaves_the_corner(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open(true, AppSettings::default(), AppLockConfig::default(), cx);
    let read = |uin: &str, message_id: &str| GuiEvent::ReadElsewhere {
        origin: AccountStamp::new(uin.to_owned(), account_epoch()),
        points: vec![ReadPoint { thread_id: "102".into(), is_group: false, message_id: message_id.into() }],
    };
    screen.writes("102", "1021", "Bình", "Mai họp lúc 9 giờ");
    screen.writes("102", "1022", "Bình", "Ở phòng 3");
    screen.event(read("2000000000002", "1022"));
    assert_eq!(screen.unread(), 2, "another account read its own messages");
    screen.event(read(UIN, "1021"));
    assert_eq!(screen.unread(), 1);
    assert!(screen.window().is_some(), "one is still new");
    screen.event(read(UIN, "1022"));
    assert_eq!(screen.unread(), 0);
    assert!(screen.window().is_none() && screen.popup().is_none());

    screen.writes("102", "1023", "Bình", "Nhớ mang loa");
    screen.click(REPLY_NAME);
    screen.typed("Đợi chút");
    screen.event(read(UIN, "1023"));
    assert_eq!(screen.unread(), 0);
    assert_eq!(screen.popup().unwrap().reply_draft, "Đợi chút", "an answer being typed stays");
}

#[gpui::test]
fn an_answer_is_sent_like_any_message_and_its_chat_is_read(cx: &mut TestAppContext) {
    let mut commands = worker();
    let mut screen = open(true, AppSettings::default(), AppLockConfig::default(), cx);
    screen.writes("103", "1031", "Chi", "Ai mang loa?");
    assert_eq!(screen.popup().unwrap().sender, "Chi");
    screen.click(REPLY_NAME);
    screen.pass(50);
    assert!(screen.popup().unwrap().reply_focused);
    screen.typed("  Mình mang ");
    assert!(screen.shows("Gửi") && !screen.shows("Mở chat"));
    screen.pass(8000);
    assert!(screen.window().is_some(), "it stays while an answer is typed");
    screen.keys("enter");
    assert_eq!(sent(&mut commands), [("103".to_owned(), "Mình mang".to_owned(), true)]);
    assert!(screen.window().is_none());
    assert_eq!((screen.unread(), screen.selected().as_deref()), (0, Some("An")));
    assert!(screen.toasts().iter().any(|text| text.ends_with("Đã gửi trả lời nhanh")));
    let thread = screen.cx.read(|cx| screen.workspace().read(cx).thread("103").cloned()).unwrap();
    let last = thread.messages.last().unwrap();
    assert!(last.is_outgoing && last.text == "Mình mang" && last.ts > 1_000_000_000_000, "shown at once");
    assert_eq!(thread.unread.last_seen_id.as_deref(), Some("1031"), "and still read after the next start");
}

#[gpui::test]
fn a_half_written_answer_is_never_lost_nor_sent_to_somebody_else(cx: &mut TestAppContext) {
    let mut commands = worker();
    let mut screen = open(true, AppSettings::default(), AppLockConfig::default(), cx);
    screen.writes("102", "1021", "Bình", "Đi ăn không?");
    let low = screen.height();
    screen.click(REPLY_NAME);
    screen.typed("Đợi chút");
    screen.writes("103", "1031", "Chi", "Họp nhé");
    assert_eq!(screen.popup().unwrap().title, "Bình");
    assert!(screen.height() > low, "a line tells what waits");
    screen.click("Chi vừa nhắn trong Nhóm lớp. Xem");
    assert_eq!(screen.popup().unwrap().title, "Nhóm lớp");
    screen.keys("x");
    assert_eq!(screen.popup().unwrap().reply_draft, "", "the box lost the focus with its conversation");
    screen.click("Đang trả lời dở Bình. Quay lại");
    assert_eq!(screen.popup().unwrap().reply_draft, "Đợi chút");
    screen.click("Gửi");
    assert_eq!(sent(&mut commands), [("102".to_owned(), "Đợi chút".to_owned(), false)]);
}

#[gpui::test]
fn the_card_opens_its_conversation_from_any_page(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open(true, AppSettings::default(), AppLockConfig::default(), cx);
    screen.cx.simulate_keystrokes("secondary-3");
    screen.settle();
    screen.writes("102", "1021", "Bình", "Đi ăn không?");
    let mut card = screen.card();
    let edge = card.debug_bounds(OPEN).unwrap();
    card.simulate_click(edge.origin + point(px(4.0), px(4.0)), Modifiers::none());
    screen.settle();
    assert_eq!(screen.selected().as_deref(), Some("Bình"));
    assert_eq!(screen.cx.read(|cx| screen.workspace().read(cx).page()), zalo_rust::ui_core::navigation::Page::Messages);
    assert!(screen.window().is_none());
    assert_eq!(screen.unread(), 0);
}

#[gpui::test]
fn a_long_message_is_read_in_place(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open(true, AppSettings::default(), AppLockConfig::default(), cx);
    screen.writes("102", "1021", "Bình", &"Nội dung cuộc họp ngày mai\n".repeat(12));
    let low = screen.height();
    screen.click("Xem thêm");
    let high = screen.height();
    assert!(high > low + 100.0 && high < 360.0, "{low} {high}");
    screen.pass(8000);
    assert!(screen.window().is_some() && !screen.shows(OPEN), "it stays, and a click on it opens nothing");
    let mut card = screen.card();
    let position = card.debug_bounds("popup-text").unwrap().center();
    let delta = ScrollDelta::Pixels(point(px(0.0), px(-900.0)));
    card.simulate_event(ScrollEvent { position, delta, ..Default::default() });
    screen.click("Thu gọn");
    assert_eq!(screen.height(), low);
    screen.keys("escape");
    assert!(screen.window().is_none());
}

/// The word after the message stands right behind it, and never outside the text.
#[gpui::test]
fn the_rest_of_a_message_is_offered_at_its_end(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open(true, AppSettings::default(), AppLockConfig::default(), cx);
    let words = "Tàu chạy lúc tám giờ nên có mặt trước nửa tiếng ";
    for (index, text) in [words.repeat(4), "a".repeat(400), "👨‍👩‍👧 đi chơi ".repeat(30)].iter().enumerate()
    {
        screen.writes("103", &format!("104{index}"), "Chi", text);
        for name in ["Xem thêm", "Thu gọn"] {
            let mut card = screen.card();
            let (text, word) = (card.debug_bounds("popup-text").unwrap(), card.debug_bounds(name).unwrap());
            assert!(word.left() >= text.left() && word.right() <= text.right(), "{index} {name} {word:?} in {text:?}");
            if name == "Xem thêm" {
                assert_eq!((word.bottom(), text.size.height), (text.bottom(), px(60.0)), "{index} {name}");
                screen.click(name);
            }
        }
        screen.keys("escape");
    }
    screen.writes("103", "1050", "Chi", "Ngắn thôi");
    assert!(!screen.shows("Xem thêm"));
}

#[gpui::test]
fn a_hidden_conversation_is_not_named_and_asks_for_its_pin(cx: &mut TestAppContext) {
    let _commands = worker();
    let (salt, hash) = create_hidden_pin_digest("1357").unwrap();
    let hidden = settings(json!({
        "hidden_threads": ["102"], "hidden_chat_pin_enabled": true,
        "hidden_chat_pin_salt": salt, "hidden_chat_pin_hash": hash,
    }));
    let mut screen = open(true, hidden, AppLockConfig::default(), cx);
    screen.writes("102", "1021", "Bình", "Chuyện riêng");
    let popup = screen.popup().unwrap();
    assert!(popup.private && popup.avatar_url.is_none());
    assert_eq!((popup.title.as_str(), popup.text.as_str()), ("1807zalo", "Bạn có 1 tin nhắn mới"));
    screen.click("Mở chat");
    assert!(screen.shell.read_with(screen.cx, |shell, _| shell.hidden_pin().is_some()));
    assert_eq!((screen.selected().as_deref(), screen.unread()), (Some("An"), 1));
    let view = screen.workspace();
    view.update(screen.cx, |view, cx| view.unlock_thread("102".into(), cx));
    view.update(screen.cx, |view, cx| view.open_by_id("101", cx));
    screen.settle();
    screen.writes("102", "1022", "Bình", "Chuyện riêng nữa");
    assert_eq!(screen.popup().unwrap().title, "Bình", "its PIN was given");
    screen.click(REPLY_NAME);
    view.update(screen.cx, |view, cx| view.lock_hidden(cx));
    screen.pass(100);
    let popup = screen.popup().unwrap();
    assert!(popup.private && !format!("{popup:?}").contains("riêng"), "locked again while it was shown: {popup:?}");
}

#[gpui::test]
fn a_locked_app_tells_nothing_and_offers_nothing(cx: &mut TestAppContext) {
    let mut commands = worker();
    let mut screen = open(true, AppSettings::default(), pin_lock(true), cx);
    screen.writes("102", "1021", "Bình", "Đi ăn không?");
    assert_eq!(screen.popup().unwrap().title, "Bình");
    screen.lock();
    assert!(screen.popup().is_none() && screen.window().is_none(), "what was shown goes when the app is locked");
    screen.writes("102", "1022", "Bình", "Bí mật");
    let popup = screen.popup().unwrap();
    assert!(popup.private && !format!("{popup:?}").contains("Bí mật") && popup.title == "1807zalo");
    for name in [OPEN, REPLY_NAME, "Mở chat"] {
        assert!(!screen.shows(name), "{name}");
    }
    screen.click(CLOSE_HINT);
    assert!(screen.window().is_none());
    assert!(sent(&mut commands).is_empty());
}

#[gpui::test]
fn a_screen_reader_hears_what_the_popup_may_show(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open(true, AppSettings::default(), pin_lock(true), cx);
    let said = |screen: &mut Screen<'_>| {
        screen.shell.read_with(screen.cx, |shell, cx| shell.corner_popup().read(cx).announcement(cx))
    };
    assert_eq!(said(&mut screen), "", "nothing to tell");
    screen.writes("102", "1021", "Bình", "Đi ăn\n\nkhông?");
    let told = said(&mut screen);
    assert!(
        told.starts_with("Tin nhắn mới từ ") && told.contains("Bình") && told.ends_with(": Đi ăn · không?"),
        "{told}"
    );
    screen.lock();
    screen.writes("102", "1022", "Bình", "Bí mật");
    assert_eq!(said(&mut screen), "Tin nhắn mới");
}

#[gpui::test]
fn typing_in_the_popup_keeps_the_app_from_locking_by_itself(cx: &mut TestAppContext) {
    let _commands = worker();
    let lock = AppLockConfig { idle_timeout_secs: 60, ..pin_lock(true) };
    let mut screen = open(true, AppSettings::default(), lock, cx);
    std::fs::write("session.json", "{}").unwrap();
    screen.writes("102", "1021", "Bình", "Đi ăn không?");
    screen.click(REPLY_NAME);
    for _ in 0..4 {
        screen.typed("a");
        screen.pass(30_000);
    }
    assert!(!screen.is_locked(), "two minutes of typing are no idle time");
    screen.pass(70_000);
    assert!(screen.is_locked() && screen.popup().is_none() && screen.window().is_none());
    screen.writes("103", "1031", "Chi", "Bí mật");
    assert!(!format!("{:?}", screen.popup()).contains("aaaa"), "nor is the reply shown while locked");
    screen.cx.simulate_input("2580");
    screen.settle();
    assert!(!screen.is_locked());
    let popup = screen.popup().unwrap();
    assert_eq!((popup.title.as_str(), popup.reply_draft.as_str()), ("Bình", "aaaa"));
    assert!(screen.shows("Gửi") && screen.shows("Có tin nhắn mới. Xem"));
    screen.lock();
    screen.event(GuiEvent::LoggedOut);
    screen.cx.simulate_input("2580");
    screen.settle();
    assert!(screen.popup().is_none(), "it goes with its account");
}

#[gpui::test]
fn an_answer_waits_until_the_window_is_back_and_unlocked(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open(true, AppSettings::default(), pin_lock(true), cx);
    let corner = screen.shell.read_with(screen.cx, |shell, _| shell.corner_popup().clone());
    screen.writes("102", "1021", "Bình", "Đi ăn không?");
    screen.click(REPLY_NAME);
    screen.typed("Đợi chút");
    corner.update(screen.cx, |corner, cx| corner.put_away(cx));
    screen.settle();
    assert!(screen.popup().is_none() && screen.window().is_none(), "gone with the window");
    screen.lock();
    corner.update(screen.cx, |corner, cx| corner.bring_back(cx));
    screen.settle();
    assert!(screen.popup().is_none(), "the window is back, but still locked");
    screen.cx.simulate_input("2580");
    screen.settle();
    assert_eq!(screen.popup().unwrap().reply_draft, "Đợi chút");
    assert!(screen.shows("Gửi"));
}

#[gpui::test]
fn a_locked_app_that_shows_notices_still_takes_no_answer(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open(true, AppSettings::default(), pin_lock(false), cx);
    screen.lock();
    screen.writes("102", "1021", "Bình", "Đi ăn không?");
    assert_eq!(screen.popup().unwrap().title, "Bình");
    assert!(!screen.shows(REPLY_NAME) && !screen.shows(OPEN));
}

#[gpui::test]
fn another_account_is_told_about_without_an_answer_box(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open(true, AppSettings::default(), AppLockConfig::default(), cx);
    screen.other_account_writes(3);
    let popup = screen.popup().unwrap();
    assert_eq!((popup.title.as_str(), popup.unread_total), ("Dũng → Tài khoản hai", 3));
    assert!(!screen.shows(REPLY_NAME));
    screen.click("Mở 1807zalo");
    assert!(screen.window().is_none());
    assert_eq!(screen.selected().as_deref(), Some("An"));
}

#[gpui::test]
fn another_account_is_told_about_on_the_login_screen(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open(false, AppSettings::default(), AppLockConfig::default(), cx);
    screen.other_account_writes(1);
    assert_eq!(screen.popup().unwrap().title, "Dũng → Tài khoản hai");
    screen.click("Mở 1807zalo");
    assert!(screen.window().is_none());
}

#[gpui::test]
fn the_simple_notice_only_counts(cx: &mut TestAppContext) {
    let _commands = worker();
    let simple = settings(json!({ "tray_bubble_mode": "simple" }));
    let mut screen = open(true, simple, AppLockConfig::default(), cx);
    screen.writes("103", "1031", "Chi", "Ai mang loa?");
    screen.writes("102", "1021", "Bình", "Đi ăn không?");
    let popup = screen.popup().unwrap();
    assert_eq!((popup.title.as_str(), popup.text.contains("ăn")), ("1807zalo", false));
    let count = screen.cx.read(|cx| screen.shell.read(cx).corner_popup().read(cx).count_text(cx));
    assert_eq!(count, "Có 2 tin nhắn mới");
    assert_eq!(screen.height(), 44.0);
    screen.pass(4000);
    assert!(screen.window().is_some());
    screen.pass(1500);
    assert!(screen.window().is_none());
    screen.writes("102", "1022", "Bình", "Này");
    screen.click(OPEN);
    assert_eq!(screen.selected().as_deref(), Some("Bình"));
}

#[gpui::test]
fn no_window_comes_when_the_user_wants_none(cx: &mut TestAppContext) {
    let _commands = worker();
    for off in [json!({ "tray_bubble_mode": "off" }), json!({ "enable_notifications": false })] {
        let mut cx = cx.clone();
        let mut screen = open(true, settings(off), AppLockConfig::default(), &mut cx);
        screen.writes("102", "1021", "Bình", "Đi ăn không?");
        screen.other_account_writes(1);
        assert!(screen.popup().is_none() && screen.window().is_none());
        assert_eq!(screen.unread(), 1);
    }
}

#[gpui::test]
fn a_shown_popup_goes_when_the_user_turns_them_off(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open(true, AppSettings::default(), AppLockConfig::default(), cx);
    screen.writes("102", "1021", "Bình", "Đi ăn không?");
    let choice = screen.cx.read(|cx| screen.workspace().read(cx).settings().clone());
    choice.update(screen.cx, |now, _| *now = settings(json!({ "enable_notifications": false })));
    screen.pass(100);
    assert!(screen.window().is_none());
}

#[gpui::test]
fn closing_the_window_from_outside_does_not_stop_later_ones(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open(true, AppSettings::default(), AppLockConfig::default(), cx);
    screen.writes("102", "1021", "Bình", "Đi ăn không?");
    assert!(!screen.card().simulate_close(), "the popup closes itself");
    screen.settle();
    assert!(screen.window().is_none() && screen.popup().is_none());
    screen.writes("102", "1022", "Bình", "Này");
    let window = screen.window().unwrap();
    window.update(screen.cx, |_, window, _| window.remove_window()).unwrap();
    screen.settle();
    assert!(screen.window().is_none() && screen.popup().is_none());
    screen.writes("102", "1023", "Bình", "Trả lời đi");
    assert!(screen.shows("Mở chat"));
}

#[gpui::test]
fn a_reaction_is_told_about_and_opens_its_conversation(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open(true, AppSettings::default(), AppLockConfig::default(), cx);
    let mut mine = message("1025", "Tôi", "Mai gặp nhé");
    mine.is_outgoing = true;
    let mut update = thread("102", "Bình", false, vec![mine]);
    update.unread.last_seen_id = None;
    screen.event(GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads: vec![update] });
    assert!(screen.popup().is_none(), "own messages are no news");
    let event = ReactionEvent {
        message_id: "1025".into(),
        thread_id: "102".into(),
        sender_id: "102".into(),
        event_id: "9001".into(),
        r_type: 5,
        emoji: "❤️".into(),
        ts: unix_now() * 1000,
        ..ReactionEvent::default()
    };
    screen.event(GuiEvent::ReactionEventsReceived(vec![event]));
    let popup = screen.popup().unwrap();
    assert!(!popup.is_message && popup.thread_id == "102" && popup.text.contains("Mai gặp nhé"), "{popup:?}");
    screen.click("Mở chat");
    assert_eq!(screen.selected().as_deref(), Some("Bình"));
}

#[gpui::test]
fn nothing_is_sent_while_another_account_is_opened(cx: &mut TestAppContext) {
    let mut commands = worker();
    let mut screen = open(true, AppSettings::default(), AppLockConfig::default(), cx);
    screen.writes("102", "1021", "Bình", "Đi ăn không?");
    screen.click(REPLY_NAME);
    screen.typed("Có");
    screen.cx.simulate_click(point(px(24.0), px(680.0)), Modifiers::none());
    screen.settle();
    let settings = screen.shell.read_with(screen.cx, |shell, _| shell.settings_window().cloned()).expect("open");
    settings.update(screen.cx, |_, cx| cx.emit(SettingsEvent::OpenAccount("2000000000002".into())));
    screen.settle();
    screen.keys("enter");
    assert!(sent(&mut commands).is_empty());
    assert_eq!(screen.popup().unwrap().reply_draft, "Có", "it can be sent when the switch did not work");
    assert!(screen.toasts().contains(&"Đang chuyển tài khoản…".to_owned()));
    screen.event(GuiEvent::LoggedOut);
    assert!(screen.window().is_none(), "what was told about the account goes with it");
}

#[gpui::test]
fn a_due_reminder_waits_for_the_window_of_a_message(cx: &mut TestAppContext) {
    let _commands = worker();
    let mut screen = open(true, AppSettings::default(), AppLockConfig::default(), cx);
    screen.writes("102", "1021", "Bình", "Đi ăn không?");
    let claim = NoteReminderClaim {
        target: ReminderTarget::Note,
        account_id: UIN.into(),
        item_id: 1,
        delivery_id: 1,
        claimed_at_ms: unix_now() * 1000,
    };
    let preview = ReminderPreview {
        claim,
        title: "Uống thuốc".into(),
        body: String::new(),
        due_at_ms: None,
        conversations: Vec::new(),
    };
    screen.event(GuiEvent::NoteReminder {
        request: ReminderWork::default().request(UIN, account_epoch()),
        job: ReminderJob::Poll,
        result: Ok(ReminderReply::Pending(vec![preview])),
    });
    let reminder = |screen: &Screen| screen.cx.read(|cx| screen.workspace().read(cx).reminder_window().is_some());
    assert!(screen.window().is_some() && !reminder(&screen), "both have the same corner");
    screen.click(CLOSE_HINT);
    assert!(screen.window().is_none() && reminder(&screen));
    screen.writes("102", "1022", "Bình", "Này");
    assert!(screen.window().is_some() && !reminder(&screen));
}
