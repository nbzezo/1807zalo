//! The windows behind the "+" of the message box, the account's own windows and the people who
//! could become friends, on GPUI's test platform. The people are made up, and nothing is asked of a
//! server: the worker is the receiving end of a channel.
#![cfg(feature = "gpui-tests")]

#[path = "support/gpui_app.rs"]
mod gpui_app;

use std::sync::Arc;

use gpui::{point, px, Entity, Modifiers, MouseButton, TestAppContext};
use gpui_app::{incoming, open, worker, App, UIN};
use zalo_rust::account_manager::{account_epoch, AccountStamp};
use zalo_rust::app_core::events::GuiEvent;
use zalo_rust::app_core::model::friendship::FriendStep;
use zalo_rust::app_core::model::stored_list::{Account, StoredList};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::bank_card::BankCard;
use zalo_rust::chat::{ChatMessage, FriendshipStatus, Thread};
use zalo_rust::friend_suggestions::{Acquaintance, Acquaintances};
use zalo_rust::gpui_ui::views::contact_dialog::ContactDialog;
use zalo_rust::gpui_ui::views::own_code::OwnCodeWindow;
use zalo_rust::gpui_ui::views::own_profile::OwnProfileWindow;
use zalo_rust::gpui_ui::views::poll_dialog::PollDialog;
use zalo_rust::gpui_ui::views::chat_tools::ToolAsk;
use zalo_rust::gpui_ui::views::workspace::Workspace;
use zalo_rust::linked_devices::LinkedDevices;
use zalo_rust::message_model::{DeliveryState, MessageKind};
use zalo_rust::own_profile::OwnDetails;
use zalo_rust::poll::{PollDetail, PollOption};
use zalo_rust::shared_reminder::{extract_due, SharedReminder};
use zalo_rust::ui_core::navigation::Page;
use zalo_rust::ui_core::overlay::Overlay;
use zalo_rust::ui_core::settings_search::SettingsTab;
use zalo_rust::zalo_tools::{Place, ToolDone, ToolJob, Trouble};

const PLUS: &str = "Thêm vào trò chuyện";

fn stamp() -> AccountStamp {
    AccountStamp::new(UIN, account_epoch())
}

fn workspace(app: &App) -> Entity<Workspace> {
    app.cx.read(|cx| app.shell.read(cx).workspace().cloned()).expect("signed in")
}

fn on_page<R>(app: &mut App, act: impl FnOnce(&mut Workspace, &mut gpui::Context<Workspace>) -> R) -> R {
    let view = workspace(app);
    let given = app.cx.update(|_, cx| view.update(cx, act));
    app.settle();
    given
}

/// A friend and a group; the conversation `id` is open and holds `messages`.
fn start<'a>(id: &str, messages: Vec<ChatMessage>, cx: &'a mut TestAppContext) -> App<'a> {
    let commands = worker();
    let mut app = open(commands, AppSettings::default(), vec![incoming("1001")], cx);
    let mut friend = Thread { id: "101".into(), name: "An".into(), messages: vec![incoming("1001")], ..Thread::default() };
    friend.presentation.is_friend = Some(true);
    let group = Thread { id: "201".into(), name: "Nhóm Kỹ thuật".into(), is_group: true, messages: vec![incoming("2001")], ..Thread::default() };
    let mut threads = vec![friend, group];
    if let Some(thread) = threads.iter_mut().find(|thread| thread.id == id && !messages.is_empty()) {
        thread.messages = messages;
    }
    let account = Account { uin: UIN.into(), name: "Người dùng thử".into(), ..Account::default() };
    let list = StoredList { account, epoch: account_epoch(), threads, labels: Some(Default::default()), ..Default::default() };
    app.tell(GuiEvent::StoredListLoaded(Box::new(list)));
    on_page(&mut app, |view, cx| view.open_by_id(id, cx));
    app.settle();
    app
}

/// The jobs handed to the worker since the last look, with their tickets.
fn jobs(app: &mut App) -> Vec<(u64, ToolJob)> {
    app.sent(|command| match command {
        WorkerCmd::Tool { ticket, job, .. } => Some((ticket, job)),
        _ => None,
    })
}

