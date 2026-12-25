//! What the GPUI main screen asks of the worker once it receives messages for real. The worker is
//! only the receiving end of a channel here: no display, no network.
#![cfg(feature = "gpui-tests")]

use std::sync::{Mutex, MutexGuard, OnceLock};

use gpui::{
    point, px, AppContext, ExternalPaths, FileDropEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, TestAppContext, VisualTestContext,
};
use gpui_component::Root;
use tokio::sync::mpsc::UnboundedReceiver;
use zalo_rust::account_manager::{account_epoch, AccountStamp};
use zalo_rust::app_core::attachments::{PreparedAttachment, PreparedBatch};
use zalo_rust::app_core::events::{GuiEvent, GuiTx};
use zalo_rust::app_core::model::lock::LockModel;
use zalo_rust::app_core::model::stored_list::{Account, StoredList};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::{WorkerCmd, WORKER_TX};
use zalo_rust::app_lock::AppLockConfig;
use zalo_rust::chat::{ChatMessage, FriendshipStatus, LinkMetadata, StickerItem, Thread};
use zalo_rust::connection_state::{board, ConnEvent};
use zalo_rust::gpui_ui::bridge::event_channel;
use zalo_rust::gpui_ui::shell::{Shell, Start};
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::login::unix_now;
use zalo_rust::message_edit::EditFailStage;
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
    take_events(cx);
    (events, cx)
}

