//! What the GPUI main screen asks of the worker once it receives messages for real. The worker is
//! only the receiving end of a channel here: no display, no network.
#![cfg(feature = "gpui-tests")]

use std::sync::{Mutex, MutexGuard, OnceLock};

use gpui::{
    point, px, AppContext, Entity, ExternalPaths, FileDropEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext,
};
use gpui_component::Root;
use tokio::sync::mpsc::UnboundedReceiver;
use zalo_rust::account_bind::finish_switch;
use zalo_rust::account_manager::{account_epoch, active_uin, set_active_uin, AccountStamp};
use zalo_rust::app_core::attachments::{PreparedAttachment, PreparedBatch};
use zalo_rust::app_core::events::{GuiEvent, GuiTx};
use zalo_rust::app_core::feed_lifecycle::FeedPermit;
use zalo_rust::app_core::model::corner_popup::QuickReply;
use zalo_rust::app_core::model::hidden_pin::PinTask;
use zalo_rust::app_core::model::lock::LockModel;
use zalo_rust::app_core::model::profile_sheet::{ProfileSheet, SheetAction};
use zalo_rust::app_core::model::removal::{DeleteQuestion, LeaveQuestion};
use zalo_rust::app_core::model::stored_list::{Account, StoredList};
use zalo_rust::app_core::model::videos::VideoState;
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::{WorkerCmd, WORKER_TX};
use zalo_rust::app_lock::{create_hidden_pin_digest, AppLockConfig};
use zalo_rust::background_accounts::{BackgroundActivity, BackgroundBanner};
use zalo_rust::chat::{ChatMessage, FriendshipStatus, LinkMetadata, PhoneLookupResult, StickerItem, Thread};
use zalo_rust::connection_state::{board, ConnEvent};
use zalo_rust::feed::{FeedItem, SocialUserProfile};
use zalo_rust::gpui_ui::bridge::event_channel;
use zalo_rust::gpui_ui::components::floating_window::card_bounds;
use zalo_rust::gpui_ui::files::{FileAsk, Files};
use zalo_rust::gpui_ui::shell::{Shell, Start};
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::gpui_ui::views::account_menu::AccountMenuEvent;
use zalo_rust::gpui_ui::views::group_admin::GroupQuestionWindow;
use zalo_rust::gpui_ui::views::hidden_pin::HiddenPinEvent;
use zalo_rust::gpui_ui::views::incoming::Alert;
use zalo_rust::gpui_ui::views::invite_dialog::InviteDialog;
use zalo_rust::gpui_ui::views::login::LoginEvent;
use zalo_rust::gpui_ui::views::message_ops::MessageAsk;
use zalo_rust::gpui_ui::views::message_windows::{HistoryWindow, ReactorWindow};
use zalo_rust::gpui_ui::views::profile_sheet::ProfileWindow;
use zalo_rust::gpui_ui::views::reminder_windows::ReminderWindow;
use zalo_rust::gpui_ui::views::saved_window::SavedWindow;
use zalo_rust::gpui_ui::views::schedule_window::ScheduleWindow;
use zalo_rust::gpui_ui::views::settings::SettingsEvent;
use zalo_rust::gpui_ui::views::share_dialog::ShareDialog;
use zalo_rust::gpui_ui::views::sync_menu::SyncMenuEvent;
use zalo_rust::gpui_ui::views::thread_removal::{RemovalWindow, ThreadAsk};
use zalo_rust::gpui_ui::views::workspace::{Workspace, WorkspaceEvent};
use zalo_rust::group_admin::{GroupAct, GroupAdmin, Roster, Switch};
use zalo_rust::group_create::CreatedGroup;
use zalo_rust::group_invite::InviteOutcome;
use zalo_rust::history_jump::{JumpOutcome, MISSING_MESSAGE};
use zalo_rust::location::LocationData;
use zalo_rust::login::unix_now;
use zalo_rust::message_edit::EditFailStage;
use zalo_rust::message_home::Rehomed;
use zalo_rust::message_model::MessageKind;
use zalo_rust::scheduler::{list_pending_scheduled, schedule_message, ScheduledMessage};
use zalo_rust::socket::LinkStatus;
use zalo_rust::store::{db_path_for_account, DraftEntry, MessageStore, ReminderItem, StoredMessage};
use zalo_rust::thread_draft::LoadedDrafts;
use zalo_rust::ui_core::document_viewer::{Document, DocumentView};
use zalo_rust::ui_core::map_viewer::is_large;
use zalo_rust::ui_core::navigation::Page;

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
    let (_, events, cx) = open_shell(settings, cx);
    (events, cx)
}

fn open_shell(settings: AppSettings, cx: &mut TestAppContext) -> (Entity<Shell>, GuiTx, &mut VisualTestContext) {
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
    let mut shell = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(start, source, window, cx));
        shell = Some(view.clone());
        Root::new(view, window, cx)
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
    (shell.unwrap(), events, cx)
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
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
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
    assert_eq!(toasts(&shell, cx), ["Đang gửi lời mời kết bạn tới An…"], "the server has not answered yet");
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

/// Press and let go one key after the other. A button acts when its key is let go.
fn walk(cx: &mut VisualTestContext, keys: &'static str) {
    for key in keys.split(' ') {
        cx.simulate_keystrokes(key);
        cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() });
    }
    cx.run_until_parked();
}

/// Pick from the menu of the only conversation with the keyboard. Returns what the server is told.
fn choose(commands: &mut UnboundedReceiver<WorkerCmd>, keys: &'static str, cx: &mut VisualTestContext) -> Vec<String> {
    let row = point(px(330.0), px(206.0));
    cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    walk(cx, keys);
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
const BOX: (f32, f32) = (800.0, 664.0);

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
    press(cx, "secondary-enter");
    assert_eq!(texts(&mut commands), ["Tiếp"], "the box still takes the keys");
}

#[gpui::test]
fn alt_enter_starts_a_line_as_well(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (_events, cx) = open(AppSettings::default(), cx);
    type_text(cx, "Chào");
    press(cx, "alt-enter");
    assert!(texts(&mut commands).is_empty());
    cx.simulate_input("An");
    press(cx, "enter");
    assert_eq!(texts(&mut commands), ["Chào\nAn"]);
}

#[gpui::test]
fn only_ctrl_enter_sends_when_the_user_wants_it(cx: &mut TestAppContext) {
    let mut commands = worker();
    let changes = serde_json::json!({ "send_message_key": "cmd_enter", "block_typing": true });
    let (_events, cx) = open(serde_json::from_value(changes).unwrap(), cx);
    type_text(cx, "Một");
    press(cx, "enter");
    cx.simulate_input("Hai");
    press(cx, "alt-enter");
    cx.simulate_input("Ba");
    let typing =
        |command| matches!(command, WorkerCmd::SendTyping { .. } | WorkerCmd::SendMessage { .. }).then_some(());
    assert!(sent(&mut commands, typing).is_empty());
    press(cx, "secondary-enter");
    assert_eq!(texts(&mut commands), ["Một\nHai\nBa"]);
}

#[gpui::test]
fn files_wait_until_they_are_sent_or_dropped(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (events, cx) = open(AppSettings::default(), cx);
    let files = |to_id: &str, cx: &mut VisualTestContext| {
        let items = ["a.txt", "b.mp4"].map(|name| PreparedAttachment { path: name.into(), preview: None });
        let batch = PreparedBatch { items: items.into(), truncated: 0 };
        assert!(events.send(GuiEvent::AttachmentsPrepared { origin: stamp(), to_id: to_id.into(), batch }).is_ok());
        take_events(cx);
    };
    files("202", cx);
    press(cx, "enter");
    assert!(texts(&mut commands).is_empty(), "they were chosen for another conversation");
    files("101", cx);
    press(cx, "escape");
    press(cx, "enter");
    assert!(texts(&mut commands).is_empty(), "Esc dropped them");
    files("101", cx);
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
    click(cx, 756.0, 624.0);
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
    for (x, y) in [(756.0, 624.0), (744.0, 250.0)] {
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

fn workspace(shell: &Entity<Shell>, cx: &VisualTestContext) -> Entity<Workspace> {
    cx.read(|cx| shell.read(cx).workspace().cloned()).expect("signed in")
}

/// Open the settings and act as if a control there was used.
fn press_in_settings(shell: &Entity<Shell>, event: SettingsEvent, cx: &mut VisualTestContext) {
    cx.simulate_click(point(px(24.0), px(680.0)), Modifiers::none());
    cx.run_until_parked();
    let view = cx.read(|cx| shell.read(cx).settings_window().cloned()).expect("open");
    cx.update(|_, cx| view.update(cx, |_, cx| cx.emit(event)));
    cx.run_until_parked();
}

fn backup_status(shell: &Entity<Shell>, cx: &VisualTestContext) -> (bool, bool, String) {
    cx.read(|cx| {
        let backup = &shell.read(cx).workspace().unwrap().read(cx).sync().backup;
        (backup.is_busy(), backup.is_ready(), backup.status.clone())
    })
}

#[gpui::test]
fn a_backup_of_zalo_desktop_is_brought_in_step_by_step(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let tell = |event: GuiEvent, cx: &mut VisualTestContext| {
        assert!(events.send(event).is_ok());
        take_events(cx);
    };
    asked(&mut commands);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.pick_backup(cx);
            view.pick_backup(cx);
        })
    });
    let picked = sent(&mut commands, |command| match command {
        WorkerCmd::PickDesktopBackup { operation } => Some(operation),
        _ => None,
    });
    assert_eq!(picked.len(), 1, "one dialog at a time");
    let path = std::path::PathBuf::from("sao-luu.zl.zip");
    tell(GuiEvent::BackupFileSelected { operation: picked[0].clone(), path: Some(path.clone()) }, cx);
    assert_eq!(backup_status(&shell, cx), (false, false, String::new()), "the key is missing");

    cx.update(|_, cx| view.update(cx, |view, cx| view.find_backup_key(cx)));
    let mut found = sent(&mut commands, |command| match command {
        WorkerCmd::RecoverDesktopBackupKey { operation, .. } => Some(operation),
        _ => None,
    });
    let operation = found.remove(0);
    let key = "k".repeat(32);
    let late = GuiEvent::BackupKeyRecovered { operation: picked[0].clone(), result: Err("Cũ".into()) };
    tell(late, cx);
    assert!(backup_status(&shell, cx).0, "an answer to something older ends nothing");
    tell(GuiEvent::BackupKeyRecovered { operation, result: Ok(key.clone().into()) }, cx);
    assert!(backup_status(&shell, cx).1);

    cx.update(|_, cx| view.update(cx, |view, cx| view.import_backup(cx)));
    let mut imports = sent(&mut commands, |command| match command {
        WorkerCmd::ImportDesktopBackup { path, key, operation } => Some((path, key.to_string(), operation)),
        _ => None,
    });
    let (from, used, operation) = imports.remove(0);
    assert_eq!((from, used), (path, key));
    assert!(cx.read(|cx| view.read(cx).sync().backup.key.is_empty()), "the key is not kept");
    cx.update(|_, cx| view.update(cx, |view, cx| view.stop_backup(cx)));
    assert!(!cx.read(|cx| view.read(cx).sync().backup.may_stop()));
    tell(GuiEvent::BackupProgress { operation: operation.clone(), phase: "Đang đọc".into() }, cx);
    assert_eq!(backup_status(&shell, cx).2, "Đang dừng tác vụ…");
    tell(GuiEvent::BackupImportFinished { operation, result: Err("Đã dừng".into()) }, cx);
    assert_eq!(backup_status(&shell, cx), (false, false, "Không thể nhập bản sao lưu: Đã dừng".to_owned()));
}

#[gpui::test]
fn messages_are_asked_from_the_phone(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    cx.update(|_, cx| view.update(cx, |view, cx| view.sync_phone(false, cx)));
    let asked = sent(&mut commands, |command| match command {
        WorkerCmd::SyncPhoneMessages { origin, threads, send_phone_prompt } => {
            Some((origin, threads.len(), send_phone_prompt))
        }
        _ => None,
    });
    assert_eq!(asked, [(stamp(), 1, true)]);
    for (uin, progress) in [(UIN, 0.4), ("1000000000002", 0.9)] {
        let news = GuiEvent::PhoneSyncProgress { uin: uin.into(), progress, status: "Đang nhận".into() };
        assert!(events.send(news).is_ok());
    }
    take_events(cx);
    assert_eq!(cx.read(|cx| view.read(cx).sync().phone.progress), 0.4, "the other account does not count");
}

fn texts_sent(commands: &mut UnboundedReceiver<WorkerCmd>) -> usize {
    texts(commands).len()
}

#[gpui::test]
fn nothing_is_sent_while_another_account_opens(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    press_in_settings(&shell, SettingsEvent::OpenAccount("1000000000002".into()), cx);
    let switches = sent(&mut commands, |command| match command {
        WorkerCmd::SwitchAccount { target_uin, seq } => Some((target_uin, seq)),
        _ => None,
    });
    assert_eq!(switches.len(), 1);
    assert_eq!(switches[0].0, "1000000000002");
    type_text(cx, "Chào");
    press(cx, "enter");
    assert_eq!(texts_sent(&mut commands), 0);
    finish_switch(switches[0].1);
    let failed = GuiEvent::AccountSwitchFailed { message: "Không mở được".into(), current: stamp() };
    assert!(events.send(failed).is_ok());
    take_events(cx);
    press(cx, "enter");
    assert_eq!(texts_sent(&mut commands), 1, "the text waited in the box");
}

#[gpui::test]
fn messages_that_wait_are_taken_before_another_account_opens(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    cx.simulate_click(point(px(24.0), px(680.0)), Modifiers::none());
    cx.run_until_parked();
    let settings = cx.read(|cx| shell.read(cx).settings_window().cloned()).expect("open");
    let threads = vec![an(vec![incoming("1002")])];
    let live = GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads };
    cx.update(|_, cx| {
        assert!(events.send(live).is_ok());
        settings.update(cx, |_, cx| cx.emit(SettingsEvent::OpenAccount("1000000000002".into())));
    });
    cx.run_until_parked();
    let view = workspace(&shell, cx);
    let has_it = |cx: &gpui::App| view.read(cx).thread("101").unwrap().messages.iter().any(|m| m.id == "1002");
    assert!(cx.read(has_it), "it would be dropped once the other account is open");
    let switches = sent(&mut commands, |command| match command {
        WorkerCmd::SwitchAccount { seq, .. } => Some(seq),
        _ => None,
    });
    finish_switch(switches[0]);
}

#[gpui::test]
fn the_account_is_left_after_the_question(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    press_in_settings(&shell, SettingsEvent::LogOut, cx);
    let is_logout = |command| matches!(command, WorkerCmd::Logout).then_some(());
    assert!(sent(&mut commands, is_logout).is_empty(), "not before the answer");
    assert!(click_until(&mut commands, cx, (391.0, 320.0, 440.0), is_logout).is_some());
    assert!(events.send(GuiEvent::LoggedOut).is_ok());
    take_events(cx);
    assert!(cx.read(|cx| shell.read(cx).workspace().is_none() && shell.read(cx).login().is_some()));
}

#[gpui::test]
fn one_more_account_is_added_and_the_way_back_opens_the_old_one(cx: &mut TestAppContext) {
    let mut commands = worker();
    std::fs::write("session.json", "{}").unwrap();
    set_active_uin(UIN);
    let (shell, _events, cx) = open_shell(AppSettings::default(), cx);
    press_in_settings(&shell, SettingsEvent::AddAccount, cx);
    let login = cx.read(|cx| shell.read(cx).login().cloned()).expect("the login screen");
    assert!(cx.read(|cx| shell.read(cx).workspace().is_none()));
    assert_eq!(active_uin(), "", "nothing is written for the old account from now on");
    asked(&mut commands);
    cx.update(|_, cx| login.update(cx, |_, cx| cx.emit(LoginEvent::OpenAccount(UIN.into()))));
    cx.run_until_parked();
    let switches = sent(&mut commands, |command| match command {
        WorkerCmd::SwitchAccount { target_uin, seq } => Some((target_uin, seq)),
        _ => None,
    });
    assert_eq!(switches[0].0, UIN);
    finish_switch(switches[0].1);
    std::fs::remove_file("session.json").unwrap();
}

fn hoa() -> PhoneLookupResult {
    PhoneLookupResult {
        user_id: "777".into(),
        display_name: "Hoà".into(),
        zalo_name: "Hoà".into(),
        phone: "0900000000".into(),
        avatar: String::new(),
        status: String::new(),
        friendship: FriendshipStatus::Stranger,
    }
}

fn lookup(commands: &mut UnboundedReceiver<WorkerCmd>) -> Vec<(AccountStamp, String)> {
    sent(commands, |command| match command {
        WorkerCmd::LookupPhone { origin, phone } => Some((origin, phone)),
        _ => None,
    })
}

/// Ids of the conversations handed over to be stored.
fn saved(commands: &mut UnboundedReceiver<WorkerCmd>) -> Vec<String> {
    let batches = sent(commands, |command| match command {
        WorkerCmd::PersistThreads(batch) => {
            Some(batch.threads.iter().map(|thread| thread.id.clone()).collect::<Vec<_>>())
        }
        _ => None,
    });
    batches.concat()
}

/// Look the number in the search box up.
fn look_up(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    cx.simulate_click(point(px(300.0), px(60.0)), Modifiers::none());
    cx.simulate_input("0900000000");
    press(cx, "enter");
    assert!(cx.read(|cx| shell.read(cx).phone_dialog().is_some()), "the dialog opens");
}

#[gpui::test]
fn a_number_is_looked_up_and_written_to(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    lookup(&mut commands);
    look_up(&shell, cx);
    let asked = lookup(&mut commands);
    assert_eq!(asked, [(stamp(), "0900000000".to_owned())]);

    let old = AccountStamp { uin: "1".into(), epoch: 0 };
    let answer = |origin| GuiEvent::PhoneLookupFinished { origin, phone: "0900000000".into(), result: Ok(hoa()) };
    assert!(events.send(answer(old)).is_ok());
    take_events(cx);
    let found = |cx: &VisualTestContext| {
        cx.read(|cx| {
            shell.read(cx).phone_dialog().unwrap().read(cx).model().found.clone().map(|found| found.friendship)
        })
    };
    assert_eq!(found(cx), None, "it was asked for another account");
    assert!(events.send(answer(stamp())).is_ok());
    take_events(cx);
    assert_eq!(found(cx), Some(FriendshipStatus::Stranger));

    let view = workspace(&shell, cx);
    cx.update(|_, cx| view.update(cx, |view, cx| view.befriend(&hoa(), cx)));
    let invited = sent(&mut commands, |command| match command {
        WorkerCmd::AddFriend { origin, user_id, .. } => Some((origin, user_id)),
        _ => None,
    });
    assert_eq!(invited, [(stamp(), "777".to_owned())]);
    let (origin, user_id) = (stamp(), "777".to_owned());
    let status = FriendshipStatus::OutgoingPending;
    assert!(events.send(GuiEvent::FriendStatusChecked { origin, user_id, status, online: None, is_oa: false }).is_ok());
    take_events(cx);
    assert_eq!(found(cx), Some(FriendshipStatus::OutgoingPending));

    press(cx, "escape");
    type_text(cx, "đang viết");
    let draft = |cx: &VisualTestContext| cx.read(|cx| view.read(cx).compose_text().to_owned());
    assert_eq!(draft(cx), "đang viết");
    for _ in 0..2 {
        cx.update(|window, cx| view.update(cx, |view, cx| view.write_to(hoa(), window, cx)));
        take_events(cx);
        assert_eq!(cx.read(|cx| view.read(cx).selected().map(str::to_owned)).as_deref(), Some("Hoà"));
        assert_eq!(draft(cx), "");
    }
    assert!(saved(&mut commands).contains(&"777".to_owned()));
    cx.update(|_, cx| view.update(cx, |view, cx| view.open_by_id("101", cx)));
    cx.run_until_parked();
    assert_eq!(draft(cx), "đang viết", "it stayed with its conversation");
}

#[gpui::test]
fn the_account_menu_opens_closes_and_acts(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, _events, cx) = open_shell(AppSettings::default(), cx);
    let is_open = |cx: &VisualTestContext| cx.read(|cx| shell.read(cx).account_menu().is_some());
    let click = |x: f32, y: f32, cx: &mut VisualTestContext| {
        cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        cx.run_until_parked();
    };
    click(60.0, 50.0, cx);
    assert!(is_open(cx));
    click(60.0, 50.0, cx);
    assert!(!is_open(cx), "the account closes it again");
    click(60.0, 50.0, cx);
    press(cx, "escape");
    assert!(!is_open(cx));
    click(60.0, 50.0, cx);
    click(700.0, 400.0, cx);
    assert!(!is_open(cx), "a click elsewhere closes it");

    click(60.0, 50.0, cx);
    sent(&mut commands, |_| None::<()>);
    let menu = cx.read(|cx| shell.read(cx).account_menu().cloned()).unwrap();
    cx.update(|_, cx| menu.update(cx, |_, cx| cx.emit(AccountMenuEvent::Refresh)));
    cx.run_until_parked();
    assert!(!is_open(cx));
    let is_refresh = |command| matches!(command, WorkerCmd::RefreshThreadsManual).then_some(());
    assert_eq!(sent(&mut commands, is_refresh).len(), 1);

    let view = workspace(&shell, cx);
    cx.update(|_, cx| view.update(cx, |_, cx| cx.emit(WorkspaceEvent::SyncSettings)));
    cx.run_until_parked();
    assert!(cx.read(|cx| shell.read(cx).settings_window().is_some()));
}

/// The button of the sync opens a small window beside it, as in the window before this one.
#[gpui::test]
fn the_sync_button_opens_its_small_window(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, _events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let is_open = |cx: &VisualTestContext| cx.read(|cx| shell.read(cx).sync_menu().is_some());
    let ask = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| view.update(cx, |_, cx| cx.emit(WorkspaceEvent::SyncMenu)));
        cx.run_until_parked();
    };
    ask(cx);
    assert!(is_open(cx));
    ask(cx);
    assert!(!is_open(cx), "the button closes it again");
    ask(cx);
    press(cx, "escape");
    assert!(!is_open(cx));
    ask(cx);
    cx.simulate_click(point(px(700.0), px(120.0)), Modifiers::none());
    cx.run_until_parked();
    assert!(!is_open(cx), "a click elsewhere closes it");

    ask(cx);
    sent(&mut commands, |_| None::<()>);
    let menu = cx.read(|cx| shell.read(cx).sync_menu().cloned()).unwrap();
    cx.update(|_, cx| menu.update(cx, |_, cx| cx.emit(SyncMenuEvent::Settings)));
    cx.run_until_parked();
    assert!(!is_open(cx));
    assert!(cx.read(|cx| shell.read(cx).settings_window().is_some()));
}

