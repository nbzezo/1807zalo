//! Deleting a saved account must not race a background history import into that account's
//! database: the import would recreate `<uin>_history.db` after the delete. Temp files only, no
//! network, no real `session.json`.

use std::path::Path;
use std::sync::mpsc::channel;
use std::time::Duration;

use zalo_rust::account_manager::delete_saved_account_in;
use zalo_rust::history_import;

/// Each test uses its own account: imports are registered process-wide, by database file name.
fn seed_account(data_dir: &Path, uin: &str) {
    let accounts = data_dir.join("accounts");
    std::fs::create_dir_all(&accounts).unwrap();
    std::fs::write(accounts.join(format!("{uin}.json")), b"{}").unwrap();
    std::fs::write(accounts.join(format!("{uin}_history.db")), b"").unwrap();
}

#[test]
fn deleting_an_account_whose_history_is_being_imported_is_refused_untouched() {
    let dir = tempfile::tempdir().unwrap();
    seed_account(dir.path(), "1000000000001");
    let db = dir.path().join("accounts").join("1000000000001_history.db");

    let running = history_import::begin_import(&db.to_string_lossy());
    let err = delete_saved_account_in(dir.path(), "1000000000001").unwrap_err();
    let msg = format!("{err}");
    assert!(msg.contains("Đang nhập lịch sử"), "{msg}");
    assert!(db.is_file(), "the history database is kept");
    assert!(
        dir.path().join("accounts").join("1000000000001.json").is_file(),
        "nothing is removed before the refusal"
    );

    drop(running);
    delete_saved_account_in(dir.path(), "1000000000001").unwrap();
    assert!(!db.exists());
}

#[test]
fn an_import_into_another_account_does_not_block_the_delete() {
    let dir = tempfile::tempdir().unwrap();
    seed_account(dir.path(), "1000000000002");
    let other = dir.path().join("accounts").join("999_history.db");
    let _running = history_import::begin_import(&other.to_string_lossy());
    delete_saved_account_in(dir.path(), "1000000000002").unwrap();
}

#[test]
fn a_spawned_import_blocks_the_delete_until_it_reports() {
    let dir = tempfile::tempdir().unwrap();
    seed_account(dir.path(), "1000000000003");
    let db = dir.path().join("accounts").join("1000000000003_history.db");
    let data_dir = dir.path().to_path_buf();
    let (tx, rx) = channel();
    // The source does not exist, so the import fails fast; `done` runs while it is still
    // registered, and checks the delete from inside the import's own report.
    history_import::spawn(
        dir.path().join("missing.db"),
        db.to_string_lossy().into_owned(),
        move |result| {
            let blocked = delete_saved_account_in(&data_dir, "1000000000003").is_err();
            let _ = tx.send((result.is_err(), blocked));
        },
    );
    let (failed, blocked_inside) = rx.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(failed);
    assert!(blocked_inside, "the import is still registered when it reports");
    // Unregistered right after reporting.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        if delete_saved_account_in(dir.path(), "1000000000003").is_ok() {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "the import never unregistered");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!db.exists());
}

#[test]
fn both_saved_account_delete_buttons_go_through_the_guarded_delete() {
    let modals = include_str!("../src/gui/modals.rs").replace("\r\n", "\n");
    assert_eq!(modals.matches("account_manager::delete_saved_account(").count(), 2);
    assert!(!modals.contains("delete_saved_account_in("), "the GUI keeps the guarded entry point");
}
