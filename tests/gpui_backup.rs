//! Backups, their restore and chat files on Drive in the GPUI frontend. The worker is only the
//! receiving end of a channel: nothing is uploaded, and no browser opens.
#![cfg(feature = "gpui-tests")]

#[path = "support/gpui_app.rs"]
mod gpui_app;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, AppContext, Entity, Modifiers, TestAppContext};
use gpui_app::{incoming, open, worker, App, IS_EXPIRED, UIN};
use zalo_rust::account_manager::{accounts_dir, set_active_uin};
use zalo_rust::app_core::drive_files::DriveFilesEvent;
use zalo_rust::app_core::events::{BackupOperation, GuiEvent, LocalBackupDone};
use zalo_rust::app_core::google_copies::GoogleEvent;
use zalo_rust::app_core::model::backup_page::{Step, Welcome};
use zalo_rust::app_core::model::drive_files::FileLineAction;
use zalo_rust::app_core::model::google_copies::{Document, GoogleAsk};
use zalo_rust::app_core::model::videos::Transfer;
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::auto_backup::{self, AutoBackup, BackupCopy, BackupSource, Destination, Period};
use zalo_rust::chat::ChatMessage;
use zalo_rust::drive_backup::Grant;
use zalo_rust::drive_store;
use zalo_rust::google_copy::{self, GoogleCopy};
use zalo_rust::gpui_ui::bridge::event_channel;
use zalo_rust::gpui_ui::files::Files;
use zalo_rust::gpui_ui::views::workspace::Workspace;
use zalo_rust::local_backup::{BackupSummary, RestoreSummary};
use zalo_rust::login::unix_now;
use zalo_rust::message_model::MessageKind;
use zalo_rust::store::{db_path_for_account, MessageStore, StoredMessage};
use zalo_rust::ui_core::settings_search::SettingsTab;

const OTHER: &str = "1000000000002";
const PASSWORD: &str = "mot cau de nho";
const WRONG: &str = "Sai mật khẩu hoặc tệp sao lưu bị hỏng";
const EMAIL: &str = "an@example.com";

type Operation = Arc<BackupOperation>;

/// A task the page handed to the worker, without its password.
#[derive(Debug, PartialEq)]
enum Asked {
    Enable(Period, Destination, Option<PathBuf>),
    Run { quiet: bool },
    List(Destination),
    Folder,
    File,
    Restore { source: BackupSource, set_up: bool },
    KeepFiles,
}

fn task(command: WorkerCmd) -> Option<(Asked, String, Operation)> {
    let (asked, password, operation) = match command {
        WorkerCmd::EnableAutoBackup { password, period, destination, folder, operation } => {
            (Asked::Enable(period, destination, folder), password.to_string(), operation)
        }
        WorkerCmd::RunAutoBackup { quiet, operation } => (Asked::Run { quiet }, String::new(), operation),
        WorkerCmd::ListBackups { destination, operation } => (Asked::List(destination), String::new(), operation),
        WorkerCmd::PickBackupFolder { operation } => (Asked::Folder, String::new(), operation),
        WorkerCmd::PickBackupFile { operation } => (Asked::File, String::new(), operation),
        WorkerCmd::RestoreBackup { source, password, set_up, operation } => {
            (Asked::Restore { source, set_up }, password.to_string(), operation)
        }
        WorkerCmd::KeepFiles { operation, .. } => (Asked::KeepFiles, String::new(), operation),
        _ => return None,
    };
    Some((asked, password, operation))
}

fn start(cx: &mut TestAppContext) -> App<'_> {
    open(worker(), AppSettings::default(), vec![incoming("1001")], cx)
}

/// The same with backups already going to a folder.
fn set_up(cx: &mut TestAppContext) -> App<'_> {
    let commands = worker();
    save(|config| {
        config.enabled = true;
        config.folder = Some("kho".into());
        config.password = PASSWORD.to_owned().into();
        config.last_success = unix_now();
    });
    open(commands, AppSettings::default(), vec![incoming("1001")], cx)
}

fn save(change: impl FnOnce(&mut AutoBackup)) {
    auto_backup::update(&accounts_dir(), UIN, change).unwrap();
}

fn saved() -> AutoBackup {
    auto_backup::load(&accounts_dir(), UIN).unwrap()
}

/// The only task asked for since the last call.
fn only(app: &mut App) -> (Asked, String, Operation) {
    let mut tasks = app.sent(task);
    assert_eq!(tasks.len(), 1, "{:?}", tasks.iter().map(|task| &task.0).collect::<Vec<_>>());
    tasks.remove(0)
}

fn finish(app: &mut App, operation: &Operation, result: Result<LocalBackupDone, &str>) {
    let result = result.map_err(str::to_owned);
    app.tell(GuiEvent::LocalBackupFinished { operation: operation.clone(), result });
}

fn copy(own: bool) -> BackupCopy {
    BackupCopy { source: BackupSource::File("ban.1807backup".into()), created_at: 1_767_225_600, bytes: 2048, own }
}

fn restored() -> RestoreSummary {
    RestoreSummary {
        created_at: 1_767_225_600,
        messages: 1200,
        threads: 3,
        drive_files: 0,
        files_added: 2,
        parked_schedules: 0,
        paused_rules: 0,
        contacts: 5,
        settings: true,
    }
}

fn workspace(app: &App) -> Entity<Workspace> {
    app.cx.read(|cx| app.shell.read(cx).workspace().cloned()).expect("signed in")
}