/// Reading the list again tells how it went, but only when the user asked for it.
#[gpui::test]
fn a_refresh_the_user_asked_for_tells_how_it_went(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let origin = stamp();
    let ended = |manual, errors: &[&str]| GuiEvent::RefreshFinished {
        origin: origin.clone(),
        threads: 12,
        messages: 0,
        errors: errors.iter().map(|error| (*error).to_owned()).collect(),
        manual,
    };
    assert!(events.send(ended(false, &["mạng"])).is_ok());
    take_events(cx);
    assert!(toasts(&shell, cx).is_empty());
    assert!(events.send(ended(true, &[])).is_ok());
    assert!(events.send(ended(true, &["mạng", "nhóm"])).is_ok());
    take_events(cx);
    let told = toasts(&shell, cx);
    assert!(told.iter().any(|text| text.contains("Đã làm mới 12 hội thoại (0 tin nhắn)")), "{told:?}");
    assert!(told.iter().any(|text| text.contains("Làm mới 12 hội thoại · 2 lỗi (vd. mạng)")), "{told:?}");
}

/// What comes for an account that is signed in but not on screen is counted, shown in the menu and
/// forgotten once that account is opened or everybody signed out.
#[gpui::test]
fn messages_of_other_accounts_are_counted_in_the_menu(cx: &mut TestAppContext) {
    const OTHER: &str = "1000000000002";
    let _commands = worker();
    std::fs::create_dir_all("accounts").unwrap();
    let saved = format!("accounts/{OTHER}.json");
    std::fs::write(&saved, format!(r#"{{"login":{{"uin":"{OTHER}","display_name":"Tài khoản hai"}}}}"#)).unwrap();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let came = |uin: &str, incoming: usize, titles: &[&str]| {
        let banner = |title: &&str| BackgroundBanner {
            thread_id: "202".into(),
            title: (*title).into(),
            body: "Mai họp nhé".into(),
            hidden: false,
        };
        GuiEvent::BackgroundAccountActivity(BackgroundActivity {
            uin: uin.into(),
            account_name: "Tài khoản hai".into(),
            banners: titles.iter().map(banner).collect(),
            incoming,
        })
    };
    let unread = |cx: &VisualTestContext| cx.read(|cx| shell.read(cx).other_accounts().read(cx).unread(OTHER));
    for event in [came(OTHER, 3, &["Bình"]), came(OTHER, 2, &[]), came(UIN, 4, &["An"])] {
        assert!(events.send(event).is_ok());
    }
    take_events(cx);
    assert_eq!(unread(cx), 3, "neither muted conversations nor the account on screen count");
    assert_eq!(cx.read(|cx| shell.read(cx).other_accounts().read(cx).total()), 3);

    cx.simulate_click(point(px(60.0), px(50.0)), Modifiers::none());
    take_events(cx);
    assert!(cx.read(|cx| shell.read(cx).account_menu().is_some()));
    assert!(events.send(came(OTHER, 100, &["Bình"])).is_ok());
    take_events(cx);
    assert_eq!(unread(cx), 103, "also while the menu is open");
    std::fs::remove_file(saved).unwrap();

    let opened = GuiEvent::LoginSuccess { name: "Tài khoản hai".into(), uin: OTHER.into(), avatar: None };
    assert!(events.send(opened).is_ok());
    take_events(cx);
    assert_eq!(unread(cx), 0);

    assert!(events.send(came(UIN, 1, &["An"])).is_ok());
    take_events(cx);
    assert_eq!(cx.read(|cx| shell.read(cx).other_accounts().read(cx).unread(UIN)), 1);
    assert!(events.send(GuiEvent::LoggedOut).is_ok());
    take_events(cx);
    assert_eq!(cx.read(|cx| shell.read(cx).other_accounts().read(cx).total()), 0);
}

/// The settings say what the desktop is told about another account.
#[test]
fn the_notice_of_another_account_follows_the_settings() {
    let banners = || vec![("Bình → Tài khoản hai".to_owned(), "Mai họp nhé".to_owned())];
    let alert = |change: fn(&mut serde_json::Value), masked: bool| {
        let mut settings = serde_json::to_value(AppSettings::default()).unwrap();
        change(&mut settings);
        let settings: AppSettings = serde_json::from_value(settings).unwrap();
        Alert::of_other_account(&settings, banners(), 5, masked)
    };
    let full = alert(|s| s["tray_bubble_mode"] = "full".into(), false).unwrap();
    assert_eq!((full.banners, full.tray.as_deref()), (banners(), Some("Bạn có tin nhắn mới")));
    assert!(full.sound && !full.flash);
    let masked = alert(|s| s["tray_bubble_mode"] = "full".into(), true).unwrap();
    assert_eq!(masked.tray.as_deref(), Some("Bạn có thông báo mới"));
    let simple = alert(|s| s["tray_bubble_mode"] = "simple".into(), false).unwrap();
    assert_eq!(simple.banners, [("1807zalo".to_owned(), "Có 5 tin nhắn mới".to_owned())]);
    let off = alert(|s| s["tray_bubble_mode"] = "off".into(), false).unwrap();
    assert!(off.banners.is_empty() && off.tray.is_none() && off.sound, "only the sound is left");
    let silent = alert(|s| s["play_notification_sound"] = false.into(), false).unwrap();
    assert!(!silent.sound);
    assert!(alert(|s| s["enable_notifications"] = false.into(), false).is_none());
}

/// Storage moved a message to its own group: the loaded copy follows.
#[gpui::test]
fn a_message_moved_to_its_group_moves_on_screen(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let group = |id: &str, messages: Vec<ChatMessage>| Thread {
        id: id.into(),
        name: format!("Nhóm {id}"),
        is_group: true,
        messages,
        ..Thread::default()
    };
    let origin = AccountStamp::new(UIN, account_epoch());
    let batch = GuiEvent::ThreadsUpdated {
        account: UIN.into(),
        epoch: origin.epoch,
        threads: vec![group("301", vec![incoming("1002")]), group("302", vec![incoming("1003")])],
    };
    assert!(events.send(batch).is_ok());
    cx.run_until_parked();
    let view = workspace(&shell, cx);
    let holds = |group: &str, id: &str, cx: &VisualTestContext| {
        cx.read(|cx| view.read(cx).thread(group).unwrap().messages.iter().any(|m| m.id == id))
    };
    assert!(holds("301", "1002", cx));
    let moved = || Rehomed {
        msg_id: "1002".into(),
        home: group("302", vec![incoming("1002")]),
        left: group("301", Vec::new()),
    };
    let stale = GuiEvent::MessagesRehomed { origin: AccountStamp::new("1000000000009", 1), moved: vec![moved()] };
    assert!(events.send(stale).is_ok());
    cx.run_until_parked();
    assert!(holds("301", "1002", cx), "that was another account");
    assert!(events.send(GuiEvent::MessagesRehomed { origin, moved: vec![moved()] }).is_ok());
    cx.run_until_parked();
    assert!(!holds("301", "1002", cx));
}

/// Ask for the stored messages to be deleted and say yes. Whether the worker was told.
fn wipe(shell: &Entity<Shell>, commands: &mut UnboundedReceiver<WorkerCmd>, cx: &mut VisualTestContext) -> bool {
    let is_wipe = |command| matches!(command, WorkerCmd::WipeLocalData).then_some(());
    cx.simulate_click(point(px(60.0), px(50.0)), Modifiers::none());
    cx.run_until_parked();
    let menu = cx.read(|cx| shell.read(cx).account_menu().cloned()).unwrap();
    cx.update(|_, cx| menu.update(cx, |_, cx| cx.emit(AccountMenuEvent::Wipe)));
    cx.run_until_parked();
    assert!(sent(commands, is_wipe).is_empty(), "not before the answer");
    click_until(commands, cx, (400.0, 340.0, 440.0), is_wipe).is_some()
}

#[gpui::test]
fn stored_messages_are_deleted_after_the_question(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let messages = |cx: &VisualTestContext| {
        cx.read(|cx| shell.read(cx).workspace().unwrap().read(cx).thread("101").map(|thread| thread.messages.len()))
    };
    assert!(wipe(&shell, &mut commands, cx));
    assert!(!wipe(&shell, &mut commands, cx), "once is enough");
    arrive(&events, cx, "1002");
    assert_eq!((messages(cx), saved(&mut commands).len()), (Some(2), 0), "nothing is written meanwhile");
    assert!(events.send(GuiEvent::LocalDataWipeFailed("busy".into())).is_ok());
    take_events(cx);
    assert_eq!(saved(&mut commands), ["101"], "now it is");
    assert!(wipe(&shell, &mut commands, cx), "it can be tried again");
    type_text(cx, "đang viết");
    assert!(events.send(GuiEvent::LocalDataWiped).is_ok());
    take_events(cx);
    assert_eq!((messages(cx), saved(&mut commands).len()), (None, 0));
    arrive(&events, cx, "1003");
    let view = workspace(&shell, cx);
    assert!(cx.read(|cx| view.read(cx).compose_text().is_empty()));
}

#[gpui::test]
fn messages_that_were_not_written_are_told_and_written_again(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    arrive(&events, cx, "1002");
    saved(&mut commands);
    let origin = stamp();
    let failed = |tell| events.send(GuiEvent::PersistFailed { origin: origin.clone(), tell }).is_ok();
    assert!(failed(Some("Chưa lưu được")) && failed(None));
    take_events(cx);
    assert_eq!(toasts(&shell, cx), ["Chưa lưu được"]);
    assert!(saved(&mut commands).is_empty(), "not at once");
    cx.executor().advance_clock(std::time::Duration::from_secs(16));
    cx.run_until_parked();
    let again = saved(&mut commands);
    assert!(again.contains(&"101".to_owned()), "{again:?}");
}

#[gpui::test]
fn nothing_is_deleted_while_another_account_opens(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, _events, cx) = open_shell(AppSettings::default(), cx);
    press_in_settings(&shell, SettingsEvent::OpenAccount("1000000000002".into()), cx);
    press(cx, "escape");
    let switches = sent(&mut commands, |command| match command {
        WorkerCmd::SwitchAccount { seq, .. } => Some(seq),
        _ => None,
    });
    assert_eq!(switches.len(), 1);
    assert!(!wipe(&shell, &mut commands, cx), "the worker would delete the data of the other account");
    finish_switch(switches[0]);
}

#[gpui::test]
fn writing_to_someone_hidden_asks_for_the_pin_with_the_focus(cx: &mut TestAppContext) {
    let _commands = worker();
    let (salt, hash) = create_hidden_pin_digest("1357").unwrap();
    let settings = serde_json::from_value(serde_json::json!({
        "hidden_threads": ["101"], "hidden_chat_pin_enabled": true,
        "hidden_chat_pin_salt": salt, "hidden_chat_pin_hash": hash,
    }));
    let (shell, events, cx) = open_shell(settings.unwrap(), cx);
    look_up(&shell, cx);
    let found = PhoneLookupResult { user_id: "101".into(), ..hoa() };
    let answer = GuiEvent::PhoneLookupFinished { origin: stamp(), phone: "0900000000".into(), result: Ok(found) };
    assert!(events.send(answer).is_ok());
    take_events(cx);
    let asks = |cx: &VisualTestContext| cx.read(|cx| shell.read(cx).hidden_pin().is_some());
    let mut y = 400.0;
    while !asks(cx) && y < 540.0 {
        cx.simulate_click(point(px(420.0), px(y)), Modifiers::none());
        cx.run_until_parked();
        y += 10.0;
    }
    assert!(asks(cx));
    cx.simulate_input("1357");
    press(cx, "enter");
    assert!(!asks(cx), "the digits went to the dialog");
    let view = workspace(&shell, cx);
    assert_eq!(cx.read(|cx| view.read(cx).selected().map(str::to_owned)).as_deref(), Some("An"));
}

#[gpui::test]
fn a_message_of_a_hidden_conversation_is_shown_after_the_pin(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (salt, hash) = create_hidden_pin_digest("1357").unwrap();
    let settings = serde_json::from_value(serde_json::json!({
        "hidden_threads": ["101"], "hidden_chat_pin_enabled": true,
        "hidden_chat_pin_salt": salt, "hidden_chat_pin_hash": hash,
    }));
    let (shell, _events, cx) = open_shell(settings.unwrap(), cx);
    let view = workspace(&shell, cx);
    let wanted = |commands: &mut UnboundedReceiver<WorkerCmd>| {
        sent(commands, |command| match command {
            WorkerCmd::LoadAroundMessage { request, .. } => Some(request),
            _ => None,
        })
    };
    view.update(cx, |view, cx| view.open_reminder("101", "9100", cx));
    cx.run_until_parked();
    assert!(cx.read(|cx| shell.read(cx).hidden_pin().is_some()));
    assert!(wanted(&mut commands).is_empty(), "not before the PIN");
    press(cx, "escape");
    assert!(cx.read(|cx| shell.read(cx).hidden_pin().is_none()));
    let unlock = cx.debug_bounds("Mở khoá bằng mã PIN").expect("on the hidden conversation").center();
    cx.simulate_click(unlock, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_input("1357");
    press(cx, "enter");
    assert!(wanted(&mut commands).is_empty(), "the jump was given up with the PIN");
    view.update(cx, |view, cx| view.lock_hidden(cx));
    view.update(cx, |view, cx| view.open_reminder("101", "9100", cx));
    cx.run_until_parked();
    cx.simulate_input("1357");
    press(cx, "enter");
    assert_eq!(cx.read(|cx| view.read(cx).selected().map(str::to_owned)).as_deref(), Some("An"));
    assert_eq!(wanted(&mut commands).len(), 1, "the message is looked for");
}

fn feed_permits(commands: &mut UnboundedReceiver<WorkerCmd>) -> (Vec<FeedPermit>, Vec<String>) {
    let (mut posts, mut profiles) = (Vec::new(), Vec::new());
    while let Ok(command) = commands.try_recv() {
        match command {
            WorkerCmd::FetchTimelineFeed { permit, .. } => posts.push(permit),
            WorkerCmd::FetchSocialProfile { target_uid, .. } => profiles.push(target_uid),
            _ => {}
        }
    }
    (posts, profiles)
}

fn hanh_and_binh() -> (Vec<SocialUserProfile>, Vec<FeedItem>) {
    let person =
        |uid: &str, name: &str| SocialUserProfile::from_json(uid, &serde_json::json!({ "displayName": name })).unwrap();
    let post = |uid: &str, name: &str| -> FeedItem {
        serde_json::from_value(serde_json::json!({
            "feed_id": uid, "author": { "uid": uid, "display_name": name, "avatar_url": "" }, "date_str": "",
            "content": "Chào", "status_badge": null, "media_list": [], "comments": [], "timestamp_ms": 0,
            "reaction": { "like_count": 0, "comment_count": 0, "is_liked": false, "top_reactions": [] },
        }))
        .unwrap()
    };
    (vec![person("501", "Hạnh"), person("502", "Bình")], vec![post("501", "Hạnh"), post("502", "Bình")])
}

#[gpui::test]
fn the_feed_shows_the_posts_and_one_person(cx: &mut TestAppContext) {
    let mut commands = worker();
    set_active_uin(UIN);
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    view.update(cx, |view, cx| view.open_page(Page::Feed, cx));
    cx.run_until_parked();
    let (posts, _) = feed_permits(&mut commands);
    assert_eq!(posts.len(), 1);
    events.send(GuiEvent::SocialTimelineLoaded(posts[0].clone(), Ok(hanh_and_binh()))).unwrap();
    take_events(cx);
    view.read_with(cx, |view, _| {
        assert_eq!(view.listed_posts(), ["Hạnh", "Bình"]);
        assert_eq!(view.listed_friends(), ["Hạnh", "Bình"]);
    });
    // The first friend of the list beside the posts.
    cx.simulate_click(point(px(330.0), px(260.0)), Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.listed_posts(), ["Hạnh"]);
        assert_eq!(view.shown_profile(), Some("Hạnh"));
    });
    assert!(feed_permits(&mut commands).1.is_empty(), "the profile is known");
}

#[gpui::test]
fn the_search_of_the_feed_narrows_friends_and_posts(cx: &mut TestAppContext) {
    let mut commands = worker();
    set_active_uin(UIN);
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    view.update(cx, |view, cx| view.open_page(Page::Feed, cx));
    let (posts, _) = feed_permits(&mut commands);
    events.send(GuiEvent::SocialTimelineLoaded(posts[0].clone(), Ok(hanh_and_binh()))).unwrap();
    take_events(cx);
    let query = view.read_with(cx, |view, _| view.feed_query().clone());
    cx.update(|window, cx| query.update(cx, |field, cx| field.set_value("binh", window, cx)));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.listed_posts(), ["Bình"]);
        assert_eq!(view.listed_friends(), ["Bình"]);
    });
}

#[gpui::test]
fn the_feed_is_dropped_when_it_is_switched_off_or_the_account_changes(cx: &mut TestAppContext) {
    let mut commands = worker();
    set_active_uin(UIN);
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let leave: [fn(&mut Workspace, &mut gpui::Context<Workspace>); 3] =
        [|view, cx| view.leave_feed(cx), |view, cx| view.lock(cx), |view, cx| view.begin_switch(cx)];
    for leave in leave {
        view.update(cx, |view, cx| view.open_page(Page::Feed, cx));
        let (posts, _) = feed_permits(&mut commands);
        assert_eq!(posts.len(), 1);
        view.update(cx, leave);
        assert!(posts[0].is_cancelled());
        events.send(GuiEvent::SocialTimelineLoaded(posts[0].clone(), Ok(hanh_and_binh()))).unwrap();
        take_events(cx);
        view.read_with(cx, |view, _| {
            assert_eq!(view.page(), Page::Messages);
            assert!(view.listed_posts().is_empty());
        });
    }
}

#[gpui::test]
fn locking_the_hidden_conversations_takes_the_person_off_the_feed(cx: &mut TestAppContext) {
    let mut commands = worker();
    set_active_uin(UIN);
    let settings = serde_json::from_value(serde_json::json!({ "hidden_threads": ["501"] })).unwrap();
    let (shell, events, cx) = open_shell(settings, cx);
    let view = workspace(&shell, cx);
    let hanh = Thread { id: "501".into(), name: "Hạnh".into(), messages: vec![incoming("77")], ..Thread::default() };
    let epoch = account_epoch();
    events.send(GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch, threads: vec![hanh] }).unwrap();
    take_events(cx);
    view.update(cx, |view, cx| {
        view.unlock_thread("501".into(), cx);
        view.open_page(Page::Feed, cx);
    });
    let (posts, _) = feed_permits(&mut commands);
    events.send(GuiEvent::SocialTimelineLoaded(posts[0].clone(), Ok(hanh_and_binh()))).unwrap();
    take_events(cx);
    cx.simulate_click(point(px(330.0), px(260.0)), Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert_eq!(view.shown_profile(), Some("Hạnh")));
    view.update(cx, |view, cx| view.lock_hidden(cx));
    view.read_with(cx, |view, _| {
        assert_eq!(view.page(), Page::Feed);
        assert_eq!(view.shown_profile(), None);
        assert_eq!(view.listed_posts(), ["Bình"]);
        assert_eq!(view.listed_friends(), ["Bình"]);
    });
}

#[gpui::test]
fn a_dropped_feed_forgets_what_was_searched_for(cx: &mut TestAppContext) {
    let _commands = worker();
    set_active_uin(UIN);
    let (shell, _, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    view.update(cx, |view, cx| view.open_page(Page::Feed, cx));
    let query = view.read_with(cx, |view, _| view.feed_query().clone());
    cx.update(|window, cx| query.update(cx, |field, cx| field.set_value("binh", window, cx)));
    cx.run_until_parked();
    view.update(cx, |view, cx| view.lock(cx));
    view.update(cx, |view, cx| view.open_page(Page::Feed, cx));
    cx.run_until_parked();
    assert_eq!(query.read_with(cx, |field, _| field.value().to_string()), "");
}

/// The Cloud conversation of the account shown as "Kho", in a window wide enough for its folders.
fn open_library(cx: &mut TestAppContext) -> (Entity<Shell>, GuiTx, &mut VisualTestContext) {
    let settings = serde_json::from_value(serde_json::json!({ "cloud_library_view": true })).unwrap();
    let (shell, events, cx) = open_shell(settings, cx);
    cx.simulate_resize(gpui::size(px(1300.0), px(800.0)));
    let account =
        Account {
            uin: UIN.into(), name: "Người dùng thử".into(), send2me_id: "900".into(), ..Default::default()
        };
    let note = |id: &str, text: &str, ago: i64| ChatMessage {
        text: text.into(),
        is_outgoing: true,
        ts: (unix_now() - ago) * 1000,
        ..incoming(id)
    };
    let messages = vec![note("1", "Mật khẩu wifi", 60), note("2", "Mua sữa", 1)];
    let mut cloud = Thread { id: "900".into(), name: "Cloud của tôi".into(), messages, ..Thread::default() };
    cloud.presentation.is_friend = Some(true);
    let threads = vec![an(vec![incoming("1001")]), cloud];
    let list =
        StoredList { account, epoch: account_epoch(), threads, labels: Some(Default::default()), ..Default::default() };
    assert!(events.send(GuiEvent::StoredListLoaded(Box::new(list))).is_ok());
    take_events(cx);
    let view = workspace(&shell, cx);
    view.update(cx, |view, cx| view.open_page(Page::Cloud, cx));
    cx.run_until_parked();
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.library().loaded));
    (shell, events, cx)
}

/// Name of every folder and how many items it holds.
fn folders(view: &Entity<Workspace>, cx: &VisualTestContext) -> Vec<(String, usize)> {
    let scopes = view.read_with(cx, |view, _| view.library().scopes());
    scopes.into_iter().skip(2).map(|(_, name, count)| (name, count)).collect()
}