fn job(app: &mut App, is_it: impl Fn(&ToolJob) -> bool) -> (u64, ToolJob) {
    let all = jobs(app);
    all.iter().find(|(_, job)| is_it(job)).cloned().unwrap_or_else(|| panic!("not among {all:?}"))
}

fn answer(app: &mut App, ticket: u64, result: Result<ToolDone, Trouble>) {
    app.tell(GuiEvent::ToolDone { origin: stamp(), ticket, result });
}

fn is_open(app: &App, overlay: Overlay) -> bool {
    app.cx.read(|cx| app.shell.read(cx).top_overlay() == Some(overlay))
}

#[gpui::test]
fn the_plus_offers_polls_only_in_a_group(cx: &mut TestAppContext) {
    let mut app = start("101", Vec::new(), cx);
    app.press(PLUS);
    assert!(!app.shows("Bình chọn") && app.shows("Danh thiếp") && app.shows("Nhắc hẹn chung") && app.shows("Số tài khoản"));
    app.key("escape");
    on_page(&mut app, |view, cx| view.open_by_id("201", cx));
    app.press(PLUS);
    assert!(app.shows("Bình chọn"));
    app.press("Bình chọn");
    assert!(is_open(&app, Overlay::ChatTool));
}

#[gpui::test]
fn a_poll_is_made_and_an_unsure_one_is_not_made_twice(cx: &mut TestAppContext) {
    let mut app = start("201", Vec::new(), cx);
    app.press(PLUS);
    app.press("Bình chọn");
    app.type_text("Ăn trưa ở đâu?");
    app.press("Tạo bình chọn");
    assert!(jobs(&mut app).iter().all(|(_, job)| !matches!(job, ToolJob::CreatePoll { .. })), "no answers to pick yet");
    app.press("Phương án 1");
    app.type_text("Quán A");
    app.press("Phương án 2");
    app.type_text("Quán B");
    app.press("Tạo bình chọn");
    let (ticket, made) = job(&mut app, |job| matches!(job, ToolJob::CreatePoll { .. }));
    let ToolJob::CreatePoll { place, poll } = made else { unreachable!() };
    assert_eq!(place, Place { id: "201".into(), is_group: true });
    assert_eq!((poll.question.as_str(), poll.options), ("Ăn trưa ở đâu?", vec!["Quán A".to_owned(), "Quán B".to_owned()]));
    app.press("Đang tạo…");
    assert!(jobs(&mut app).is_empty(), "one press, one poll");

    let unsure = Trouble { text: "Chưa rõ".into(), is_unsure: true, is_refused: false };
    answer(&mut app, ticket, Err(unsure));
    let dialog = app.cx.read(|cx| app.shell.read(cx).about_message::<PollDialog>());
    assert!(dialog.is_some(), "what was typed stays");
    app.press("Tạo bình chọn");
    let (ticket, _) = job(&mut app, |job| matches!(job, ToolJob::CreatePoll { .. }));
    answer(&mut app, ticket, Ok(ToolDone::Done));
    assert!(!is_open(&app, Overlay::ChatTool));
    assert_eq!(app.toasts().len(), 1);
}

#[gpui::test]
fn an_answer_for_another_account_is_dropped(cx: &mut TestAppContext) {
    let mut app = start("201", Vec::new(), cx);
    on_page(&mut app, |view, cx| view.ask_with_tool(ToolAsk::Profile, cx));
    let (ticket, _) = job(&mut app, |job| matches!(job, ToolJob::ReadProfile));
    let own = OwnDetails { name: "Người khác".into(), ..OwnDetails::default() };
    let origin = AccountStamp::new("1000000000002", account_epoch());
    app.tell(GuiEvent::ToolDone { origin, ticket, result: Ok(ToolDone::Profile(own)) });
    assert!(!app.shows("Tên Zalo"));
}

