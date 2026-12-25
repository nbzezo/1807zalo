//! What the GPUI main screen asks of the worker once it receives messages for real. The worker is
//! only the receiving end of a channel here: no display, no network.
#![cfg(feature = "gpui-tests")]

use std::sync::{Mutex, MutexGuard, OnceLock};

use gpui::{AppContext, TestAppContext, VisualTestContext};
use gpui_component::Root;
use tokio::sync::mpsc::UnboundedReceiver;
use zalo_rust::account_manager::account_epoch;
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

const UIN: &str = "1000000000001";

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

/// Ids of the messages reported as read, and what history was asked for, in order.
fn asked(commands: &mut UnboundedReceiver<WorkerCmd>) -> (Vec<String>, Vec<(String, bool)>) {
    let (mut seen, mut history) = (Vec::new(), Vec::new());
    while let Ok(command) = commands.try_recv() {
        match command {
            WorkerCmd::SendSeen { targets, .. } => seen.extend(targets.into_iter().map(|target| target.msg_id)),
            WorkerCmd::LoadGroupHistory { group_id, user_initiated, .. } => history.push((group_id, user_initiated)),
            WorkerCmd::LoadLocalHistory(_) => panic!("a signed-in account reads through the worker's history"),
            _ => {}
        }
    }
    (seen, history)
}

fn incoming(id: &str) -> ChatMessage {
    ChatMessage {
        id: id.into(),
        client_message_id: format!("5{id}"),
        sender: "An".into(),
        text: "Chào bạn".into(),
        ts: unix_now() * 1000,
        ..ChatMessage::default()
    }
}

fn an(messages: Vec<ChatMessage>) -> Thread {
    Thread { id: "101".into(), name: "An".into(), messages, ..Thread::default() }
}

fn open(settings: AppSettings, cx: &mut TestAppContext) -> (GuiTx, &mut VisualTestContext) {
    cx.update(|cx| zalo_rust::gpui_ui::init(Palette::built_in(true), "", cx).unwrap());
    let (events, source) = event_channel();
    let account = Account { uin: UIN.into(), name: "Người dùng thử".into(), ..Account::default() };
    let start = Start {
        settings,
        account: Some(account.clone()),
        expired: None,
        lock: LockModel::new(AppLockConfig::default(), false, false, unix_now()),
        has_accounts: true,
    };
    let (_, cx) = cx.add_window_view(|window, cx| {
        let shell = cx.new(|cx| Shell::new(start, source, window, cx));
        Root::new(shell, window, cx)
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let list =
        StoredList { account, epoch: account_epoch(), threads: vec![an(vec![incoming("1001")])], ..Default::default() };
    assert!(events.send(GuiEvent::StoredListLoaded(Box::new(list))).is_ok());
    cx.run_until_parked();
    (events, cx)
}

fn arrive(events: &GuiTx, cx: &mut VisualTestContext, id: &str) {
    let threads = vec![an(vec![incoming(id)])];
    let sent = events.send(GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads });
    assert!(sent.is_ok());
    cx.run_until_parked();
}

#[gpui::test]
fn the_open_conversation_is_loaded_and_reported_as_read_once(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (events, cx) = open(AppSettings::default(), cx);
    let (seen, history) = asked(&mut commands);
    assert_eq!(seen, ["1001"]);
    assert_eq!(history, [("101".to_owned(), false)]);
    arrive(&events, cx, "1002");
    assert_eq!(asked(&mut commands).0, ["1002"], "only what is new");
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(asked(&mut commands), (Vec::new(), Vec::new()));
}

#[gpui::test]
fn nothing_is_reported_when_the_user_blocks_it(cx: &mut TestAppContext) {
    let mut commands = worker();
    let blocking: AppSettings = serde_json::from_value(serde_json::json!({ "block_seen": true })).unwrap();
    let (events, cx) = open(blocking, cx);
    arrive(&events, cx, "1002");
    assert!(asked(&mut commands).0.is_empty());
}

#[gpui::test]
fn a_window_in_the_background_reports_when_the_user_is_back(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (events, cx) = open(AppSettings::default(), cx);
    asked(&mut commands);
    cx.deactivate_window();
    arrive(&events, cx, "1002");
    assert!(asked(&mut commands).0.is_empty());
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(asked(&mut commands).0, ["1002"]);
}