#[gpui::test]
fn cloud_items_are_filed_by_dragging_and_go_back_when_the_folder_does(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, _events, cx) = open_library(cx);
    let view = workspace(&shell, cx);
    let at = |x: f32, y: f32| point(px(x), px(y));
    cx.simulate_click(at(600.0, 230.0), Modifiers::default());
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.folder_dialog().is_some()));
    cx.simulate_input("Việc nhà");
    press(cx, "enter");
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.folder_dialog().is_none()));
    assert_eq!(folders(&view, cx), [("Việc nhà".to_owned(), 0)]);

    let (from, to) = (at(900.0, 245.0), at(610.0, 230.0));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(at(880.0, 247.0), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(folders(&view, cx), [("Việc nhà".to_owned(), 1)]);

    // A folder with an item asks first.
    let id = view.read_with(cx, |view, _| view.library().folders.folders[0].id);
    cx.simulate_mouse_down(to, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_click(at(650.0, 282.0), Modifiers::default());
    cx.run_until_parked();
    let asked = view.read_with(cx, |view, _| view.library().confirm_delete.as_ref().map(|folder| folder.id));
    assert_eq!(asked, Some(id));
    view.update(cx, |view, cx| view.delete_folder_confirmed(cx));
    cx.run_until_parked();
    assert!(folders(&view, cx).is_empty());
    assert!(shell.read_with(cx, |shell, _| shell.folder_dialog().is_none()));
}

#[gpui::test]
fn the_search_key_looks_in_the_library_and_a_note_opens_in_the_chat(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, _events, cx) = open_library(cx);
    let view = workspace(&shell, cx);
    press(cx, "ctrl-f");
    cx.simulate_input("wifi");
    cx.run_until_parked();
    let shown = view.read_with(cx, |view, _| view.library().shown().map(|shown| shown.items.len()));
    assert_eq!(shown, Some(1));
    cx.simulate_click(point(px(900.0), px(245.0)), Modifiers::default());
    cx.run_until_parked();
    let shown = |cx: &VisualTestContext| view.read_with(cx, |view, cx| view.shows_library(cx));
    assert!(!shown(cx), "a note is shown among the messages");
    cx.simulate_click(point(px(1120.0), px(68.0)), Modifiers::default());
    cx.run_until_parked();
    assert!(shown(cx));
}

#[gpui::test]
fn an_item_is_filed_with_the_keys_and_nothing_is_while_messages_are_deleted(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, _events, cx) = open_library(cx);
    let view = workspace(&shell, cx);
    let more = point(px(1251.0), px(243.0));
    cx.simulate_click(more, Modifiers::default());
    cx.run_until_parked();
    walk(cx, "down down enter");
    walk(cx, "down down enter");
    assert!(shell.read_with(cx, |shell, _| shell.folder_dialog().is_some()), "the last row makes a folder");
    cx.simulate_input("Tạm");
    view.update(cx, |view, _| view.set_wiping(true));
    press(cx, "enter");
    assert_eq!(folders(&view, cx), []);
    view.update(cx, |view, _| view.set_wiping(false));
    press(cx, "enter");
    assert_eq!(folders(&view, cx), [("Tạm".to_owned(), 1)]);
    let id = view.read_with(cx, |view, _| view.library().folders.folders[0].id);
    view.update(cx, |view, cx| {
        assert!(view.library().confirm_delete.is_none());
        view.remove_folder(id, cx);
        view.delete_folder_confirmed(cx);
    });
    cx.run_until_parked();
    assert_eq!(folders(&view, cx), []);
}

#[gpui::test]
fn locking_the_app_closes_the_folder_dialog(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, _events, cx) = open_library(cx);
    let view = workspace(&shell, cx);
    cx.simulate_click(point(px(600.0), px(230.0)), Modifiers::default());
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.library().is_asking()));
    view.update(cx, |view, cx| view.lock(cx));
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.folder_dialog().is_none()));
}

/// Pick from the menu of the only message with the keyboard, the message being at `y`.
fn choose_for_message(y: f32, keys: &'static str, cx: &mut VisualTestContext) {
    let at = point(px(690.0), px(y));
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    walk(cx, keys);
}

/// Where the only message is, found by picking it from its menu.
fn message_place(view: &Entity<Workspace>, cx: &mut VisualTestContext) -> f32 {
    let mut y = 100.0;
    while y < 600.0 {
        choose_for_message(y, "up up enter", cx);
        if view.read_with(cx, |view, _| view.picked().is_some()) {
            press(cx, "escape");
            return y;
        }
        y += 10.0;
    }
    panic!("the message is nowhere")
}

/// What was asked of the server about messages.
fn message_ops(commands: &mut UnboundedReceiver<WorkerCmd>) -> Vec<String> {
    sent(commands, |command| match command {
        WorkerCmd::React { to_id, msg, reaction, .. } => Some(format!("react {to_id} {} {reaction}", msg.id)),
        WorkerCmd::PinMessage { thread_id, msg, pin, .. } => Some(format!("pin {thread_id} {} {pin}", msg.id)),
        WorkerCmd::DeleteForMe { to_id, msg, .. } => Some(format!("delete {to_id} {}", msg.id)),
        WorkerCmd::DeleteForMeBatch { to_id, msgs, .. } => Some(format!("delete {} of {to_id}", msgs.len())),
        WorkerCmd::Forward { target_id, msg, .. } => Some(format!("forward {} to {target_id}", msg.id)),
        _ => None,
    })
}

fn shown_message(view: &Entity<Workspace>, cx: &VisualTestContext) -> Option<ChatMessage> {
    view.read_with(cx, |view, _| view.thread("101")?.messages.first().cloned())
}

#[gpui::test]
fn the_menu_of_a_message_reacts_stars_and_deletes(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let y = message_place(&view, cx);
    choose_for_message(y, "down enter", cx);
    assert_eq!(message_ops(&mut commands), ["react 101 1001 👍"]);
    choose_for_message(y, "up up up up up up up up enter", cx);
    assert!(shown_message(&view, cx).unwrap().is_starred);
    choose_for_message(y, "up enter", cx);
    assert_eq!(message_ops(&mut commands), ["delete 101 1001"]);
    assert!(shown_message(&view, cx).is_some(), "it stays until the server agrees");
    let deleted = GuiEvent::MessageDeleted { origin: stamp(), thread_id: "101".into(), msg_id: "1001".into(), ts: 0 };
    assert!(events.send(deleted).is_ok());
    take_events(cx);
    assert!(shown_message(&view, cx).is_none());
}

#[gpui::test]
fn a_recalled_message_and_a_refused_pin_are_shown(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let y = message_place(&view, cx);
    choose_for_message(y, "up up up up up up up up up enter", cx);
    assert_eq!(message_ops(&mut commands), ["pin 101 1001 true"]);
    assert!(shown_message(&view, cx).unwrap().is_pinned, "shown before the server answers");
    let refused = |seq| GuiEvent::MessagePinResult {
        origin: stamp(),
        thread_id: "101".into(),
        msg_id: "1001".into(),
        pin: true,
        topic_id: String::new(),
        error: Some("mất mạng".into()),
        seq,
    };
    for seq in 0..3 {
        assert!(events.send(refused(seq)).is_ok());
    }
    take_events(cx);
    assert!(!shown_message(&view, cx).unwrap().is_pinned, "taken back");
    let (thread_id, msg_id) = ("101".to_owned(), "1001".to_owned());
    assert!(events.send(GuiEvent::MessageRecalled { origin: stamp(), thread_id, msg_id, ts: 0 }).is_ok());
    take_events(cx);
    assert!(shown_message(&view, cx).unwrap().text.contains("thu hồi"));
}

#[gpui::test]
fn picked_messages_are_deleted_after_a_question(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, _events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let picked = |cx: &VisualTestContext| view.read_with(cx, |view, _| view.picked().map(|picked| picked.len()));
    let y = message_place(&view, cx);
    choose_for_message(y, "up up enter", cx);
    assert_eq!(picked(cx), Some(1), "the message itself comes first");
    let row = point(px(900.0), px(y));
    cx.simulate_click(row, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(picked(cx), Some(0), "a click beside the bubble counts");
    cx.simulate_click(row, Modifiers::none());
    press(cx, "escape");
    assert_eq!(picked(cx), None);
    choose_for_message(y, "up up enter", cx);
    let delete = point(px(885.0), px(563.0));
    cx.simulate_click(delete, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(message_ops(&mut commands), [""; 0], "the first click only asks");
    press(cx, "escape");
    assert_eq!(picked(cx), Some(1), "Esc takes the question back first");
    cx.simulate_click(delete, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_click(point(px(925.0), px(563.0)), Modifiers::none());
    cx.run_until_parked();
    let found = message_ops(&mut commands).pop();
    assert_eq!(found.as_deref(), Some("delete 1 of 101"));
    assert_eq!(picked(cx), None);
}

#[gpui::test]
fn a_message_is_shared_from_the_dialog(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, _events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let dialog = |cx: &VisualTestContext| shell.read_with(cx, |shell, _| shell.about_message::<ShareDialog>());
    let ask = |cx: &mut VisualTestContext| {
        let message = Box::new(shown_message(&view, cx).unwrap());
        view.update(cx, |_, cx| cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Share(message))));
        cx.run_until_parked();
    };
    ask(cx);
    assert!(dialog(cx).is_some());
    press(cx, "escape");
    assert!(dialog(cx).is_none());
    ask(cx);
    cx.simulate_click(point(px(5.0), px(400.0)), Modifiers::none());
    cx.run_until_parked();
    assert!(dialog(cx).is_none(), "a click beside the card closes it");
    ask(cx);
    cx.simulate_click(point(px(697.0), px(646.0)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(message_ops(&mut commands), [""; 0], "nobody was picked");
    cx.simulate_click(point(px(420.0), px(209.0)), Modifiers::none());
    cx.run_until_parked();
    let picked = dialog(cx).unwrap().read_with(cx, |dialog, _| dialog.share().picked.clone());
    assert_eq!(picked.into_iter().collect::<Vec<_>>(), ["101"]);
    cx.simulate_click(point(px(690.0), px(646.0)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(message_ops(&mut commands), ["forward 1001 to 101"]);
    assert!(dialog(cx).is_none());
}

#[gpui::test]
fn who_reacted_is_listed_until_the_message_is_gone(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let (thread_id, msg_id) = ("101".to_owned(), "1001".to_owned());
    view.update(cx, |_, cx| cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Reactors { thread_id, msg_id })));
    cx.run_until_parked();
    let open =
        |cx: &VisualTestContext| shell.read_with(cx, |shell, _| shell.about_message::<ReactorWindow>().is_some());
    assert!(open(cx));
    view.update(cx, |view, _| view.unreact("101", "1001"));
    assert_eq!(message_ops(&mut commands), [format!("react 101 1001 {}", zalo_rust::chat::CLEAR_REACTION_CODE)]);
    let deleted = GuiEvent::MessageDeleted { origin: stamp(), thread_id: "101".into(), msg_id: "1001".into(), ts: 0 };
    assert!(events.send(deleted).is_ok());
    take_events(cx);
    assert!(!open(cx), "there is nothing left to show");
}

#[gpui::test]
fn earlier_texts_of_a_message_are_read_from_the_store(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, _events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let ask = MessageAsk::History { msg_id: "1001".into(), text: "Chào bạn".into() };
    view.update(cx, |_, cx| cx.emit(WorkspaceEvent::AskMessage(ask)));
    cx.run_until_parked();
    let history = shell.read_with(cx, |shell, _| shell.about_message::<HistoryWindow>()).unwrap();
    assert_eq!(history.read_with(cx, |history, _| history.edits().map(<[_]>::len)), Some(0), "the store answered");
    press(cx, "escape");
    assert!(shell.read_with(cx, |shell, _| shell.about_message::<HistoryWindow>().is_none()));
}

#[gpui::test]
fn a_failed_action_on_a_message_is_told(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let shown = |cx: &VisualTestContext| {
        shell.read_with(cx, |shell, cx| shell.toasts().read(cx).texts().map(str::to_owned).collect::<Vec<_>>())
    };
    let told = |uin: &str| GuiEvent::MessageActionTold {
        origin: AccountStamp::new(uin.to_owned(), account_epoch()),
        text: "Thu hồi thất bại".into(),
        failed: true,
    };
    assert!(events.send(told("2")).is_ok());
    take_events(cx);
    assert!(shown(cx).is_empty(), "of another account");
    assert!(events.send(told(UIN)).is_ok());
    take_events(cx);
    assert_eq!(shown(cx), ["Thu hồi thất bại"]);
}

#[gpui::test]
fn the_box_takes_text_beside_the_window_about_a_message(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, _events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let (thread_id, msg_id) = ("101".to_owned(), "1001".to_owned());
    view.update(cx, |_, cx| cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Reactors { thread_id, msg_id })));
    cx.run_until_parked();
    cx.simulate_click(point(px(700.0), px(626.0)), Modifiers::none());
    cx.run_until_parked();
    type_text(cx, "Ừ");
    press(cx, "enter");
    assert_eq!(texts(&mut commands).len(), 1);
    assert!(shell.read_with(cx, |shell, _| shell.about_message::<ReactorWindow>().is_some()));
}

#[gpui::test]
fn picking_ends_with_its_conversation_and_after_what_floats_above(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let binh = Thread { id: "102".into(), name: "Bình".into(), messages: vec![incoming("2001")], ..Thread::default() };
    let threads = vec![binh];
    let update = GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads };
    assert!(events.send(update).is_ok());
    take_events(cx);
    view.update(cx, |view, cx| view.open_by_id("101", cx));
    cx.run_until_parked();
    let picking = |cx: &VisualTestContext| view.read_with(cx, |view, _| view.picked().is_some());
    let y = message_place(&view, cx);
    choose_for_message(y, "up up enter", cx);
    assert!(picking(cx));
    view.update(cx, |view, cx| view.open_by_id("102", cx));
    view.update(cx, |view, cx| view.open_by_id("101", cx));
    cx.run_until_parked();
    assert!(!picking(cx));
    choose_for_message(y, "up up enter", cx);
    cx.simulate_click(point(px(756.0), px(624.0)), Modifiers::none());
    cx.run_until_parked();
    let panel = |cx: &VisualTestContext| view.read_with(cx, |view, _| view.stickers().open);
    assert!(panel(cx));
    press(cx, "escape");
    assert_eq!((panel(cx), picking(cx)), (false, true));
    press(cx, "escape");
    assert!(!picking(cx));
}

/// Photo `number` sent by An.
fn photo(number: u32) -> ChatMessage {
    ChatMessage {
        text: "[Hình ảnh]".into(),
        link_thumb: Some(photo_url(number)),
        link_title: Some(format!("Biển {number}")),
        ..incoming(&format!("100{number}"))
    }
}

fn photo_url(number: u32) -> String {
    format!("https://photo-stal-1.zdn.vn/{number}.jpg")
}

/// The worker brings the picture kept as `key`.
fn bring_picture(events: &GuiTx, key: String, size: (u32, u32), cx: &mut VisualTestContext) {
    let image = image::RgbaImage::from_pixel(size.0, size.1, image::Rgba([90, 120, 150, 255]));
    assert!(events.send(GuiEvent::StickerImageReady { key, image }).is_ok());
    take_events(cx);
}

/// Click along the row `y` of the window until a command that `is_it` picks was sent.
fn click_along<R>(
    commands: &mut UnboundedReceiver<WorkerCmd>,
    cx: &mut VisualTestContext,
    (y, from, to): (f32, f32, f32),
    is_it: impl Fn(WorkerCmd) -> Option<R> + Copy,
) -> Option<R> {
    let mut x = from;
    while x < to {
        cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        cx.run_until_parked();
        if let Some(found) = sent(commands, is_it).pop() {
            return Some(found);
        }
        x += 8.0;
    }
    None
}

/// Photos of the viewer, the one shown and its zoom.
fn viewed(shell: &Entity<Shell>, cx: &VisualTestContext) -> Option<(usize, usize, f32)> {
    shell.read_with(cx, |shell, cx| {
        let viewer = shell.photo_viewer()?.read(cx);
        Some((viewer.place().0, viewer.place().1, viewer.placing().zoom))
    })
}

/// A conversation with three photos, the second one open in the viewer.
fn open_photo(cx: &mut TestAppContext) -> (Entity<Shell>, GuiTx, &mut VisualTestContext) {
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    cx.simulate_resize(gpui::size(px(1100.0), px(746.0)));
    let photos = zalo_rust::ui_core::photo_viewer::photos_of(&[photo(1), photo(2), photo(3)]);
    let view = workspace(&shell, cx);
    view.update(cx, |_, cx| cx.emit(WorkspaceEvent::ShowPhoto(photos.into(), 1)));
    cx.run_until_parked();
    (shell, events, cx)
}

fn toasts(shell: &Entity<Shell>, cx: &VisualTestContext) -> Vec<String> {
    shell.read_with(cx, |shell, cx| shell.toasts().read(cx).texts().map(str::to_owned).collect())
}

#[gpui::test]
fn the_viewer_steps_through_the_photos_and_gives_the_keys_back(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, _, cx) = open_photo(cx);
    assert_eq!(viewed(&shell, cx), Some((3, 1, 1.0)));
    press(cx, "left");
    press(cx, "left");
    assert_eq!(viewed(&shell, cx), Some((3, 0, 1.0)), "the first one is the end");
    // The arrow at the right, then the last photo of the strip.
    cx.simulate_click(point(px(1060.0), px(376.0)), Modifiers::none());
    assert_eq!(viewed(&shell, cx), Some((3, 1, 1.0)));
    cx.simulate_click(point(px(608.0), px(710.0)), Modifiers::none());
    assert_eq!(viewed(&shell, cx), Some((3, 2, 1.0)));
    press(cx, "right");
    assert_eq!(viewed(&shell, cx), Some((3, 2, 1.0)));
    press(cx, "escape");
    assert_eq!(viewed(&shell, cx), None);
    // This window is higher than the usual one, so the message box is lower.
    cx.simulate_click(point(px(BOX.0), px(BOX.1 + 46.0)), Modifiers::none());
    cx.simulate_input("chào");
    cx.run_until_parked();
    assert!(viewed(&shell, cx).is_none() && toasts(&shell, cx).is_empty());
}

#[gpui::test]
fn a_photo_is_zoomed_moved_and_left_by_a_click_beside_it(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, events, cx) = open_photo(cx);
    let key = zalo_rust::app_core::thumb_cache_key(&photo_url(2));
    bring_picture(&events, key, (400, 300), cx);
    let middle = point(px(550.0), px(412.0));
    let button = |click_count| {
        let down = MouseDownEvent { button: MouseButton::Left, position: middle, click_count, ..Default::default() };
        (down, MouseUpEvent { button: MouseButton::Left, position: middle, click_count, ..Default::default() })
    };
    for count in [1, 2] {
        let (down, up) = button(count);
        cx.simulate_event(down);
        cx.simulate_event(up);
    }
    assert_eq!(viewed(&shell, cx), Some((3, 1, 2.0)), "a double click doubles it");
    let pan = |cx: &VisualTestContext| {
        shell.read_with(cx, |shell, cx| shell.photo_viewer().map(|viewer| viewer.read(cx).placing().pan))
    };
    cx.simulate_mouse_down(middle, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(px(580.0), px(402.0)), Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(point(px(580.0), px(402.0)), MouseButton::Left, Modifiers::none());
    let (across, down) = pan(cx).unwrap();
    assert!(across > 20.0 && down < -5.0, "{across} {down}");
    press(cx, "right");
    press(cx, "left");
    assert_eq!(pan(cx), Some((0.0, 0.0)), "each photo starts in the middle");
    cx.simulate_click(point(px(60.0), px(200.0)), Modifiers::none());
    assert_eq!(viewed(&shell, cx), None);
}

#[gpui::test]
fn a_photo_is_saved_from_the_viewer_and_shown_where_it_went(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_photo(cx);
    let _ = sent(&mut commands, Some);
    let saves = |command| match command {
        WorkerCmd::SaveMedia { url, file_name, .. } => Some((url, file_name)),
        _ => None,
    };
    let asked = click_along(&mut commands, cx, (55.0, 500.0, 1040.0), saves);
    assert_eq!(asked, Some((photo_url(2), "Biển 2".to_owned())));
    assert_eq!(toasts(&shell, cx).last().map(String::as_str), Some("Đang lưu tập tin về máy…"));
    let result = Err("hết chỗ".to_owned());
    assert!(events.send(GuiEvent::MediaSaved { url: photo_url(2), result }).is_ok());
    take_events(cx);
    assert_eq!(toasts(&shell, cx).last().map(String::as_str), Some("Lỗi tải về: hết chỗ"));
}

#[gpui::test]
fn a_download_is_listed_above_the_messages_until_it_is_stopped(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let other = AccountStamp::new("1000000000009", 0);
    for (id, origin) in [(7, stamp()), (8, other)] {
        let (file_name, url) = ("Bảng.xlsx".to_owned(), "https://files.zdn.vn/1".to_owned());
        assert!(events.send(GuiEvent::DownloadStarted { id, origin, file_name, url }).is_ok());
    }
    take_events(cx);
    let stops = |command| match command {
        WorkerCmd::CancelDownload { id } => Some(id),
        _ => None,
    };
    let stopped = click_along(&mut commands, cx, (54.0, 700.0, 1016.0), stops);
    assert_eq!(stopped, Some(7));
    assert!(events.send(GuiEvent::DownloadFinished { id: 7, origin: stamp(), result: None }).is_ok());
    take_events(cx);
    assert!(toasts(&shell, cx).is_empty());
    assert_eq!(click_along(&mut commands, cx, (54.0, 700.0, 1016.0), stops), None);
}

#[gpui::test]
fn the_keys_turn_the_photos_again_after_a_dialog_above_them(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, _, cx) = open_photo(cx);
    let (count, at, _) = viewed(&shell, cx).expect("open");
    press(cx, "secondary-k");
    assert!(shell.read_with(cx, |shell, _| shell.quick_switch().is_some()));
    press(cx, "escape");
    press(cx, "right");
    assert_eq!(viewed(&shell, cx).map(|seen| (seen.0, seen.1)), Some((count, at + 1)));
}

#[gpui::test]
fn locking_the_hidden_conversations_or_changing_their_pin_closes_the_photo(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, _, cx) = open_shell(AppSettings::default(), cx);
    cx.simulate_click(point(px(24.0), px(680.0)), Modifiers::none());
    cx.run_until_parked();
    let settings = cx.read(|cx| shell.read(cx).settings_window().cloned()).expect("open");
    let open = |cx: &mut VisualTestContext| {
        let photos = zalo_rust::ui_core::photo_viewer::photos_of(&[photo(1)]);
        workspace(&shell, cx).update(cx, |_, cx| cx.emit(WorkspaceEvent::ShowPhoto(photos.into(), 0)));
        cx.run_until_parked();
        assert!(viewed(&shell, cx).is_some());
    };
    open(cx);
    settings.update(cx, |_, cx| cx.emit(SettingsEvent::LockHiddenChats));
    cx.run_until_parked();
    assert_eq!(viewed(&shell, cx), None);

    open(cx);
    settings.update(cx, |_, cx| cx.emit(SettingsEvent::ManagePin(PinTask::Change)));
    cx.run_until_parked();
    let pin = cx.read(|cx| shell.read(cx).hidden_pin().cloned()).expect("asked");
    pin.update(cx, |_, cx| cx.emit(HiddenPinEvent::Managed(PinTask::Change)));
    cx.run_until_parked();
    assert_eq!(viewed(&shell, cx), None);
}