#[gpui::test]
fn the_creator_of_a_poll_can_end_it(cx: &mut TestAppContext) {
    let wire = serde_json::json!({ "original_type": "group.poll", "fields": {
        "content": { "action": "create", "params": { "pollId": 11, "question": "Ăn gì?" } } } });
    let event = ChatMessage {
        kind: MessageKind::System,
        wire_ref: serde_json::from_value(wire).expect("wire"),
        ..incoming("2002")
    };
    let mut app = start("201", vec![event], cx);
    let show = |app: &mut App, creator: &str, closed: bool| {
        let option = |id| PollOption { id, content: format!("Món {id}"), ..PollOption::default() };
        let options = vec![option(1), option(2)];
        let detail = PollDetail { poll_id: "11".into(), creator: creator.into(), closed, options, ..PollDetail::default() };
        app.tell(GuiEvent::PollDetailLoaded { origin: stamp(), poll_id: "11".into(), result: Ok(detail) });
    };
    const MORE: &str = "Thao tác với bình chọn";
    show(&mut app, "777", false);
    assert!(!app.shows(MORE), "somebody else made it");
    show(&mut app, UIN, true);
    assert!(!app.shows(MORE), "it is over");
    show(&mut app, UIN, false);
    app.press(MORE);
    app.press("Kết thúc bình chọn");
    assert!(jobs(&mut app).iter().all(|(_, job)| !matches!(job, ToolJob::EndPoll(_))), "the user is asked first");
    app.press("Kết thúc");
    let (ticket, ended) = job(&mut app, |job| matches!(job, ToolJob::EndPoll(_)));
    assert_eq!(ended, ToolJob::EndPoll("11".into()));
    answer(&mut app, ticket, Ok(ToolDone::Done));
    assert!(!is_open(&app, Overlay::ChatTool));
    let read_again = app.sent(|command| matches!(command, WorkerCmd::FetchPoll { .. }).then_some(()));
    assert_eq!(read_again.len(), 1, "the card shows that it is closed");
}

#[gpui::test]
fn a_contact_card_is_sent_and_can_be_sent_again(cx: &mut TestAppContext) {
    let mut app = start("201", Vec::new(), cx);
    app.press(PLUS);
    app.press("Danh thiếp");
    let dialog = app.cx.read(|cx| app.shell.read(cx).about_message::<ContactDialog>()).expect("open");
    app.press("An");
    app.press("Gửi danh thiếp");
    drop(dialog);
    let sent = app.sent(|command| match command {
        WorkerCmd::SendContact { client_id, to_id, is_group, person, .. } => Some((client_id, to_id, is_group, person)),
        _ => None,
    });
    assert_eq!(sent.len(), 1);
    let (_, to, is_group, person) = &sent[0];
    assert_eq!((to.as_str(), *is_group, person.id.as_str(), person.phone.as_deref()), ("201", true, "101", None));
    assert!(!is_open(&app, Overlay::ChatTool));
    let echo = |app: &mut App| {
        on_page(app, |view, _| {
            view.thread("201").and_then(|thread| thread.messages.last()).cloned().expect("echo")
        })
    };
    let shown = echo(&mut app);
    assert_eq!((shown.kind, shown.contact_uid.as_deref()), (MessageKind::Contact, Some("101")));
    assert_eq!(shown.delivery, DeliveryState::Pending);
}

#[gpui::test]
fn a_reminder_for_everyone_is_made_listed_and_taken_back(cx: &mut TestAppContext) {
    let mut app = start("201", Vec::new(), cx);
    app.press(PLUS);
    app.press("Nhắc hẹn chung");
    app.type_text("Họp giao ban");
    app.press("Sáng mai 08:00");
    app.press("Hằng tuần");
    app.press("Tạo nhắc hẹn");
    let (ticket, made) = job(&mut app, |job| matches!(job, ToolJob::CreateReminder { .. }));
    let ToolJob::CreateReminder { draft, .. } = made else { unreachable!() };
    assert_eq!(draft.title, "Họp giao ban");
    answer(&mut app, ticket, Ok(ToolDone::Done));
    assert!(!is_open(&app, Overlay::ChatTool));

    on_page(&mut app, |_, cx| {
        use zalo_rust::gpui_ui::views::message_ops::MessageAsk;
        use zalo_rust::gpui_ui::views::workspace::WorkspaceEvent;
        cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Reminders));
    });
    let (ticket, _) = job(&mut app, |job| matches!(job, ToolJob::ListReminders(_)));
    let reminder = SharedReminder { id: "77".into(), title: "Họp giao ban".into(), start_ms: draft.start_ms, repeat: draft.repeat, creator: UIN.into() };
    answer(&mut app, ticket, Ok(ToolDone::Reminders(vec![reminder])));
    app.press("Hủy");
    app.press("Hủy nhắc hẹn");
    let (_, dropped) = job(&mut app, |job| matches!(job, ToolJob::RemoveReminder { .. }));
    assert!(matches!(dropped, ToolJob::RemoveReminder { id, .. } if id == "77"));
}

