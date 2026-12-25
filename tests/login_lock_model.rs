//! The login screen and application lock state shared by both frontends.

use zalo_rust::app_core::model::lock::LockModel;
use zalo_rust::app_core::model::login::{LoginModel, QrVisualState};
use zalo_rust::app_lock::{AppLockConfig, PasscodeMode, VerifyOutcome};
use zalo_rust::login_error::{LoginFailure, LoginFailureKind};

fn scanning(now: f64) -> LoginModel {
    let mut login = LoginModel::default();
    login.in_progress = true;
    login.qr_ready(180, now);
    login
}

fn lock(locked: bool) -> LockModel {
    let mut config = AppLockConfig::create_enabled(PasscodeMode::Pin4, "2580").expect("valid PIN");
    config.lock_on_sleep = true;
    config.idle_timeout_secs = 300;
    LockModel::new(config, locked, false, 1_000)
}

#[test]
fn a_code_counts_down_and_expires_once() {
    let mut login = scanning(100.0);
    assert!(!login.in_progress);
    assert_eq!(login.qr.remaining_secs(100.5), Some(180));
    assert_eq!(login.qr.remaining_secs(279.5), Some(1));
    assert_eq!(login.qr.remaining_secs(280.0), None);
    assert_eq!(login.qr.state, QrVisualState::ExpiredOrFailed);
    assert_eq!(login.qr.status, "hết thời gian chờ quét QR (180s)");
    assert!(login.qr.has_code, "the blurred picture stays behind the notice");
    assert_eq!(login.qr.remaining_secs(281.0), None);
}

#[test]
fn a_code_lives_at_least_ten_seconds() {
    let mut login = LoginModel::default();
    login.qr_ready(0, 0.0);
    assert_eq!(login.qr.remaining_secs(0.0), Some(10));
}

#[test]
fn a_scanned_code_no_longer_expires() {
    let mut login = scanning(0.0);
    login.qr.scanned("Lan".into());
    assert_eq!(login.qr.remaining_secs(9_999.0), None);
    assert_eq!(login.qr.state, QrVisualState::Scanned);
    assert_eq!(login.qr.scanned_name, "Lan");
    assert!(login.qr.status.starts_with("Đã quét bởi Lan"));
}

#[test]
fn a_password_login_retires_the_code_and_runs_once() {
    let mut login = scanning(0.0);
    assert!(!login.enter_submits(), "a phone number is needed");
    login.phone = "0900000000".into();
    assert!(login.enter_submits());
    login.submit_password();
    assert!(login.in_progress && !login.enter_submits() && !login.qr.has_code);
    assert_eq!((login.status.as_str(), login.qr.state), ("Đang kết nối…", QrVisualState::ExpiredOrFailed));
    login.status = "đang chờ".into();
    login.submit_password();
    assert_eq!(login.status, "đang chờ", "a second click does nothing");
    assert!(!login.request_qr());
}

#[test]
fn asking_for_a_code_waits_for_it() {
    let mut login = scanning(0.0);
    assert!(login.request_qr());
    assert!(login.in_progress && !login.qr.has_code);
    assert_eq!((login.qr.state, login.qr.status.as_str()), (QrVisualState::Loading, "Đang xin mã QR mới…"));
    login.qr_failed("Lỗi kết nối máy chủ".into());
    assert!(!login.in_progress);
    assert_eq!((login.qr.state, login.qr.status.as_str()), (QrVisualState::ExpiredOrFailed, "Lỗi kết nối máy chủ"));
}

#[test]
fn a_failed_switch_ends_only_a_login_under_way() {
    let mut idle = LoginModel::default();
    idle.switch_failed();
    assert_eq!(idle.qr.state, QrVisualState::Loading);
    assert!(idle.status.is_empty());

    let mut login = scanning(0.0);
    login.switch_failed();
    assert_eq!(login.qr.state, QrVisualState::ExpiredOrFailed);
    assert!(!login.qr.has_code && !login.in_progress);
    assert_eq!(login.status, login.qr.status);
}