/// A conversation whose last message shares a place, and the large map of it once it is clicked.
fn open_map(cx: &mut TestAppContext) -> (Entity<Shell>, GuiTx, &mut VisualTestContext) {
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let place = LocationData { label: Some("Văn phòng".into()), ..LocationData::new(10.77, 106.69).unwrap() };
    let shared = ChatMessage { text: "[Vị trí]".into(), location: Some(place), ..incoming("1002") };
    let threads = vec![an(vec![shared])];
    let sent = events.send(GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads });
    assert!(sent.is_ok());
    take_events(cx);
    for y in (100..600).step_by(20) {
        cx.simulate_click(point(px(660.0), px(y as f32)), Modifiers::none());
        cx.run_until_parked();
        if map_zoom(&shell, cx).is_some() {
            break;
        }
    }
    assert!(map_zoom(&shell, cx).is_some(), "a click on the small map opens the large one");
    (shell, events, cx)
}

fn map_zoom(shell: &Entity<Shell>, cx: &VisualTestContext) -> Option<u8> {
    workspace(shell, cx).read_with(cx, |view, _| view.map_view().map(|map| map.zoom()))
}

fn large_maps(commands: &mut UnboundedReceiver<WorkerCmd>) -> Vec<(String, [u32; 2])> {
    sent(commands, |command| match command {
        WorkerCmd::FetchMapPreview { key, width, height, .. } if is_large(&key) => Some((key, [width, height])),
        _ => None,
    })
}

#[gpui::test]
fn a_shared_place_opens_over_the_conversation_until_esc(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_map(cx);
    let asked = large_maps(&mut commands);
    assert_eq!(asked.len(), 1);
    let (key, [width, height]) = asked[0].clone();
    assert!(width >= 440 && height >= 640, "it covers the pane: {width} x {height}");
    let start = map_zoom(&shell, cx).unwrap();
    // "Phóng to", above "Thu nhỏ" and "Về ghim".
    cx.simulate_click(point(px(987.0), px(554.0)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(map_zoom(&shell, cx), Some(start + 1));
    let second = large_maps(&mut commands);
    assert!(second.len() == 1 && second[0].0 != key);
    type_text(cx, "chào");
    assert!(texts(&mut commands).is_empty());
    assert!(events.send(GuiEvent::MapImageFailed { key: second[0].0.clone(), error: "Mất mạng".into() }).is_ok());
    take_events(cx);
    assert!(large_maps(&mut commands).is_empty(), "it waits for the user");
    press(cx, "escape");
    assert_eq!(map_zoom(&shell, cx), None);
}

#[gpui::test]
fn a_dragged_map_is_asked_for_once_it_is_let_go(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, _, cx) = open_map(cx);
    let _ = large_maps(&mut commands);
    let from = point(px(700.0), px(200.0));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    for x in [720.0, 760.0] {
        cx.simulate_mouse_move(point(px(x), px(200.0)), Some(MouseButton::Left), Modifiers::none());
    }
    assert!(large_maps(&mut commands).is_empty());
    cx.simulate_mouse_up(point(px(760.0), px(200.0)), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(large_maps(&mut commands).len(), 1);
    // The round button in the corner.
    cx.simulate_click(point(px(988.0), px(64.0)), Modifiers::none());
    assert_eq!(map_zoom(&shell, cx), None);
}

#[gpui::test]
fn locking_the_hidden_conversations_closes_the_map(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, _, cx) = open_map(cx);
    workspace(&shell, cx).update(cx, |view, cx| view.lock_hidden(cx));
    assert_eq!(map_zoom(&shell, cx), None);
}

#[gpui::test]
fn a_second_click_stops_a_video_on_its_way(cx: &mut TestAppContext) {
    const URL: &str = "https://video.example/a.mp4";
    let _commands = worker();
    let settings = cx.new(|_| AppSettings::default());
    let files = cx.new(|_| Files::new(settings));
    let state = |cx: &TestAppContext| files.read_with(cx, |files, _| files.video(URL, UIN));
    let click = |cx: &mut TestAppContext| {
        files.update(cx, |files, cx| files.ask(FileAsk::Video(URL.into()), stamp(), cx));
    };
    assert_eq!(state(cx), VideoState::Idle);
    // Nobody answers what the proxy is, so nothing leaves this machine.
    click(cx);
    assert_eq!(state(cx), VideoState::Coming(None));
    click(cx);
    assert_eq!(state(cx), VideoState::Coming(None), "a double click is one click");
    std::thread::sleep(std::time::Duration::from_millis(450));
    click(cx);
    assert_eq!(state(cx), VideoState::Idle);
    std::thread::sleep(std::time::Duration::from_millis(450));
    click(cx);
    files.update(cx, |files, _| files.stop_videos());
    assert_eq!(state(cx), VideoState::Idle, "locking the app stops it");
}

#[gpui::test]
fn a_click_on_a_video_that_cannot_be_downloaded_is_told(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let video = ChatMessage {
        kind: MessageKind::Video,
        text: "[Video]".into(),
        link_url: Some("backup-media:1".into()),
        link_title: Some("Phim hè.mp4".into()),
        ..incoming("1002")
    };
    let threads = vec![an(vec![video])];
    let sent_all = events.send(GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads });
    assert!(sent_all.is_ok());
    take_events(cx);
    let before = active_uin();
    set_active_uin(UIN);
    // No web address: it ends before it reaches the network.
    for y in (100..600).step_by(6) {
        cx.simulate_click(point(px(660.0), px(y as f32)), Modifiers::none());
        cx.run_until_parked();
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            cx.executor().advance_clock(std::time::Duration::from_millis(100));
            cx.run_until_parked();
        }
        if !toasts(&shell, cx).is_empty() {
            break;
        }
    }
    set_active_uin(&before);
    let told = toasts(&shell, cx);
    assert_eq!(told, ["Tin nhắn chưa có liên kết tệp"]);
}

/// A conversation with only the file `name` in it.
fn open_file<'a>(name: &str, cx: &'a mut TestAppContext) -> (Entity<Shell>, GuiTx, &'a mut VisualTestContext) {
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let file = ChatMessage {
        text: "[Tập tin]".into(),
        link_title: Some(name.to_owned()),
        link_url: Some("https://files.zdn.vn/1".into()),
        ..incoming("1001")
    };
    let threads = vec![an(vec![file])];
    let came = GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads };
    assert!(events.send(came).is_ok());
    take_events(cx);
    (shell, events, cx)
}

/// Click over the messages until the preview of the file is asked for.
fn ask_preview(commands: &mut UnboundedReceiver<WorkerCmd>, cx: &mut VisualTestContext) -> Option<String> {
    let asks = |command| match command {
        WorkerCmd::FetchDocPreview { msg_id, .. } => Some(msg_id),
        _ => None,
    };
    // Stops above the message box: a click on one of its tools opens a window over the messages.
    let rows = (0..42).map(|row| 100.0 + 12.0 * row as f32);
    rows.into_iter().find_map(|y| click_along(commands, cx, (y, 390.0, 800.0), asks))
}

fn preview(id: &str, text: &str, pages: usize) -> GuiEvent {
    let mut png = std::io::Cursor::new(Vec::new());
    let page = image::RgbaImage::from_pixel(90, 120, image::Rgba([250, 250, 250, 255]));
    page.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let pages_png = vec![png.into_inner().into_boxed_slice(); pages];
    GuiEvent::DocPreviewReady { msg_id: id.into(), text: text.into(), thumb: (pages > 0).then_some(page), pages_png }
}

/// The name of the open document, its pages that can be shown, and how it is looked at.
fn read(shell: &Entity<Shell>, cx: &VisualTestContext) -> Option<(String, Option<usize>, DocumentView)> {
    shell.read_with(cx, |shell, cx| {
        let viewer = shell.document_viewer()?.read(cx);
        Some((viewer.document().file_name.clone(), viewer.pages(), viewer.view().clone()))
    })
}

/// Click over the messages until the document opens.
fn open_document(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    let mut y = 100.0;
    while y < 600.0 {
        for x in [660.0, 680.0, 700.0] {
            cx.simulate_click(point(px(x), px(y)), Modifiers::none());
            cx.run_until_parked();
            if read(shell, cx).is_some() {
                return true;
            }
        }
        y += 8.0;
    }
    false
}

fn file(name: &str, text: &str) -> Document {
    Document::new("1001".into(), name.into(), text.into(), Vec::new().into())
}

fn show_document(shell: &Entity<Shell>, file: Document, cx: &mut VisualTestContext) {
    let view = DocumentView::new(false);
    workspace(shell, cx).update(cx, |_, cx| cx.emit(WorkspaceEvent::ShowDocument(file.into(), view)));
    cx.run_until_parked();
}

#[gpui::test]
fn a_document_is_previewed_in_its_card_and_opened(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_file("Báo cáo.pdf", cx);
    let _ = sent(&mut commands, Some);
    let id = ask_preview(&mut commands, cx).expect("the card offers it");
    assert_eq!(id, "1001");
    let told = "⏳ Đang trích nội dung \"Báo cáo.pdf\"…";
    assert!(toasts(&shell, cx).iter().any(|text| text == told));
    assert_eq!(ask_preview(&mut commands, cx), None, "it is on its way");

    assert!(events.send(GuiEvent::DocPreviewFailed { msg_id: id.clone(), err: "hết hạn".into() }).is_ok());
    take_events(cx);
    assert!(ask_preview(&mut commands, cx).is_some(), "a failure can be tried again");
    assert!(events.send(preview(&id, "Dòng một\nDòng hai", 3)).is_ok());
    take_events(cx);
    assert!(open_document(&shell, cx));
    let (name, pages, view) = read(&shell, cx).unwrap();
    assert_eq!((name.as_str(), pages, view.shows_text), ("Báo cáo.pdf", Some(3), false));
    press(cx, "escape");
    assert_eq!(read(&shell, cx), None);
}

#[gpui::test]
fn every_kind_of_document_is_searched_and_remembers_it(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, _, cx) = open_shell(AppSettings::default(), cx);
    for (name, text) in [
        ("a.xlsx", "=== [Sheet: Một] ===\nTên\tSố\nĐỗ Ánh\t1\n=== [Sheet: Hai] ===\nBình\t2"),
        ("a.zip", "=== [Archive: a.zip] ===\nDIR\t-\t-\tẢnh/\nFILE\t2 KB\t1 KB\tẢnh/ánh.jpg\n… và 3 mục nữa"),
        ("a.rs", "// ánh\n\tfn main() {}\n"),
        ("a.csv", "\n"),
        ("a.docx", "Một dòng dài\r\nĐỗ Ánh\tBình"),
    ] {
        show_document(&shell, file(name, text), cx);
        assert_eq!(read(&shell, cx).map(|seen| seen.0).as_deref(), Some(name));
        let query = |cx: &VisualTestContext| read(&shell, cx).map(|seen| seen.2.query).unwrap_or_default();
        // Somewhere in the header is the search field.
        for place in 0..150 {
            let (row, column) = (place / 15, place % 15);
            cx.simulate_click(point(px(620.0 + 12.0 * column as f32), px(80.0 + 10.0 * row as f32)), Modifiers::none());
            cx.simulate_input("ÁNH");
            cx.run_until_parked();
            if !query(cx).is_empty() {
                break;
            }
        }
        assert_eq!(query(cx), "ÁNH", "{name}");
        press(cx, "escape");
        assert_eq!(read(&shell, cx), None);
        let left = workspace(&shell, cx).read_with(cx, |view, _| view.document_view(&file(name, text)));
        assert_eq!(left.query, "ÁNH");
    }
}

#[gpui::test]
fn the_keys_go_back_to_the_message_box_after_a_document(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, _, cx) = open_shell(AppSettings::default(), cx);
    show_document(&shell, file("a.txt", "Chữ"), cx);
    press(cx, "escape");
    assert_eq!(read(&shell, cx), None);
    type_text(cx, "chào");
    assert_eq!(workspace(&shell, cx).read_with(cx, |view, _| view.compose_text().to_owned()), "chào");
}

#[gpui::test]
fn a_late_preview_does_not_show_after_the_account_changed(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_file("Báo cáo.docx", cx);
    let _ = sent(&mut commands, Some);
    let id = ask_preview(&mut commands, cx).expect("the card offers it");
    workspace(&shell, cx).update(cx, |view, cx| view.forget_documents(cx));
    assert!(events.send(preview(&id, "Của tài khoản trước", 0)).is_ok());
    take_events(cx);
    assert_eq!(ask_preview(&mut commands, cx).as_ref(), Some(&id), "the card offers it as if it never came");
    assert!(events.send(preview(&id, "Của tài khoản này", 0)).is_ok());
    take_events(cx);
    assert!(open_document(&shell, cx));
    let text = shell.read_with(cx, |shell, cx| shell.document_viewer().unwrap().read(cx).document().text.clone());
    assert_eq!(text, "Của tài khoản này");
}

#[gpui::test]
fn text_of_a_document_is_selected_and_copied(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, _, cx) = open_shell(AppSettings::default(), cx);
    let text = "Dòng một\nDòng hai\nDòng ba\nDòng bốn\nDòng năm\nDòng sáu";
    show_document(&shell, file("a.txt", text), cx);
    let at = |x: f32, y: f32| point(px(x), px(y));
    let copied = (0..15).find_map(|step| {
        let y = 130.0 + 10.0 * step as f32;
        cx.simulate_mouse_down(at(140.0, y), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(at(160.0, y + 40.0), Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_up(at(160.0, y + 40.0), MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        press(cx, if cfg!(target_os = "macos") { "cmd-c" } else { "ctrl-c" });
        cx.read_from_clipboard().and_then(|item| item.text())
    });
    let copied = copied.expect("some of the text");
    assert!(text.contains(&copied) && copied.contains('\n'), "{copied:?}");
}

#[gpui::test]
fn locking_the_hidden_conversations_or_changing_their_pin_closes_the_document(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, _, cx) = open_shell(AppSettings::default(), cx);
    cx.simulate_click(point(px(24.0), px(680.0)), Modifiers::none());
    cx.run_until_parked();
    let settings = cx.read(|cx| shell.read(cx).settings_window().cloned()).expect("open");
    show_document(&shell, file("a.txt", "Bí mật"), cx);
    assert!(read(&shell, cx).is_some());
    settings.update(cx, |_, cx| cx.emit(SettingsEvent::LockHiddenChats));
    cx.run_until_parked();
    assert_eq!(read(&shell, cx), None);

    show_document(&shell, file("a.txt", "Bí mật"), cx);
    assert!(read(&shell, cx).is_some());
    settings.update(cx, |_, cx| cx.emit(SettingsEvent::ManagePin(PinTask::Change)));
    cx.run_until_parked();
    let pin = cx.read(|cx| shell.read(cx).hidden_pin().cloned()).expect("asked");
    pin.update(cx, |_, cx| cx.emit(HiddenPinEvent::Managed(PinTask::Change)));
    cx.run_until_parked();
    assert_eq!(read(&shell, cx), None);
}

/// Empty the store of what other tests scheduled.
fn nothing_planned() -> String {
    let db = db_path_for_account(UIN);
    let mut store = MessageStore::open(&db).unwrap();
    for item in list_pending_scheduled(&db, None).unwrap() {
        zalo_rust::scheduler::cancel_scheduled_message(&db, item.id).unwrap();
    }
    for item in store.list_reminders() {
        store.delete_reminder(item.id).unwrap();
    }
    db
}

fn scheduled(db: &str) -> Vec<(String, i64)> {
    list_pending_scheduled(db, None).unwrap().into_iter().map(|item| (item.text, item.deliver_at)).collect()
}

fn ask_schedule(cx: &mut VisualTestContext, shell: &Entity<Shell>) -> Entity<ScheduleWindow> {
    // Right-click on the button that sends.
    let at = point(px(988.0), px(670.0));
    let (button, modifiers) = (MouseButton::Right, Modifiers::none());
    cx.simulate_event(MouseDownEvent { position: at, modifiers, button, click_count: 1, first_mouse: false });
    cx.simulate_event(MouseUpEvent { position: at, modifiers, button, click_count: 1 });
    cx.run_until_parked();
    shell.read_with(cx, |shell, _| shell.about_message::<ScheduleWindow>()).expect("open")
}

fn enter_time(view: &Entity<ScheduleWindow>, time: &str, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| {
        let time = time.to_owned();
        view.custom().update(cx, |field, cx| {
            field.set_value("", window, cx);
            field.focus(window, cx);
            field.insert(time, window, cx);
        });
    });
    press(cx, "enter");
}

#[gpui::test]
fn the_typed_text_is_scheduled_changed_and_sent_at_once(cx: &mut TestAppContext) {
    let mut commands = worker();
    let db = nothing_planned();
    let (shell, _events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let text = |cx: &VisualTestContext| view.read_with(cx, |view, _| view.compose_text().to_owned());
    type_text(cx, "Chúc mừng");
    let window = ask_schedule(cx, &shell);
    cx.simulate_input(" năm mới");
    cx.run_until_parked();
    assert_eq!(text(cx), "Chúc mừng năm mới", "the box and the window share the text");
    enter_time(&window, "lúc nào đó", cx);
    assert!(scheduled(&db).is_empty());
    assert!(toasts(&shell, cx).last().is_some_and(|told| told.starts_with("⚠️")));
    enter_time(&window, "31/12/2090 23:59", cx);
    let saved = scheduled(&db);
    assert_eq!(saved.len(), 1);
    assert_eq!((saved[0].0.as_str(), text(cx).as_str()), ("Chúc mừng năm mới", ""));
    let item = view.read_with(cx, |view, _| view.planned().model.scheduled_items.clone()).remove(0);

    cx.simulate_input("đang gõ");
    cx.run_until_parked();
    window.update_in(cx, |view, window, cx| view.text().update(cx, |field, cx| field.focus(window, cx)));
    cx.simulate_input("đang gõ");
    cx.run_until_parked();
    let typed = text(cx);
    view.update(cx, |view, cx| view.edit_scheduled(&item, cx));
    cx.run_until_parked();
    assert_eq!(text(cx), "Chúc mừng năm mới");
    press(cx, "escape");
    assert!(shell.read_with(cx, |shell, _| shell.about_message::<ScheduleWindow>().is_none()));
    assert_eq!(text(cx), typed, "what was typed before the change is back");

    view.update(cx, |view, cx| view.send_scheduled_now(item.id, cx));
    cx.run_until_parked();
    let mut sent = Vec::new();
    while let Ok(command) = commands.try_recv() {
        if let WorkerCmd::SendMessage { to_id, text, .. } = command {
            sent.push((to_id, text));
        }
    }
    assert_eq!(sent, [("101".to_owned(), "Chúc mừng năm mới".to_owned())]);
    assert!(scheduled(&db).is_empty());
    assert!(view.read_with(cx, |view, _| view.planned().model.scheduled_items.is_empty()));
}

#[gpui::test]
fn a_message_sent_by_itself_leaves_the_strip_and_is_told(cx: &mut TestAppContext) {
    let _commands = worker();
    let db = nothing_planned();
    schedule_message(&db, "101", "An", false, "hẹn", unix_now() + 3600, unix_now()).unwrap();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let count = |cx: &VisualTestContext| view.read_with(cx, |view, _| view.planned().model.scheduled_items.len());
    assert_eq!(count(cx), 1, "read with the conversations");
    let sounds = std::rc::Rc::new(std::cell::Cell::new(0));
    let heard = sounds.clone();
    let _listening = cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &WorkspaceEvent, _| {
            if matches!(event, WorkspaceEvent::Alert(alert) if alert.sound) {
                heard.set(heard.get() + 1);
            }
        })
    });
    nothing_planned();
    assert!(events.send(GuiEvent::ScheduledListUpdated { origin: stamp() }).is_ok());
    take_events(cx);
    assert_eq!(count(cx), 0);
    assert!(toasts(&shell, cx).iter().any(|told| told.contains("Đã gửi tự động")));
    assert_eq!(sounds.get(), 1, "with the sound");
}

#[gpui::test]
fn a_reminder_is_stored_listed_and_dropped(cx: &mut TestAppContext) {
    let _commands = worker();
    let db = nothing_planned();
    let (shell, _events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let msg = incoming("1001");
    view.update(cx, |view, cx| view.ask_reminder(&msg, cx));
    cx.run_until_parked();
    let picker = shell.read_with(cx, |shell, _| shell.about_message::<ReminderWindow>()).expect("open");
    view.update(cx, |_, cx| cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Reminders)));
    cx.run_until_parked();
    let list = |cx: &VisualTestContext| shell.read_with(cx, |shell, _| shell.reminders().is_some());
    assert!(list(cx));
    press(cx, "escape");
    assert!(!list(cx), "the list was opened last");
    picker.update_in(cx, |view, window, cx| {
        view.custom().update(cx, |field, cx| {
            field.focus(window, cx);
            field.insert("+30m", window, cx);
        });
    });
    press(cx, "enter");
    assert!(shell.read_with(cx, |shell, _| shell.about_message::<ReminderWindow>().is_none()), "it was stored");
    let stored = MessageStore::open(&db).unwrap().list_reminders();
    assert_eq!((stored.len(), stored[0].msg_id.as_str()), (1, "1001"));
    view.update(cx, |view, cx| view.drop_reminder(stored[0].id, cx));
    cx.run_until_parked();
    assert!(MessageStore::open(&db).unwrap().list_reminders().is_empty());
    assert!(view.read_with(cx, |view, _| view.planned().model.reminder_items.is_empty()));
}

