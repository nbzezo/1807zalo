//! Login and lock screens of the GPUI window, on GPUI's test platform: no display, no network.
//! Settings and the passcode go to a temporary folder, and the only account in it is made up.
#![cfg(feature = "gpui-tests")]

use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use gpui::{AppContext, Entity, TestAppContext, VisualTestContext};
use gpui_component::Root;
use zalo_rust::account_manager::AccountStamp;
use zalo_rust::app_core::events::{GuiEvent, GuiTx, LocalHistoryRequest};
use zalo_rust::app_core::model::lock::LockModel;
use zalo_rust::app_core::model::login::QrVisualState;
use zalo_rust::app_core::model::stored_list::Account;
use zalo_rust::app_core::model::translations::Translations;
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::{is_login_command, WorkerCmd};
use zalo_rust::app_lock::{AppLockConfig, PasscodeMode};
use zalo_rust::chat::ChatMessage;
use zalo_rust::gpui_ui::bridge::event_channel;
use zalo_rust::gpui_ui::shell::{Shell, Start};
use zalo_rust::gpui_ui::shortcuts::{LOCK_KEYS, SHORTCUT_SHEET_KEYS};
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::login::unix_now;
use zalo_rust::login_error::LoginFailure;
use zalo_rust::qr::QrLogin;
use zalo_rust::ui_core::overlay::Overlay;
use zalo_rust::ui_core::toast::ToastKind;

const PIN: &str = "2580";
const UIN: &str = "1000000000001";

/// Work in a folder of our own that keeps one saved account.
fn use_temporary_data() {
    static DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_current_dir(dir.path()).unwrap();
        std::fs::create_dir_all("accounts").unwrap();
        std::fs::write(Path::new("accounts").join(format!("{UIN}.json")), b"{}").unwrap();
        dir
    });
}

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

    fn pass(&mut self, time: Duration) {
        self.cx.executor().advance_clock(time);
        self.cx.run_until_parked();
    }

    fn account(&self) -> Option<String> {
        self.cx.read(|cx| self.shell.read(cx).account(cx).map(str::to_owned))
    }

    fn is_locked(&self) -> bool {
        self.cx.read(|cx| self.shell.read(cx).lock().read(cx).model().locked)
    }

    fn lock_error(&self) -> Option<String> {
        self.cx.read(|cx| self.shell.read(cx).lock().read(cx).model().error.clone())
    }

    fn overlay(&self) -> Option<Overlay> {
        self.cx.read(|cx| self.shell.read(cx).top_overlay())
    }

    fn toasts(&self) -> Vec<String> {
        self.cx.read(|cx| self.shell.read(cx).toasts().read(cx).texts().map(str::to_owned).collect())
    }

    /// State and text of the QR code; `None` when the login screen is not shown.
    fn qr(&self) -> Option<(QrVisualState, String)> {
        self.cx.read(|cx| {
            let qr = &self.shell.read(cx).login()?.read(cx).model().qr;
            Some((qr.state, qr.status.clone()))
        })
    }
}

fn open<'a>(account: Option<&str>, lock: AppLockConfig, locked: bool, cx: &'a mut TestAppContext) -> App<'a> {
    use_temporary_data();
    cx.update(|cx| zalo_rust::gpui_ui::init(Palette::built_in(true), "", cx).unwrap());
    let (events, source) = event_channel();
    let start = Start {
        settings: AppSettings::default(),
        account: account.map(|uin| Account { uin: uin.to_owned(), ..Account::default() }),
        lock: LockModel::new(lock, locked, false, unix_now()),
        expired: None,
        has_accounts: true,
    };
    let mut shell = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(start, source, window, cx));
        shell = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.run_until_parked();
    App { shell: shell.unwrap(), events, cx }
}

fn pin_lock() -> AppLockConfig {
    AppLockConfig { idle_timeout_secs: 0, ..AppLockConfig::create_enabled(PasscodeMode::Pin4, PIN).unwrap() }
}