/// Let the window handle what was sent. A slow computer spends its time for one pass on the first
/// event and takes the next after a pause, for which the clock of the test has to move.
fn take_events(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    for _ in 0..3 {
        cx.executor().advance_clock(std::time::Duration::from_millis(1));
        cx.run_until_parked();
    }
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
    take_events(cx);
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
    take_events(cx);
    let added = click_until(&mut commands, cx, (600.0, 90.0, 200.0), adds);
    assert_eq!(added, Some(("101".to_owned(), "An".to_owned())));
    assert!(events.send(told(FriendshipStatus::Friend)).is_ok());
    take_events(cx);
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
    take_events(cx);
    let asks = |command| match command {
        WorkerCmd::ParseLinkPreview { url, .. } => Some(url),
        _ => None,
    };
    assert_eq!(sent(&mut commands, asks), ["https://example.com/bai"]);
    let meta = LinkMetadata { url: "https://example.com/bai".into(), title: "Bài".into(), ..Default::default() };
    assert!(events.send(GuiEvent::LinkPreviewReady { origin: stamp(), meta }).is_ok());
    take_events(cx);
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

/// Where the text of the message box is.
const BOX: (f32, f32) = (800.0, 630.0);

fn texts(commands: &mut UnboundedReceiver<WorkerCmd>) -> Vec<String> {
    sent(commands, |command| match command {
        WorkerCmd::SendMessage { text, .. } => Some(text),
        WorkerCmd::SendQuote { text, quoted, .. } => Some(format!("{text} > {}", quoted.id)),
        WorkerCmd::EditMessageCommit { new_text, old_msg, .. } => Some(format!("{new_text} = {}", old_msg.id)),
        WorkerCmd::SendAttachments { paths, caption, .. } => Some(format!("{caption} + {}", paths.len())),
        _ => None,
    })
}

fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_click(point(px(BOX.0), px(BOX.1)), Modifiers::none());
    cx.simulate_input(text);
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

#[gpui::test]
fn enter_sends_the_text_once_and_shift_enter_starts_a_line(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (_events, cx) = open(AppSettings::default(), cx);
    type_text(cx, "Chào");
    let typing = |command| matches!(command, WorkerCmd::SendTyping { .. }).then_some(());
    assert_eq!(sent(&mut commands, typing).len(), 1, "the other side sees it once, not for each letter");
    press(cx, "shift-enter");
    cx.simulate_input("An");
    press(cx, "enter");
    assert_eq!(texts(&mut commands), ["Chào\nAn"]);
    press(cx, "enter");
    assert!(texts(&mut commands).is_empty(), "the box is empty after sending");
    cx.simulate_input("Tiếp");
    press(cx, "ctrl-enter");
    assert_eq!(texts(&mut commands), ["Tiếp"], "the box still takes the keys");
}

#[gpui::test]
fn only_ctrl_enter_sends_when_the_user_wants_it(cx: &mut TestAppContext) {
    let mut commands = worker();
    let changes = serde_json::json!({ "send_message_key": "cmd_enter", "block_typing": true });
    let (_events, cx) = open(serde_json::from_value(changes).unwrap(), cx);
    type_text(cx, "Một");
    press(cx, "enter");
    cx.simulate_input("Hai");
    let typing =
        |command| matches!(command, WorkerCmd::SendTyping { .. } | WorkerCmd::SendMessage { .. }).then_some(());
    assert!(sent(&mut commands, typing).is_empty());
    press(cx, "ctrl-enter");
    assert_eq!(texts(&mut commands), ["Một\nHai"]);
}

#[gpui::test]
fn files_wait_until_they_are_sent_or_dropped(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (events, cx) = open(AppSettings::default(), cx);
    let files = |cx: &mut VisualTestContext| {
        let items = ["a.txt", "b.mp4"].map(|name| PreparedAttachment { path: name.into(), preview: None });
        let batch = PreparedBatch { items: items.into(), truncated: 0 };
        assert!(events.send(GuiEvent::AttachmentsPrepared { origin: stamp(), batch }).is_ok());
        take_events(cx);
    };
    files(cx);
    press(cx, "escape");
    press(cx, "enter");
    assert!(texts(&mut commands).is_empty(), "Esc dropped them");
    files(cx);
    cx.simulate_input("Báo cáo");
    press(cx, "enter");
    assert_eq!(texts(&mut commands), ["Báo cáo + 2"], "adding files puts the cursor into the box");
}

#[gpui::test]
fn a_double_click_answers_a_message(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (_events, cx) = open(AppSettings::default(), cx);
    let mut y = 100.0;
    let mut answered = Vec::new();
    while y < 560.0 && answered.is_empty() {
        let position = point(px(690.0), px(y));
        cx.simulate_event(MouseDownEvent { position, button: MouseButton::Left, click_count: 2, ..Default::default() });
        cx.simulate_event(MouseUpEvent { position, button: MouseButton::Left, click_count: 2, ..Default::default() });
        cx.run_until_parked();
        type_text(cx, "Ừ");
        press(cx, "enter");
        answered = texts(&mut commands).into_iter().filter(|text| text.contains('>')).collect();
        y += 20.0;
    }
    assert_eq!(answered, ["Ừ > 1001"]);
}

#[gpui::test]
fn an_edit_that_failed_comes_back_into_the_box(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (events, cx) = open(AppSettings::default(), cx);
    let mut mine = incoming("1002");
    mine.sender = "Bạn".into();
    mine.is_outgoing = true;
    let threads = vec![an(vec![mine])];
    let live = GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads };
    assert!(events.send(live).is_ok());
    let failed = GuiEvent::EditFailed {
        origin: stamp(),
        thread_id: "101".into(),
        old_msg_id: "1002".into(),
        new_text: "Chào An".into(),
        mentions: Vec::new(),
        stage: EditFailStage::NotEditable,
        reason: String::new(),
    };
    assert!(events.send(failed).is_ok());
    take_events(cx);
    press(cx, "enter");
    assert_eq!(texts(&mut commands), ["Chào An = 1002"]);
}

#[gpui::test]
fn files_dropped_low_are_looked_at_first(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (_events, cx) = open(AppSettings::default(), cx);
    let mut drop = |y: f32| {
        let position = point(px(700.0), px(y));
        let paths = ExternalPaths(vec!["a.txt".into()].into());
        cx.simulate_event(FileDropEvent::Entered { position, paths });
        cx.simulate_event(FileDropEvent::Pending { position });
        cx.run_until_parked();
        cx.simulate_event(FileDropEvent::Submit { position });
        cx.run_until_parked();
        sent(&mut commands, |command| match command {
            WorkerCmd::SendAttachments { paths, .. } => Some(("send", paths.len())),
            WorkerCmd::PrepareAttachments { paths, .. } => Some(("prepare", paths.len())),
            _ => None,
        })
    };
    assert_eq!(drop(300.0), [("send", 1)]);
    assert_eq!(drop(640.0), [("prepare", 1)]);
}

#[gpui::test]
fn a_start_looks_after_the_messages_left_unsent(cx: &mut TestAppContext) {
    let mut commands = worker();
    open(AppSettings::default(), cx);
    let asks = |command| match command {
        WorkerCmd::ReconcileOutbox { origin } => Some(origin.uin),
        _ => None,
    };
    assert_eq!(sent(&mut commands, asks), [UIN]);
}