/// Opening the window anew must not end what it was opened for.
#[gpui::test]
fn a_window_asked_for_twice_keeps_what_was_asked_last(cx: &mut TestAppContext) {
    let _commands = worker();
    let db = nothing_planned();
    let (shell, _events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    for id in ["1001", "1002"] {
        view.update(cx, |view, cx| view.ask_reminder(&incoming(id), cx));
        cx.run_until_parked();
    }
    let picker = shell.read_with(cx, |shell, _| shell.about_message::<ReminderWindow>()).expect("still open");
    picker.update_in(cx, |view, window, cx| {
        view.custom().update(cx, |field, cx| {
            field.focus(window, cx);
            field.insert("+30m", window, cx);
        });
    });
    press(cx, "enter");
    let stored = MessageStore::open(&db).unwrap().list_reminders();
    assert_eq!(stored.iter().map(|item| item.msg_id.as_str()).collect::<Vec<_>>(), ["1002"]);

    let window = ask_schedule(cx, &shell);
    let item = ScheduledMessage {
        id: 9,
        thread_id: "101".into(),
        thread_name: "An".into(),
        is_group: false,
        text: "hẹn".into(),
        deliver_at: unix_now() + 3600,
        created_at: 0,
        status: "pending".into(),
        error_msg: String::new(),
        mentions: Vec::new(),
    };
    view.update(cx, |view, cx| view.edit_scheduled(&item, cx));
    cx.run_until_parked();
    view.update(cx, |_, cx| cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Schedule)));
    cx.run_until_parked();
    let again = shell.read_with(cx, |shell, _| shell.about_message::<ScheduleWindow>());
    assert_eq!(again.map(|view| view.entity_id()), Some(window.entity_id()));
    assert_eq!(view.read_with(cx, |view, _| view.compose_text().to_owned()), "hẹn", "the change goes on");
}

#[gpui::test]
fn a_reminder_of_a_hidden_conversation_waits_for_the_pin(cx: &mut TestAppContext) {
    let _commands = worker();
    nothing_planned();
    let (salt, hash) = create_hidden_pin_digest("1357").unwrap();
    let settings = serde_json::from_value(serde_json::json!({
        "hidden_threads": ["102"], "hidden_chat_pin_enabled": true,
        "hidden_chat_pin_salt": salt, "hidden_chat_pin_hash": hash,
    }));
    let (shell, events, cx) = open_group(settings.unwrap(), cx);
    let view = workspace(&shell, cx);
    let item = ReminderItem {
        id: 6,
        thread_id: "102".into(),
        msg_id: "1021".into(),
        due_at: unix_now(),
        text_preview: "Kín".into(),
        created_at: 0,
    };
    assert!(events.send(GuiEvent::ReminderDue { origin: stamp(), items: vec![item] }).is_ok());
    take_events(cx);
    view.update(cx, |view, cx| view.open_reminder("102", "1021", cx));
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.hidden_pin().is_some()));
    assert_eq!(opened(&view, cx).as_deref(), Some("An"));
    assert_eq!(view.read_with(cx, |view, _| view.planned().model.reminder_due_pending.len()), 1, "still to look at");
    assert!(!view.update(cx, |view, cx| view.open_by_id("102", cx)), "nothing is scheduled for who is open instead");
}

#[gpui::test]
fn a_due_reminder_is_shown_and_acknowledged_once_drawn(cx: &mut TestAppContext) {
    let mut commands = worker();
    nothing_planned();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let item = ReminderItem {
        id: 5,
        thread_id: "101".into(),
        msg_id: "1001".into(),
        due_at: unix_now(),
        text_preview: "Chào bạn".into(),
        created_at: 0,
    };
    let due = |origin| GuiEvent::ReminderDue { origin, items: vec![item.clone()] };
    assert!(events.send(due(AccountStamp::new("2".to_owned(), account_epoch()))).is_ok());
    take_events(cx);
    let pending =
        |cx: &VisualTestContext| view.read_with(cx, |view, _| view.planned().model.reminder_due_pending.len());
    assert_eq!(pending(cx), 0, "of another account");
    assert!(events.send(due(stamp())).is_ok());
    take_events(cx);
    assert_eq!(pending(cx), 1);
    assert!(toasts(&shell, cx).iter().any(|told| told.starts_with("⏰ Nhắc tin: Chào bạn")));
    let mut acked = Vec::new();
    while let Ok(command) = commands.try_recv() {
        if let WorkerCmd::AckReminders { ids, .. } = command {
            acked.extend(ids);
        }
    }
    assert_eq!(acked, [5]);
    view.update(cx, |view, cx| view.open_reminder("101", "1001", cx));
    cx.run_until_parked();
    assert_eq!(pending(cx), 0);
}

/// A group and two friends beside "An", who is open; the group is listed below.
fn open_group(settings: AppSettings, cx: &mut TestAppContext) -> (Entity<Shell>, GuiTx, &mut VisualTestContext) {
    let (shell, events, cx) = open_shell(settings, cx);
    let earlier = |id: &str| ChatMessage { ts: 1_700_000_000_000, ..incoming(id) };
    let group = Thread { id: "700".into(), name: "Nhóm bảy".into(), is_group: true, ..Thread::default() };
    let group = Thread { messages: vec![earlier("7001")], ..group };
    let friend = |id: &str, name: &str| {
        let mut thread = Thread { id: id.into(), name: name.into(), ..an(vec![earlier(&format!("{id}1"))]) };
        thread.messages[0].ts -= 1000 * id.parse::<i64>().unwrap();
        thread
    };
    let threads = vec![group, friend("102", "Bình"), friend("103", "Chi")];
    assert!(events.send(live(threads)).is_ok());
    let ids = ["101", "102", "103"].map(str::to_owned).into();
    assert!(events.send(GuiEvent::FriendsLoaded { account: UIN.into(), epoch: account_epoch(), ids }).is_ok());
    take_events(cx);
    (shell, events, cx)
}

fn live(threads: Vec<Thread>) -> GuiEvent {
    GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads }
}

#[gpui::test]
fn a_mark_from_the_phone_shows_until_the_conversation_is_opened(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let listed = Thread { id: "102".into(), name: "Bình".into(), ..Thread::default() };
    assert!(events.send(live(vec![listed])).is_ok());
    let marks = vec![zalo_rust::unread::ManualUnreadMark { thread_id: "102".into(), is_group: false }];
    assert!(events.send(GuiEvent::UnreadMarksSynced { account: UIN.into(), epoch: account_epoch(), marks }).is_ok());
    take_events(cx);
    let count = |cx: &VisualTestContext| view.read_with(cx, |view, _| view.unread());
    assert_eq!(count(cx), 1);
    let mut taken_back = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| view.open_by_id("102", cx));
        cx.run_until_parked();
        let mut sent = 0;
        while let Ok(command) = commands.try_recv() {
            if let WorkerCmd::MarkThreadUnread { thread_id, unread, .. } = command {
                assert!(thread_id == "102" && !unread);
                sent += 1;
            }
        }
        sent
    };
    assert_eq!(taken_back(cx), 1, "Zalo is told, or the mark comes back");
    assert_eq!(count(cx), 0);
    assert_eq!(taken_back(cx), 0, "once");
}

/// What Zalo is told about reading: receipts, and marks set or taken back.
fn told_as_read(commands: &mut UnboundedReceiver<WorkerCmd>) -> Vec<String> {
    sent(commands, |command| match command {
        WorkerCmd::SendSeen { thread_id, targets, .. } => {
            let ids: Vec<_> = targets.into_iter().map(|target| target.msg_id).collect();
            Some(format!("seen {thread_id}: {}", ids.join(" ")))
        }
        WorkerCmd::MarkThreadUnread { thread_id, unread, .. } => Some(format!("mark {thread_id} {unread}")),
        _ => None,
    })
}

fn marked(events: &GuiTx, cx: &mut VisualTestContext, id: &str) {
    let marks = vec![zalo_rust::unread::ManualUnreadMark { thread_id: id.into(), is_group: false }];
    assert!(events.send(GuiEvent::UnreadMarksSynced { account: UIN.into(), epoch: account_epoch(), marks }).is_ok());
    take_events(cx);
}

fn binh(id: &str) -> GuiEvent {
    live(vec![Thread { id: "102".into(), name: "Bình".into(), ..an(vec![incoming(id)]) }])
}

#[gpui::test]
fn an_answer_from_the_popup_tells_the_phone_that_the_message_was_read(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    for id in ["2001", "2002"] {
        assert!(events.send(binh(id)).is_ok());
        take_events(cx);
    }
    marked(&events, cx, "102");
    told_as_read(&mut commands);
    assert_eq!(view.read_with(cx, |view, _| view.unread()), 1);
    let answer = |text: &str| QuickReply { thread_id: "102".into(), is_group: false, text: text.into() };
    cx.update(|window, cx| view.update(cx, |view, cx| view.quick_reply(answer("Ừ"), window, cx)));
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| view.unread()), 0);
    assert_eq!(told_as_read(&mut commands), ["seen 102: 2001 2002", "mark 102 false"]);
    cx.update(|window, cx| view.update(cx, |view, cx| view.quick_reply(answer("Nhé"), window, cx)));
    view.update(cx, |view, cx| view.open_by_id("102", cx));
    cx.run_until_parked();
    assert!(told_as_read(&mut commands).is_empty(), "once");
}

#[gpui::test]
fn a_mark_from_the_phone_on_the_open_conversation_is_taken_back(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    told_as_read(&mut commands);
    cx.deactivate_window();
    marked(&events, cx, "101");
    assert_eq!(view.read_with(cx, |view, _| view.unread()), 1);
    assert!(told_as_read(&mut commands).is_empty(), "nobody is looking");
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| view.unread()), 0);
    assert_eq!(told_as_read(&mut commands), ["mark 101 false"]);
}

#[gpui::test]
fn the_open_conversation_marked_by_hand_stays_unread_here_and_on_the_phone(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let unread = |cx: &VisualTestContext| view.read_with(cx, |view, _| view.unread());
    told_as_read(&mut commands);
    let row = point(px(330.0), px(206.0));
    let mark = |cx: &mut VisualTestContext| {
        cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
        walk(cx, "down down down enter");
    };
    mark(cx);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!((unread(cx), told_as_read(&mut commands)), (1, vec!["mark 101 true".to_owned()]));
    view.update(cx, |view, cx| view.open_by_id("101", cx));
    cx.run_until_parked();
    assert_eq!((unread(cx), told_as_read(&mut commands)), (0, vec!["mark 101 false".to_owned()]), "opened again");
    mark(cx);
    told_as_read(&mut commands);
    arrive(&events, cx, "1002");
    let mut told = told_as_read(&mut commands);
    told.sort();
    assert_eq!((unread(cx), told), (0, vec!["mark 101 false".to_owned(), "seen 101: 1002".to_owned()]), "news is read");
}

#[gpui::test]
fn a_receipt_that_was_not_taken_is_sent_again_when_the_conversation_is_opened(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    assert_eq!(told_as_read(&mut commands), ["seen 101: 1001"]);
    let open = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| view.open_by_id("101", cx));
        cx.run_until_parked();
    };
    open(cx);
    assert!(told_as_read(&mut commands).is_empty());
    let other = AccountStamp::new("2000000000002".to_owned(), account_epoch());
    assert!(events.send(GuiEvent::SeenNotSent { origin: other, thread_id: "101".into() }).is_ok());
    take_events(cx);
    open(cx);
    assert!(told_as_read(&mut commands).is_empty(), "of another account");
    assert!(events.send(GuiEvent::SeenNotSent { origin: stamp(), thread_id: "101".into() }).is_ok());
    take_events(cx);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(told_as_read(&mut commands).is_empty(), "a receipt that is refused is not sent over and over");
    open(cx);
    assert_eq!(told_as_read(&mut commands), ["seen 101: 1001"]);
    open(cx);
    assert!(told_as_read(&mut commands).is_empty());
}

fn asks_about_thread(shell: &Entity<Shell>, cx: &VisualTestContext) -> Option<[String; 2]> {
    let window = shell.read_with(cx, |shell, _| shell.about_message::<RemovalWindow>())?;
    Some(window.read_with(cx, |window, _| window.texts()))
}

/// Pick from the menu of the conversation at `y` with the keyboard.
fn choose_at(y: f32, keys: &'static str, cx: &mut VisualTestContext) {
    let row = point(px(330.0), px(y));
    cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    walk(cx, keys);
}

/// Ask for "An" to be deleted and click "Xoá vĩnh viễn".
fn delete_an(shell: &Entity<Shell>, commands: &mut UnboundedReceiver<WorkerCmd>, cx: &mut VisualTestContext) -> u64 {
    choose_at(206.0, "up enter", cx);
    let asked = asks_about_thread(shell, cx).expect("asked");
    assert_eq!(asked[0], "Xoá cuộc trò chuyện với \"An\"?");
    sent(commands, |_| None::<()>);
    let job = click_until(commands, cx, (650.0, 340.0, 460.0), |command| match command {
        WorkerCmd::DeleteThreadLocal(job) => Some(job),
        _ => None,
    });
    let job = job.expect("the button was clicked");
    assert_eq!((job.thread_id.as_str(), job.origin, job.held.keys.len()), ("101", stamp(), 1));
    assert_eq!(asks_about_thread(shell, cx), None);
    job.op_id
}

fn deleted(op_id: u64, result: Result<usize, String>) -> GuiEvent {
    GuiEvent::LocalThreadDeleted { origin: stamp(), op_id, result, tombstone: Default::default() }
}

fn server_deletes(command: WorkerCmd) -> Option<(String, String)> {
    match command {
        WorkerCmd::DeleteThread { thread_id, last_cli_msg_id, .. } => Some((thread_id, last_cli_msg_id)),
        _ => None,
    }
}

fn listed(view: &Entity<Workspace>, cx: &VisualTestContext) -> Vec<String> {
    view.read_with(cx, |view, _| view.listed().map(str::to_owned).collect())
}

fn opened(view: &Entity<Workspace>, cx: &VisualTestContext) -> Option<String> {
    view.read_with(cx, |view, _| view.selected().map(str::to_owned))
}

#[gpui::test]
fn a_conversation_is_deleted_here_and_then_on_the_server(cx: &mut TestAppContext) {
    let mut commands = worker();
    let db = nothing_planned();
    schedule_message(&db, "101", "An", false, "hẹn", unix_now() + 3600, unix_now()).unwrap();
    let (shell, events, cx) = open_group(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let waiting = |cx: &VisualTestContext| view.read_with(cx, |view, _| view.planned().model.scheduled_items.len());
    choose_at(206.0, "up enter", cx);
    assert!(asks_about_thread(&shell, cx).is_some());
    press(cx, "escape");
    assert_eq!(asks_about_thread(&shell, cx), None);
    assert_eq!(listed(&view, cx).len(), 4, "Esc deletes nothing");

    let op_id = delete_an(&shell, &mut commands, cx);
    assert_eq!(listed(&view, cx), ["Nhóm bảy", "Bình", "Chi"]);
    assert_eq!(opened(&view, cx).as_deref(), Some("Nhóm bảy"), "its neighbour opens");
    assert!(sent(&mut commands, server_deletes).is_empty(), "not before the data here is gone");
    arrive(&events, cx, "1002");
    assert_eq!(listed(&view, cx).len(), 3, "a message does not bring it back");

    let other = AccountStamp::new("1000000000002", account_epoch());
    let foreign = GuiEvent::LocalThreadDeleted { origin: other, op_id, result: Ok(0), tombstone: Default::default() };
    assert!(events.send(foreign).is_ok());
    take_events(cx);
    assert!(sent(&mut commands, server_deletes).is_empty(), "the answer of another account");
    assert_eq!(waiting(cx), 1);
    nothing_planned();
    assert!(events.send(deleted(op_id, Ok(2))).is_ok());
    take_events(cx);
    assert_eq!(waiting(cx), 0, "what waited for it went with it");
    assert_eq!(sent(&mut commands, server_deletes), [("101".to_owned(), "1001".to_owned())]);
    let told = toasts(&shell, cx);
    assert!(told.iter().any(|text| *text == zalo_rust::thread_delete::success_toast("An", 2)), "{told:?}");
    assert!(events
        .send(GuiEvent::ThreadServerDeleteFailed { origin: stamp(), op_id, thread_id: "101".into() })
        .is_ok());
    take_events(cx);
    assert!(toasts(&shell, cx).iter().any(|text| text == zalo_rust::thread_delete::SERVER_FAIL_TEXT));
    assert_eq!(listed(&view, cx).len(), 3);
}

#[gpui::test]
fn a_failed_delete_brings_the_conversation_back_with_its_text_and_messages(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_group(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    type_text(cx, "chưa gửi");
    let op_id = delete_an(&shell, &mut commands, cx);
    let text = |cx: &VisualTestContext| {
        view.read_with(cx, |view, cx| {
            (view.compose_text().to_owned(), view.compose_field().read(cx).value().to_string())
        })
    };
    assert_eq!(text(cx), (String::new(), String::new()));
    arrive(&events, cx, "1002");
    saved(&mut commands);
    assert!(events.send(deleted(op_id, Err("ổ đĩa đầy".into()))).is_ok());
    take_events(cx);
    assert_eq!(listed(&view, cx), ["An", "Nhóm bảy", "Bình", "Chi"]);
    assert_eq!(opened(&view, cx).as_deref(), Some("An"));
    assert_eq!(text(cx), ("chưa gửi".to_owned(), "chưa gửi".to_owned()));
    let messages = view.read_with(cx, |view, _| view.thread("101").unwrap().messages.len());
    assert_eq!(messages, 2, "with what came meanwhile");
    let told = toasts(&shell, cx);
    assert!(told.iter().any(|text| *text == zalo_rust::thread_delete::local_fail_text("ổ đĩa đầy")), "{told:?}");
    let commands = std::iter::from_fn(|| commands.try_recv().ok()).collect::<Vec<_>>();
    assert!(
        !commands.iter().any(|command| matches!(command, WorkerCmd::DeleteThread { .. })),
        "the server is not asked"
    );
}

fn leaves(command: WorkerCmd) -> Option<String> {
    match command {
        WorkerCmd::LeaveGroup { uin, activation_gen, group_id, silent } => {
            assert_eq!((uin.as_str(), activation_gen), (UIN, account_epoch()));
            Some(format!("leave {group_id} silent {silent}"))
        }
        WorkerCmd::ClearThreadLocal(job) => Some(format!("clear {} {:?}", job.thread_id, job.kind)),
        _ => None,
    }
}

#[gpui::test]
fn a_history_is_deleted_only_after_the_answer(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, _events, cx) = open_group(AppSettings::default(), cx);
    cx.simulate_resize(gpui::size(px(1900.0), px(1800.0)));
    let view = workspace(&shell, cx);
    view.update(cx, |view, cx| {
        view.open_by_id("700", cx);
        view.show_info(true, cx);
    });
    cx.run_until_parked();
    sent(&mut commands, leaves);
    let ask = |cx: &mut VisualTestContext| {
        let row = cx.debug_bounds("Xoá lịch sử trò chuyện").expect("in the info panel").center();
        cx.simulate_click(row, Modifiers::none());
        cx.run_until_parked();
        asks_about_thread(&shell, cx).expect("asked")
    };
    let [question, about] = ask(cx);
    assert_eq!(question, "Xoá lịch sử trò chuyện với \"Nhóm bảy\"?");
    assert!(about.contains("Ghi chú nhóm"), "{about}");
    walk(cx, "tab enter");
    assert_eq!(asks_about_thread(&shell, cx), None);
    assert!(sent(&mut commands, leaves).is_empty(), "\"Huỷ\" comes first");
    ask(cx);
    walk(cx, "tab tab enter");
    assert_eq!(sent(&mut commands, leaves), ["clear 700 History"]);
}

#[gpui::test]
fn a_group_is_left_silently_and_the_open_conversation_stays(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_group(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    type_text(cx, "cho An");
    choose_at(270.0, "up enter", cx);
    let asked = asks_about_thread(&shell, cx).expect("asked");
    assert_eq!(asked[0], "Rời nhóm \"Nhóm bảy\"?");
    sent(&mut commands, leaves);
    // The check box comes first in the order of the keys, then "Huỷ" and "Rời nhóm".
    walk(cx, "tab space tab tab enter");
    assert_eq!(sent(&mut commands, leaves), ["leave 700 silent true"], "nothing is deleted before the answer");
    assert_eq!(asks_about_thread(&shell, cx), None);
    let all = listed(&view, cx);
    assert!(all.iter().any(|name| name == "Nhóm bảy"), "{all:?}");
    choose_at(270.0, "up enter", cx);
    walk(cx, "tab tab tab enter");
    assert!(sent(&mut commands, leaves).is_empty(), "the first request still waits");
    assert_eq!(view.read_with(cx, |view, _| view.compose_text().to_owned()), "cho An");
    assert!(toasts(&shell, cx).iter().any(|text| text == "Đang rời nhóm \"Nhóm bảy\"…"));
    let left = |error: Option<&str>| GuiEvent::GroupLeft {
        uin: UIN.into(),
        activation_gen: account_epoch(),
        group_id: "700".into(),
        success: error.is_none(),
        error: error.map(str::to_owned),
    };
    assert!(events.send(left(Some("mã 3"))).is_ok());
    take_events(cx);
    let told = toasts(&shell, cx);
    assert!(told.iter().any(|text| text == "Rời nhóm thất bại: mã 3"), "{told:?}");
    assert_eq!(listed(&view, cx), all, "the group stays when the server refuses");
    assert!(sent(&mut commands, leaves).is_empty());

    choose_at(270.0, "up enter", cx);
    walk(cx, "tab tab tab enter");
    assert_eq!(sent(&mut commands, leaves), ["leave 700 silent true"], "it can be tried again");
    assert!(events.send(left(None)).is_ok());
    take_events(cx);
    assert_eq!(sent(&mut commands, leaves), ["clear 700 LeftGroup"]);
    assert_eq!(listed(&view, cx), ["An", "Bình", "Chi"]);
    assert_eq!(opened(&view, cx).as_deref(), Some("An"));
    assert_eq!(view.read_with(cx, |view, _| view.compose_text().to_owned()), "cho An");
    let told = toasts(&shell, cx);
    assert!(told.iter().any(|text| text == "Đã rời nhóm thành công"), "{told:?}");
}

#[gpui::test]
fn locking_the_hidden_conversations_or_changing_their_pin_closes_the_questions(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, _events, cx) = open_group(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    cx.simulate_click(point(px(24.0), px(680.0)), Modifiers::none());
    cx.run_until_parked();
    let settings = cx.read(|cx| shell.read(cx).settings_window().cloned()).expect("open");
    let ask = |ask: ThreadAsk, cx: &mut VisualTestContext| {
        view.update(cx, |_, cx| cx.emit(WorkspaceEvent::AskThread(ask)));
        cx.run_until_parked();
        assert!(asks_about_thread(&shell, cx).is_some());
    };
    let leave = || ThreadAsk::Leave(LeaveQuestion { group_id: "700".into(), name: "Nhóm bảy".into() });
    let delete = |cx: &VisualTestContext| {
        ThreadAsk::Delete(view.read_with(cx, |view, _| DeleteQuestion::new(view.thread("101").unwrap())))
    };
    ask(leave(), cx);
    settings.update(cx, |_, cx| cx.emit(SettingsEvent::LockHiddenChats));
    cx.run_until_parked();
    assert_eq!(asks_about_thread(&shell, cx), None);
    let question = delete(cx);
    ask(question, cx);
    settings.update(cx, |_, cx| cx.emit(SettingsEvent::ManagePin(PinTask::Change)));
    cx.run_until_parked();
    let pin = cx.read(|cx| shell.read(cx).hidden_pin().cloned()).expect("asked");
    pin.update(cx, |_, cx| cx.emit(HiddenPinEvent::Managed(PinTask::Change)));
    cx.run_until_parked();
    assert_eq!(asks_about_thread(&shell, cx), None);
    assert!(sent(&mut commands, leaves).is_empty());
}

fn invited(shell: &Entity<Shell>, cx: &VisualTestContext) -> bool {
    shell.read_with(cx, |shell, _| shell.about_message::<InviteDialog>().is_some())
}

#[gpui::test]
fn friends_are_added_to_the_open_group(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_group(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    view.update(cx, |view, cx| view.invite_to_open_group(cx));
    cx.run_until_parked();
    assert!(!invited(&shell, cx), "An is no group");
    view.update(cx, |view, cx| {
        view.open_by_id("700", cx);
        view.invite_to_open_group(cx);
    });
    cx.run_until_parked();
    assert!(invited(&shell, cx));
    let members = |command| match command {
        WorkerCmd::FetchGroupMembers { group_id } => Some(group_id),
        _ => None,
    };
    assert_eq!(sent(&mut commands, members), ["700"]);
    let invites = |command| match command {
        WorkerCmd::InviteToGroup { uin, activation_gen, group_id, user_ids } => {
            assert_eq!((uin.as_str(), activation_gen), (UIN, account_epoch()));
            Some((group_id, user_ids))
        }
        _ => None,
    };
    let member = zalo_rust::chat::SidebarMember { id: "102".into(), name: "Bình".into(), ..Default::default() };
    assert!(events.send(GuiEvent::GroupMembersLoaded { group_id: "700".into(), members: vec![member] }).is_ok());
    take_events(cx);
    // Of An and Chi, who are offered, Chi is the second.
    let chi = point(px(510.0), px(280.0));
    cx.simulate_click(chi, Modifiers::none());
    cx.run_until_parked();
    let add = (410.0, 480.0, 600.0);
    let expected = Some(("700".to_owned(), vec!["103".to_owned()]));
    assert_eq!(click_until(&mut commands, cx, add, invites), expected);
    assert_eq!(click_until(&mut commands, cx, add, invites), None, "once while it is on its way");
    let answer = |result| GuiEvent::GroupInviteDone {
        uin: UIN.into(),
        activation_gen: account_epoch(),
        group_id: "700".into(),
        result,
    };
    assert!(events.send(answer(Err("mã 9".into()))).is_ok());
    take_events(cx);
    assert!(invited(&shell, cx), "it says why and can be tried again");
    assert_eq!(click_until(&mut commands, cx, (410.0, 480.0, 640.0), invites), expected);
    let outcome = InviteOutcome { added: vec!["103".into()], ..Default::default() };
    assert!(events.send(answer(Ok(outcome))).is_ok());
    take_events(cx);
    assert!(!invited(&shell, cx));
    assert!(toasts(&shell, cx).iter().any(|text| text == "Đã thêm vào nhóm: Chi."));
    assert_eq!(sent(&mut commands, members), ["700"], "the members are read again");

    view.update(cx, |view, cx| view.invite_to_open_group(cx));
    cx.run_until_parked();
    assert!(invited(&shell, cx));
    press(cx, "escape");
    assert!(!invited(&shell, cx));
}

#[gpui::test]
fn a_new_friend_is_told_of_once_and_can_be_added_to_a_group(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_group(still(), cx);
    let view = workspace(&shell, cx);
    let told = |shell: &Entity<Shell>, cx: &VisualTestContext| {
        toasts(shell, cx).iter().filter(|text| text.contains("Lan")).cloned().collect::<Vec<_>>()
    };
    let offered = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            view.open_by_id("700", cx);
            view.invite_to_open_group(cx);
        });
        cx.run_until_parked();
        let is_offered = cx.debug_bounds("Lan").is_some();
        press(cx, "escape");
        is_offered
    };
    assert!(!offered(cx));

    let changed = |status, notice: Option<&str>| GuiEvent::FriendshipChanged {
        origin: stamp(),
        user_id: "104".into(),
        status,
        notice: notice.map(str::to_owned),
    };
    let lan = Thread { id: "104".into(), name: "Lan".into(), ..Thread::default() };
    assert!(events.send(live(vec![lan])).is_ok());
    let notice = "Bạn và Lan đã trở thành bạn bè";
    assert!(events.send(changed(FriendshipStatus::Friend, Some(notice))).is_ok());
    assert!(events.send(changed(FriendshipStatus::Friend, Some(notice))).is_ok());
    take_events(cx);
    assert_eq!(told(&shell, cx), [notice], "it comes over two channels");
    assert!(offered(cx));

    assert!(events.send(changed(FriendshipStatus::Stranger, None)).is_ok());
    take_events(cx);
    assert!(!offered(cx));

    let members = |command| match command {
        WorkerCmd::FetchGroupMembers { group_id } => Some(group_id),
        _ => None,
    };
    let known = vec![zalo_rust::chat::SidebarMember { id: "102".into(), name: "Bình".into(), ..Default::default() }];
    assert!(events.send(GuiEvent::GroupMembersLoaded { group_id: "700".into(), members: known }).is_ok());
    take_events(cx);
    sent(&mut commands, members);
    let joined = GuiEvent::GroupMembersChanged { origin: stamp(), group_ids: vec!["700".into(), "701".into()] };
    assert!(events.send(joined).is_ok());
    take_events(cx);
    assert_eq!(sent(&mut commands, members), ["700"], "only of a group whose members are known");
}

