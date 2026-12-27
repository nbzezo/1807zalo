//! What the settings do about the lock of the app, the PIN of hidden conversations and messages
//! brought over from elsewhere. No UI, no network; files go to a temporary folder.

use std::path::Path;
use std::sync::OnceLock;

use zalo_rust::app_core::model::hidden_pin::{self, PinTask, TypedPins};
use zalo_rust::app_core::model::imports;
use zalo_rust::app_core::model::lock::{LockForm, LockModel, LockTask};
use zalo_rust::app_core::model::phone_sync::{
    chats_finished, server_history, step_lines, sync_mark, PhoneSync, SyncTone,
};
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_lock::{AppLockConfig, PasscodeMode};
use zalo_rust::backup::BackupImportSummary;
use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::history_import::HistoryImportOutcome;
use zalo_rust::history_sync::{PhoneSyncProtocol, PhoneSyncReport};
use zalo_rust::store::ImportReport;
use zalo_rust::sync_state::{SyncFailureReason, SyncProgressSnapshot, SyncSessionStep};
use zeroize::Zeroizing;

/// The lock is stored in the current folder.
fn in_temporary_folder() {
    static DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_current_dir(dir.path()).unwrap();
        dir
    });
}

fn typed(text: &str) -> Zeroizing<String> {
    Zeroizing::new(text.to_owned())
}

#[test]
fn a_passcode_is_set_changed_and_taken_away() {
    in_temporary_folder();
    let mut lock = LockModel::new(AppLockConfig::default(), false, false, 0);
    let options = AppLockConfig { idle_timeout_secs: 60, lock_on_sleep: false, ..AppLockConfig::default() };

    let mut form = LockForm::new(LockTask::Enable, PasscodeMode::Pin4);
    assert!(form.missing(&lock.config).is_some());
    (form.new, form.confirm) = (typed("1357"), typed("1358"));
    assert_eq!(form.submit(&mut lock, &options, 0), Err(Some(1)), "the second field is wrong");
    assert!(form.error.is_some() && !lock.config.enabled);
    form.confirm = typed("1357");
    assert_eq!(form.missing(&lock.config), None);
    assert!(form.submit(&mut lock, &options, 0).is_ok());
    assert!(lock.config.enabled && !lock.config.lock_on_sleep);
    assert_eq!(lock.config.idle_timeout_secs, 60);
    let stored = std::fs::read_to_string("app_lock.json").unwrap();
    assert!(!stored.contains("1357"), "only a digest is stored");

    let mut form = LockForm::new(LockTask::Change, PasscodeMode::Pin4);
    (form.current, form.new, form.confirm) = (typed("9999"), typed("2468"), typed("2468"));
    assert_eq!(form.submit(&mut lock, &options, 1), Err(Some(0)));
    assert!(form.current.is_empty(), "a wrong passcode is typed again");
    assert_eq!(form.new.as_str(), "2468");
    form.current = typed("1357");
    assert!(form.submit(&mut lock, &options, 2).is_ok());

    let mut form = LockForm::new(LockTask::Disable, PasscodeMode::Pin4);
    form.current = typed("1357");
    assert_eq!(form.submit(&mut lock, &options, 3), Err(Some(0)), "the old passcode is gone");
    form.current = typed("2468");
    assert!(form.submit(&mut lock, &options, 4).is_ok());
    assert!(!lock.config.enabled);
}

#[test]
fn another_kind_of_passcode_starts_over() {
    let mut form = LockForm::new(LockTask::Change, PasscodeMode::Pin4);
    (form.current, form.new, form.confirm) = (typed("1357"), typed("2468"), typed("2468"));
    form.error = Some("Sai".into());
    form.set_mode(PasscodeMode::Custom);
    assert!(form.new.is_empty() && form.confirm.is_empty() && form.error.is_none());
    assert_eq!(form.current.as_str(), "1357");
}