fn qr_ready(secs: u64) -> GuiEvent {
    let data = serde_json::json!({ "qr_cnt": "code", "chk_wait_scan": "scan", "qr_timeout": secs });
    let qr_login = QrLogin::from_data(&data).unwrap();
    GuiEvent::QrReady { qr_login, qr_image: image::RgbaImage::new(8, 8) }
}

fn login_success() -> GuiEvent {
    GuiEvent::LoginSuccess { name: "Người dùng thử".into(), uin: UIN.into(), avatar: None }
}

#[gpui::test]
fn the_code_follows_the_login_under_way(cx: &mut TestAppContext) {
    let mut app = open(None, AppLockConfig::default(), false, cx);
    app.send(qr_ready(60));
    assert_eq!(app.qr().unwrap().0, QrVisualState::Ready);
    app.send(GuiEvent::QrScanned { name: "An".into() });
    assert_eq!(app.qr().unwrap().0, QrVisualState::Scanned);
    app.send(qr_ready(60));
    app.send(GuiEvent::QrFailed("Mã QR đã hết hạn".into()));
    assert_eq!(app.qr().unwrap().0, QrVisualState::ExpiredOrFailed);
}

#[gpui::test]
fn signing_in_leaves_the_login_screen_and_turns_shortcuts_on(cx: &mut TestAppContext) {
    let mut app = open(None, AppLockConfig::default(), false, cx);
    app.cx.simulate_keystrokes(SHORTCUT_SHEET_KEYS);
    assert_eq!(app.overlay(), None, "as in egui, the sheet needs a signed-in account");
    app.send(login_success());
    assert_eq!(app.account().as_deref(), Some(UIN));
    assert!(app.qr().is_none(), "the screen, and the password in it, is gone");
    app.cx.simulate_keystrokes(SHORTCUT_SHEET_KEYS);
    assert_eq!(app.overlay(), Some(Overlay::ShortcutSheet));
}

#[gpui::test]
fn a_failed_login_is_explained_and_can_be_repeated(cx: &mut TestAppContext) {
    let mut app = open(None, AppLockConfig::default(), false, cx);
    app.send(GuiEvent::LoginFailed(LoginFailure::account_info_missing()));
    let (status, busy) = app.cx.read(|cx| {
        let model = app.shell.read(cx).login().unwrap().read(cx).model();
        (model.status.clone(), model.in_progress)
    });
    assert!(!status.is_empty());
    assert!(!busy);
}

#[gpui::test]
fn a_saved_account_that_cannot_be_opened_keeps_the_login_screen(cx: &mut TestAppContext) {
    let mut app = open(None, AppLockConfig::default(), false, cx);
    let current = AccountStamp::new(String::new(), 0);
    app.send(GuiEvent::AccountSwitchFailed { message: "Phiên đã hết hạn".into(), current });
    assert_eq!(app.toasts(), ["Phiên đã hết hạn"]);
    assert_eq!(app.qr().unwrap().0, QrVisualState::Loading, "a new code was asked for");
    assert_eq!(app.account(), None);
}

#[gpui::test]
fn only_the_right_pin_opens_the_lock(cx: &mut TestAppContext) {
    let app = open(Some(UIN), pin_lock(), true, cx);
    app.cx.simulate_keystrokes(SHORTCUT_SHEET_KEYS);
    assert_eq!(app.overlay(), None, "the lock blocks shortcuts");
    app.cx.simulate_input("12a");
    app.cx.simulate_keystrokes("enter");
    assert!(app.lock_error().is_some(), "two digits are too few");
    app.cx.simulate_input("34");
    assert!(app.is_locked());
    assert!(app.lock_error().is_some_and(|e| e.contains("không đúng")));
    app.cx.simulate_input(PIN);
    assert!(!app.is_locked());
    app.cx.simulate_keystrokes(SHORTCUT_SHEET_KEYS);
    assert_eq!(app.overlay(), Some(Overlay::ShortcutSheet), "the window has the keys again");
}