/// Let the store answer what it was asked.
fn answer_store(app: &mut App) {
    for _ in 0..4 {
        app.settle();
        assert!(zalo_rust::store_jobs::shared().flush(std::time::Duration::from_secs(20)));
    }
    app.settle();
}

fn step(app: &App) -> Step {
    app.cx.read(|cx| app.shell.read(cx).workspace().unwrap().read(cx).backup().step)
}

fn status(app: &App) -> (bool, String) {
    app.cx.read(|cx| {
        let page = app.shell.read(cx).workspace().unwrap().read(cx).backup();
        (page.failed, page.status.clone())
    })
}

fn is_busy(app: &App) -> bool {
    app.cx.read(|cx| app.shell.read(cx).workspace().unwrap().read(cx).is_backing_up())
}

#[gpui::test]
fn a_backup_is_set_up_in_two_steps(cx: &mut TestAppContext) {
    let mut app = start(cx);
    app.settings(SettingsTab::Backup);
    app.press("Thiết lập sao lưu");
    assert_eq!(step(&app), Step::Place);
    if app.shows("Thư mục trên máy hoặc ổ USB") {
        app.press("Thư mục trên máy hoặc ổ USB");
    }
    app.press("Chọn thư mục…");
    app.press("Chọn thư mục…");
    let (asked, _, operation) = only(&mut app);
    assert_eq!(asked, Asked::Folder, "one dialog at a time");
    finish(&mut app, &operation, Ok(LocalBackupDone::FolderPicked("kho".into())));
    assert_eq!(step(&app), Step::Password);

    app.press("Mật khẩu cho bản sao lưu");
    app.type_text("ngan");
    app.press("Tôi đã ghi lại mật khẩu");
    app.press("Bật và sao lưu ngay");
    assert!(app.sent(task).is_empty(), "a short password turns nothing on");
    app.press("Mật khẩu cho bản sao lưu");
    app.type_text(" nhung du dai");
    app.press("Hằng tuần");
    app.press("Bật và sao lưu ngay");
    let (asked, password, operation) = only(&mut app);
    assert_eq!(asked, Asked::Enable(Period::Weekly, Destination::Folder, Some("kho".into())));
    assert_eq!(password, "ngan nhung du dai");
    assert!(app.cx.read(|cx| app.shell.read(cx).workspace().unwrap().read(cx).backup().password.is_empty()));

    save(|config| config.enabled = true);
    let done = BackupSummary { path: "kho/ban".into(), bytes: 2048, messages: 7 };
    finish(&mut app, &operation, Ok(LocalBackupDone::Created(done)));
    assert_eq!(app.toasts(), ["Đã sao lưu 7 tin nhắn (2.0 KB)"]);
    assert_eq!(only(&mut app).0, Asked::List(Destination::Folder), "the new copy is listed");
}

#[gpui::test]
fn a_wrong_password_is_asked_for_again_and_a_restore_waits_for_the_next_start(cx: &mut TestAppContext) {
    let mut app = set_up(cx);
    app.settings(SettingsTab::Backup);
    let (_, _, listed) = only(&mut app);
    finish(&mut app, &listed, Ok(LocalBackupDone::Listed(vec![copy(true)])));
    app.press("Khôi phục…");
    app.press("Khôi phục");
    assert!(app.sent(task).is_empty(), "no password yet");
    app.press("Mật khẩu sao lưu");
    app.type_text("sai mat khau");
    app.key("enter");
    let (asked, password, operation) = only(&mut app);
    assert_eq!(asked, Asked::Restore { source: copy(true).source, set_up: false });
    assert_eq!(password, "sai mat khau");
    let left = |app: &App| app.cx.read(|cx| workspace(app).read(cx).backup().restore_password.is_empty());
    assert!(left(&app), "the field does not bring it back");
    finish(&mut app, &operation, Err(WRONG));
    assert_eq!(status(&app), (true, WRONG.to_owned()));

    app.press("Mật khẩu sao lưu");
    app.type_text(PASSWORD);
    app.press("Khôi phục");
    let (_, password, operation) = only(&mut app);
    assert_eq!(password, PASSWORD, "the wrong one is gone");
    finish(&mut app, &operation, Ok(LocalBackupDone::Staged(restored())));
    assert!(app.shows("Mở lại ngay") && app.shows("Hủy khôi phục"));
    app.press("Hủy khôi phục");
    assert!(!app.shows("Mở lại ngay") && app.shows("Sao lưu ngay"));
}

#[gpui::test]
fn esc_leaves_the_question_and_forgets_what_was_typed(cx: &mut TestAppContext) {
    let mut app = set_up(cx);
    app.settings(SettingsTab::Backup);
    let (_, _, listed) = only(&mut app);
    finish(&mut app, &listed, Ok(LocalBackupDone::Listed(vec![copy(true)])));
    app.press("Khôi phục…");
    app.press("Mật khẩu sao lưu");
    app.type_text(PASSWORD);
    app.key("escape");
    let left = app.cx.read(|cx| {
        let page = app.shell.read(cx).workspace().unwrap().read(cx).backup();
        page.restore.is_none() && page.restore_password.is_empty()
    });
    assert!(left && app.shows("Khôi phục…"), "the settings stay open");
}

