//! What both frontends share about backups, chat files on Drive and new releases
//! (`app_core::model::{backup_page, drive_files, updates}`): states and texts, without a window, a
//! worker or a network.

use std::sync::mpsc;

use zalo_rust::app_core::drive_files::DriveFilesEvent;
use zalo_rust::app_core::events::{GuiTx, LocalBackupDone, UpdateCheckResult};
use zalo_rust::app_core::model::backup_page::{
    welcome_lines, After, BackupPage, Job, StateButton, StateCard, Step, Task, Tone, Welcome,
};
use zalo_rust::app_core::model::downloads::Told;
use zalo_rust::app_core::model::drive_files::{setup_question, DriveFiles, FileLineAction, News, OpenThread, Reporter};
use zalo_rust::app_core::model::updates::{Updates, VERSION};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::UiWaker;
use zalo_rust::auto_backup::{AutoBackupView, BackupCopy, BackupSource, Destination, Period};
use zalo_rust::drive_backup::RECONNECT;
use zalo_rust::drive_store::{self, FileStore, Rule};
use zalo_rust::local_backup::{RestoreSummary, PHASE_MESSAGES};

/// Not a real account, so nothing is read or written for it.
const UIN: &str = "";
const NOW: i64 = 1_767_225_600;
const WRONG: &str = "Sai mật khẩu hoặc tệp sao lưu bị hỏng";

fn view() -> AutoBackupView {
    AutoBackupView { enabled: true, last_success: NOW, ..Default::default() }
}

fn on_drive() -> AutoBackupView {
    AutoBackupView { destination: Destination::Drive, drive_email: Some("an@example.com".into()), ..view() }
}

fn copy(own: bool) -> BackupCopy {
    BackupCopy { source: BackupSource::Drive("ban-1".into()), created_at: NOW, bytes: 1, own }
}

fn restored(settings: bool, paused_rules: usize) -> RestoreSummary {
    RestoreSummary {
        created_at: NOW,
        messages: 1200,
        threads: 3,
        drive_files: 4,
        files_added: 0,
        parked_schedules: 0,
        paused_rules,
        contacts: 0,
        settings,
    }
}

#[test]
fn the_card_tells_the_state_and_offers_the_way_forward() {
    let card = |view: &AutoBackupView| {
        let card = StateCard::of(view, NOW);
        (card.title, card.tone, card.button)
    };
    let backup = StateButton::Backup("Sao lưu ngay");
    let off = AutoBackupView { enabled: false, ..view() };
    assert_eq!(card(&off), ("Dữ liệu chưa được sao lưu", Tone::Warning, StateButton::SetUp));
    assert_eq!(card(&view()), ("Dữ liệu đang được bảo vệ", Tone::Good, backup));
    let manual = AutoBackupView { period: Period::Manual, ..view() };
    assert_eq!(card(&manual), ("Đã có bản sao lưu", Tone::Good, backup));
    let none = AutoBackupView { last_success: 0, ..view() };
    assert_eq!(card(&none), ("Chưa có bản sao lưu", Tone::Warning, backup));
    let failed = AutoBackupView { last_error: "Không đủ chỗ.".into(), ..view() };
    assert_eq!(card(&failed).2, StateButton::Backup("Thử lại"));
    assert!(StateCard::of(&failed, NOW).detail.starts_with("Không đủ chỗ. Bản gần nhất:"));
    let lost = AutoBackupView { drive_email: None, ..on_drive() };
    assert_eq!(card(&lost), ("Google Drive cần kết nối lại", Tone::Warning, StateButton::Reconnect));
    assert_eq!(card(&on_drive()).1, Tone::Good);
}

#[test]
fn the_card_leads_to_the_room_on_drive_only_while_drive_is_connected() {
    let shows = |view: &AutoBackupView| StateCard::of(view, NOW).shows_storage(view);
    assert!(shows(&on_drive()));
    assert!(shows(&AutoBackupView { last_error: "Google Drive đã đầy".into(), ..on_drive() }), "room is what it needs");
    assert!(!shows(&view()), "backups go to a folder");
    assert!(!shows(&AutoBackupView { drive_email: None, ..on_drive() }), "to be connected again");
    assert!(!shows(&AutoBackupView { last_error: RECONNECT.into(), ..on_drive() }), "refused by Google");
    assert!(!shows(&AutoBackupView { enabled: false, ..on_drive() }));
}