fn due(at_ms: i64) -> GuiEvent {
    let data = serde_json::json!({ "groupId": "201", "params": { "title": "Họp giao ban" }, "startTime": at_ms, "remindType": 1 });
    let control = serde_json::json!({ "controls": [{ "content": { "act": "remind_topic", "data": data.to_string() } }] });
    GuiEvent::SharedRemindersDue { origin: stamp(), due: extract_due(&control) }
}

#[gpui::test]
fn a_due_reminder_shows_once_in_the_corner_and_opens_its_conversation(cx: &mut TestAppContext) {
    let mut app = start("101", Vec::new(), cx);
    app.tell(due(1_799_000_000_000));
    app.tell(due(1_799_000_000_000));
    on_page(&mut app, |view, _| {
        let popup = view.due_reminders().popup.as_ref().expect("shown");
        assert_eq!((popup.due.place.as_str(), popup.due.title.as_str()), ("Nhóm Kỹ thuật", "Họp giao ban"));
        assert!(view.reminder_window().is_some(), "in a window of its own");
    });
    on_page(&mut app, |view, cx| view.open_due(cx));
    on_page(&mut app, |view, _| {
        assert!(view.due_reminders().popup.is_none(), "told once, though it came twice");
        assert_eq!(view.selected(), Some("Nhóm Kỹ thuật"));
        assert!(view.reminder_window().is_none());
    });
}

#[gpui::test]
fn a_reminder_that_comes_while_the_app_is_locked_waits_for_the_user(cx: &mut TestAppContext) {
    let mut app = start("101", Vec::new(), cx);
    on_page(&mut app, |view, cx| view.set_notes_locked(true, cx));
    app.tell(due(1_799_000_000_000));
    on_page(&mut app, |view, _| assert!(view.reminder_window().is_none(), "nothing over the lock"));
    assert!(app.toasts().is_empty());
    on_page(&mut app, |view, cx| view.set_notes_locked(false, cx));
    app.tell(GuiEvent::NoteReminderTick { account: UIN.into(), epoch: account_epoch() });
    on_page(&mut app, |view, _| assert!(view.reminder_window().is_some()));
}

#[gpui::test]
fn an_account_is_saved_picked_and_sent(cx: &mut TestAppContext) {
    let mut app = start("101", Vec::new(), cx);
    app.press(PLUS);
    app.press("Số tài khoản");
    let (ticket, _) = job(&mut app, |job| matches!(job, ToolJob::ListAccounts));
    let card = BankCard { bin: "970436".into(), number: "0123456789".into(), holder: "NGUYEN VAN AN".into() };
    answer(&mut app, ticket, Ok(ToolDone::Accounts(vec![card.clone()])));
    app.press("Gửi số tài khoản");
    let (ticket, sent) = job(&mut app, |job| matches!(job, ToolJob::SendAccount { .. }));
    assert_eq!(sent, ToolJob::SendAccount { place: Place { id: "101".into(), is_group: false }, card });
    answer(&mut app, ticket, Ok(ToolDone::Done));
    assert!(!is_open(&app, Overlay::ChatTool));
}

fn acquaintance(id: &str, name: &str) -> Acquaintance {
    Acquaintance { id: id.into(), name: name.into(), ..Acquaintance::default() }
}