/// Ids of the stickers sent and how many text messages were.
fn stickers_sent(commands: &mut UnboundedReceiver<WorkerCmd>) -> (Vec<u64>, usize) {
    let (mut stickers, mut texts) = (Vec::new(), 0);
    while let Ok(command) = commands.try_recv() {
        match command {
            WorkerCmd::SendSticker { origin, to_id, sticker_id, is_group, .. } => {
                assert_eq!((origin, to_id.as_str(), is_group), (stamp(), "101", false));
                stickers.push(sticker_id);
            }
            WorkerCmd::SendMessage { .. } => texts += 1,
            _ => {}
        }
    }
    (stickers, texts)
}

#[gpui::test]
fn the_keys_send_a_suggested_sticker_in_the_place_of_the_text(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (events, cx) = open(AppSettings::default(), cx);
    type_text(cx, "haha");
    cx.executor().advance_clock(std::time::Duration::from_millis(200));
    cx.run_until_parked();
    let asked = sent(&mut commands, |command| match command {
        WorkerCmd::SuggestComposerStickers { keyword } => Some(keyword),
        _ => None,
    });
    assert_eq!(asked, ["haha"], "asked once, when typing paused");
    let item = |sticker_id| StickerItem { sticker_id, cate_id: 7_000, sticker_type: 7, label: "Haha".into() };
    let items = vec![item(1), item(2), item(3)];
    assert!(events.send(GuiEvent::ComposerStickerSuggestions { keyword: "haha".into(), items }).is_ok());
    take_events(cx);
    ["up", "right", "right", "left", "enter"].into_iter().for_each(|key| press(cx, key));
    assert_eq!(stickers_sent(&mut commands), (vec![2], 0));
    press(cx, "enter");
    assert_eq!(stickers_sent(&mut commands), (Vec::new(), 0), "the text is gone");
    type_text(cx, "haha");
    ["up", "down", "enter"].into_iter().for_each(|key| press(cx, key));
    assert_eq!(stickers_sent(&mut commands), (Vec::new(), 1), "nothing was chosen");
}

#[gpui::test]
fn a_click_sends_a_sticker_of_the_panel_once(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (_, cx) = open(AppSettings::default(), cx);
    let click = |cx: &mut VisualTestContext, x: f32, y: f32| {
        cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        cx.run_until_parked();
    };
    click(cx, 724.0, 666.0);
    let asked = sent(&mut commands, |command| matches!(command, WorkerCmd::FetchStickerStore).then_some(()));
    assert_eq!(asked.len(), 1);
    click(cx, 634.0, 330.0);
    click(cx, 634.0, 330.0);
    assert_eq!(stickers_sent(&mut commands).0.len(), 1, "the panel closed");
}

#[gpui::test]
fn the_search_of_stickers_waits_for_a_pause(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (_, cx) = open(AppSettings::default(), cx);
    for (x, y) in [(724.0, 666.0), (744.0, 250.0)] {
        cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        cx.run_until_parked();
    }
    let mut searched = |cx: &mut VisualTestContext, text: &str, wait: u64| {
        cx.simulate_input(text);
        cx.executor().advance_clock(std::time::Duration::from_millis(wait));
        cx.run_until_parked();
        sent(&mut commands, |command| match command {
            WorkerCmd::SearchStickers { keyword } => Some(keyword),
            _ => None,
        })
    };
    assert!(searched(cx, "xin", 100).is_empty());
    assert_eq!(searched(cx, " chào", 300), ["xin chào"]);
    assert!(searched(cx, "", 300).is_empty());
}

#[gpui::test]
fn splitting_the_list_from_the_settings_asks_the_server(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (_events, cx) = open(AppSettings::default(), cx);
    for (x, y) in [(24.0, 680.0), (150.0, 343.0), (869.0, 244.0)] {
        cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        cx.run_until_parked();
    }
    let asked = sent(&mut commands, |command| match command {
        WorkerCmd::SetSplitPriorityInbox { uin, enabled, previous, .. } => Some((uin, enabled, previous)),
        _ => None,
    });
    assert_eq!(asked, [(UIN.to_owned(), true, false)]);
}