#[test]
fn the_failure_detail_is_offered_only_with_its_message() {
    let mut login = LoginModel::default();
    login.failed(LoginFailure { kind: LoginFailureKind::Unknown, detail: "mã 114".into() });
    assert_eq!(login.failure_detail(), Some("mã 114"));
    login.in_progress = true;
    assert_eq!(login.failure_detail(), None);
    login.in_progress = false;
    login.status.clear();
    assert_eq!(login.failure_detail(), None);
}

#[test]
fn the_lock_closes_only_when_set_up_with_an_account() {
    assert!(lock(false).may_close(true));
    assert!(!lock(false).may_close(false));
    assert!(!lock(true).may_close(true));
    assert!(!LockModel::new(AppLockConfig::default(), false, false, 0).may_close(true));
    assert!(lock(true).focus_requested, "an app that starts locked is ready for typing");
    assert!(!lock(false).focus_requested);
}

#[test]
fn closing_drops_what_was_typed() {
    let mut lock = lock(false);
    lock.input = "25".into();
    lock.error = Some("sai".into());
    lock.confirm_forgot = true;
    lock.close();
    assert!(lock.locked && lock.focus_requested && !lock.confirm_forgot);
    assert!(lock.input.is_empty() && lock.error.is_none());
    assert!(lock.masks_notifications());
}

#[test]
fn idle_time_locks_unless_someone_acts_or_calls() {
    let mut lock = lock(false);
    lock.note_activity(100.0);
    assert!(!lock.idle_expired(399.0, false));
    assert!(lock.idle_expired(400.0, false));
    assert!(!lock.idle_expired(400.0, true), "never during a call");
    lock.note_activity(390.0);
    assert!(!lock.idle_expired(400.0, false));
    lock.close();
    assert!(!lock.idle_expired(9_999.0, false));
}

#[test]
fn a_jump_of_the_wall_clock_is_sleep() {
    let mut lock = lock(false);
    lock.config.idle_timeout_secs = 0;
    assert!(!lock.tick(1.0, 1_001, false));
    assert!(!lock.tick(601.0, 1_601, false), "both clocks ran: the app was only quiet");
    assert!(lock.tick(602.0, 2_201, false), "the app's clock stood still");
    assert!(!lock.tick(603.0, 2_202, false), "reported once");
    lock.config.lock_on_sleep = false;
    assert!(!lock.tick(604.0, 9_000, false));
}

#[test]
fn passcode_answers_open_or_keep_the_lock() {
    let mut lock = lock(true);
    lock.corrupted = true;
    lock.input = "1111".into();
    assert!(!lock.settle(VerifyOutcome::Wrong { remaining_attempts: 3 }, 5.0));
    assert!(lock.locked && lock.focus_requested && lock.input.is_empty());
    assert!(lock.error.is_some());

    assert!(lock.settle(VerifyOutcome::Unlocked, 500.0));
    assert!(!lock.locked && !lock.focus_requested && !lock.corrupted && lock.error.is_none());
    assert!(!lock.idle_expired(799.0, false), "opening counts as activity");
}

#[test]
fn an_unreadable_configuration_refuses_every_passcode() {
    let mut lock = LockModel::new(AppLockConfig::default(), true, true, 0);
    lock.input = "2580".into();
    assert!(!lock.submit("2580", 1.0, 1));
    assert!(lock.locked && lock.corrupted && lock.input.is_empty());
    assert_eq!(lock.config, AppLockConfig::default(), "no attempt was counted, so nothing was saved");
}

#[test]
fn forgetting_the_passcode_starts_without_a_lock() {
    let mut lock = lock(true);
    lock.forget(50.0, 2_000);
    assert!(!lock.locked && !lock.config.enabled && !lock.focus_requested);
    assert!(!lock.tick(51.0, 2_001, false));
}