#[test]
fn a_password_is_long_enough_and_written_down() {
    let mut page = BackupPage::default();
    page.password = "ngắn".to_owned().into();
    assert_eq!(page.password_lacks(), "Mật khẩu còn thiếu 6 ký tự.");
    assert!(page.use_password(UIN, false).is_none());
    page.password = "một câu dễ nhớ".to_owned().into();
    assert!(page.password_lacks().starts_with("Hãy ghi lại mật khẩu"));
    assert!(page.use_password(UIN, false).is_none());
    page.noted = true;
    let job = page.use_password(UIN, false).expect("ready");
    assert_eq!(job.task, Task::Backup);
    assert!(page.password.is_empty() && !page.noted, "nothing of it stays on the page");
}

#[test]
fn a_password_that_cannot_be_saved_starts_no_backup() {
    let mut page = BackupPage::default();
    page.password = "một câu dễ nhớ".to_owned().into();
    page.noted = true;
    assert!(page.use_password(UIN, true).is_none(), "the old password would be used without a word");
    assert!(page.failed && page.status.starts_with("Chưa lưu được thay đổi"));
}

#[test]
fn a_wrong_password_asks_for_the_same_copy_again() {
    let mut page = BackupPage::default();
    page.ask_restore(&copy(true));
    assert!(page.start_restore().is_none(), "no password yet");
    let choice = page.restore.clone();
    page.restore_password = "sai".to_owned().into();
    let job = page.start_restore().expect("a task");
    page.started(job.task, job.status, true);
    assert!(page.restore.is_none() && page.restore_password.is_empty());
    assert!(page.finish(UIN, Err(WRONG.into())).is_empty());
    assert_eq!(page.restore, choice);
    page.restore_password = "đúng".to_owned().into();
    let job = page.start_restore().expect("a task");
    page.started(job.task, job.status, true);
    let after = page.finish(UIN, Err("Không đủ chỗ".into()));
    assert!(matches!(after.as_slice(), [After::Failed(why)] if why == "Không đủ chỗ"));
    assert!(page.restore.is_none(), "another password would not help");
}

#[test]
fn a_failed_list_is_not_asked_for_again_by_itself() {
    let mut page = BackupPage::default();
    let job = Job::list(Destination::Drive);
    page.started(job.task, job.status, true);
    assert!(page.finish(UIN, Err("Mất mạng".into())).is_empty(), "told in place");
    assert!(page.copies_asked && page.failed);
    assert_eq!(page.no_copies(true), Some("Chưa tải được danh sách."));
}

#[test]
fn the_offer_goes_back_to_the_choice_after_a_failure() {
    let mut page = BackupPage::default();
    page.offer_restore();
    let after = page.finish(UIN, Ok(LocalBackupDone::DriveConnected));
    assert!(matches!(after.as_slice(), [After::Start(job)] if job.task == Task::List));
    page.finish(UIN, Ok(LocalBackupDone::Listed(vec![copy(true), copy(false)])));
    page.pick_copy(1);
    page.restore_password = "sai".to_owned().into();
    let job = page.welcome_restore().expect("a task");
    page.started(job.task, job.status, true);
    page.welcome_started(true);
    page.offer_restore();
    assert_eq!(page.welcome, Some(Welcome::Working), "a second offer does not cover the running restore");
    page.status = PHASE_MESSAGES.to_owned();
    assert_eq!(page.restore_steps(false).map(|(_, at)| at), Some(2));
    page.finish(UIN, Err(WRONG.into()));
    assert_eq!(page.welcome, Some(Welcome::Choose { file: None, picked: 1 }));

    page.restore_password = "đúng".to_owned().into();
    let job = page.welcome_restore().expect("a task");
    page.started(job.task, job.status, true);
    page.welcome_started(true);
    page.finish(UIN, Ok(LocalBackupDone::Staged(restored(false, 2))));
    let lines: Vec<_> = page.restored(UIN).into_iter().map(|line| (line.1, line.2)).collect();
    assert_eq!(lines[0].1, "1.200 tin nhắn, 3 cuộc trò chuyện");
    assert_eq!(lines.iter().filter(|line| line.0 == Tone::Warning).count(), 2, "{lines:?}");
    assert!(!welcome_lines(false).1.iter().any(|line| line.2.contains("Drive")));
}