#[gpui::test]
fn the_timer_backs_up_only_the_account_on_screen(cx: &mut TestAppContext) {
    let mut app = set_up(cx);
    app.tell(GuiEvent::AutoBackupDue(OTHER.into()));
    assert!(app.sent(task).is_empty());
    app.tell(GuiEvent::AutoBackupDue(UIN.into()));
    app.tell(GuiEvent::AutoBackupDue(UIN.into()));
    let (asked, _, operation) = only(&mut app);
    assert_eq!(asked, Asked::Run { quiet: true }, "one at a time");
    app.tell(GuiEvent::LocalBackupProgress { operation: operation.clone(), phase: "Đang mã hóa…".into() });
    assert_eq!(status(&app).1, "Đang mã hóa…");
    let failed = LocalBackupDone::AutoFailed { error: "Không đủ chỗ".into(), first: true };
    finish(&mut app, &operation, Ok(failed));
    assert_eq!(app.toasts(), ["Tự động sao lưu chưa chạy được: Không đủ chỗ"]);
    assert!(!is_busy(&app));
}

#[gpui::test]
fn a_task_of_another_time_or_account_changes_nothing(cx: &mut TestAppContext) {
    let mut app = set_up(cx);
    app.settings(SettingsTab::Backup);
    let (_, _, old) = only(&mut app);
    finish(&mut app, &old, Ok(LocalBackupDone::Listed(Vec::new())));
    app.press("Sao lưu ngay");
    let (_, _, running) = only(&mut app);
    finish(&mut app, &old, Ok(LocalBackupDone::Staged(restored())));
    assert!(is_busy(&app) && !app.shows("Mở lại ngay"), "an old answer ends nothing");
    app.press("Dừng");
    assert!(running.is_cancelled() && is_busy(&app));
    app.tell(GuiEvent::LocalBackupProgress { operation: running.clone(), phase: "Đang tải".into() });
    assert_eq!(status(&app).1, "Đang dừng…");
    set_active_uin(OTHER);
    finish(&mut app, &running, Ok(LocalBackupDone::Staged(restored())));
    set_active_uin(UIN);
    assert!(is_busy(&app), "nothing is taken over while another account is active");
    assert!(app.sent(task).is_empty());
}

#[gpui::test]
fn leaving_the_account_stops_its_task(cx: &mut TestAppContext) {
    let mut app = set_up(cx);
    app.tell(GuiEvent::AutoBackupDue(UIN.into()));
    let (_, _, operation) = only(&mut app);
    app.tell(GuiEvent::LoggedOut);
    assert!(app.cx.read(|cx| app.shell.read(cx).workspace().is_none()));
    assert!(operation.is_cancelled());
    finish(&mut app, &operation, Ok(LocalBackupDone::Staged(restored())));
    assert!(app.cx.read(|cx| app.shell.read(cx).workspace().is_none()));
}

#[gpui::test]
fn settings_of_the_backup_are_changed_in_place(cx: &mut TestAppContext) {
    let mut app = set_up(cx);
    app.settings(SettingsTab::Backup);
    let (_, _, listed) = only(&mut app);
    finish(&mut app, &listed, Err("Không đọc được thư mục"));
    assert!(app.toasts().is_empty(), "told in place");
    app.press("Hằng tháng");
    assert_eq!(saved().period, Period::Monthly);
    app.press("Đổi…");
    app.press("Mật khẩu cho bản sao lưu");
    app.type_text("mat khau moi day");
    app.press("Tôi đã ghi lại mật khẩu");
    app.press("Lưu mật khẩu mới");
    assert_eq!(saved().password.as_str(), "mat khau moi day");
    let (asked, _, operation) = only(&mut app);
    assert_eq!(asked, Asked::Run { quiet: false }, "a copy with the new password");
    finish(&mut app, &operation, Err("Không đủ chỗ"));
    app.sent(task);
    app.press("Thay đổi…");
    app.press("Tắt sao lưu trên máy này");
    assert!(!saved().enabled && saved().password.is_empty());
}

#[gpui::test]
fn the_first_login_offers_a_restore(cx: &mut TestAppContext) {
    let mut app = start(cx);
    let welcome = |app: &App| app.cx.read(|cx| app.shell.read(cx).welcome().is_some());
    app.tell(GuiEvent::OfferRestore { uin: OTHER.into() });
    assert!(!welcome(&app), "of another account");
    app.tell(GuiEvent::OfferRestore { uin: UIN.into() });
    assert!(welcome(&app));
    app.key("escape");
    assert!(welcome(&app), "it is answered with a button");

    app.press("Khôi phục từ tệp…");
    let (asked, _, operation) = only(&mut app);
    assert_eq!(asked, Asked::File);
    finish(&mut app, &operation, Ok(LocalBackupDone::FilePicked("ban.1807backup".into())));
    app.press("Khôi phục");
    assert!(app.sent(task).is_empty(), "no password yet");
    let view = workspace(&app);
    let type_password = |app: &mut App, text: &str| {
        app.press("Mật khẩu sao lưu");
        app.type_text(text);
    };
    type_password(&mut app, "sai mat khau");
    app.press("Khôi phục");
    let (asked, password, operation) = only(&mut app);
    assert_eq!(asked, Asked::Restore { source: copy(true).source, set_up: true });
    assert_eq!(password, "sai mat khau");
    let is_working = |app: &App| app.cx.read(|cx| view.read(cx).backup().welcome == Some(Welcome::Working));
    assert!(is_working(&app));
    finish(&mut app, &operation, Err(WRONG));
    assert_eq!(status(&app), (true, WRONG.to_owned()));
    type_password(&mut app, PASSWORD);
    app.key("enter");
    let (_, password, operation) = only(&mut app);
    assert_eq!(password, PASSWORD);
    assert!(app.cx.read(|cx| view.read(cx).backup().restore_password.is_empty()), "used once");
    finish(&mut app, &operation, Ok(LocalBackupDone::Staged(restored())));
    assert!(app.shows("Mở lại ứng dụng") && !app.shows("Bắt đầu mới"));
}