#[gpui::test]
fn all_members_of_a_group_have_a_page_of_their_own(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, events, cx) = open_group(still(), cx);
    cx.simulate_resize(gpui::size(px(1400.0), px(1000.0)));
    let view = workspace(&shell, cx);
    view.update(cx, |view, cx| {
        view.open_by_id("700", cx);
        view.show_info(true, cx);
    });
    let member = |n: usize| zalo_rust::chat::SidebarMember {
        id: format!("9{n:02}"),
        name: format!("Thành viên {n:02}"),
        role: if n == 20 { "creator".into() } else { String::new() },
        ..Default::default()
    };
    let members = (1..=20).map(member).collect();
    assert!(events.send(GuiEvent::GroupMembersLoaded { group_id: "700".into(), members }).is_ok());
    take_events(cx);
    let rows = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.thread_info().shows_members("700"));
    assert!(!rows(cx));
    assert!(cx.debug_bounds("Tìm thành viên nhóm").is_none(), "the field is on the page");
    click_name(cx, "Xem tất cả 20 thành viên");
    assert!(rows(cx));
    assert!(cx.debug_bounds("Xoá lịch sử trò chuyện").is_none(), "the page fills the panel");
    click_name(cx, "Tìm thành viên nhóm");
    cx.simulate_input("viên 07");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| view.thread_info().member_query.clone()), "viên 07");
    assert!(cx.debug_bounds("Nhắn tin riêng").is_some());
    cx.simulate_input("x");
    cx.run_until_parked();
    assert!(cx.debug_bounds("Nhắn tin riêng").is_none(), "nobody is called so");
    click_name(cx, "Quay lại");
    assert!(!rows(cx) && view.read_with(cx, |view, _| view.shows_info()));
    click_name(cx, "Xem tất cả 20 thành viên");
    assert_eq!(view.read_with(cx, |view, _| view.thread_info().member_query.clone()), "", "it starts over");
}

/// Settings under which nothing slides, so that controls are clicked where they stay.
fn still() -> AppSettings {
    serde_json::from_str(r#"{"animations_enabled": false}"#).unwrap()
}

/// Click the control `name`.
fn click_name(cx: &mut VisualTestContext, name: &'static str) {
    let place = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not drawn")).center();
    cx.simulate_click(place, Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn a_group_is_renamed_for_all_its_members(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_group(still(), cx);
    cx.simulate_resize(gpui::size(px(1400.0), px(900.0)));
    let view = workspace(&shell, cx);
    view.update(cx, |view, cx| view.open_by_id("700", cx));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_info(true, cx);
            view.toggle_renaming(window, cx);
        });
    });
    cx.run_until_parked();
    let field = view.read_with(cx, |view, _| view.new_name_field().clone());
    let typed = |text: &'static str, cx: &mut VisualTestContext| {
        cx.update(|window, cx| field.update(cx, |field, cx| field.set_value(text, window, cx)));
        click_name(cx, "Lưu");
    };
    let renames = |command| match command {
        WorkerCmd::RenameGroup { uin, activation_gen, group_id, name } => {
            assert_eq!((uin.as_str(), activation_gen), (UIN, account_epoch()));
            Some((group_id, name))
        }
        _ => None,
    };
    let answer = |name: &str, result| GuiEvent::GroupRenamed {
        uin: UIN.into(),
        activation_gen: account_epoch(),
        group_id: "700".into(),
        name: name.into(),
        result,
    };
    typed("Nhóm mới", cx);
    assert_eq!(sent(&mut commands, renames), [("700".to_owned(), "Nhóm mới".to_owned())]);
    assert_eq!(opened(&view, cx).as_deref(), Some("Nhóm bảy"), "not before Zalo agrees");
    assert!(events.send(answer("Nhóm mới", Err("chỉ trưởng nhóm được đổi (mã 166)".into()))).is_ok());
    take_events(cx);
    assert_eq!(opened(&view, cx).as_deref(), Some("Nhóm bảy"));
    let told = toasts(&shell, cx);
    assert!(told.iter().any(|text| text == "Không đổi được tên nhóm: chỉ trưởng nhóm được đổi (mã 166)"), "{told:?}");

    click_name(cx, "Chỉ mình bạn");
    typed("Tên riêng", cx);
    assert!(sent(&mut commands, renames).is_empty(), "nobody else is told");
    assert_eq!(opened(&view, cx).as_deref(), Some("Tên riêng"));

    cx.update(|window, cx| view.update(cx, |view, cx| view.toggle_renaming(window, cx)));
    cx.run_until_parked();
    assert_eq!(field.read_with(cx, |field, _| field.value().to_string()), "Nhóm bảy", "what the others see");
    typed("Nhóm mới", cx);
    assert_eq!(sent(&mut commands, renames).len(), 1);
    assert!(events.send(answer("Nhóm mới", Ok(()))).is_ok());
    take_events(cx);
    assert_eq!(opened(&view, cx).as_deref(), Some("Nhóm mới"), "the user's own name makes room");
    assert!(cx.debug_bounds("Chỉ mình bạn").is_none(), "the form closed");
}

#[gpui::test]
fn a_group_is_created_from_the_list_and_from_a_chat(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_group(still(), cx);
    cx.simulate_resize(gpui::size(px(1400.0), px(900.0)));
    let view = workspace(&shell, cx);
    let creates = |command| match command {
        WorkerCmd::CreateGroup { uin, activation_gen, name, user_ids } => {
            assert_eq!((uin.as_str(), activation_gen), (UIN, account_epoch()));
            Some((name, user_ids))
        }
        _ => None,
    };
    let answer = |result| GuiEvent::GroupCreated { uin: UIN.into(), activation_gen: account_epoch(), result };
    click_name(cx, "Tạo nhóm");
    assert!(invited(&shell, cx));
    click_name(cx, "Bình");
    click_name(cx, "Tạo nhóm (1)");
    assert!(sent(&mut commands, creates).is_empty(), "one other person is no group");
    press(cx, "escape");
    assert!(!invited(&shell, cx));

    view.update(cx, |view, cx| {
        view.open_by_id("102", cx);
        view.show_info(true, cx);
    });
    cx.run_until_parked();
    click_name(cx, "Tạo nhóm với Bình");
    click_name(cx, "Chi");
    click_name(cx, "Tên nhóm");
    cx.simulate_input("Đi chơi");
    click_name(cx, "Tạo nhóm (2)");
    let expected = [("Đi chơi".to_owned(), vec!["102".to_owned(), "103".to_owned()])];
    assert_eq!(sent(&mut commands, creates), expected);
    assert!(events.send(answer(Err("mã 9".into()))).is_ok());
    take_events(cx);
    assert!(invited(&shell, cx), "it says why and can be tried again");
    click_name(cx, "Tạo nhóm (2)");
    assert_eq!(sent(&mut commands, creates), expected);
    let created = CreatedGroup { id: "800".into(), name: "Đi chơi".into(), rejected: Vec::new() };
    assert!(events.send(answer(Ok(created.clone()))).is_ok());
    take_events(cx);
    assert!(!invited(&shell, cx));
    assert_eq!(opened(&view, cx).as_deref(), Some("Đi chơi"));
    assert!(view.read_with(cx, |view, _| view.thread("800").is_some_and(|group| group.is_group)));

    view.update(cx, |view, cx| view.open_by_id("101", cx));
    assert!(events.send(answer(Ok(CreatedGroup { id: "801".into(), ..created }))).is_ok());
    take_events(cx);
    assert_eq!(opened(&view, cx).as_deref(), Some("An"), "nobody waits for it any more");
}

#[gpui::test]
fn without_a_login_nothing_is_deleted_left_or_invited(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_group(AppSettings::default(), cx);
    let account = workspace(&shell, cx).read_with(cx, |view, _| view.account().clone());
    let reason = "Phiên đã hết hạn".into();
    assert!(events.send(GuiEvent::SessionExpired { origin: stamp(), reason }).is_ok());
    let group = Thread { id: "700".into(), name: "Nhóm bảy".into(), is_group: true, ..Thread::default() };
    let threads = vec![Thread { messages: vec![incoming("7001")], ..group }];
    let list = StoredList { account, epoch: account_epoch(), threads, ..Default::default() };
    assert!(events.send(GuiEvent::StoredListLoaded(Box::new(list))).is_ok());
    take_events(cx);
    cx.update(|window, cx| shell.update(cx, |shell, cx| shell.show_history(window, cx)));
    take_events(cx);
    let view = workspace(&shell, cx);
    assert!(view.read_with(cx, |view, _| view.is_stored_only()));
    assert_eq!(opened(&view, cx).as_deref(), Some("Nhóm bảy"));
    sent(&mut commands, |_| None::<()>);
    choose_at(206.0, "up enter", cx);
    choose_at(206.0, "up up enter", cx);
    view.update(cx, |view, cx| view.invite_to_open_group(cx));
    cx.run_until_parked();
    assert_eq!(asks_about_thread(&shell, cx), None);
    assert!(!invited(&shell, cx));
    let ended = "Phiên đăng nhập đã hết hạn. Vui lòng đăng nhập lại.";
    assert!(toasts(&shell, cx).iter().any(|text| text == ended), "{:?}", toasts(&shell, cx));
    // A question that was asked before the login ended is answered no more either.
    let question = LeaveQuestion { group_id: "700".into(), name: "Nhóm bảy".into() };
    view.update(cx, |_, cx| cx.emit(WorkspaceEvent::AskThread(ThreadAsk::Leave(question))));
    cx.run_until_parked();
    assert!(asks_about_thread(&shell, cx).is_some());
    walk(cx, "tab tab tab enter");
    assert_eq!(asks_about_thread(&shell, cx), None);
    assert!(sent(&mut commands, Some).is_empty());
    assert_eq!(listed(&view, cx), ["Nhóm bảy"]);
}

/// The sections of the info panel that belong to one conversation, without the panel around them.
struct Sections {
    view: Entity<Workspace>,
    id: String,
    scripts: bool,
}

impl gpui::Render for Sections {
    fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        use gpui::{ParentElement, Styled};
        let section = self.view.update(cx, |view, cx| {
            if self.scripts {
                view.scripts_section(&self.id, 288.0, window, cx)
            } else {
                view.group_workspace_section(&self.id, 288.0, window, cx)
            }
        });
        gpui::div().size_full().p(px(16.0)).child(section)
    }
}

/// The main screen and, in a second window, a section about the conversation `id`.
fn section_of<'a>(
    shell: &Entity<Shell>,
    (id, scripts): (&str, bool),
    cx: &'a mut VisualTestContext,
) -> (Entity<Workspace>, Entity<Sections>, &'a mut VisualTestContext) {
    let view = workspace(shell, cx);
    let (shown, id) = (view.clone(), id.to_owned());
    let mut sections = None;
    let (_, cx) = cx.cx.add_window_view(|window, cx| {
        let section = cx.new(|cx| {
            cx.observe(&shown, |_, _, cx| cx.notify()).detach();
            Sections { view: shown.clone(), id, scripts }
        });
        sections = Some(section.clone());
        Root::new(section, window, cx)
    });
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(gpui::size(px(320.0), px(1400.0)));
    settle(cx);
    (view, sections.unwrap(), cx)
}

/// Wait for the writer of the store, which has a thread of its own, and for what it answers.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.run_until_parked();
        assert!(zalo_rust::store_jobs::shared().flush(std::time::Duration::from_secs(20)));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    cx.run_until_parked();
}

fn type_note(view: &Entity<Workspace>, text: &str, cx: &mut VisualTestContext) {
    let field = view.read_with(cx, |view, _| view.group_note_field().cloned()).expect("drawn");
    cx.update(|window, cx| field.update(cx, |field, cx| field.focus(window, cx)));
    cx.simulate_input(text);
    cx.run_until_parked();
}

/// Take what was stored for these conversations by another test away.
fn start_empty(ids: &[&str]) {
    let mut store = MessageStore::open(&db_path_for_account(UIN)).unwrap();
    for id in ids {
        store.set_group_note(id, "", 1).unwrap();
        store.clear_script_logs(id).unwrap();
        for script in store.list_thread_scripts(id) {
            store.delete_thread_script(script.id, id).unwrap();
        }
        for word in store.list_group_watch(id) {
            store.remove_group_watch(id, &word).unwrap();
        }
    }
}

fn stored() -> MessageStore {
    MessageStore::open(&db_path_for_account(UIN)).unwrap()
}

#[gpui::test]
fn a_group_note_shows_and_saves_itself(cx: &mut TestAppContext) {
    let _commands = worker();
    cx.executor().allow_parking();
    start_empty(&["700"]);
    stored().set_group_note("700", "cũ", 1).unwrap();
    let (shell, _events, cx) = open_group(AppSettings::default(), cx);
    let (view, _, cx) = section_of(&shell, ("700", false), cx);
    let note = |cx: &VisualTestContext| {
        view.read_with(cx, |view, cx| view.group_note_field().unwrap().read(cx).value().to_string())
    };
    assert_eq!(note(cx), "cũ");
    type_note(&view, "mới ", cx);
    let typed = note(cx);
    assert!(typed.contains("mới") && typed.contains("cũ"), "{typed}");
    settle(cx);
    assert_eq!(stored().get_group_note("700"), "cũ", "the user may go on typing");
    cx.executor().advance_clock(std::time::Duration::from_millis(1100));
    settle(cx);
    assert_eq!(stored().get_group_note("700"), typed);
    let state = view.read_with(cx, |view, _| view.group_workspace().note_state("700").to_owned());
    assert!(state.starts_with("Đã lưu "), "{state}");
}

#[gpui::test]
fn a_group_note_is_kept_when_the_app_locks_or_another_account_opens(cx: &mut TestAppContext) {
    let _commands = worker();
    cx.executor().allow_parking();
    start_empty(&["700"]);
    let (shell, _events, cx) = open_group(AppSettings::default(), cx);
    let (view, _, cx) = section_of(&shell, ("700", false), cx);
    type_note(&view, "a", cx);
    view.update(cx, |view, cx| view.lock(cx));
    settle(cx);
    assert_eq!(stored().get_group_note("700"), "a");
    type_note(&view, "b", cx);
    view.update(cx, |view, cx| view.begin_switch(cx));
    settle(cx);
    assert_eq!(stored().get_group_note("700").len(), 2);
    type_note(&view, "c", cx);
    view.update(cx, |view, cx| drop(view.put_drafts_aside(cx)));
    settle(cx);
    assert_eq!(stored().get_group_note("700").len(), 3, "the screen goes away");
    type_note(&view, "d", cx);
    view.update(cx, |view, cx| {
        view.set_wiping(true);
        view.lock(cx);
    });
    cx.executor().advance_clock(std::time::Duration::from_secs(5));
    settle(cx);
    assert_eq!(stored().get_group_note("700").len(), 3, "nothing is written while messages are deleted");
}

#[gpui::test]
fn another_group_has_its_own_note(cx: &mut TestAppContext) {
    let _commands = worker();
    cx.executor().allow_parking();
    start_empty(&["700", "800"]);
    stored().set_group_note("800", "của tám", 1).unwrap();
    let (shell, _events, cx) = open_group(AppSettings::default(), cx);
    let (view, section, cx) = section_of(&shell, ("700", false), cx);
    type_note(&view, "của bảy", cx);
    section.update(cx, |section, cx| {
        section.id = "800".into();
        cx.notify();
    });
    settle(cx);
    cx.executor().advance_clock(std::time::Duration::from_secs(2));
    settle(cx);
    let shown = view.read_with(cx, |view, cx| view.group_note_field().unwrap().read(cx).value().to_string());
    assert_eq!(shown, "của tám");
    assert_eq!((stored().get_group_note("700"), stored().get_group_note("800")), ("của bảy".into(), "của tám".into()));
}

#[gpui::test]
fn a_word_is_watched_with_enter(cx: &mut TestAppContext) {
    let _commands = worker();
    cx.executor().allow_parking();
    start_empty(&["700"]);
    let (shell, _events, cx) = open_group(AppSettings::default(), cx);
    let (view, _, cx) = section_of(&shell, ("700", false), cx);
    let field = view.read_with(cx, |view, _| view.group_word_field().cloned()).unwrap();
    for _ in 0..2 {
        cx.update(|window, cx| field.update(cx, |field, cx| field.focus(window, cx)));
        cx.simulate_input("Chào");
        press(cx, "enter");
        settle(cx);
    }
    assert_eq!(stored().list_group_watch("700"), ["chào"]);
    let refused = |text: &String| text == "Từ khóa đã có hoặc lưu thất bại";
    assert_eq!(toasts(&shell, cx).iter().filter(|text| refused(text)).count(), 1);
}