#[test]
fn the_pin_of_hidden_conversations_is_managed() {
    let mut settings = AppSettings::default();
    let pins = |current: &str, new: &str, confirm: &str| TypedPins {
        current: typed(current),
        new: typed(new),
        confirm: typed(confirm),
    };
    let differs = hidden_pin::apply(PinTask::Set, &pins("", "1357", "1358"), &mut settings);
    assert_eq!(differs, Err("Mã PIN xác nhận không khớp".to_owned()));
    assert!(hidden_pin::apply(PinTask::Set, &pins("", "135", "135"), &mut settings).is_err());
    assert!(!settings.hidden_chat_pin_enabled);
    assert!(hidden_pin::apply(PinTask::Set, &pins("", "1357", "1357"), &mut settings).is_ok());
    assert!(settings.hidden_chat_pin_enabled && hidden_pin::is_right("1357", &settings));

    let wrong = Err("Mã PIN hiện tại không đúng".to_owned());
    assert_eq!(hidden_pin::apply(PinTask::Change, &pins("0000", "2468", "2468"), &mut settings), wrong);
    assert_eq!(hidden_pin::apply(PinTask::Remove, &pins("0000", "", ""), &mut settings), wrong);
    assert!(hidden_pin::apply(PinTask::Change, &pins("1357", "2468", "2468"), &mut settings).is_ok());
    assert!(hidden_pin::is_right("2468", &settings) && !hidden_pin::is_right("1357", &settings));
    assert!(hidden_pin::apply(PinTask::Remove, &pins("2468", "", ""), &mut settings).is_ok());
    assert!(!settings.hidden_chat_pin_enabled && settings.hidden_chat_pin_hash.is_empty());
}

#[test]
fn a_forgotten_pin_shows_every_hidden_conversation() {
    let mut settings = AppSettings::default();
    settings.hidden_threads.insert("1".into());
    let mut threads = [thread("1", "An", false, 0), thread("2", "Nhóm", true, 0), thread("3", "Bình", false, 0)];
    threads[1].presentation.hidden = true;
    let shown = hidden_pin::show_all(&mut settings, &mut threads);
    assert_eq!(shown, [("1".to_owned(), false), ("2".to_owned(), true)]);
    assert!(settings.hidden_threads.is_empty());
    assert!(threads.iter().all(|thread| !thread.presentation.hidden));
}

fn thread(id: &str, name: &str, is_group: bool, messages: usize) -> Thread {
    let message = |number| ChatMessage { id: format!("{id}{number}"), text: "Chào".into(), ..Default::default() };
    let messages = (0..messages).map(message).collect();
    Thread { id: id.into(), name: name.into(), is_group, messages, ..Default::default() }
}

#[test]
fn the_state_of_a_phone_sync_is_told() {
    let mut sync = PhoneSync::default();
    assert_eq!((sync.tone(), sync.shown_progress()), (SyncTone::Plain, 0.05));
    assert_ne!(sync.asked(false), PhoneSync::default().asked(true));
    assert!(sync.progress > 0.0 && !sync.status.is_empty());
    sync.progress = f32::NAN;
    assert_eq!(sync.shown_progress(), 0.05);
    sync.progress = 3.0;
    assert_eq!(sync.shown_progress(), 1.0);

    let report = PhoneSyncReport { protocol: PhoneSyncProtocol::V2, ..Default::default() };
    sync.report = Some(report.clone());
    assert_eq!(sync.tone(), SyncTone::Good);
    sync.report = Some(PhoneSyncReport { warnings: vec!["Thiếu".into()], ..report.clone() });
    assert_eq!(sync.tone(), SyncTone::Warning);
    sync.report = Some(PhoneSyncReport { failure_reason: Some(SyncFailureReason::MobileBusy), ..report });
    assert_eq!(sync.tone(), SyncTone::Failed);
}

#[test]
fn the_steps_of_a_phone_sync_are_told() {
    let mut snapshot = SyncProgressSnapshot {
        sync_id: "1".into(),
        step: SyncSessionStep::WaitingConfirm,
        received_batches: 0,
        total_batches: None,
        imported_messages: 0,
        mobile_idle: false,
        failure_reason: None,
    };
    let lines = step_lines(&snapshot);
    assert_eq!((lines.len(), lines[0].1), (1, SyncTone::Warning));

    snapshot.step = SyncSessionStep::ReceivingBackup;
    (snapshot.received_batches, snapshot.total_batches, snapshot.imported_messages) = (2, Some(5), 40);
    let lines = step_lines(&snapshot);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[2].0, "Gói dữ liệu: 2/5 · Đã nhập 40 tin nhắn");
    snapshot.mobile_idle = true;
    assert_eq!(step_lines(&snapshot)[1].1, SyncTone::Warning, "the phone rests");
}

#[test]
fn only_groups_and_the_cloud_are_read_from_the_server() {
    let threads = [thread("1", "An", false, 3), thread("2", "Nhóm", true, 2), thread("9", "Lưu trữ", false, 1)];
    let kept: Vec<_> = server_history(&threads, "9").into_iter().map(|(id, ..)| id).collect();
    assert_eq!(kept, ["2", "9"]);

    let told = chats_finished(&threads, 0, &[], false);
    assert_eq!(told, "Đồng bộ xong: đã có đầy đủ 2 tin nhắn Nhóm/Cloud mới nhất (0 tin cũ hơn trên máy chủ)");
    let failed = ["Nhóm: lỗi mạng".to_owned(), "Khác".to_owned()];
    let told = chats_finished(&threads, 7, &failed, true);
    assert_eq!(told, "Đã dừng đồng bộ: lưu thêm 7 tin cũ · 2 lỗi (vd. Nhóm: lỗi mạng)");
}