#[gpui::test]
fn starting_empty_closes_the_offer(cx: &mut TestAppContext) {
    let mut app = start(cx);
    app.tell(GuiEvent::OfferRestore { uin: UIN.into() });
    app.press("Bắt đầu mới");
    assert!(app.cx.read(|cx| app.shell.read(cx).welcome().is_none()));
    assert!(app.sent(task).is_empty());
}

/// A document in the conversation, on screen and in the store of messages.
fn document() -> ChatMessage {
    let mut db = MessageStore::open(&db_path_for_account(UIN)).unwrap();
    db.conn.execute_batch("DELETE FROM messages; DELETE FROM drive_items; DELETE FROM drive_threads").unwrap();
    let url = "https://file.zdn.vn/2001";
    let row = StoredMessage {
        msg_id: "2001".into(),
        thread_id: "101".into(),
        sender_id: "101".into(),
        sender_name: "An".into(),
        text: "Bang.xlsx".into(),
        msg_type: "chat.file".into(),
        ts: unix_now() * 1000,
        is_outgoing: false,
        raw_json: format!(r#"{{"link_url":"{url}"}}"#),
    };
    db.upsert_message(&row).unwrap();
    ChatMessage {
        kind: MessageKind::File,
        text: "[Tệp]".into(),
        link_title: Some("Bang.xlsx".into()),
        link_url: Some(url.into()),
        ..incoming("2001")
    }
}

fn keep_files(change: impl FnOnce(&mut drive_store::FileStore)) {
    save(|config| {
        config.enabled = true;
        config.destination = Destination::Drive;
        config.password = PASSWORD.to_owned().into();
        config.last_success = unix_now();
        config.drive = Some(Grant { refresh_token: "x".to_owned().into(), email: EMAIL.into() });
        config.files.enable(EMAIL, false, 0).unwrap();
        change(&mut config.files);
    });
}

fn state_of_file() -> drive_store::FileState {
    let db = MessageStore::open(&db_path_for_account(UIN)).unwrap();
    drive_store::thread_files(&db.conn, "101").unwrap().files.remove("2001").expect("known")
}

fn choice() -> Option<drive_store::Choice> {
    let db = MessageStore::open(&db_path_for_account(UIN)).unwrap();
    drive_store::choices(&db.conn).unwrap().remove("101")
}

#[gpui::test]
fn a_file_is_sent_to_drive_from_its_line(cx: &mut TestAppContext) {
    let commands = worker();
    keep_files(|files| files.priority = drive_store::Rule::Never);
    let message = document();
    let mut app = open(commands, AppSettings::default(), vec![message], cx);
    answer_store(&mut app);
    app.press("Lưu lên Drive");
    assert_eq!(app.toasts(), ["Tệp sẽ được lưu lên Google Drive"]);
    answer_store(&mut app);
    assert!(!app.shows("Lưu lên Drive"), "it waits for its turn");
    assert!(matches!(state_of_file(), drive_store::FileState::Waiting { .. }));
}

/// Every row of the list has a button, and each says its own name.
/// Open the panel with the details of the conversation in a high window.
fn open_info(app: &mut App) {
    app.cx.simulate_resize(size(px(1400.0), px(1500.0)));
    let view = workspace(app);
    app.cx.update(|_, cx| view.update(cx, |view, cx| view.show_info(true, cx)));
    answer_store(app);
    for _ in 0..40 {
        // The panel slides in.
        app.cx.executor().advance_clock(Duration::from_millis(16));
        app.cx.update(|window, cx| window.simulate_next_frame(cx));
    }
}

#[gpui::test]
fn only_the_file_under_the_pointer_tells_its_name(cx: &mut TestAppContext) {
    let commands = worker();
    keep_files(|files| files.priority = drive_store::Rule::Never);
    let first = document();
    let db = MessageStore::open(&db_path_for_account(UIN)).unwrap();
    db.conn
        .execute_batch(
            "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
             SELECT '2002', thread_id, sender_id, sender_name, 'Thu.docx', msg_type, ts, is_outgoing,
                    '{\"link_url\":\"https://file.zdn.vn/2002\"}' FROM messages WHERE msg_id = '2001'",
        )
        .unwrap();
    let other = ChatMessage {
        id: "2002".into(),
        link_title: Some("Thu.docx".into()),
        link_url: Some("https://file.zdn.vn/2002".into()),
        ..first.clone()
    };
    let mut app = open(commands, AppSettings::default(), vec![first, other], cx);
    open_info(&mut app);
    let place = app.cx.debug_bounds("Lưu Bang.xlsx lên Drive").expect("a button").center();
    app.cx.simulate_mouse_move(place, None, Modifiers::none());
    app.cx.executor().advance_clock(Duration::from_secs(1));
    app.settle();
    assert!(app.shows("Lưu Thu.docx lên Drive"));
    assert!(app.shows("hint: Lưu Bang.xlsx lên Drive"));
    assert!(!app.shows("hint: Lưu Thu.docx lên Drive"));
}

#[gpui::test]
fn the_info_panel_chooses_what_happens_to_files(cx: &mut TestAppContext) {
    let commands = worker();
    keep_files(|files| files.priority = drive_store::Rule::Never);
    let message = document();
    let mut app = open(commands, AppSettings::default(), vec![message], cx);
    open_info(&mut app);
    const CHOICE: &str = "Lưu tệp của hội thoại này: Theo cài đặt chung";
    assert!(!app.shows(CHOICE), "folded at first");
    app.press("Lưu tệp lên Drive");
    app.press(CHOICE);
    app.press("Luôn lưu");
    answer_store(&mut app);
    assert_eq!(choice(), Some(drive_store::Choice::Always));
}

#[gpui::test]
fn a_conversation_is_asked_about_once(cx: &mut TestAppContext) {
    let commands = worker();
    keep_files(|files| files.priority = drive_store::Rule::Ask);
    let message = document();
    let mut app = open(commands, AppSettings::default(), vec![message], cx);
    answer_store(&mut app);
    app.press("Không lưu");
    answer_store(&mut app);
    assert!(!app.shows("Luôn lưu"));
    assert_eq!(choice(), Some(drive_store::Choice::Never));
}

#[gpui::test]
fn the_store_is_offered_before_a_file_goes_up(cx: &mut TestAppContext) {
    let mut app = set_up(cx);
    let view = workspace(&app);
    let upload = |app: &mut App| {
        let action = FileLineAction::Upload(vec!["2001".into()]);
        app.cx.update(|_, cx| view.update(cx, |view, cx| view.act_on_files(action, cx)));
        app.settle();
    };
    upload(&mut app);
    assert!(app.shows("Thiết lập…"));
    app.key("escape");
    assert!(!app.shows("Thiết lập…"));
    upload(&mut app);
    app.press("Thiết lập…");
    assert_eq!(step(&app), Step::Place);
    let tab = app.cx.read(|cx| app.shell.read(cx).settings_window().map(|view| view.read(cx).tab()));
    assert_eq!(tab, Some(SettingsTab::Backup));
    assert!(app.sent(task).iter().all(|(asked, ..)| *asked != Asked::KeepFiles), "not before a backup is on Drive");
}

const OPEN: &str = "Mở bản có trên máy, chưa có thì lấy từ mạng";

/// Right-click the card of the document, above its first button.
fn open_menu(app: &mut App) {
    let button = app.cx.debug_bounds(OPEN).expect("the card is drawn");
    let at = gpui::point(button.right(), button.top() - gpui::px(8.0));
    app.cx.simulate_mouse_down(at, gpui::MouseButton::Right, gpui::Modifiers::none());
    app.cx.simulate_mouse_up(at, gpui::MouseButton::Right, gpui::Modifiers::none());
    app.settle();
}

#[gpui::test]
fn the_menu_of_a_message_sends_its_file_and_keeps_it_here(cx: &mut TestAppContext) {
    let commands = worker();
    keep_files(|files| files.priority = drive_store::Rule::Never);
    let message = document();
    let mut app = open(commands, AppSettings::default(), vec![message], cx);
    answer_store(&mut app);
    open_menu(&mut app);
    assert!(!app.shows("Tải về và luôn giữ trên máy"));
    app.press("Tải lên Drive ngay");
    assert_eq!(app.toasts(), ["Tệp sẽ được lưu lên Google Drive"]);

    let db = MessageStore::open(&db_path_for_account(UIN)).unwrap();
    db.conn.execute_batch("UPDATE drive_items SET state = 1, bytes = 10 WHERE msg_id = '2001'").unwrap();
    app.tell(GuiEvent::DriveFiles { uin: OTHER.into(), event: DriveFilesEvent::Changed(None) });
    answer_store(&mut app);
    app.tell(GuiEvent::DriveFiles { uin: UIN.into(), event: DriveFilesEvent::Changed(None) });
    answer_store(&mut app);
    open_menu(&mut app);
    assert!(!app.shows("Tải lên Drive ngay") && app.shows("Tải về và luôn giữ trên máy"));
    app.key("escape");
    app.press(OPEN);
    // The file is looked for on this machine by a thread, which needs its own time.
    let mut opened = Vec::new();
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while opened.is_empty() && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
        app.cx.executor().advance_clock(Duration::from_millis(100));
        app.settle();
        opened = app.sent(|command| match command {
            WorkerCmd::OpenStoredFile { msg_id, .. } => Some(msg_id),
            _ => None,
        });
    }
    assert_eq!(opened, ["2001"], "the copy on Drive, as the link of Zalo ends");
}

