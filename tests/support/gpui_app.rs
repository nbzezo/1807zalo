//! The GPUI main screen with a signed-in account, whose worker is only the receiving end of a
//! channel: no display, no network, and a folder of its own that is removed afterwards.

use std::sync::{Mutex, MutexGuard, OnceLock};

use gpui::{px, AppContext, Entity, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext};
use gpui_component::Root;
use tokio::sync::mpsc::UnboundedReceiver;
use zalo_rust::account_manager::{account_epoch, set_active_uin};
use zalo_rust::app_core::events::{GuiEvent, GuiTx};
use zalo_rust::app_core::model::lock::LockModel;
use zalo_rust::app_core::model::stored_list::{Account, StoredList};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::{WorkerCmd, WORKER_TX};
use zalo_rust::app_lock::AppLockConfig;
use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::gpui_ui::bridge::event_channel;
use zalo_rust::gpui_ui::shell::{Shell, Start};
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::login::unix_now;
use zalo_rust::ui_core::settings_search::SettingsTab;

pub const UIN: &str = "1000000000001";

/// The commands of one test at a time, as the program has a single worker and a single folder. The
/// account starts with nothing stored.
pub fn worker() -> MutexGuard<'static, UnboundedReceiver<WorkerCmd>> {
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
    zalo_rust::auto_backup::remove(&zalo_rust::account_manager::accounts_dir(), UIN).unwrap();
    set_active_uin(UIN);
    commands
}

thread_local! {
    /// The next window opens for a login that has ended.
    pub static IS_EXPIRED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn incoming(id: &str) -> ChatMessage {
    ChatMessage {
        id: id.into(),
        client_message_id: format!("5{id}"),
        sender: "An".into(),
        text: "Chào bạn".into(),
        ts: unix_now() * 1000,
        ..ChatMessage::default()
    }
}

pub struct App<'a> {
    pub shell: Entity<Shell>,
    pub events: GuiTx,
    pub commands: MutexGuard<'static, UnboundedReceiver<WorkerCmd>>,
    pub cx: &'a mut VisualTestContext,
}

/// Open the main screen of [`UIN`], with a conversation that holds `messages`. The store writes and
/// answers on a thread of its own.
pub fn open<'a>(
    commands: MutexGuard<'static, UnboundedReceiver<WorkerCmd>>,
    settings: AppSettings,
    messages: Vec<ChatMessage>,
    cx: &'a mut TestAppContext,
) -> App<'a> {
    cx.executor().allow_parking();
    cx.update(|cx| zalo_rust::gpui_ui::init(Palette::built_in(true), "", cx).unwrap());
    let (events, source) = event_channel();
    let account = Account { uin: UIN.into(), name: "Người dùng thử".into(), ..Account::default() };
    let start = Start {
        settings,
        account: Some(account.clone()),
        expired: IS_EXPIRED.replace(false).then(|| UIN.into()),
        lock: LockModel::new(AppLockConfig::default(), false, false, unix_now()),
        has_accounts: true,
    };
    let mut shell = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(start, source, window, cx));
        shell = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(gpui::size(px(1340.0), px(860.0)));
    cx.run_until_parked();
    let mut thread = Thread { id: "101".into(), name: "An".into(), messages, ..Thread::default() };
    thread.presentation.is_friend = Some(true);
    let list = StoredList {
        account,
        epoch: account_epoch(),
        threads: vec![thread],
        labels: Some(Default::default()),
        ..Default::default()
    };
    let mut app = App { shell: shell.unwrap(), events, commands, cx };
    app.tell(GuiEvent::StoredListLoaded(Box::new(list)));
    app
}

impl App<'_> {
    /// Hand an event of the worker to the window. A slow computer takes some after a pause, for
    /// which the clock of the test has to move.
    pub fn tell(&mut self, event: GuiEvent) {
        assert!(self.events.send(event).is_ok());
        self.settle();
    }

    pub fn settle(&mut self) {
        self.cx.run_until_parked();
        for _ in 0..3 {
            self.cx.executor().advance_clock(std::time::Duration::from_millis(1));
            self.cx.run_until_parked();
        }
    }

    pub fn shows(&mut self, name: &'static str) -> bool {
        self.cx.debug_bounds(name).is_some()
    }

    /// Click the control `name` where it is, which differs between systems.
    pub fn press(&mut self, name: &'static str) {
        let place = self.cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not drawn")).center();
        self.cx.simulate_click(place, Modifiers::none());
        self.settle();
    }

    pub fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.settle();
    }

    pub fn key(&mut self, key: &'static str) {
        self.cx.simulate_keystrokes(key);
        let os = self.cx.read(|cx| cx.platform_info().os);
        self.cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse_with_os(key, os).unwrap() });
        self.settle();
    }

    pub fn settings(&mut self, tab: SettingsTab) {
        let place = gpui::point(px(24.0), px(840.0));
        if self.cx.read(|cx| self.shell.read(cx).settings_window().is_none()) {
            self.cx.simulate_click(place, Modifiers::none());
            self.settle();
        }
        let view = self.cx.read(|cx| self.shell.read(cx).settings_window().cloned()).expect("open");
        self.cx.update(|_, cx| view.update(cx, |view, cx| view.show(tab, cx)));
        self.settle();
    }

    pub fn toasts(&self) -> Vec<String> {
        self.cx.read(|cx| self.shell.read(cx).toasts().read(cx).texts().map(str::to_owned).collect())
    }

    /// What of the commands sent since the last call `is_it` picks.
    pub fn sent<R>(&mut self, is_it: impl Fn(WorkerCmd) -> Option<R>) -> Vec<R> {
        std::iter::from_fn(|| self.commands.try_recv().ok()).filter_map(is_it).collect()
    }
}