#[test]
fn the_place_step_leads_on_only_while_it_is_open() {
    let mut page = BackupPage::default();
    page.choose_place(false);
    let after = page.finish(UIN, Ok(LocalBackupDone::FolderPicked("kho".into())));
    assert!(after.is_empty());
    assert_eq!((page.step, page.folder.clone()), (Step::Password, Some("kho".into())));
    page.choose_place(true);
    let after = page.finish(UIN, Ok(LocalBackupDone::DriveConnected));
    assert!(matches!(after.as_slice(), [After::DriveConnected, After::Start(job)] if job.task == Task::List));
    assert_eq!(page.step, Step::Found);
    page.open(Step::Home);
    let after = page.finish(UIN, Ok(LocalBackupDone::DriveConnected));
    assert!(matches!(after.as_slice(), [After::DriveConnected]), "only connected again");
}

fn reporter() -> (Reporter, mpsc::Receiver<zalo_rust::app_core::events::GuiEvent>) {
    let (tx, rx) = mpsc::channel();
    (Reporter::new(UIN, GuiTx::new(tx, UiWaker::new(|| {}))), rx)
}

#[test]
fn a_file_waits_until_the_store_can_be_turned_on() {
    let (reporter, _events) = reporter();
    let mut files = DriveFiles::default();
    let upload = || FileLineAction::Upload(vec!["2001".into()]);
    assert_eq!(files.act(upload(), false, &reporter), None);
    assert!(files.asks_setup());
    assert!(!files.setup_answered(false, &reporter) && !files.may_turn_on(&on_drive()), "put off");

    files.act(upload(), false, &reporter);
    assert!(files.setup_answered(true, &reporter));
    let without = AutoBackupView { last_success: 0, ..on_drive() };
    assert!(!files.may_turn_on(&view()) && !files.may_turn_on(&without), "its key needs a backup on Drive");
    assert!(files.may_turn_on(&on_drive()));
    assert!(!files.may_turn_on(&on_drive()), "once");
    assert_eq!(files.act(upload(), true, &reporter), Some("Tệp sẽ được lưu lên Google Drive"));
}

#[test]
fn leaving_an_account_keeps_the_tabs_of_the_next_one() {
    let (reporter, _events) = reporter();
    let none = std::collections::HashSet::new();
    let (mut old, mut next) = (DriveFiles::default(), DriveFiles::default());
    let files = drive_store::ThreadFiles::default();
    next.came(DriveFilesEvent::Thread { thread_id: "101".into(), files }, true, &reporter);
    let is_waiting = |files: &DriveFiles| {
        let thread = OpenThread { id: "101", is_group: false, version: 0 };
        let section = files.section(&FileStore::default(), thread).expect("read");
        section.summary.starts_with("Đang chờ danh sách hội thoại.")
    };
    let section = next.section(&FileStore::default(), OpenThread { id: "101", is_group: false, version: 0 });
    let section = section.expect("read");
    assert_eq!((section.chosen(), section.button()), ((0, "Theo cài đặt chung"), None));
    assert!(section.summary.ends_with("Chưa có tệp nào trên Drive."), "{}", section.summary);
    old.publish_tabs("1000000000001", false, 0, &none);
    next.publish_tabs("1000000000002", false, 0, &none);
    drop(old);
    assert!(!is_waiting(&next), "the uploader would stand still");
    let last = DriveFiles::default();
    drop(last);
    assert!(!is_waiting(&next), "a screen that published nothing takes nothing away");
}

#[test]
fn the_question_about_the_store_says_what_else_happens() {
    let (text, yes) = setup_question(&view(), false);
    assert!(yes == "Thiết lập…" && text.contains("Cần kết nối Google Drive"));
    let mut view = on_drive();
    view.files.priority = Rule::Auto;
    let (text, yes) = setup_question(&view, true);
    assert!(yes == "Bật" && text.contains("mục Ưu tiên") && !text.contains("Cần kết nối"));
    view.files.priority = Rule::Ask;
    assert!(!setup_question(&view, true).0.contains("cũng được tự lưu"));
}