#[gpui::test]
fn the_card_changes_what_the_store_does(cx: &mut TestAppContext) {
    let commands = worker();
    keep_files(|_| {});
    let message = document();
    let mut app = open(commands, AppSettings::default(), vec![message], cx);
    app.settings(SettingsTab::Backup);
    answer_store(&mut app);
    let (_, _, listed) = only(&mut app);
    finish(&mut app, &listed, Ok(LocalBackupDone::Listed(Vec::new())));
    assert_eq!(saved().files.keep, drive_store::Keep::Month);
    let scroll = gpui::ScrollEvent {
        position: gpui::point(gpui::px(780.0), gpui::px(500.0)),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.0), gpui::px(-4000.0))),
        ..Default::default()
    };
    app.cx.simulate_event(scroll);
    app.settle();
    app.press("Không xóa");
    app.press("Video");
    let files = saved().files;
    assert_eq!(files.keep, drive_store::Keep::Forever);
    assert!(!files.videos && files.photos && files.has_key(), "the rest stays");
}

const MANAGE: &str = "Quản lý dung lượng…";

#[gpui::test]
fn the_state_card_leads_to_the_room_on_drive(cx: &mut TestAppContext) {
    let commands = worker();
    keep_files(|_| {});
    let mut app = open(commands, AppSettings::default(), vec![document()], cx);
    app.settings(SettingsTab::Backup);
    answer_store(&mut app);
    let (_, _, listed) = only(&mut app);
    finish(&mut app, &listed, Ok(LocalBackupDone::Listed(Vec::new())));
    assert!(app.shows(MANAGE) && app.shows("Tải lên ngay"));
    app.press("Sao lưu ngay");
    assert!(!app.shows(MANAGE), "a backup runs");
    let (_, _, run) = only(&mut app);
    finish(&mut app, &run, Err("Không đủ chỗ"));
    app.press(MANAGE);
    let tab = |app: &App| app.cx.read(|cx| app.shell.read(cx).settings_window().unwrap().read(cx).tab());
    assert_eq!(tab(&app), SettingsTab::DataStorage);
    assert!(!app.shows("Dọn dẹp") && !app.shows("Mở trang Sao lưu"), "the place for Drive is open");
    app.press("Trên máy này");
    assert!(app.shows("Dọn dẹp") && app.shows("Thay đổi vị trí"));
    app.settings(SettingsTab::Backup);
    app.settings(SettingsTab::DataStorage);
    assert!(app.shows("Dọn dẹp"), "the page starts with this machine");
}

