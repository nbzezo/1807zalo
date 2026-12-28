//! Encrypted backup file and staged restore (`local_backup`). Temporary folders only.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use zalo_rust::local_backup::{
    apply_pending_in, create, discard_pending, is_pending, missing_password_chars, remove_copies,
    restore, user_message, AccountPaths, BackupOptions, BackupSummary, RestoreSummary,
};
use zalo_rust::store::{MessageStore, StoredMessage};

const UIN: &str = "100200300";
const PASSWORD: &str = "mật khẩu đủ dài";
const NOTE_FILE: &str = "0123456789abcdef0123456789abcdef.txt";

struct Machine {
    root: tempfile::TempDir,
}

impl Machine {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("accounts").join(UIN)).unwrap();
        Self { root }
    }

    fn paths(&self) -> AccountPaths {
        AccountPaths {
            accounts_root: self.root.path().join("accounts"),
            media_dir: self.root.path().join("media").join(UIN),
        }
    }

    fn db(&self) -> PathBuf {
        self.root.path().join("accounts").join(format!("{UIN}_history.db"))
    }

    fn account(&self, name: &str) -> PathBuf {
        self.root.path().join("accounts").join(UIN).join(name)
    }

    fn add_message(&self, id: &str, text: &str) {
        let mut store = MessageStore::open(self.db().to_str().unwrap()).unwrap();
        store
            .upsert_message(&StoredMessage {
                msg_id: id.into(),
                thread_id: "t1".into(),
                sender_id: "u1".into(),
                sender_name: "An".into(),
                text: text.into(),
                msg_type: "text".into(),
                ts: 1_700_000_000_000,
                is_outgoing: false,
                raw_json: "{}".into(),
            })
            .unwrap();
    }

    fn sql(&self, sql: &str) {
        rusqlite::Connection::open(self.db()).unwrap().execute_batch(sql).unwrap();
    }

    fn query(&self, sql: &str) -> String {
        rusqlite::Connection::open(self.db())
            .unwrap()
            .query_row(sql, [], |r| r.get::<_, String>(0))
            .unwrap()
    }

    fn backup(&self, media: bool) -> (PathBuf, BackupSummary) {
        let target = self.root.path().join("out.1807backup");
        let options = BackupOptions { include_media: media, iterations: 10_000 };
        let done = create(&self.paths(), UIN, &target, PASSWORD, options, &AtomicBool::new(false), &|_| {}).unwrap();
        (target, done)
    }

    fn restore(&self, source: &Path, password: &str) -> Result<RestoreSummary, String> {
        restore(&self.paths(), UIN, source, password, &AtomicBool::new(false), &|_| {})
            .map_err(|e| user_message(&e))
    }
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn moves_an_account_to_another_machine() {
    let old = Machine::new();
    old.add_message("m1", "tin cũ");
    old.sql("INSERT INTO group_notes(thread_id, note, updated_at) VALUES('t1', 'ghi chú cũ', 1)");
    write(&old.account("note_files").join(NOTE_FILE), "đính kèm");
    write(&old.paths().media_dir.join("photos/ảnh gia đình.jpg"), "ảnh");
    write(&old.account("sync_identity.json"), "secret-key");
    write(&old.root.path().join("accounts").join(format!("{UIN}.json")), "secret-session");
    let (file, done) = old.backup(true);
    assert_eq!(done.messages, 1);

    let new = Machine::new();
    new.add_message("m2", "tin mới");
    let summary = new.restore(&file, PASSWORD).unwrap();
    assert_eq!((summary.messages, summary.files_added), (2, 2));
    assert_eq!(new.query("SELECT CAST(COUNT(*) AS TEXT) FROM messages"), "1", "live database untouched before restart");
    assert!(is_pending(&new.paths(), UIN));

    assert_eq!(apply_pending_in(new.root.path()), 1);
    assert_eq!(new.query("SELECT group_concat(text, '|') FROM (SELECT text FROM messages ORDER BY msg_id)"), "tin cũ|tin mới");
    assert_eq!(new.query("SELECT note FROM group_notes"), "ghi chú cũ");
    assert_eq!(std::fs::read_to_string(new.account("note_files").join(NOTE_FILE)).unwrap(), "đính kèm");
    assert!(new.paths().media_dir.join("photos/ảnh gia đình.jpg").is_file());
    assert!(!new.account("sync_identity.json").exists());
    assert!(!new.root.path().join("accounts").join(format!("{UIN}.json")).exists());
    assert!(new.account("before_restore/history.db").is_file());
    assert!(!is_pending(&new.paths(), UIN));
    assert!(!new.account("local_backup_work").exists());
    assert_eq!(apply_pending_in(new.root.path()), 0);
    MessageStore::open(new.db().to_str().unwrap()).unwrap();

    remove_copies(&new.paths(), UIN).unwrap();
    assert!(!new.account("before_restore").exists());
}

#[test]
fn restored_sends_never_fire_on_their_own() {
    let m = Machine::new();
    m.add_message("m1", "a");
    m.sql(
        "INSERT INTO outbox(client_id, thread_id, is_group, text, created_at) VALUES('c', 't1', 0, 'x', 1);
         INSERT INTO scheduled_messages(thread_id, text, deliver_at, created_at) VALUES('t1', 'hẹn', 1, 1);",
    );
    let (file, _) = m.backup(false);
    assert_eq!(m.restore(&file, PASSWORD).unwrap().parked_schedules, 1);
    apply_pending_in(m.root.path());
    assert_eq!(m.query("SELECT status FROM scheduled_messages"), "failed");
    assert_eq!(m.query("SELECT CAST(COUNT(*) AS TEXT) FROM outbox"), "0");
}