#[test]
fn a_problem_of_the_uploader_is_told_once() {
    let (reporter, _events) = reporter();
    let mut files = DriveFiles::default();
    let mut came = |error: Option<&str>| {
        let news = files.came(DriveFilesEvent::Changed(error.map(str::to_owned)), true, &reporter);
        news.into_iter().map(|news| matches!(news, News::Told(Told::Failed(_)))).collect::<Vec<_>>()
    };
    assert_eq!(came(Some("Drive đã đầy")), [true]);
    assert!(came(Some("Drive đã đầy")).is_empty());
    assert!(came(None).is_empty());
    assert_eq!(came(Some("Drive đã đầy")), [true]);
}

#[test]
fn a_store_of_another_machine_offers_its_newest_backup() {
    let mut page = BackupPage::default();
    page.finish(UIN, Ok(LocalBackupDone::Listed(vec![copy(true), copy(false)])));
    let mut store = FileStore::default();
    let refusal = store.enable("an@example.com", true, 0).unwrap_err().to_string();
    assert!(drive_store::is_refusal(&refusal));
    assert_eq!(page.other_machine(&refusal), Some(copy(false)));
    assert_eq!(page.other_machine("Không đủ chỗ"), None);
}

fn release(version: &str, has_update: bool) -> UpdateCheckResult {
    UpdateCheckResult {
        current_version: VERSION.into(),
        latest_version: version.into(),
        has_update,
        release_title: String::new(),
        release_notes: "- Mới".into(),
        html_url: "https://example.com".into(),
        download_url: Some("https://example.com/tep".into()),
        asset_name: Some("tep".into()),
        asset_size: 4 * 1024 * 1024,
        expected_sha256: None,
        published_at: String::new(),
    }
}

#[test]
fn a_release_is_announced_once_and_its_notes_are_kept() {
    let (mut updates, mut settings) = (Updates::default(), AppSettings::default());
    let told = updates.checked(Ok(release("99.0.0", true)), true, &mut settings);
    assert!(told.announce && told.store_settings && updates.open && updates.waits);
    updates.open = false;
    assert_eq!(updates.checked(Ok(release("99.0.0", true)), true, &mut settings), Default::default());
    assert!(!updates.open);
    let told = updates.checked(Ok(release("99.0.0", true)), false, &mut settings);
    assert!(told.text.is_some() && updates.open && !updates.waits, "asked for");
    updates.skip(&mut settings);
    assert_eq!(serde_json::to_value(&settings).unwrap()["skipped_update_version"], "99.0.0");
    assert_eq!(updates.banner(&settings), None);
    assert!(updates.pill().is_some());

    assert!(Updates::current_notes(&settings).is_none(), "of another version");
    updates.checked(Ok(release(VERSION, false)), true, &mut settings);
    assert!(updates.pill().is_none());
    assert_eq!(Updates::current_notes(&settings).map(|(_, new)| new), Some(true));
    let mut kept = serde_json::to_value(&settings).unwrap();
    kept["viewed_release_versions"] = serde_json::json!([VERSION]);
    let settings: AppSettings = serde_json::from_value(kept).unwrap();
    assert_eq!(Updates::current_notes(&settings).map(|(_, new)| new), Some(false));
}

#[test]
fn a_download_that_cannot_start_is_told_and_can_be_tried_again() {
    let (mut updates, mut settings) = (Updates::default(), AppSettings::default());
    updates.checked(Ok(release("99.0.0", true)), true, &mut settings);
    assert!(updates.has_file() && !updates.can_install(), "the window wants a checksum");
    updates.install(&mut settings);
    assert!(!updates.downloading, "there is no worker here");
    assert_eq!(updates.failure(), Some("Chưa gửi được yêu cầu cập nhật. Hãy thử lại."));

    updates.download_progress(1024 * 1024, 4 * 1024 * 1024);
    assert_eq!(updates.pill(), Some(("Đang cập nhật 25%".to_owned(), true)));
    assert_eq!(updates.download(), Some((0.25, "Đang tải gói cập nhật: 1.0 / 4.0 MB (25%)".to_owned())));
    assert_eq!(updates.failure(), None);
    updates.download_status(false, "Lỗi mạng");
    assert!(updates.download().is_none() && updates.failure() == Some("Lỗi mạng"));
}