#[gpui::test]
fn requests_are_answered_and_suggestions_asked_or_hidden(cx: &mut TestAppContext) {
    let mut app = start("101", Vec::new(), cx);
    on_page(&mut app, |view, cx| view.open_page(Page::Contacts, cx));
    app.press("Lời mời và gợi ý");
    let (ticket, _) = job(&mut app, |job| matches!(job, ToolJob::ListAcquaintances));
    let found = Acquaintances {
        invites: vec![acquaintance("5", "Hoàng Vy")],
        suggestions: vec![acquaintance("6", "Minh"), acquaintance("7", "Đức")],
    };
    answer(&mut app, ticket, Ok(ToolDone::Acquaintances(found)));
    let listed = |app: &mut App| on_page(app, |view, _| view.listed_people().to_vec());
    assert_eq!(listed(&mut app), ["5", "6", "7"]);

    app.press("Đồng ý");
    let accepted = app.sent(|command| match command {
        WorkerCmd::AcceptFriend { user_id, .. } => Some(user_id),
        _ => None,
    });
    assert_eq!(accepted, ["5"]);
    let status = FriendshipStatus::Friend;
    app.tell(GuiEvent::FriendStatusChecked { origin: stamp(), user_id: "5".into(), status, online: None, is_oa: false });
    assert_eq!(listed(&mut app), ["6", "7"]);

    app.press("Ẩn gợi ý Minh");
    assert_eq!(listed(&mut app), ["7"]);
    app.press("Hiện lại");
    assert_eq!(listed(&mut app), ["6", "7"]);
    on_page(&mut app, |view, cx| view.step_to("6", FriendStep::Ask, cx));
    on_page(&mut app, |view, cx| view.step_to("6", FriendStep::Ask, cx));
    let asked = app.sent(|command| match command {
        WorkerCmd::AddFriend { user_id, .. } => Some(user_id),
        _ => None,
    });
    assert_eq!(asked, ["6"], "asked once");
    app.tell(GuiEvent::FriendStepFailed { origin: stamp(), user_id: "6".into() });
    on_page(&mut app, |view, cx| view.step_to("6", FriendStep::Ask, cx));
    assert_eq!(app.sent(|command| matches!(command, WorkerCmd::AddFriend { .. }).then_some(())).len(), 1, "it can be tried again");
}

#[gpui::test]
fn a_change_of_the_profile_stays_when_it_could_not_be_saved(cx: &mut TestAppContext) {
    let mut app = start("101", Vec::new(), cx);
    on_page(&mut app, |view, cx| view.ask_with_tool(ToolAsk::Profile, cx));
    let (ticket, _) = job(&mut app, |job| matches!(job, ToolJob::ReadProfile));
    let own = OwnDetails { name: "Nguyễn An".into(), bio: "Xin chào".into(), ..OwnDetails::default() };
    answer(&mut app, ticket, Ok(ToolDone::Profile(own.clone())));
    app.press("Lưu thay đổi");
    assert!(jobs(&mut app).is_empty(), "nothing was changed");
    app.press("Giới thiệu");
    app.type_text("!");
    app.press("Lưu thay đổi");
    let (ticket, saved) = job(&mut app, |job| matches!(job, ToolJob::SaveProfile { .. }));
    let ToolJob::SaveProfile { before, now } = saved else { unreachable!() };
    assert_eq!((before.bio.as_str(), now.name.as_str()), ("Xin chào", "Nguyễn An"));
    assert!(now.bio.contains('!'), "{}", now.bio);
    answer(&mut app, ticket, Err(Trouble::certain("Mất mạng")));
    let window = app.cx.read(|cx| app.shell.read(cx).about_message::<OwnProfileWindow>()).expect("still open");
    assert!(app.cx.read(|cx| window.read(cx).form().is_some_and(|form| form.now.bio == now.bio)));
    app.press("Lưu thay đổi");
    let (ticket, _) = job(&mut app, |job| matches!(job, ToolJob::SaveProfile { .. }));
    answer(&mut app, ticket, Ok(ToolDone::Profile(now)));
    assert!(!is_open(&app, Overlay::OwnProfile), "nothing is left to do in it");
}