#[gpui::test]
fn locking_clears_what_was_on_screen(cx: &mut TestAppContext) {
    let mut app = open(Some(UIN), pin_lock(), false, cx);
    app.cx.simulate_keystrokes(SHORTCUT_SHEET_KEYS);
    let toasts = app.cx.read(|cx| app.shell.read(cx).toasts().clone());
    toasts.update(app.cx, |toasts, cx| toasts.push("Tin nhắn riêng", ToastKind::Error, cx));
    app.cx.simulate_keystrokes(LOCK_KEYS);
    assert!(app.is_locked());
    assert_eq!(app.overlay(), None);
    assert!(app.toasts().is_empty());
    app.send(GuiEvent::ProxyUpdated(Err("hỏng".into())));
    assert!(app.toasts().is_empty(), "nothing shows above the lock");
    app.cx.simulate_input(PIN);
    assert_eq!(app.toasts().len(), 1, "what came meanwhile is told after unlocking");
}

#[gpui::test]
fn the_lock_closes_when_nobody_uses_the_app(cx: &mut TestAppContext) {
    let lock = AppLockConfig { idle_timeout_secs: 60, ..pin_lock() };
    let mut app = open(Some(UIN), lock, false, cx);
    for _ in 0..10 {
        app.pass(Duration::from_secs(5));
    }
    app.cx.simulate_keystrokes("a");
    for _ in 0..10 {
        app.pass(Duration::from_secs(5));
    }
    assert!(!app.is_locked(), "a key counts as use");
    for _ in 0..3 {
        app.pass(Duration::from_secs(5));
    }
    assert!(app.is_locked());
}

/// On Windows the clock of the interface goes on during sleep, so only the wall clock tells.
#[gpui::test]
fn sleep_is_seen_on_the_wall_clock_alone(cx: &mut TestAppContext) {
    let app = open(Some(UIN), pin_lock(), false, cx);
    let lock = app.cx.read(|cx| app.shell.read(cx).lock().clone());
    let now = unix_now();
    let slept = |cx: &mut VisualTestContext, at| lock.update(cx, |lock, _| lock.slept(at));
    assert!(!slept(app.cx, now + 5));
    assert!(slept(app.cx, now + 3600));
    assert!(!slept(app.cx, now + 3605), "one sleep locks once");
}

#[gpui::test]
fn a_forgotten_passcode_ends_at_the_login_screen(cx: &mut TestAppContext) {
    let mut app = open(Some(UIN), pin_lock(), true, cx);
    app.send(GuiEvent::ForgotLockSignedOut);
    assert!(!app.is_locked());
    assert_eq!(app.account(), None);
    assert_eq!(app.qr().unwrap().0, QrVisualState::Loading);
}

/// The window cannot show new messages yet, so its worker must not take them either: they would be
/// marked as received and never seen. Pictures of the list and stored messages are fine.
#[test]
fn the_login_worker_takes_only_login_commands() {
    assert!(is_login_command(&WorkerCmd::RequestQr));
    assert!(is_login_command(&WorkerCmd::ForgetLockAndSignOutAll));
    assert!(is_login_command(&WorkerCmd::SwitchAccount { target_uin: UIN.into(), seq: 1 }));
    let older = WorkerCmd::LoadGroupHistory { group_id: "201".into(), is_group: true, have: 0, user_initiated: true };
    assert!(!is_login_command(&older), "it also asks the server");
    let stored = LocalHistoryRequest::new(UIN, "201", 1, 1);
    assert!(is_login_command(&WorkerCmd::LoadLocalHistory(stored)));
    let translate =
        Translations::default().ask("201", &ChatMessage { text: "Hello".into(), ..Default::default() }, "auto", "vi");
    assert!(translate.is_some_and(|command| is_login_command(&command)));
    assert!(!is_login_command(&WorkerCmd::ReconcileOutbox { origin: AccountStamp::new(UIN, 1) }));
}