#[gpui::test]
fn without_drive_the_page_about_room_leads_to_the_backup(cx: &mut TestAppContext) {
    let mut app = set_up(cx);
    app.settings(SettingsTab::Backup);
    assert!(app.shows("Sao lưu ngay") && !app.shows(MANAGE), "backups go to a folder");
    app.settings(SettingsTab::DataStorage);
    app.press("Google Drive");
    app.press("Mở trang Sao lưu");
    assert!(app.shows("Sao lưu ngay"));
}

#[gpui::test]
fn locking_forgets_the_typed_password(cx: &mut TestAppContext) {
    let mut app = start(cx);
    app.tell(GuiEvent::OfferRestore { uin: UIN.into() });
    app.press("Khôi phục từ tệp…");
    let (_, _, operation) = only(&mut app);
    finish(&mut app, &operation, Ok(LocalBackupDone::FilePicked("ban.1807backup".into())));
    app.press("Mật khẩu sao lưu");
    app.type_text(PASSWORD);
    let view = workspace(&app);
    app.cx.update(|_, cx| view.update(cx, |view, cx| view.lock(cx)));
    app.settle();
    assert!(app.cx.read(|cx| view.read(cx).backup().restore_password.is_empty()));
    app.press("Khôi phục");
    assert!(app.sent(task).is_empty());
}

#[gpui::test]
fn nothing_runs_for_an_account_whose_login_ended(cx: &mut TestAppContext) {
    let commands = worker();
    keep_files(|_| {});
    let message = document();
    IS_EXPIRED.set(true);
    let mut app = open(commands, AppSettings::default(), vec![message], cx);
    let shell = app.shell.clone();
    app.cx.update(|window, cx| shell.update(cx, |shell, cx| shell.show_history(window, cx)));
    answer_store(&mut app);
    assert!(app.cx.read(|cx| shell.read(cx).workspace().unwrap().read(cx).is_stored_only()));
    app.tell(GuiEvent::AutoBackupDue(UIN.into()));
    app.settings(SettingsTab::Backup);
    assert!(app.sent(task).is_empty());
    assert!(!app.shows("Lưu lên Drive") && !app.shows("Sao lưu ngay"));
}

#[gpui::test]
fn a_locked_card_answers_no_key(cx: &mut TestAppContext) {
    let mut app = set_up(cx);
    app.settings(SettingsTab::Backup);
    let (_, _, listed) = only(&mut app);
    finish(&mut app, &listed, Ok(LocalBackupDone::Listed(Vec::new())));
    app.press("Sao lưu ngay");
    only(&mut app);
    let before = saved();
    for _ in 0..40 {
        app.key("tab");
        app.key("space");
    }
    assert_eq!((saved().period, saved().include_media), (before.period, before.include_media));
}

#[gpui::test]
fn a_saved_file_is_looked_for_again(cx: &mut TestAppContext) {
    let _commands = worker();
    cx.executor().allow_parking();
    let (events, source) = event_channel();
    let settings = cx.new(|_| AppSettings::default());
    let files = cx.new(|_| Files::new(settings).telling(events));
    let news = || {
        let mut news = Vec::new();
        source.drain(std::time::Duration::from_secs(5), |event| {
            if let GuiEvent::DriveFiles { uin, event: DriveFilesEvent::Local } = event {
                news.push(uin);
            }
        });
        news
    };
    let url = "https://file.zdn.vn/2001".to_owned();
    let mut saved = |result| {
        let event = GuiEvent::MediaSaved { url: url.clone(), result };
        files.update(cx, |files, cx| files.came(event, |_, _| true, cx));
        assert!(zalo_rust::store_jobs::shared().flush(std::time::Duration::from_secs(20)));
    };
    saved(Err("Hết chỗ".into()));
    assert!(news().is_empty());
    saved(Ok(("Bang.xlsx".into(), "Bang.xlsx".into())));
    assert_eq!(news(), [UIN], "its line says that it is here only after it is read again");
}