#[gpui::test]
fn a_script_is_written_run_and_kept_to_its_conversation(cx: &mut TestAppContext) {
    let mut commands = worker();
    cx.executor().allow_parking();
    start_empty(&["700", "800"]);
    let (shell, _events, cx) = open_group(AppSettings::default(), cx);
    let (view, section, cx) = section_of(&shell, ("700", true), cx);
    let panel =
        |cx: &VisualTestContext, id: &str| view.read_with(cx, |view, _| view.thread_scripts().panel(id).cloned());
    let click = |x: f32, y: f32, cx: &mut VisualTestContext| {
        cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        cx.run_until_parked();
    };
    let mut x = 304.0;
    while panel(cx, "700").is_none_or(|panel| panel.tab == 0) && x > 150.0 {
        click(x, 24.0, cx);
        x -= 6.0;
    }
    assert_eq!(panel(cx, "700").map(|panel| panel.tab), Some(1), "\"+ Mới\" opens the editor");
    let (name, code) = view.read_with(cx, |view, _| {
        (view.script_name_field().cloned().unwrap(), view.script_code_field().cloned().unwrap())
    });
    cx.update(|window, cx| name.update(cx, |field, cx| field.focus(window, cx)));
    cx.simulate_input("chào");
    cx.update(|window, cx| code.update(cx, |field, cx| field.focus(window, cx)));
    cx.simulate_input("send_queued(thread_id, 1.to_string());");
    cx.run_until_parked();
    let written = panel(cx, "700").unwrap();
    assert_eq!((written.name.as_str(), written.code.contains("send_queued")), ("chào", true));
    let press = |name: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not drawn"));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    };
    press("+ Mới", cx);
    assert_eq!(panel(cx, "700").map(|panel| (panel.asking.is_some(), panel.code)), Some((true, written.code.clone())));
    press("Viết tiếp", cx);
    assert_eq!(panel(cx, "700"), Some(written.clone()));

    section.update(cx, |section, cx| {
        section.id = "800".into();
        cx.notify();
    });
    settle(cx);
    assert!(panel(cx, "800").is_none_or(|panel| panel.code.is_empty() && panel.tab == 0));
    let shown = view.read_with(cx, |view, cx| view.script_code_field().unwrap().read(cx).value().to_string());
    assert_eq!(shown, "");
    section.update(cx, |section, cx| {
        section.id = "700".into();
        cx.notify();
    });
    settle(cx);
    let shown = view.read_with(cx, |view, cx| view.script_code_field().unwrap().read(cx).value().to_string());
    assert_eq!(shown, written.code, "the draft waited");

    texts(&mut commands);
    let (mut x, mut y, mut sent) = (90.0, 250.0, Vec::new());
    while sent.is_empty() && y < 700.0 {
        click(x, y, cx);
        settle(cx);
        sent = texts(&mut commands);
        (x, y) = if x > 180.0 { (90.0, y + 12.0) } else { (x + 40.0, y) };
    }
    assert_eq!(sent, ["1"], "a trial run sends");
    assert!(panel(cx, "700").unwrap().output.contains("1 tin đã xếp hàng gửi"));
}

#[gpui::test]
fn a_message_starts_the_scripts_of_its_conversation(cx: &mut TestAppContext) {
    let mut commands = worker();
    cx.executor().allow_parking();
    set_active_uin(UIN);
    start_empty(&["101", "700"]);
    let script = "send_queued(thread_id, \"tự trả lời\"); toast(\"đã trả lời\");";
    stored().save_thread_script("101", "đáp", script, "on_message", "", true).unwrap();
    stored().save_thread_script("700", "khác", "toast(\"sai chỗ\");", "on_message", "", true).unwrap();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    texts(&mut commands);
    arrive(&events, cx, "1009");
    settle(cx);
    assert_eq!(texts(&mut commands), ["tự trả lời"]);
    let told = toasts(&shell, cx);
    assert!(told.iter().any(|text| text == "đã trả lời") && !told.iter().any(|text| text == "sai chỗ"), "{told:?}");
    start_empty(&["101", "700"]);
}

/// The sheet of a person, while it is open.
fn sheet(shell: &Entity<Shell>, cx: &VisualTestContext) -> Option<Entity<ProfileWindow>> {
    shell.read_with(cx, |shell, _| shell.about_message::<ProfileWindow>())
}

/// Click over the messages at the left and collect whose sheets open.
fn people_clicked(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut y = 150.0;
    while y < 260.0 {
        let mut x = 640.0;
        while x < 770.0 {
            cx.simulate_click(point(px(x), px(y)), Modifiers::none());
            cx.run_until_parked();
            if let Some(open) = sheet(shell, cx) {
                let uid = open.read_with(cx, |open, _| open.sheet().uid.clone());
                if !found.contains(&uid) {
                    found.push(uid);
                }
                press(cx, "escape");
                assert!(sheet(shell, cx).is_none());
            }
            x += 14.0;
        }
        y += 8.0;
    }
    found
}

/// Show a group in which Bình tags two members of the same name.
fn open_tagging_group(events: &GuiTx, view: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let raw = serde_json::json!({
        "uidFrom": "302",
        "mentions": [{ "uid": "303", "pos": 0, "len": 3 }, { "uid": "304", "pos": 7, "len": 3 }],
    });
    let mut message = ChatMessage { sender: "Bình".into(), text: "@An và @An".into(), ..incoming("3001") };
    message.wire_ref = zalo_rust::message_model::WireMessageRef::from_raw(&raw);
    let group =
        Thread { id: "300".into(), name: "Nhóm".into(), is_group: true, messages: vec![message], ..Thread::default() };
    let live = GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads: vec![group] };
    assert!(events.send(live).is_ok());
    take_events(cx);
    view.update(cx, |view, cx| view.open_by_id("300", cx));
    take_events(cx);
}

#[gpui::test]
fn names_in_the_messages_open_the_sheet_of_the_right_person(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    open_tagging_group(&events, &view, cx);
    let mut found = people_clicked(&shell, cx);
    found.sort();
    assert_eq!(found, ["302", "303", "304"], "the sender and each of the two members called An");
}

fn person(uid: &str, name: &str, thread_id: &str, in_group: bool) -> MessageAsk {
    MessageAsk::Person(Box::new(ProfileSheet {
        uid: uid.into(),
        name: name.into(),
        saved_name: None,
        avatar: None,
        role_label: "Thành viên nhóm",
        badge: None,
        thread_id: thread_id.into(),
        in_group,
    }))
}

#[gpui::test]
fn the_sheet_of_a_person_does_what_it_offers(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    open_tagging_group(&events, &view, cx);
    let ask = |uid: &str, cx: &mut VisualTestContext| {
        let ask = person(uid, "Hoà", "300", true);
        view.update(cx, |_, cx| cx.emit(WorkspaceEvent::AskMessage(ask)));
        cx.run_until_parked();
        sheet(&shell, cx).expect("open")
    };
    let act = |action, cx: &mut VisualTestContext| {
        let open = ask("777", cx);
        open.update(cx, |open, cx| open.act(action, cx));
        take_events(cx);
        assert!(sheet(&shell, cx).is_none());
    };
    let own = ask(UIN, cx);
    assert_eq!(own.read_with(cx, |own, cx| own.actions(cx)), [SheetAction::Tag, SheetAction::Profile]);
    // Beside the card.
    cx.simulate_click(point(px(100.0), px(400.0)), Modifiers::none());
    cx.run_until_parked();
    assert!(sheet(&shell, cx).is_none());

    act(SheetAction::Tag, cx);
    assert_eq!(view.read_with(cx, |view, _| view.compose_text().to_owned()).trim(), "@Hoà");
    cx.simulate_input("chào");
    assert!(view.read_with(cx, |view, _| view.compose_text().ends_with("chào")), "the box has the keys");
    act(SheetAction::Call, cx);
    let called = sent(&mut commands, |command| match command {
        WorkerCmd::StartCall { partner_id, is_video, is_group, .. } => Some((partner_id, is_video, is_group)),
        _ => None,
    });
    assert_eq!(called, [("777".to_owned(), false, false)], "a voice call, started once");
    shell.read_with(cx, |shell, _| shell.calls().clone()).update(cx, |calls, cx| calls.hang_up(cx));
    cx.run_until_parked();
    feed_permits(&mut commands);

    let answer = |status, cx: &mut VisualTestContext| {
        let origin = AccountStamp::new(UIN, account_epoch());
        let user_id = "777".to_owned();
        let told = GuiEvent::FriendStatusChecked { origin, user_id, status, online: None, is_oa: false };
        assert!(events.send(told).is_ok());
        take_events(cx);
        ask("777", cx).read_with(cx, |open, cx| open.actions(cx))
    };
    assert!(answer(FriendshipStatus::IncomingPending, cx).contains(&SheetAction::Accept));
    assert!(answer(FriendshipStatus::Stranger, cx).contains(&SheetAction::Befriend));
    act(SheetAction::Befriend, cx);
    let asked = sent(&mut commands, |command| match command {
        WorkerCmd::AddFriend { user_id, .. } => Some(user_id),
        _ => None,
    });
    assert_eq!(asked, ["777"], "asked once");
    act(SheetAction::Profile, cx);
    assert!(view.read_with(cx, |view, _| view.page() == Page::Feed));
    let (posts, profiles) = feed_permits(&mut commands);
    assert_eq!((posts.len(), profiles), (1, vec!["777".to_owned()]), "each is asked for once");

    act(SheetAction::Chat, cx);
    let open = |cx: &VisualTestContext| view.read_with(cx, |view, _| (view.page(), view.selected().map(str::to_owned)));
    assert_eq!(open(cx), (Page::Messages, Some("Hoà".to_owned())));
    assert!(saved(&mut commands).contains(&"777".to_owned()));
    assert_eq!(toasts(&shell, cx).last().map(String::as_str), Some("Đã mở cuộc trò chuyện với Hoà"));
}

#[gpui::test]
fn the_sheet_goes_with_its_conversation_and_the_feed_can_be_off(cx: &mut TestAppContext) {
    let mut commands = worker();
    let off: AppSettings =
        serde_json::from_value(serde_json::json!({ "feed_enabled_by_uin": { UIN: false } })).unwrap();
    let (shell, events, cx) = open_shell(off, cx);
    let view = workspace(&shell, cx);
    open_tagging_group(&events, &view, cx);
    view.update(cx, |_, cx| cx.emit(WorkspaceEvent::AskMessage(person("777", "Hoà", "300", true))));
    cx.run_until_parked();
    let open = sheet(&shell, cx).expect("open");
    assert!(!open.read_with(cx, |open, cx| open.actions(cx)).contains(&SheetAction::Profile));
    assert!(!view.update(cx, |view, cx| view.open_profile("777", cx)));
    assert!(feed_permits(&mut commands).0.is_empty());
    view.update(cx, |view, cx| view.open_by_id("101", cx));
    take_events(cx);
    assert!(sheet(&shell, cx).is_none(), "its conversation is no longer open");
}

#[gpui::test]
fn a_draft_shows_the_message_it_answers_although_it_is_not_loaded(cx: &mut TestAppContext) {
    let mut commands = worker();
    let mut store = MessageStore::open(&db_path_for_account(UIN)).unwrap();
    let old = StoredMessage {
        msg_id: "9001".into(),
        thread_id: "101".into(),
        sender_id: "101".into(),
        sender_name: "An".into(),
        text: "Tin cũ".into(),
        msg_type: "webchat".into(),
        ts: 5_000,
        is_outgoing: false,
        raw_json: String::new(),
    };
    store.upsert_message(&old).unwrap();
    let (_shell, events, cx) = open_shell(AppSettings::default(), cx);
    let draft =
        DraftEntry { text: "Trả lời".into(), reply_ref: "9001".into(), updated_at: 1, thread_id: "101".into() };
    let list = StoredList {
        account: Account { uin: UIN.into(), name: "Người dùng thử".into(), ..Account::default() },
        epoch: account_epoch(),
        threads: vec![an(vec![incoming("1001")])],
        labels: Some(Default::default()),
        drafts: LoadedDrafts { draft_threads: vec!["101".into()], drafts: vec![draft] },
        ..Default::default()
    };
    assert!(events.send(GuiEvent::StoredListLoaded(Box::new(list))).is_ok());
    take_events(cx);
    cx.simulate_click(point(px(BOX.0), px(BOX.1)), Modifiers::none());
    press(cx, "enter");
    assert_eq!(texts(&mut commands), ["Trả lời > 9001"]);
}

#[gpui::test]
fn a_long_search_for_a_quoted_message_is_told(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let numbered = |id: usize| ChatMessage { ts: id as i64 * 60_000, ..incoming(&id.to_string()) };
    let answer = ChatMessage {
        reply_to_id: Some("9100".into()),
        reply_to_sender: Some("An".into()),
        reply_to_text: Some("Tin cũ".into()),
        ..incoming("9999")
    };
    let threads = vec![an((9200..9260).map(numbered).chain([answer]).collect())];
    let live = GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads };
    assert!(events.send(live).is_ok());
    take_events(cx);
    let look = |command| match command {
        WorkerCmd::LoadAroundMessage { request, .. } => Some(request),
        _ => None,
    };
    let place = (665.0, 90.0, 600.0);
    let request = click_until(&mut commands, cx, place, look).expect("the quote is there");
    let says = |cx: &VisualTestContext| view.read_with(cx, |view, _| view.says_it_looks());
    assert!(!says(cx), "a quick answer shows nothing");
    cx.executor().advance_clock(std::time::Duration::from_millis(350));
    cx.run_until_parked();
    assert!(says(cx));
    assert!(events.send(GuiEvent::AroundMessageLoaded { request, outcome: JumpOutcome::Missing }).is_ok());
    take_events(cx);
    assert!(!says(cx));
    assert_eq!(toasts(&shell, cx).last().map(String::as_str), Some(MISSING_MESSAGE));

    let request = click_until(&mut commands, cx, place, look).expect("it can be tried again");
    let found = || {
        let thread = Box::new(an((9090..9120).map(numbered).collect()));
        JumpOutcome::Loaded { thread, rows: 30 }
    };
    let reading = |cx: &mut VisualTestContext| cx.update(|window, cx| view.read(cx).reading_place(window));
    let (_, before, _) = reading(cx);
    let mut old = request.clone();
    old.epoch = old.epoch.wrapping_add(1);
    assert!(events.send(GuiEvent::AroundMessageLoaded { request: old, outcome: found() }).is_ok());
    take_events(cx);
    assert_eq!(reading(cx).1, before, "an answer for another turn changes nothing");
    assert!(events.send(GuiEvent::AroundMessageLoaded { request, outcome: found() }).is_ok());
    take_events(cx);
    for _ in 0..40 {
        cx.executor().advance_clock(std::time::Duration::from_millis(16));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
    let (below, rows, _) = reading(cx);
    assert!(rows == before + 30 && below > 1000.0, "{below} points, {rows} rows");
    assert!(!says(cx));
}

fn drag(cx: &mut VisualTestContext, from: (f32, f32), to: (f32, f32)) {
    let [from, to] = [from, to].map(|(x, y)| point(px(x), px(y)));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    for at in [from + point(px(5.0), px(5.0)), to] {
        cx.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::none());
    }
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

/// Left, top, right and lower side of the window about earlier texts.
fn history_card(cx: &mut VisualTestContext) -> [f32; 4] {
    let card = cx.update(|_, cx| card_bounds("history-window", cx));
    [card.left(), card.top(), card.right(), card.bottom()].map(f32::from)
}

