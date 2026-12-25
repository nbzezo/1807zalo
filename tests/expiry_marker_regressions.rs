//! A server-refused session stays refused across restarts even when neither `session.json` nor
//! the saved snapshot could be marked: the durable marker `accounts/<uin>.expired` carries the
//! verdict until a fresh login for that account.

use std::path::Path;

use zalo_rust::account_manager::{
    apply_expiry_marker_in, clear_expiry_after_login_in, delete_saved_account_in, expiry_marker_in,
    record_expiry_in, stage_switch_in, validate_staged,
};
use zalo_rust::session::{LoginInfo, Session};

const A: &str = "111000111";
const B: &str = "222000222";
const AT: i64 = 1_800_000_000;

fn session_for(uin: &str) -> Session {
    let mut s = Session::new(false, false, false).unwrap();
    s.login = Some(LoginInfo {
        uin: uin.into(),
        zpw_enk: "a2V5".into(),
        zpw_sek: format!("sek-{uin}"),
        display_name: format!("Tài khoản {uin}"),
        send2me_id: String::new(),
        ..Default::default()
    });
    s.set_zpw_sek(format!("sek-{uin}"));
    s
}

fn write_session(dir: &Path, rel: &str, uin: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    session_for(uin).save_to_file(path.to_str().unwrap()).unwrap();
}

fn snapshot_expired_at(dir: &Path, uin: &str) -> Option<i64> {
    let v = zalo_rust::session_vault::read_session_value(&dir.join(format!("accounts/{uin}.json"))).unwrap();
    v["expired_at"].as_i64()
}

fn src(rel: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)).unwrap().replace("\r\n", "\n")
}

#[test]
fn the_marker_is_written_even_when_the_snapshot_cannot_be_marked() {
    let dir = tempfile::tempdir().unwrap();
    assert!(record_expiry_in(dir.path(), A, AT).is_err(), "no snapshot to mark is reported");
    assert_eq!(expiry_marker_in(dir.path(), A), Some(AT));
    assert_eq!(expiry_marker_in(dir.path(), B), None);
}

#[test]
fn recording_marks_both_the_marker_and_the_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    write_session(dir.path(), &format!("accounts/{A}.json"), A);
    record_expiry_in(dir.path(), A, AT).unwrap();
    assert_eq!(expiry_marker_in(dir.path(), A), Some(AT));
    assert_eq!(snapshot_expired_at(dir.path(), A), Some(AT));
}

#[test]
fn a_restart_with_an_unmarked_session_file_still_sees_the_expiry() {
    let dir = tempfile::tempdir().unwrap();
    record_expiry_in(dir.path(), A, AT).ok();
    let mut s = session_for(A);
    assert!(apply_expiry_marker_in(dir.path(), &mut s));
    assert_eq!(s.expired_at, Some(AT));
    assert!(s.is_expired_marked());
    assert!(!apply_expiry_marker_in(dir.path(), &mut s), "already marked: nothing changes");
    let mut other = session_for(B);
    assert!(!apply_expiry_marker_in(dir.path(), &mut other), "another account is untouched");
    assert_eq!(other.expired_at, None);
}

#[test]
fn saving_the_snapshot_from_an_unmarked_session_keeps_the_mark() {
    let dir = tempfile::tempdir().unwrap();
    record_expiry_in(dir.path(), A, AT).ok();
    write_session(dir.path(), "session.json", A);
    write_session(dir.path(), &format!("accounts/{B}.json"), B);
    let staged = stage_switch_in(dir.path(), A, B).unwrap();
    assert_eq!(snapshot_expired_at(dir.path(), A), Some(AT), "the strict save of A re-marks it");
    let mut fresh = Session::new(false, false, false).unwrap();
    fresh.load_from_str(staged.raw(), None).unwrap();
    validate_staged(&fresh, B).unwrap();
}

#[test]
fn switching_back_to_an_account_with_a_marker_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    record_expiry_in(dir.path(), A, AT).ok();
    write_session(dir.path(), &format!("accounts/{A}.json"), A);
    assert_eq!(snapshot_expired_at(dir.path(), A), None, "the snapshot was rewritten unmarked");
    write_session(dir.path(), "session.json", B);
    let staged = stage_switch_in(dir.path(), B, A).unwrap();
    assert_eq!(snapshot_expired_at(dir.path(), A), Some(AT));
    let mut fresh = Session::new(false, false, false).unwrap();
    fresh.load_from_str(staged.raw(), None).unwrap();
    assert!(validate_staged(&fresh, A).is_err());
}

#[test]
fn a_fresh_login_clears_the_marker() {
    let dir = tempfile::tempdir().unwrap();
    record_expiry_in(dir.path(), A, AT).ok();
    clear_expiry_after_login_in(dir.path(), A).unwrap();
    assert_eq!(expiry_marker_in(dir.path(), A), None);
    let mut s = session_for(A);
    assert!(!apply_expiry_marker_in(dir.path(), &mut s));
    clear_expiry_after_login_in(dir.path(), A).unwrap();
}

#[test]
fn deleting_a_saved_account_removes_its_marker() {
    let dir = tempfile::tempdir().unwrap();
    write_session(dir.path(), &format!("accounts/{A}.json"), A);
    record_expiry_in(dir.path(), A, AT).unwrap();
    delete_saved_account_in(dir.path(), A).unwrap();
    assert!(!dir.path().join(format!("accounts/{A}.expired")).exists());
}

#[test]
fn unsafe_account_ids_never_reach_the_file_system() {
    let dir = tempfile::tempdir().unwrap();
    assert!(record_expiry_in(dir.path(), "../x", AT).is_err());
    assert_eq!(expiry_marker_in(dir.path(), "../x"), None);
    assert!(!dir.path().join("x.expired").exists());
}

#[test]
fn the_app_wires_the_marker_into_startup_login_and_expiry() {
    let main = src("src/main.rs");
    let load = main.find("if s.load_from_file(\"session.json\").is_ok() {").unwrap();
    let apply = main.find("account_manager::apply_expiry_marker_in(").unwrap();
    let restored = main.find("Đã khôi phục phiên từ session.json").unwrap();
    assert!(load < apply && apply < restored, "the marker is applied right after loading");
    assert!(main.contains("account_manager::record_expiry_in("), "the TUI expiry records the marker");
    assert!(main.contains("account_manager::clear_expiry_after_login_in("), "a TUI login clears it");
    let worker = src("src/app_core/worker.rs");
    let install = &worker[worker.find("async fn install_login(").unwrap()..];
    let clear = install.find("clear_expiry_after_login_in(").unwrap();
    let save = install.find("save_current_account_snapshot(&uin)").unwrap();
    assert!(clear < save, "a GUI login clears the marker before saving the snapshot");
    let expire = &worker[worker.find("async fn expire_if_current_gen(").unwrap()..];
    let expire = &expire[..expire.find("\n}\n").unwrap()];
    let record = expire.find("record_expiry_in(").unwrap();
    let save = expire.find("sl.save_to_file(\"session.json\")").unwrap();
    assert!(record < save, "the durable marker is written before session.json");
    assert!(!expire.contains("mark_saved_snapshot_expired_in("), "one recording path");
}