#[test]
fn an_import_is_told_and_merged() {
    let report = ImportReport { threads_imported: 2, messages_imported: 30, sources_read: Vec::new() };
    let mut outcome = HistoryImportOutcome { report, threads: Vec::new(), refreshed: true };
    assert_eq!(imports::finished(&outcome, true), "✅ Đã nhập 30 tin nhắn từ 2 hội thoại");
    assert!(imports::finished(&outcome, false).ends_with("vào tài khoản đã chọn lúc bắt đầu nhập"));
    outcome.refreshed = false;
    assert!(imports::finished(&outcome, true).contains("hãy mở lại ứng dụng"));
    assert!(imports::started(Path::new("sao-luu.db")).contains("sao-luu.db"));
    let summary = BackupImportSummary { messages_added: 4, media_added: 1, ..Default::default() };
    assert!(imports::backup_finished(&summary, true).starts_with("Đã nhập 4 tin nhắn · 1 tệp"));

    let mut data = ThreadDataState { threads: vec![thread("1", "An", false, 1)], ..Default::default() };
    data.merge_imported(vec![thread("1", "An", false, 3), thread("2", "Nhóm", true, 2)]);
    let counts: Vec<_> = data.threads.iter().map(|thread| (thread.id.as_str(), thread.messages.len())).collect();
    assert_eq!(counts, [("1", 3), ("2", 2)]);
}

/// The button in the navigation tells how far a sync is, and what the last one came to.
#[test]
fn the_button_of_the_sync_shows_how_it_goes() {
    let mut last = PhoneSync { progress: 0.31, ..PhoneSync::default() };
    let mut snapshot = SyncProgressSnapshot {
        sync_id: "s1".into(),
        step: SyncSessionStep::ReceivingBackup,
        total_batches: Some(26),
        received_batches: 23,
        imported_messages: 5,
        mobile_idle: false,
        failure_reason: None,
    };
    let runs = sync_mark(true, false, &last, Some(&snapshot));
    assert_eq!((runs.label.as_str(), runs.percent, runs.dot), ("Đang đồng bộ 31%", Some(31), Some(SyncTone::Good)));
    assert_eq!(runs.hint, "Trung tâm đồng bộ · 31% · Đang nhận dữ liệu (Gói 23/26 · +5 tin)");
    snapshot.imported_messages = 0;
    snapshot.total_batches = None;
    snapshot.step = SyncSessionStep::WaitingConfirm;
    let waits = sync_mark(true, false, &last, Some(&snapshot)).hint;
    assert_eq!(waits, "Trung tâm đồng bộ · 31% · Đang chờ xác nhận trên điện thoại (23 gói)");
    last.progress = f32::NAN;
    assert_eq!(sync_mark(true, true, &last, None).label, "Đang đồng bộ 0%");

    let chats = sync_mark(false, true, &last, None);
    assert_eq!((chats.label.as_str(), chats.percent, chats.dot), ("Đang đồng bộ…", None, Some(SyncTone::Good)));

    let rests = sync_mark(false, false, &PhoneSync::default(), None);
    assert_eq!((rests.label.as_str(), rests.dot), ("Đồng bộ", None));
    assert_eq!(rests.hint, "Trung tâm đồng bộ (Điện thoại, Nhóm & Cloud)");
    let report = PhoneSyncReport { protocol: PhoneSyncProtocol::V2, ..Default::default() };
    let mut ended = |report| {
        last.status = "Xong".into();
        last.report = Some(report);
        sync_mark(false, false, &last, None)
    };
    let good = ended(report.clone());
    assert_eq!((good.hint.as_str(), good.dot), ("Trung tâm đồng bộ · Xong (Bấm để mở)", None));
    let partly = ended(PhoneSyncReport { warnings: vec!["Thiếu".into()], ..report.clone() });
    assert_eq!(partly.hint, "Đồng bộ gần nhất có cảnh báo · Xong (Bấm để mở)");
    assert_eq!(partly.dot, Some(SyncTone::Warning));
    let failed = ended(PhoneSyncReport { failure_reason: Some(SyncFailureReason::ConnectTimeout), ..report });
    assert_eq!(failed.hint, "Đồng bộ gần nhất gặp lỗi · Xong (Bấm để mở)");
    assert_eq!(failed.dot, Some(SyncTone::Failed));
}