#[gpui::test]
fn the_window_of_earlier_texts_is_moved_and_resized(cx: &mut TestAppContext) {
    let _commands = worker();
    let (shell, _events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let ask = || {
        let ask = MessageAsk::History { msg_id: "1001".into(), text: "Chào bạn".into() };
        WorkspaceEvent::AskMessage(ask)
    };
    view.update(cx, |_, cx| cx.emit(ask()));
    cx.run_until_parked();
    let near = |one: [f32; 4], other: [f32; 4]| one.iter().zip(other).all(|(a, b)| (a - b).abs() < 1.5);
    let [left, top, right, bottom] = history_card(cx);
    drag(cx, (left + 40.0, top + 18.0), (left + 240.0, top + 118.0));
    // It is held where the pointer is once the drag counts as one, 5 points on.
    let moved = [left + 195.0, top + 95.0, right + 195.0, bottom + 95.0];
    assert!(near(history_card(cx), moved), "{:?} is not {moved:?}", history_card(cx));

    let [left, top, right, bottom] = moved;
    drag(cx, (right - 2.0, bottom - 2.0), (right + 60.0, bottom + 80.0));
    let larger = [left, top, right + 60.0, bottom + 80.0];
    assert!(near(history_card(cx), larger), "{:?} is not {larger:?}", history_card(cx));
    drag(cx, (left + 40.0, top + 18.0), (-900.0, top + 18.0));
    let at_edge = history_card(cx);
    assert!(near(at_edge, [0.0, top - 5.0, larger[2] - left, larger[3] - 5.0]), "it stays inside: {at_edge:?}");

    press(cx, "escape");
    view.update(cx, |_, cx| cx.emit(ask()));
    cx.run_until_parked();
    assert!(near(history_card(cx), at_edge), "it is where it was left");
}

fn saved_window(shell: &Entity<Shell>, cx: &VisualTestContext) -> Option<Entity<SavedWindow>> {
    shell.read_with(cx, |shell, _| shell.about_message::<SavedWindow>())
}

/// Store the message 1001 of An and one of nobody among the saved ones.
fn save_two() -> MessageStore {
    let mut store = MessageStore::open(&db_path_for_account(UIN)).unwrap();
    let message = StoredMessage {
        msg_id: "1001".into(),
        thread_id: "101".into(),
        sender_id: "101".into(),
        sender_name: "An".into(),
        text: "Báo giá".into(),
        msg_type: "webchat".into(),
        ts: 5_000,
        is_outgoing: false,
        raw_json: String::new(),
    };
    store.upsert_message(&message).unwrap();
    for item in store.list_saved_items() {
        store.unsave_message_item(&item.msg_id).unwrap();
    }
    store.save_message_item("1001", "101", 2).unwrap();
    store.save_message_item("gone", "999", 1).unwrap();
    store.set_saved_note_due("1001", "101", "gọi lại", 1).unwrap();
    store
}

/// The saved messages of a hidden conversation come out when the PIN opens it.
#[gpui::test]
fn saved_messages_behind_the_pin_are_left_out(cx: &mut TestAppContext) {
    let _commands = worker();
    let _store = save_two();
    let (salt, hash) = create_hidden_pin_digest("1357").unwrap();
    let settings = serde_json::from_value(serde_json::json!({
        "hidden_threads": ["101"], "hidden_chat_pin_enabled": true,
        "hidden_chat_pin_salt": salt, "hidden_chat_pin_hash": hash,
    }));
    let (shell, _events, cx) = open_shell(settings.unwrap(), cx);
    let view = workspace(&shell, cx);
    let shown = |cx: &VisualTestContext| {
        let window = saved_window(&shell, cx).expect("open");
        window.read_with(cx, |window, _| window.items().iter().map(|item| item.msg_id.clone()).collect::<Vec<_>>())
    };
    view.update(cx, |view, cx| view.open_saved(cx));
    cx.run_until_parked();
    assert_eq!(shown(cx), ["gone"]);
    assert!(!toasts(&shell, cx).iter().any(|told| told.contains("Báo giá")));

    view.update(cx, |view, cx| view.open_by_id("101", cx));
    cx.run_until_parked();
    cx.simulate_input("1357");
    press(cx, "enter");
    cx.run_until_parked();
    view.update(cx, |view, cx| view.open_saved(cx));
    cx.run_until_parked();
    assert_eq!(shown(cx), ["1001", "gone"]);
    assert!(toasts(&shell, cx).iter().any(|told| told.contains("Báo giá")), "the deadline is told now");
}

#[gpui::test]
fn saved_messages_are_noted_opened_and_dropped(cx: &mut TestAppContext) {
    let _commands = worker();
    let store = save_two();
    let (shell, _events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    view.update(cx, |view, cx| view.open_saved(cx));
    cx.run_until_parked();
    let items = |cx: &VisualTestContext| view.read_with(cx, |view, _| view.saved().items.clone());
    assert_eq!(items(cx).iter().map(|item| item.msg_id.as_str()).collect::<Vec<_>>(), ["1001", "gone"]);
    assert!(toasts(&shell, cx).iter().any(|told| told.contains("Đã lưu tới hạn") && told.contains("Báo giá")));

    let window = saved_window(&shell, cx).expect("open");
    let item = items(cx)[0].clone();
    let (note, due) = window.update_in(cx, |window, view, cx| window.fields(&item, view, cx));
    assert_eq!(note.read_with(cx, |field, _| field.value().to_string()), "gọi lại");
    let write = |field: &Entity<gpui_component::input::InputState>, text: &str, cx: &mut VisualTestContext| {
        field.update_in(cx, |field, window, cx| field.focus(window, cx));
        press(cx, "secondary-a");
        press(cx, "backspace");
        cx.simulate_input(text);
        cx.run_until_parked();
    };
    write(&due, "mai mốt", cx);
    window.update_in(cx, |window, view, cx| window.save(&item, view, cx));
    cx.run_until_parked();
    assert_eq!(store.list_saved_items()[0].due_at, 1, "nobody can read that");
    assert_eq!(due.read_with(cx, |field, _| field.value().to_string()), "mai mốt", "it can be corrected");

    write(&due, "+30m", cx);
    write(&note, "gọi gấp", cx);
    window.update_in(cx, |window, view, cx| window.save(&item, view, cx));
    cx.run_until_parked();
    let stored = store.list_saved_items().swap_remove(0);
    assert_eq!(stored.note, "gọi gấp");
    assert!(stored.due_at > unix_now());
    let item = items(cx)[0].clone();
    let (note, due) = window.update_in(cx, |window, view, cx| window.fields(&item, view, cx));
    assert_eq!(note.read_with(cx, |field, _| field.value().to_string()), "gọi gấp");
    assert_eq!(due.read_with(cx, |field, _| field.value().to_string()), "");

    let at = cx.debug_bounds("Bỏ hạn").expect("only a message with a deadline has it").center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    let stored = store.list_saved_items().swap_remove(0);
    assert_eq!((stored.note.as_str(), stored.due_at), ("gọi gấp", 0));
    assert!(cx.debug_bounds("Bỏ hạn").is_none());

    let gone = items(cx)[1].clone();
    assert!(!view.update(cx, |view, cx| view.open_saved_message(&gone, cx)));
    view.update(cx, |view, cx| view.unsave(&gone, cx));
    cx.run_until_parked();
    assert_eq!((items(cx).len(), store.list_saved_items().len()), (1, 1));
    assert!(view.update(cx, |view, cx| view.open_saved_message(&item, cx)));
    press(cx, "escape");
    assert!(saved_window(&shell, cx).is_none());
}

#[gpui::test]
fn a_shared_file_whose_message_is_gone_is_told(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let live = |messages| GuiEvent::LiveThreadsUpdated {
        account: UIN.into(),
        epoch: account_epoch(),
        threads: vec![an(messages)],
    };
    assert!(events.send(live(vec![incoming("9200")])).is_ok());
    take_events(cx);
    // The panel listed it before it went out of memory, or was deleted.
    let ask = |commands: &mut UnboundedReceiver<WorkerCmd>, cx: &mut VisualTestContext| {
        while commands.try_recv().is_ok() {}
        cx.update(|_, cx| view.update(cx, |view, cx| view.show_shared_message("9100", cx)));
        cx.run_until_parked();
        std::iter::from_fn(|| commands.try_recv().ok()).find_map(|command| match command {
            WorkerCmd::LoadAroundMessage { request, .. } => Some(request),
            _ => None,
        })
    };
    let request = ask(&mut commands, cx).expect("it is looked for in the store");
    assert!(events.send(GuiEvent::AroundMessageLoaded { request, outcome: JumpOutcome::Missing }).is_ok());
    take_events(cx);
    assert_eq!(toasts(&shell, cx).last().map(String::as_str), Some(MISSING_MESSAGE));

    let request = ask(&mut commands, cx).expect("it can be tried again");
    let thread = Box::new(an(vec![incoming("9100")]));
    assert!(events.send(GuiEvent::AroundMessageLoaded { request, outcome: JumpOutcome::Loaded { thread, rows: 1 } }).is_ok());
    take_events(cx);
    let loaded = view.read_with(cx, |view, _| view.thread("101").unwrap().messages.iter().any(|msg| msg.id == "9100"));
    assert!(loaded, "a message that was only not loaded is read");
}

/// The open group 700 with the user in `role`, a deputy and two members, and its panel.
fn open_led_group<'a>(
    role: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Shell>, Entity<Workspace>, GuiTx, &'a mut VisualTestContext) {
    let (shell, events, cx) = open_group(still(), cx);
    cx.simulate_resize(gpui::size(px(1400.0), px(1000.0)));
    let view = workspace(&shell, cx);
    view.update(cx, |view, cx| {
        view.open_by_id("700", cx);
        view.show_info(true, cx);
    });
    let member = |id: &str, name: &str, role: &str| zalo_rust::chat::SidebarMember {
        id: id.into(),
        name: name.into(),
        role: role.into(),
        ..Default::default()
    };
    let members = vec![
        member(UIN, "Bạn", role),
        member("901", "Lê Mai", "admin"),
        member("902", "Phạm Lâm", "member"),
        member("903", "Bùi Trí", "member"),
    ];
    assert!(events.send(GuiEvent::GroupMembersLoaded { group_id: "700".into(), members }).is_ok());
    take_events(cx);
    (shell, view, events, cx)
}

fn changes(commands: &mut UnboundedReceiver<WorkerCmd>) -> Vec<GroupAct> {
    sent(commands, |command| match command {
        WorkerCmd::ChangeGroup { origin, group_id, act } => {
            assert_eq!((origin, group_id.as_str()), (stamp(), "700"));
            Some(act)
        }
        _ => None,
    })
}

fn reads(commands: &mut UnboundedReceiver<WorkerCmd>) -> usize {
    sent(commands, |command| matches!(command, WorkerCmd::ReadGroup { .. }).then_some(())).len()
}

fn led_by(owner: &str) -> GroupAdmin {
    let info = serde_json::json!({
        "creatorId": owner, "adminIds": ["901"], "setting": {"joinAppr": 1, "lockSendMsg": 0, "blockName": 1},
    });
    let person = |id: &str, name: &str| zalo_rust::group_admin::Person {
        id: id.into(),
        name: name.into(),
        ..Default::default()
    };
    GroupAdmin {
        link: Some("https://zalo.me/g/abc".into()),
        waiting: Some(vec![person("905", "Hà Huy")]),
        blocked: Some(vec![person("906", "Võ Ngân")]),
        ..GroupAdmin::of(&info)
    }
}

fn answer(act: &GroupAct, result: Result<(), String>) -> GuiEvent {
    GuiEvent::GroupChanged { origin: stamp(), group_id: "700".into(), act: act.clone(), result }
}

fn group_read(group: GroupAdmin) -> GuiEvent {
    GuiEvent::GroupRead { origin: stamp(), group_id: "700".into(), result: Ok(group) }
}

#[gpui::test]
fn the_owner_of_a_group_manages_it_from_its_page(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, view, events, cx) = open_led_group("creator", cx);
    click_name(cx, "Quản lý nhóm");
    assert_eq!(reads(&mut commands), 1);
    assert!(events.send(group_read(led_by(UIN))).is_ok());
    take_events(cx);

    click_name(cx, "Chỉ trưởng, phó nhóm gửi tin");
    let [act] = changes(&mut commands).try_into().unwrap();
    assert!(matches!(act, GroupAct::Set { switch: Switch::LeadersWrite, on: true, .. }));
    click_name(cx, "Ẩn danh sách thành viên");
    assert!(changes(&mut commands).is_empty(), "one change of the settings at a time");
    assert!(events.send(answer(&act, Err("không có quyền (mã 166)".into()))).is_ok());
    take_events(cx);
    let told = toasts(&shell, cx);
    assert!(told.iter().any(|text| text == "Không đổi được cài đặt nhóm: không có quyền (mã 166)"), "{told:?}");
    assert!(!view.read_with(cx, |view, _| view.group_desk().shows_on("700", Switch::LeadersWrite)));

    click_name(cx, "Duyệt");
    let act = GroupAct::Review { id: "905".into(), approve: true };
    assert_eq!(changes(&mut commands), std::slice::from_ref(&act));
    assert!(events.send(answer(&act, Ok(()))).is_ok());
    take_events(cx);
    assert!(cx.debug_bounds("Từ chối").is_none(), "nobody waits any more");
    assert_eq!(reads(&mut commands), 1, "the group is read again");

    click_name(cx, "Đổi link mới");
    let question = |cx: &VisualTestContext| shell.read_with(cx, |shell, _| shell.about_message::<GroupQuestionWindow>());
    assert!(question(cx).is_some() && changes(&mut commands).is_empty(), "the old link would stop working");
    click_name(cx, "Đổi link");
    assert_eq!(changes(&mut commands), [GroupAct::NewLink]);
    click_name(cx, "Link tham gia nhóm");
    assert!(changes(&mut commands).is_empty(), "a new link is on its way");

    // The error stays until it is closed, and on Windows it lies over the head of the page.
    let told = shell.read_with(cx, |shell, _| shell.toasts().clone());
    told.update(cx, |toasts, cx| toasts.clear(cx));
    click_name(cx, "Danh sách chặn");
    click_name(cx, "Bỏ chặn");
    assert_eq!(changes(&mut commands), [GroupAct::Unblock("906".into())]);
    click_name(cx, "Quay lại");
    assert!(cx.debug_bounds("Danh sách chặn").is_some());
}

#[gpui::test]
fn the_page_of_a_group_leads_to_its_new_name(cx: &mut TestAppContext) {
    let _commands = worker();
    let (_shell, view, events, cx) = open_led_group("creator", cx);
    click_name(cx, "Quản lý nhóm");
    assert!(events.send(group_read(led_by(UIN))).is_ok());
    take_events(cx);
    click_name(cx, "Đổi tên nhóm");
    assert!(cx.debug_bounds("Danh sách chặn").is_none());
    assert!(view.read_with(cx, |view, _| view.thread_info().renaming.is_some()));
}

#[gpui::test]
fn a_group_is_disbanded_once_its_name_was_typed(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (_shell, view, events, cx) = open_led_group("creator", cx);
    click_name(cx, "Quản lý nhóm");
    assert!(events.send(group_read(led_by(UIN))).is_ok());
    take_events(cx);
    click_name(cx, "Giải tán nhóm");
    click_name(cx, "Giải tán");
    cx.simulate_input("Nhóm");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(changes(&mut commands).is_empty());
    cx.simulate_input(" bảy");
    cx.run_until_parked();
    click_name(cx, "Giải tán");
    assert_eq!(changes(&mut commands), [GroupAct::Disband]);
    assert_eq!(opened(&view, cx).as_deref(), Some("Nhóm bảy"), "not before Zalo agrees");
    assert!(events.send(answer(&GroupAct::Disband, Ok(()))).is_ok());
    take_events(cx);
    assert_ne!(opened(&view, cx).as_deref(), Some("Nhóm bảy"));
}

#[gpui::test]
fn a_member_only_looks_at_the_settings_of_a_group(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (_shell, _view, events, cx) = open_led_group("member", cx);
    click_name(cx, "Quản lý nhóm");
    let group = GroupAdmin { waiting: None, blocked: None, ..led_by("901") };
    assert!(events.send(group_read(group)).is_ok());
    take_events(cx);
    click_name(cx, "Duyệt thành viên mới");
    assert!(changes(&mut commands).is_empty());
    for hidden in ["Giải tán nhóm", "Danh sách chặn", "Đổi link mới", "Đổi tên nhóm", "Duyệt"] {
        assert!(cx.debug_bounds(hidden).is_none(), "{hidden}");
    }
    assert!(cx.debug_bounds("Sao chép").is_some() && cx.debug_bounds("Rời nhóm").is_some());
}

#[gpui::test]
fn the_row_of_a_member_shows_who_it_is_writes_and_manages(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, view, events, cx) = open_led_group("creator", cx);
    let right_click = |cx: &mut VisualTestContext, name: &'static str| {
        let at = cx.debug_bounds(name).unwrap().center();
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    };
    right_click(cx, "Phạm Lâm");
    click_name(cx, "Đặt làm phó nhóm");
    assert_eq!(changes(&mut commands), [GroupAct::Promote("902".into())]);
    right_click(cx, "Bùi Trí");
    click_name(cx, "Xoá khỏi nhóm");
    let question = shell.read_with(cx, |shell, _| shell.about_message::<GroupQuestionWindow>()).unwrap();
    let about = question.read_with(cx, |window, _| window.question().about.clone());
    assert_eq!(about, "Bùi Trí sẽ rời nhóm “Nhóm bảy”. Có thể thêm lại sau.");
    assert!(changes(&mut commands).is_empty());
    click_name(cx, "Xoá");
    let act = GroupAct::Remove("903".into());
    assert_eq!(changes(&mut commands), std::slice::from_ref(&act));
    assert!(events.send(answer(&act, Ok(()))).is_ok());
    take_events(cx);
    let asks = |command| match command {
        WorkerCmd::FetchGroupMembers { group_id } => Some(group_id),
        _ => None,
    };
    assert_eq!(sent(&mut commands, asks), ["700"], "who is left");

    right_click(cx, "Lê Mai");
    assert!(cx.debug_bounds("Bỏ phó nhóm").is_some() && cx.debug_bounds("Đặt làm phó nhóm").is_none());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    click_name(cx, "Lê Mai");
    assert!(view.read_with(cx, |view, _| view.page()) == Page::Feed, "the name leads to the page of the person");
    view.update(cx, |view, cx| {
        view.open_by_id("700", cx);
    });
    cx.run_until_parked();
    click_name(cx, "Nhắn tin riêng");
    assert_eq!(opened(&view, cx).as_deref(), Some("Bùi Trí"), "the last row");
}

#[gpui::test]
fn a_person_shows_the_groups_shared_with_them(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_group(still(), cx);
    cx.simulate_resize(gpui::size(px(1400.0), px(1000.0)));
    let view = workspace(&shell, cx);
    view.update(cx, |view, cx| {
        view.open_by_id("102", cx);
        view.show_info(true, cx);
    });
    cx.run_until_parked();
    let asks = |command| match command {
        WorkerCmd::ReadRosters { group_ids, .. } => Some(group_ids),
        _ => None,
    };
    assert_eq!(sent(&mut commands, asks), [vec!["700".to_owned()]]);
    let info = serde_json::json!({"creatorId": UIN, "name": "Tên ở Zalo", "memVerList": ["102_0", "104_0"]});
    let result = Ok(vec![Roster::of("700", &info)]);
    assert!(events.send(GuiEvent::RostersRead { origin: stamp(), result }).is_ok());
    take_events(cx);
    click_name(cx, "Nhóm bảy");
    assert_eq!(opened(&view, cx).as_deref(), Some("Nhóm bảy"));
    view.update(cx, |view, cx| {
        view.open_by_id("103", cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("Nhóm chung").is_some());
    assert!(sent(&mut commands, asks).is_empty(), "known already");
}

/// Someone else's contact card in the open conversation with An.
fn contact(id: &str, name: &str, phone: Option<&str>, uid: Option<&str>) -> ChatMessage {
    ChatMessage {
        kind: zalo_rust::message_model::MessageKind::Contact,
        text: format!("[Danh thiếp] {name}"),
        link_title: Some(name.into()),
        link_desc: phone.map(str::to_owned),
        link_src: Some(zalo_rust::contact_card::CONTACT_LINK_SRC.into()),
        contact_uid: uid.map(str::to_owned),
        ..incoming(id)
    }
}

fn arrive_in(events: &GuiTx, cx: &mut VisualTestContext, thread: Thread) {
    let live = GuiEvent::LiveThreadsUpdated { account: UIN.into(), epoch: account_epoch(), threads: vec![thread] };
    assert!(events.send(live).is_ok());
    take_events(cx);
}

fn shows(name: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(name).is_some()
}

fn press_on(name: &'static str, cx: &mut VisualTestContext) {
    let place = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not drawn")).center();
    cx.simulate_click(place, Modifiers::none());
    take_events(cx);
}

fn told_friendship(user_id: &str, status: FriendshipStatus) -> GuiEvent {
    GuiEvent::FriendStatusChecked { origin: stamp(), user_id: user_id.into(), status, online: None, is_oa: false }
}

#[gpui::test]
fn a_file_that_is_not_on_this_machine_is_brought_here(cx: &mut TestAppContext) {
    const OPEN: &str = "Mở bản có trên máy, chưa có thì lấy từ mạng";
    let mut commands = worker();
    set_active_uin(UIN);
    let file = |id: &str, name: &str, url: &str| ChatMessage {
        kind: MessageKind::File,
        text: format!("[Tập tin] {name}"),
        link_title: Some(name.into()),
        link_url: Some(url.into()),
        ..incoming(id)
    };
    let mut open = |id: &str, name: &str, url: &str, leave: bool, cx: &mut TestAppContext| {
        set_active_uin(UIN);
        let (shell, events, cx) = open_shell(AppSettings::default(), cx);
        arrive_in(&events, cx, an(vec![file(id, name, url)]));
        sent(&mut commands, |_| None::<()>);
        if leave {
            set_active_uin("");
        }
        press_on(OPEN, cx);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(if leave { 1 } else { 20 });
        while toasts(&shell, cx).is_empty() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(5));
            cx.executor().advance_clock(std::time::Duration::from_millis(100));
            take_events(cx);
        }
        let fetched = sent(&mut commands, |command| match command {
            WorkerCmd::DownloadFile { url, file_name, .. } => Some((url, file_name)),
            _ => None,
        });
        (toasts(&shell, cx), fetched)
    };
    let url = "https://files.zdn.vn/renewmedia/1";
    for name in ["Bảng.xlsx", "ảnh.png"] {
        let (told, fetched) = open("61", name, url, false, cx);
        assert_eq!(told, [format!("⏳ Đang tải tập tin \"{name}\"…")]);
        assert_eq!(fetched, [(url.to_owned(), name.to_owned())]);
    }
    let (told, fetched) = open("62", "Bảng.xlsx", "/usr/bin/true", false, cx);
    assert_eq!((told, fetched.len()), (vec!["Tin nhắn chưa có liên kết tệp".to_owned()], 0), "no web address");
    let (told, fetched) = open("63", "Bảng.xlsx", url, true, cx);
    assert_eq!((told.len(), fetched.len()), (0, 0), "another account is on screen");
    set_active_uin("");
}

#[gpui::test]
fn a_contact_card_opens_the_profile_and_offers_what_fits(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    arrive_in(&events, cx, an(vec![contact("2001", "Hoà", Some("0900000000"), Some("777"))]));
    let checked = |commands: &mut UnboundedReceiver<WorkerCmd>| {
        sent(commands, |command| match command {
            WorkerCmd::CheckFriendStatus { user_id, .. } => Some(user_id),
            WorkerCmd::LookupPhone { .. } => panic!("the message tells the account"),
            _ => None,
        })
    };
    let asked = checked(&mut commands).into_iter().filter(|id| id == "777").count();
    assert_eq!(asked, 1, "the server is asked once, however often the card is drawn");
    assert!(shows("Nhắn tin", cx) && !shows("Kết bạn", cx) && !shows("Gọi", cx), "not known yet");

    assert!(events.send(told_friendship("777", FriendshipStatus::Stranger)).is_ok());
    take_events(cx);
    assert!(!checked(&mut commands).contains(&"777".to_owned()));
    press_on("Kết bạn", cx);
    let invited = sent(&mut commands, |command| match command {
        WorkerCmd::AddFriend { user_id, .. } => Some(user_id),
        _ => None,
    });
    assert_eq!(invited, ["777"]);
    assert!(events.send(told_friendship("777", FriendshipStatus::OutgoingPending)).is_ok());
    take_events(cx);
    assert!(shows("Đã mời", cx) && !shows("Kết bạn", cx));
    assert!(events.send(told_friendship("777", FriendshipStatus::Friend)).is_ok());
    take_events(cx);
    assert!(shows("Gọi", cx));

    press_on("Sao chép số điện thoại", cx);
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("0900000000"));

    for target in ["Xem trang cá nhân của Hoà", "Ảnh trên danh thiếp của Hoà"] {
        feed_permits(&mut commands);
        press_on(target, cx);
        assert!(view.read_with(cx, |view, _| view.page() == Page::Feed), "{target}");
        assert_eq!(feed_permits(&mut commands).1, ["777"], "{target} asks for the profile");
        view.update(cx, |view, cx| view.open_page(Page::Messages, cx));
        take_events(cx);
    }
    press_on("Nhắn tin", cx);
    let open = view.read_with(cx, |view, _| (view.page(), view.selected().map(str::to_owned)));
    assert_eq!(open, (Page::Messages, Some("Hoà".to_owned())));
}

#[gpui::test]
fn the_sheet_opens_from_a_contact_card_when_the_page_of_posts_is_off(cx: &mut TestAppContext) {
    let mut commands = worker();
    let off: AppSettings =
        serde_json::from_value(serde_json::json!({ "feed_enabled_by_uin": { UIN: false } })).unwrap();
    let (shell, events, cx) = open_shell(off, cx);
    arrive_in(&events, cx, an(vec![contact("2001", "Hoà", None, Some("777"))]));
    assert!(!shows("Sao chép số điện thoại", cx), "the number is hidden");
    press_on("Xem trang cá nhân của Hoà", cx);
    let open = sheet(&shell, cx).expect("the sheet opens");
    assert_eq!(open.read_with(cx, |open, _| open.sheet().uid.clone()), "777");
    assert!(feed_permits(&mut commands).1.is_empty());
}

#[gpui::test]
fn an_old_contact_card_finds_the_account_by_its_number_first(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    let other = Thread { id: "102".into(), name: "Bình".into(), messages: vec![incoming("3001")], ..Thread::default() };
    arrive_in(&events, cx, other);
    arrive_in(&events, cx, an(vec![contact("2001", "Hoà", Some("0900000000"), None)]));
    assert!(lookup(&mut commands).is_empty(), "showing a card asks nobody about the number");
    let answer = |result, cx: &mut VisualTestContext| {
        let phone = "0900000000".to_owned();
        assert!(events.send(GuiEvent::PhoneLookupFinished { origin: stamp(), phone, result }).is_ok());
        take_events(cx);
    };
    let page = |cx: &VisualTestContext| view.read_with(cx, |view, _| (view.page(), view.selected().map(str::to_owned)));

    press_on("Xem trang cá nhân của Hoà", cx);
    assert_eq!(lookup(&mut commands), [(stamp(), "0900000000".to_owned())]);
    assert!(shows("Đang tìm…", cx));
    answer(Err("Không tìm thấy tài khoản".into()), cx);
    assert!(shows("Tìm lại", cx) && !shows("Nhắn tin", cx));
    assert!(shell.read_with(cx, |shell, _| shell.phone_dialog().is_none()), "the card tells it, no dialog");

    press_on("Tìm lại", cx);
    assert_eq!(lookup(&mut commands).len(), 1);
    // The user went on to another conversation, where nothing may jump into view.
    view.update(cx, |view, cx| view.open_by_id("102", cx));
    take_events(cx);
    answer(Ok(hoa()), cx);
    assert_eq!(page(cx), (Page::Messages, Some("Bình".to_owned())));

    view.update(cx, |view, cx| view.open_by_id("101", cx));
    take_events(cx);
    assert!(shows("Nhắn tin", cx) && shows("Kết bạn", cx), "the answer was kept");
    press_on("Xem trang cá nhân của Hoà", cx);
    assert!(lookup(&mut commands).is_empty());
    assert!(page(cx).0 == Page::Feed);
}

#[gpui::test]
fn a_number_found_for_a_contact_card_opens_what_was_pressed(cx: &mut TestAppContext) {
    let mut commands = worker();
    let (shell, events, cx) = open_shell(AppSettings::default(), cx);
    let view = workspace(&shell, cx);
    arrive_in(&events, cx, an(vec![contact("2001", "Hoà", Some("0900000000"), None)]));
    press_on("Xem trang cá nhân của Hoà", cx);
    feed_permits(&mut commands);
    let phone = "0900000000".to_owned();
    assert!(events.send(GuiEvent::PhoneLookupFinished { origin: stamp(), phone, result: Ok(hoa()) }).is_ok());
    take_events(cx);
    assert!(view.read_with(cx, |view, _| view.page() == Page::Feed));
    assert_eq!(feed_permits(&mut commands).1, ["777"]);
    assert!(shell.read_with(cx, |shell, _| shell.phone_dialog().is_none()));
}