#[gpui::test]
fn the_store_is_turned_on_after_another_import_ends(cx: &mut TestAppContext) {
    let commands = worker();
    keep_files(|files| files.enabled = false);
    let mut app = open(commands, AppSettings::default(), vec![incoming("1001")], cx);
    let view = workspace(&app);
    app.cx.update(|_, cx| view.update(cx, |view, cx| view.pick_backup(cx)));
    let mut picks = app.sent(|command| match command {
        WorkerCmd::PickDesktopBackup { operation } => Some(operation),
        _ => None,
    });
    let action = FileLineAction::Upload(vec!["2001".into()]);
    app.cx.update(|_, cx| view.update(cx, |view, cx| view.act_on_files(action, cx)));
    app.settle();
    app.press("Bật");
    assert!(app.sent(task).is_empty(), "one task at a time");
    app.tell(GuiEvent::BackupFileSelected { operation: picks.remove(0), path: None });
    assert_eq!(only(&mut app).0, Asked::KeepFiles);
}

const CHOOSE: &str = "Chọn cách mở";
const WITH_GOOGLE: &str = "Mở bằng Google Sheets";

fn google_copy(id: &str) -> GoogleCopy {
    GoogleCopy {
        file_id: id.into(),
        link: format!("https://docs.google.com/spreadsheets/d/{id}/edit"),
        account: EMAIL.into(),
    }
}

/// The document with a Google account connected.
fn with_google<'a>(settings: AppSettings, cx: &'a mut TestAppContext) -> App<'a> {
    let commands = worker();
    keep_files(|files| files.priority = drive_store::Rule::Never);
    let message = document();
    let mut app = open(commands, settings, vec![message], cx);
    answer_store(&mut app);
    app
}

/// The documents that went to the worker since the last call.
fn sent_to_google(app: &mut App) -> Vec<(String, Arc<Transfer>)> {
    app.sent(|command| match command {
        WorkerCmd::OpenWithGoogle { msg, transfer, .. } => Some((msg.id.clone(), transfer)),
        _ => None,
    })
}

fn tell_google(app: &mut App, event: GoogleEvent) {
    app.tell(GuiEvent::DriveFiles { uin: UIN.into(), event: DriveFilesEvent::Google(event) });
    answer_store(app);
}

fn asks(app: &App) -> bool {
    let view = workspace(app);
    app.cx.read(|cx| view.read(cx).asks_about_google())
}