#[gpui::test]
fn a_new_picture_is_cut_to_what_is_in_the_circle(cx: &mut TestAppContext) {
    let mut app = start("101", Vec::new(), cx);
    on_page(&mut app, |view, cx| view.ask_with_tool(ToolAsk::Profile, cx));
    let (ticket, _) = job(&mut app, |job| matches!(job, ToolJob::ReadProfile));
    let own = OwnDetails { name: "Nguyễn Văn An".into(), ..OwnDetails::default() };
    answer(&mut app, ticket, Ok(ToolDone::Profile(own)));
    app.press("Đổi ảnh đại diện");
    let (ticket, _) = job(&mut app, |job| matches!(job, ToolJob::ListPictures));
    answer(&mut app, ticket, Ok(ToolDone::Pictures(Vec::new())));
    // Red at the left, green in the middle and blue at the right, three times as wide as high.
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("ba-mau.png");
    let color = |x: u32| [[220, 20, 20], [20, 200, 20], [20, 20, 220]][(x / 200) as usize];
    image::RgbImage::from_fn(600, 200, |x, _| image::Rgb(color(x))).save(&file).expect("png");
    let window = app.cx.read(|cx| app.shell.read(cx).about_message::<OwnProfileWindow>()).expect("open");
    window.update(app.cx, |window, cx| window.take_file(file, cx));
    app.settle();
    // Pull the picture to the right as far as it goes: its left end is in the circle then.
    let middle = app.cx.update(|window, _| window.viewport_size()).map(|side| side / 2.0);
    let (from, to) = (point(middle.width, middle.height - px(70.0)), point(middle.width + px(900.0), middle.height));
    app.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    app.cx.simulate_mouse_move(from + point(px(8.0), px(0.0)), MouseButton::Left, Modifiers::none());
    app.cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    app.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    app.press("Dùng ảnh này");
    let (ticket, sent) = job(&mut app, |job| matches!(job, ToolJob::SendPicture(_)));
    let ToolJob::SendPicture(jpeg) = sent else { unreachable!() };
    let cut = image::load_from_memory_with_format(&jpeg, image::ImageFormat::Jpeg).expect("a JPEG").into_rgb8();
    assert_eq!(cut.dimensions(), (640, 640));
    for (x, y) in [(20, 20), (320, 320), (620, 620)] {
        let [red, green, blue] = cut.get_pixel(x, y).0;
        assert!(red > 180 && green < 80 && blue < 80, "({x}, {y}) is {red} {green} {blue}");
    }
    answer(&mut app, ticket, Err(Trouble::certain("Zalo không nhận ảnh này.")));
    assert!(app.cx.read(|cx| window.read(cx).changes_picture()), "the picture is still there to try again");
    app.press("Dùng ảnh này");
    let (ticket, _) = job(&mut app, |job| matches!(job, ToolJob::SendPicture(_)));
    answer(&mut app, ticket, Ok(ToolDone::Done));
    assert!(!app.cx.read(|cx| window.read(cx).changes_picture()));
}

#[gpui::test]
fn the_code_of_the_account_waits_in_the_message_box(cx: &mut TestAppContext) {
    let mut app = start("101", Vec::new(), cx);
    on_page(&mut app, |view, cx| view.ask_with_tool(ToolAsk::OwnCode, cx));
    let (ticket, _) = job(&mut app, |job| matches!(job, ToolJob::ReadQr));
    let mut png = Vec::new();
    let picture = image::DynamicImage::ImageRgb8(image::RgbImage::new(40, 40));
    picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).expect("png");
    answer(&mut app, ticket, Ok(ToolDone::Qr(Arc::new(png))));
    let window = app.cx.read(|cx| app.shell.read(cx).about_message::<OwnCodeWindow>()).expect("open");
    assert!(app.cx.read(|cx| window.read(cx).has_code()));
    app.press("Gửi vào trò chuyện");
    assert!(!is_open(&app, Overlay::OwnCode));
    let sent = app.sent(|command| matches!(command, WorkerCmd::SendAttachments { .. }).then_some(()));
    assert!(sent.is_empty(), "the user sends it, or not");
}

#[gpui::test]
fn the_settings_list_the_devices(cx: &mut TestAppContext) {
    let mut app = start("101", Vec::new(), cx);
    app.settings(SettingsTab::Account);
    let (ticket, _) = job(&mut app, |job| matches!(job, ToolJob::ListDevices));
    answer(&mut app, ticket, Err(Trouble::certain("Mất mạng")));
    assert!(app.shows("Thử lại"));
    app.press("Thử lại");
    let (ticket, _) = job(&mut app, |job| matches!(job, ToolJob::ListDevices));
    answer(&mut app, ticket, Ok(ToolDone::Devices(LinkedDevices { has_phone: true, others: Vec::new() })));
    assert!(!app.shows("Thử lại") && app.shows("Làm mới"));
}