#[test]
fn damaged_foreign_or_wrongly_unlocked_files_stage_nothing() {
    let m = Machine::new();
    m.add_message("m1", "nội dung bí mật");
    // Incompressible media so the file spans several chunks.
    let mut noise = vec![0u8; 3 * 1024 * 1024];
    getrandom::fill(&mut noise).unwrap();
    std::fs::create_dir_all(m.paths().media_dir.join("files")).unwrap();
    std::fs::write(m.paths().media_dir.join("files/noise.bin"), &noise).unwrap();
    let (file, done) = m.backup(true);
    let good = std::fs::read(&file).unwrap();
    assert_eq!(done.bytes, good.len() as u64);

    let wrong = "Sai mật khẩu hoặc tệp sao lưu bị hỏng";
    let damaged = "Tệp sao lưu bị hỏng hoặc bị cắt ngắn";
    assert_eq!(m.restore(&file, "mật khẩu khác").unwrap_err(), wrong);

    let chunk = 1024 * 1024 + 16;
    let mut flipped = good.clone();
    flipped[32 + chunk + 5] ^= 1;
    let mut swapped = good.clone();
    swapped[32 + chunk..32 + 3 * chunk].rotate_left(chunk);
    let mut extended = good.clone();
    extended.push(0);
    let cases = [
        (flipped, damaged),
        (swapped, damaged),
        (extended, damaged),
        (good[..32 + 2 * chunk].to_vec(), damaged),
        (good[..good.len() - 1].to_vec(), damaged),
        (good[..32].to_vec(), wrong),
        (b"PK\x03\x04".repeat(20), "Đây không phải tệp sao lưu của 1807zalo"),
    ];
    let bad = m.root.path().join("bad");
    for (index, (bytes, reason)) in cases.into_iter().enumerate() {
        std::fs::write(&bad, bytes).unwrap();
        assert_eq!(m.restore(&bad, PASSWORD).unwrap_err(), reason, "case {index}");
        assert!(!is_pending(&m.paths(), UIN) && !m.account("local_backup_work").exists());
    }

    let other = restore(&AccountPaths { ..m.paths() }, "999", &file, PASSWORD, &AtomicBool::new(false), &|_| {});
    assert!(user_message(&other.unwrap_err()).contains("tài khoản Zalo khác"));
}

#[test]
fn a_stopped_backup_keeps_the_previous_file() {
    let m = Machine::new();
    m.add_message("m1", "a");
    let (file, _) = m.backup(false);
    let before = std::fs::read(&file).unwrap();
    let stop = AtomicBool::new(false);
    stop.store(true, Ordering::SeqCst);
    let options = BackupOptions { include_media: false, iterations: 10_000 };
    let error = create(&m.paths(), UIN, &file, PASSWORD, options, &stop, &|_| {}).unwrap_err();
    assert_eq!(user_message(&error), "Đã dừng tác vụ");
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert!(!m.root.path().join("out.1807backup.part").exists());
}

#[test]
fn an_interrupted_swap_finishes_on_the_next_start_and_can_be_discarded_before() {
    let m = Machine::new();
    m.add_message("m1", "a");
    let (file, _) = m.backup(false);
    m.restore(&file, PASSWORD).unwrap();
    discard_pending(&m.paths(), UIN).unwrap();
    assert_eq!(apply_pending_in(m.root.path()), 0);

    m.restore(&file, PASSWORD).unwrap();
    std::fs::create_dir_all(m.account("before_restore")).unwrap();
    std::fs::rename(m.db(), m.account("before_restore/history.db")).unwrap();
    assert_eq!(apply_pending_in(m.root.path()), 1);
    assert_eq!(m.query("SELECT text FROM messages"), "a");
    assert!(m.account("before_restore/history.db").is_file(), "the only old copy survives");
}

#[test]
fn messages_that_arrive_before_the_restart_survive_the_restore() {
    let m = Machine::new();
    m.add_message("m1", "trong bản sao lưu");
    let (file, _) = m.backup(false);
    m.restore(&file, PASSWORD).unwrap();
    m.add_message("m2", "đến sau khi khôi phục");
    m.sql("INSERT INTO outbox(client_id, thread_id, is_group, text, created_at) VALUES('c', 't1', 0, 'x', 1)");

    assert_eq!(apply_pending_in(m.root.path()), 1);
    assert_eq!(m.query("SELECT group_concat(msg_id, '|') FROM (SELECT msg_id FROM messages ORDER BY msg_id)"), "m1|m2");
    assert_eq!(m.query("SELECT CAST(COUNT(*) AS TEXT) FROM outbox"), "0", "nothing is sent by itself");
}

#[test]
fn an_unreadable_database_does_not_block_the_restore() {
    let m = Machine::new();
    m.add_message("m1", "trong bản sao lưu");
    let (file, _) = m.backup(false);
    m.restore(&file, PASSWORD).unwrap();
    std::fs::write(m.db(), "không phải SQLite").unwrap();
    assert_eq!(apply_pending_in(m.root.path()), 1);
    assert_eq!(m.query("SELECT text FROM messages"), "trong bản sao lưu");
}

#[test]
fn password_rules() {
    assert_eq!(missing_password_chars("ngắn"), 6);
    assert_eq!(missing_password_chars(PASSWORD), 0);
}

#[test]
fn pending_restore_is_applied_under_the_instance_lock() {
    let main = include_str!("../src/main.rs");
    let acquired = main.find("Acquired::Primary(guard)").unwrap();
    let apply = main.find("local_backup::apply_pending_in").unwrap();
    assert!(acquired < apply && apply < main.find("instance_guard = Some(guard)").unwrap());
}