fn unasked() -> bool {
    std::fs::read_to_string("app_settings.json").is_ok_and(|saved| saved.contains(r#""google_docs_unasked": true"#))
}

#[gpui::test]
fn a_document_opens_with_google_from_the_arrow(cx: &mut TestAppContext) {
    let mut app = with_google(AppSettings::default(), cx);
    app.press(CHOOSE);
    app.press("Mở bằng ứng dụng trên máy");
    assert!(!app.shows(WITH_GOOGLE), "the menu closes");
    assert!(!asks(&app) && sent_to_google(&mut app).is_empty());

    app.press(CHOOSE);
    app.press(WITH_GOOGLE);
    assert!(asks(&app) && sent_to_google(&mut app).is_empty(), "nothing goes up before the answer");
    app.press("Hủy");
    assert!(!asks(&app) && sent_to_google(&mut app).is_empty() && !unasked());

    app.press(CHOOSE);
    app.press(WITH_GOOGLE);
    app.press("Tải lên và mở");
    let (id, transfer) = sent_to_google(&mut app).remove(0);
    assert_eq!(id, "2001");
    assert!(app.shows("Dừng") && !unasked());
    // A second click while it goes up does nothing.
    app.press(CHOOSE);
    app.press(WITH_GOOGLE);
    assert!(!asks(&app) && sent_to_google(&mut app).is_empty());
    app.key("escape");

    tell_google(&mut app, GoogleEvent::Opened { msg_id: id, transfer, result: Ok(google_copy("a")) });
    assert!(!app.shows("Dừng"));
    app.press("Mở lại");
    assert!(!asks(&app), "the copy is there already");
    assert_eq!(sent_to_google(&mut app).len(), 1);
}

#[gpui::test]
fn the_question_about_google_is_asked_until_told_otherwise(cx: &mut TestAppContext) {
    let mut app = with_google(AppSettings::default(), cx);
    app.press(CHOOSE);
    app.press(WITH_GOOGLE);
    app.press("Không hỏi lại");
    app.press("Hủy");
    assert!(!unasked(), "only a yes counts");
    app.press(CHOOSE);
    app.press(WITH_GOOGLE);
    app.press("Không hỏi lại");
    app.press("Tải lên và mở");
    let (msg_id, transfer) = sent_to_google(&mut app).remove(0);
    assert!(unasked());
    app.press("Dừng");
    assert!(transfer.stopped().load(std::sync::atomic::Ordering::SeqCst) && !app.shows("Dừng"));
    let result = Err(zalo_rust::local_backup::CANCELLED.to_owned());
    tell_google(&mut app, GoogleEvent::Opened { msg_id, transfer, result });
    assert!(!app.shows("Thử lại"), "the user stopped it");
    app.press(CHOOSE);
    app.press(WITH_GOOGLE);
    assert!(!asks(&app));
    assert_eq!(sent_to_google(&mut app).len(), 1);
}

#[gpui::test]
fn a_document_that_did_not_open_is_tried_again(cx: &mut TestAppContext) {
    let mut app = with_google(serde_json::from_str(r#"{ "google_docs_unasked": true }"#).unwrap(), cx);
    app.press(CHOOSE);
    app.press(WITH_GOOGLE);
    let (msg_id, transfer) = sent_to_google(&mut app).remove(0);
    let result = Err("Không kết nối được Google Drive".to_owned());
    tell_google(&mut app, GoogleEvent::Opened { msg_id: msg_id.clone(), transfer, result });
    app.press("Thử lại");
    let (_, transfer) = sent_to_google(&mut app).remove(0);
    assert!(app.shows("Dừng"));

    // The user is signed out of Google.
    let result = Err(zalo_rust::drive_backup::RECONNECT.to_owned());
    tell_google(&mut app, GoogleEvent::Opened { msg_id, transfer, result });
    app.press("Kết nối lại");
    let operation = connecting(&mut app);
    finish(&mut app, &operation, Ok(LocalBackupDone::DriveConnected));
    assert_eq!(sent_to_google(&mut app).len(), 1, "it goes on by itself");
}

/// The task of signing in to Google.
fn connecting(app: &mut App) -> Operation {
    let mut asked = app.sent(|command| match command {
        WorkerCmd::ConnectDrive { operation, .. } => Some(operation),
        _ => None,
    });
    assert_eq!(asked.len(), 1);
    asked.remove(0)
}

#[gpui::test]
fn a_document_waits_for_the_google_account(cx: &mut TestAppContext) {
    let commands = worker();
    let message = document();
    let mut app = open(commands, AppSettings::default(), vec![message, incoming("2002")], cx);
    answer_store(&mut app);
    let ask = |app: &mut App| {
        let document = Document { msg_id: "2001".into(), file_name: "Bang.xlsx".into() };
        let view = workspace(app);
        app.cx.update(|_, cx| view.update(cx, |view, cx| view.google_asked(GoogleAsk::Open(document), cx)));
        app.settle();
    };
    ask(&mut app);
    app.press("Để sau");
    assert!(!asks(&app));

    ask(&mut app);
    app.press("Kết nối");
    let operation = connecting(&mut app);
    finish(&mut app, &operation, Err("Chưa cho phép"));
    assert!(!asks(&app) && sent_to_google(&mut app).is_empty(), "nothing goes on without an account");

    ask(&mut app);
    app.press("Kết nối");
    let operation = connecting(&mut app);
    save(|config| config.drive = Some(Grant { refresh_token: "x".to_owned().into(), email: EMAIL.into() }));
    finish(&mut app, &operation, Ok(LocalBackupDone::DriveConnected));
    assert!(asks(&app) && sent_to_google(&mut app).is_empty(), "it still says what goes up");
    app.press("Tải lên và mở");
    assert_eq!(sent_to_google(&mut app)[0].0, "2001");
}

#[gpui::test]
fn copies_are_known_after_a_restart_and_removed_from_the_card(cx: &mut TestAppContext) {
    let commands = worker();
    keep_files(|files| files.priority = drive_store::Rule::Never);
    let message = document();
    let db = MessageStore::open(&db_path_for_account(UIN)).unwrap();
    google_copy::remember(&db.conn, "2001", &google_copy("a")).unwrap();
    // Another Google account is connected by now, so nothing is asked of Google.
    save(|config| {
        config.drive = Some(Grant { refresh_token: "x".to_owned().into(), email: "binh@example.com".into() });
    });
    let mut app = open(commands, AppSettings::default(), vec![message], cx);
    answer_store(&mut app);
    assert!(app.shows("Mở lại"));
    tell_google(&mut app, GoogleEvent::Removed { msg_id: "2001".into(), result: Err("mất mạng".into()) });
    assert!(app.shows("Xóa khỏi Drive"), "it is still there");
    tell_google(&mut app, GoogleEvent::Removed { msg_id: "2001".into(), result: Ok(()) });
    assert!(!app.shows("Xóa khỏi Drive"));
    assert_eq!(app.toasts().len(), 2);
    google_copy::forget(&db.conn, "2001", "a").unwrap();
}

#[gpui::test]
fn no_arrow_without_google_or_for_other_files(cx: &mut TestAppContext) {
    let commands = worker();
    let message = document();
    let mut app = open(commands, AppSettings::default(), vec![message], cx);
    answer_store(&mut app);
    assert!(app.shows(OPEN) && !app.shows(CHOOSE), "this build has no keys of Google");
    drop(app);
}

#[gpui::test]
fn a_program_has_no_arrow(cx: &mut TestAppContext) {
    let commands = worker();
    keep_files(|files| files.priority = drive_store::Rule::Never);
    let message = ChatMessage { link_title: Some("cai-dat.zip".into()), ..document() };
    let mut app = open(commands, AppSettings::default(), vec![message], cx);
    answer_store(&mut app);
    assert!(app.shows(OPEN) && !app.shows(CHOOSE));
}
