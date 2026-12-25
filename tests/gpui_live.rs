//! What the GPUI main screen asks of the worker once it receives messages for real. The worker is
//! only the receiving end of a channel here: no display, no network.
#![cfg(feature = "gpui-tests")]

use std::sync::{Mutex, MutexGuard, OnceLock};

use gpui::{point, px, AppContext, KeyUpEvent, Keystroke, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use gpui_component::Root;
use tokio::sync::mpsc::UnboundedReceiver;
use zalo_rust::account_manager::{account_epoch, AccountStamp};
use zalo_rust::app_core::events::{GuiEvent, GuiTx};
use zalo_rust::app_core::model::lock::LockModel;
use zalo_rust::app_core::model::stored_list::{Account, StoredList};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::{WorkerCmd, WORKER_TX};
use zalo_rust::app_lock::AppLockConfig;
use zalo_rust::chat::{ChatMessage, FriendshipStatus, LinkMetadata, Thread};
use zalo_rust::connection_state::{board, ConnEvent};
use zalo_rust::gpui_ui::bridge::event_channel;
use zalo_rust::gpui_ui::shell::{Shell, Start};
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::login::unix_now;
use zalo_rust::socket::LinkStatus;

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
    let mut thread = Thread { id: "101".into(), name: "An".into(), messages, ..Thread::default() };
    thread.presentation.is_friend = Some(true);
    thread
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
    cx.simulate_resize(gpui::size(px(1020.0), px(700.0)));
    cx.run_until_parked();
    let list = StoredList {
        account,
        epoch: account_epoch(),
        threads: vec![an(vec![incoming("1001")])],
        labels: Some(Default::default()),
        ..Default::default()
    };
    assert!(events.send(GuiEvent::StoredListLoaded(Box::new(list))).is_ok());
    cx.run_until_parked();
    (events, cx)
}

/// Click down the column `x` of the window until a command that `is_it` picks was sent.
fn click_until<R>(
    commands: &mut UnboundedReceiver<WorkerCmd>,
    cx: &mut VisualTestContext,
    (x, from, to): (f32, f32, f32),
    is_it: impl Fn(WorkerCmd) -> Option<R>,
) -> Option<R> {
    let mut y = from;
    while y < to {
        cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        cx.run_until_parked();
        while let Ok(command) = commands.try_recv() {
            if let Some(found) = is_it(command) {
                return Some(found);
            }
        }
        y += 5.0;
    }
    None
}

fn sent<R>(commands: &mut UnboundedReceiver<WorkerCmd>, is_it: impl Fn(WorkerCmd) -> Option<R>) -> Vec<R> {
    std::iter::from_fn(|| commands.try_recv().ok()).filter_map(is_it).collect()
}

fn stamp() -> AccountStamp {
    AccountStamp::new(UIN.to_owned(), account_epoch())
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

#[gpui::test]
fn someone_who_is_no_friend_can_be_added_above_the_messages(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (events, cx) = open(AppSettings::default(), cx);
    // Too narrow for one line, so that the button stands below the text.
    let checks = |command| match command {
        WorkerCmd::CheckFriendStatus { user_id, .. } => Some(user_id),
        _ => None,
    };
    assert_eq!(sent(&mut commands, checks), ["101"], "asked once");
    let adds = |command| match command {
        WorkerCmd::AddFriend { user_id, user_name, .. } => Some((user_id, user_name)),
        _ => None,
    };
    let told = |status| GuiEvent::FriendStatusChecked {
        origin: stamp(),
        user_id: "101".into(),
        status,
        online: None,
        is_oa: false,
    };
    assert!(events.send(told(FriendshipStatus::Stranger)).is_ok());
    cx.run_until_parked();
    let added = click_until(&mut commands, cx, (600.0, 90.0, 200.0), adds);
    assert_eq!(added, Some(("101".to_owned(), "An".to_owned())));
    assert!(events.send(told(FriendshipStatus::Friend)).is_ok());
    cx.run_until_parked();
    assert_eq!(click_until(&mut commands, cx, (960.0, 105.0, 160.0), adds), None, "the strip is gone");
}

#[gpui::test]
fn a_lost_connection_can_be_tried_again(cx: &mut TestAppContext) {
    let mut commands = worker();
    let lost = ConnEvent::Link(LinkStatus::Reconnecting { attempt: 1, wait: 7 });
    let since = std::time::Instant::now() - std::time::Duration::from_secs(20);
    board().record(&stamp(), 0, &lost, since);
    let (events, cx) = open(AppSettings::default(), cx);
    sent(&mut commands, |_| None::<()>);
    let retries = |command| match command {
        WorkerCmd::ReconnectNow { ticket } => Some(ticket.wait),
        _ => None,
    };
    assert_eq!(click_until(&mut commands, cx, (970.0, 35.0, 80.0), retries), Some(7));
    board().clear();
    events.wake();
    cx.run_until_parked();
    assert_eq!(click_until(&mut commands, cx, (970.0, 45.0, 60.0), retries), None, "gone without any event");
}

#[gpui::test]
fn the_page_of_a_link_is_asked_for_once(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (events, cx) = open(AppSettings::default(), cx);
    let link = |id: &str| ChatMessage { text: "https://example.com/bai".into(), ..incoming(id) };
    let threads = vec![an(vec![link("1002"), link("1003")])];
    let live = GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads };
    assert!(events.send(live).is_ok());
    cx.run_until_parked();
    let asks = |command| match command {
        WorkerCmd::ParseLinkPreview { url, .. } => Some(url),
        _ => None,
    };
    assert_eq!(sent(&mut commands, asks), ["https://example.com/bai"]);
    let meta = LinkMetadata { url: "https://example.com/bai".into(), title: "Bài".into(), ..Default::default() };
    assert!(events.send(GuiEvent::LinkPreviewReady { origin: stamp(), meta }).is_ok());
    cx.run_until_parked();
    assert!(sent(&mut commands, asks).is_empty(), "a page without a picture is not asked for again");
}

/// Pick from the menu of the only conversation with the keyboard. Returns what the server is told.
fn choose(commands: &mut UnboundedReceiver<WorkerCmd>, keys: &'static str, cx: &mut VisualTestContext) -> Vec<String> {
    let row = point(px(330.0), px(206.0));
    cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    for key in keys.split(' ') {
        cx.simulate_keystrokes(key);
        // A button acts when its key is let go.
        cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() });
    }
    cx.run_until_parked();
    sent(commands, |command| match command {
        WorkerCmd::PinThread { pin, .. } => Some(format!("pin {pin}")),
        WorkerCmd::MuteThread { mute, duration_sec, .. } => Some(format!("mute {mute} {duration_sec}")),
        WorkerCmd::HideThread { hide, .. } => Some(format!("hide {hide}")),
        _ => None,
    })
}

#[gpui::test]
fn the_menu_of_a_conversation_tells_the_server(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (_events, cx) = open(AppSettings::default(), cx);
    assert_eq!(choose(&mut commands, "down enter", cx), ["pin true"]);
    assert_eq!(choose(&mut commands, "down enter", cx), ["pin false"]);
    assert_eq!(choose(&mut commands, "down down down down right down enter", cx), ["mute true 3600"]);
    assert_eq!(choose(&mut commands, "down down down down enter", cx), ["mute false -1"]);
    assert_eq!(choose(&mut commands, "down down down down down enter", cx), ["hide true"]);
}
