//! History import must treat the user's source database as read-only: no byte, mtime or new file
//! may appear beside it (no `-wal`/`-shm`, no `.vN.bak`), whatever its `user_version`, and even
//! when the import fails. Temp files only, no network, no real `session.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rusqlite::Connection;
use zalo_rust::store::{import_history_from_path, import_history_from_path_with_scratch, MessageStore};
use zalo_rust::store_migration::SCHEMA_VERSION;

/// File name -> (bytes, mtime) of every entry in `dir` (sub-directories by name only).
type DirSnapshot = BTreeMap<String, (Vec<u8>, Option<SystemTime>)>;

fn snapshot(dir: &Path) -> DirSnapshot {
    let mut out = DirSnapshot::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let meta = entry.metadata().unwrap();
        let bytes = if meta.is_file() {
            std::fs::read(entry.path()).unwrap()
        } else {
            Vec::new()
        };
        out.insert(
            entry.file_name().to_string_lossy().into_owned(),
            (bytes, meta.modified().ok()),
        );
    }
    out
}

fn assert_unchanged(before: &DirSnapshot, dir: &Path) {
    let after = snapshot(dir);
    let names_before: Vec<&String> = before.keys().collect();
    let names_after: Vec<&String> = after.keys().collect();
    assert_eq!(names_before, names_after, "no file may appear or vanish beside the source");
    for (name, (bytes, mtime)) in before {
        let (a_bytes, a_mtime) = &after[name];
        assert!(bytes == a_bytes, "{name} changed bytes");
        assert_eq!(mtime, a_mtime, "{name} changed mtime");
    }
}

fn user_version(conn: &Connection) -> i64 {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap()
}

/// The shape an older app left at `version` (<= 8), with one ordinary 1-1 message.
fn write_legacy(conn: &Connection, version: i64) {
    conn.execute_batch(
        "CREATE TABLE messages (
            msg_id TEXT PRIMARY KEY, thread_id TEXT NOT NULL, sender_id TEXT, sender_name TEXT,
            text TEXT, msg_type TEXT, ts INTEGER, is_outgoing INTEGER, raw_json TEXT);
         CREATE TABLE threads (thread_id TEXT PRIMARY KEY, name TEXT, is_group INTEGER, last_ts INTEGER);
         INSERT INTO messages VALUES ('m1', 'u1', 'u1', 'An', 'xin chào', 'webchat', 1700000000000, 0, '');
         INSERT INTO threads VALUES ('u1', 'An', 0, 1700000000000);",
    )
    .unwrap();
    if version >= 5 {
        conn.execute_batch(
            "CREATE TABLE backup_media (
                msg_id TEXT PRIMARY KEY REFERENCES messages(msg_id) ON DELETE CASCADE,
                data BLOB NOT NULL, extension TEXT NOT NULL);
             CREATE TABLE backup_unknown_records (
                msg_id TEXT PRIMARY KEY REFERENCES messages(msg_id) ON DELETE CASCADE,
                payload TEXT NOT NULL);
             CREATE TABLE profile_owner (id INTEGER PRIMARY KEY CHECK(id=1), account_id TEXT NOT NULL);",
        )
        .unwrap();
    }
    if version >= 6 {
        conn.execute_batch("ALTER TABLE backup_media ADD COLUMN preview_data BLOB;")
            .unwrap();
    }
    if version >= 8 {
        conn.execute_batch(
            "CREATE TABLE storage_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             ALTER TABLE messages ADD COLUMN cli_msg_id TEXT NOT NULL DEFAULT '';
             CREATE INDEX idx_messages_thread_cli ON messages(thread_id, cli_msg_id) WHERE cli_msg_id != '';",
        )
        .unwrap();
    }
    conn.pragma_update(None, "user_version", version).unwrap();
}

/// A current-schema database (written by this app), then stamped `version`; it is closed, so
/// SQLite has folded its WAL back and removed `-wal`/`-shm`.
fn write_current(path: &Path, version: i64) {
    let store = MessageStore::open(path.to_str().unwrap()).unwrap();
    store
        .conn
        .execute_batch(
            "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
                 VALUES ('m1', 'u1', 'u1', 'An', 'xin chào', 'webchat', 1700000000000, 0, '');
             INSERT INTO threads (thread_id, name, is_group, last_ts) VALUES ('u1', 'An', 0, 1700000000000);",
        )
        .unwrap();
    store.conn.pragma_update(None, "user_version", version).unwrap();
}

/// Like the previous release's v9 file: the late auxiliary tables are missing.
fn write_v9(path: &Path) {
    write_current(path, 9);
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(
        "DROP TABLE IF EXISTS shared_label_links; DROP TABLE IF EXISTS shared_labels;
         DROP TABLE IF EXISTS shared_label_migrations; DROP TABLE IF EXISTS scheduled_messages;
         PRAGMA journal_mode = DELETE;",
    )
    .unwrap();
}

fn source_dir_with(name: &str, fill: impl FnOnce(&Path)) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    fill(&path);
    (dir, path)
}

fn dst_path(dir: &tempfile::TempDir) -> String {
    dir.path().join("dst.db").to_string_lossy().into_owned()
}

fn imported_text(dst: &str, msg_id: &str) -> Option<String> {
    let store = MessageStore::open(dst).unwrap();
    store
        .conn
        .query_row("SELECT text FROM messages WHERE msg_id = ?1", [msg_id], |r| r.get(0))
        .ok()
}

fn imported_count(dst: &str) -> i64 {
    let store = MessageStore::open(dst).unwrap();
    store
        .conn
        .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
        .unwrap()
}

fn check_untouched_import(src_dir: &Path, src: &Path) {
    let before = snapshot(src_dir);
    let dst_dir = tempfile::tempdir().unwrap();
    let dst = dst_path(&dst_dir);
    let report = import_history_from_path(src, &dst).unwrap();
    assert_unchanged(&before, src_dir);
    assert_eq!(report.messages_imported, 1);
    assert_eq!(report.threads_imported, 1);
    assert_eq!(imported_text(&dst, "m1").as_deref(), Some("xin chào"));
}

#[test]
fn importing_a_v8_source_leaves_it_untouched() {
    let (dir, src) = source_dir_with("old.db", |p| write_legacy(&Connection::open(p).unwrap(), 8));
    check_untouched_import(dir.path(), &src);
    assert_eq!(user_version(&Connection::open(&src).unwrap()), 8);
}

#[test]
fn importing_a_v2_source_leaves_it_untouched() {
    let (dir, src) = source_dir_with("old.db", |p| write_legacy(&Connection::open(p).unwrap(), 2));
    check_untouched_import(dir.path(), &src);
}

#[test]
fn importing_a_v9_source_leaves_it_untouched() {
    let (dir, src) = source_dir_with("v9.db", write_v9);
    check_untouched_import(dir.path(), &src);
}

#[test]
fn importing_a_current_source_leaves_it_untouched() {
    let (dir, src) = source_dir_with("v10.db", |p| write_current(p, SCHEMA_VERSION));
    // A file left in rollback-journal mode must not be switched to WAL either.
    Connection::open(&src)
        .unwrap()
        .query_row("PRAGMA journal_mode = DELETE", [], |r| r.get::<_, String>(0))
        .unwrap();
    check_untouched_import(dir.path(), &src);
}

#[test]
fn importing_a_directory_leaves_every_file_in_it_untouched() {
    let dir = tempfile::tempdir().unwrap();
    write_legacy(&Connection::open(dir.path().join("zalo_history.db")).unwrap(), 8);
    write_v9(&dir.path().join("other.sqlite"));
    let before = snapshot(dir.path());
    let dst_dir = tempfile::tempdir().unwrap();
    let dst = dst_path(&dst_dir);
    let report = import_history_from_path(dir.path(), &dst).unwrap();
    assert_unchanged(&before, dir.path());
    assert_eq!(report.sources_read.len(), 2);
    assert_eq!(imported_text(&dst, "m1").as_deref(), Some("xin chào"));
}

/// Rows only in `-wal` (the writer still has the file open, no checkpoint yet).
fn write_wal_only_rows(path: &Path) -> Connection {
    let writer = Connection::open(path).unwrap();
    writer
        .execute_batch("PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;")
        .unwrap();
    write_legacy(&writer, 8);
    for i in 0..50 {
        writer
            .execute(
                "INSERT INTO messages (msg_id, thread_id, text, ts, is_outgoing) VALUES (?1, 'u1', ?2, ?3, 0)",
                rusqlite::params![format!("w{i}"), format!("wal {i}"), 1_700_000_000_001_i64 + i],
            )
            .unwrap();
    }
    writer
}

#[test]
fn rows_still_in_the_write_ahead_log_are_imported_without_touching_it() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("live.db");
    let writer = write_wal_only_rows(&src);
    assert!(dir.path().join("live.db-wal").is_file());
    let before = snapshot(dir.path());
    let dst_dir = tempfile::tempdir().unwrap();
    let dst = dst_path(&dst_dir);
    let report = import_history_from_path(&src, &dst).unwrap();
    assert_unchanged(&before, dir.path());
    assert_eq!(report.messages_imported, 51);
    assert_eq!(imported_text(&dst, "w49").as_deref(), Some("wal 49"));
    drop(writer);
}

#[test]
fn a_left_over_write_ahead_log_without_shm_is_imported_and_no_shm_appears() {
    // What a crashed app leaves: the main file and its `-wal`, no `-shm`, nobody has it open.
    let live = tempfile::tempdir().unwrap();
    let live_db = live.path().join("crashed.db");
    let writer = write_wal_only_rows(&live_db);
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(&live_db, dir.path().join("crashed.db")).unwrap();
    std::fs::copy(live.path().join("crashed.db-wal"), dir.path().join("crashed.db-wal")).unwrap();
    drop(writer);

    let src = dir.path().join("crashed.db");
    let before = snapshot(dir.path());
    let dst_dir = tempfile::tempdir().unwrap();
    let dst = dst_path(&dst_dir);
    let report = import_history_from_path(&src, &dst).unwrap();
    assert_unchanged(&before, dir.path());
    assert_eq!(report.messages_imported, 51);
    assert_eq!(imported_count(&dst), 51);
}

#[test]
fn a_source_newer_than_the_app_is_refused_in_vietnamese_and_left_untouched() {
    let (dir, src) = source_dir_with("future.db", |p| write_current(p, SCHEMA_VERSION + 1));
    let before = snapshot(dir.path());
    let dst_dir = tempfile::tempdir().unwrap();
    let err = import_history_from_path(&src, &dst_path(&dst_dir)).unwrap_err();
    let msg = format!("{err}");
    assert!(msg.contains("mới hơn"), "{msg}");
    assert!(msg.contains("future.db"), "names the file: {msg}");
    assert_unchanged(&before, dir.path());
}

#[test]
fn a_corrupt_sqlite_source_reports_a_vietnamese_error_and_is_left_untouched() {
    let (dir, src) = source_dir_with("broken.db", |p| {
        let mut bytes = b"SQLite format 3\0".to_vec();
        bytes.extend(std::iter::repeat_n(0xA5_u8, 8192));
        std::fs::write(p, bytes).unwrap();
    });
    let before = snapshot(dir.path());
    let dst_dir = tempfile::tempdir().unwrap();
    let err = import_history_from_path(&src, &dst_path(&dst_dir)).unwrap_err();
    let msg = format!("{err}");
    assert!(msg.contains("Không đọc được"), "{msg}");
    assert_unchanged(&before, dir.path());
}

#[test]
fn a_file_that_is_neither_sqlite_nor_json_is_reported_in_vietnamese() {
    let (dir, src) = source_dir_with("notes.db", |p| std::fs::write(p, b"plain text, not a db").unwrap());
    let before = snapshot(dir.path());
    let dst_dir = tempfile::tempdir().unwrap();
    let err = import_history_from_path(&src, &dst_path(&dst_dir)).unwrap_err();
    let msg = format!("{err}");
    assert!(msg.contains("Không nhận dạng được"), "{msg}");
    assert_unchanged(&before, dir.path());
}

fn scratch_is_empty(root: &Path) -> bool {
    std::fs::read_dir(root).unwrap().next().is_none()
}

#[test]
fn a_successful_import_removes_its_scratch_copy() {
    let (dir, src) = source_dir_with("old.db", |p| write_legacy(&Connection::open(p).unwrap(), 8));
    let scratch = tempfile::tempdir().unwrap();
    let dst_dir = tempfile::tempdir().unwrap();
    let dst = dst_path(&dst_dir);
    import_history_from_path_with_scratch(&src, &dst, scratch.path()).unwrap();
    assert!(scratch_is_empty(scratch.path()));
    assert!(dir.path().join("old.db").is_file());
}

#[test]
fn an_import_failing_midway_rolls_back_and_leaves_no_scratch_file_or_source_change() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("live.db");
    let writer = write_wal_only_rows(&src);
    let before = snapshot(dir.path());
    let dst_dir = tempfile::tempdir().unwrap();
    let dst = dst_path(&dst_dir);
    {
        // The 20th message written into the destination aborts the import.
        let store = MessageStore::open(&dst).unwrap();
        store
            .conn
            .execute_batch(
                "CREATE TRIGGER trap BEFORE INSERT ON messages WHEN NEW.msg_id = 'w19'
                     BEGIN SELECT RAISE(ABORT, 'trap'); END;",
            )
            .unwrap();
    }
    let scratch = tempfile::tempdir().unwrap();
    assert!(import_history_from_path_with_scratch(&src, &dst, scratch.path()).is_err());
    assert!(scratch_is_empty(scratch.path()), "no scratch copy is left behind");
    assert_unchanged(&before, dir.path());
    assert_eq!(imported_count(&dst), 0, "the destination transaction rolled back");
    drop(writer);
}

#[test]
fn a_refused_source_leaves_no_scratch_file() {
    let (_dir, src) = source_dir_with("future.db", |p| write_current(p, SCHEMA_VERSION + 1));
    let scratch = tempfile::tempdir().unwrap();
    let dst_dir = tempfile::tempdir().unwrap();
    assert!(import_history_from_path_with_scratch(&src, &dst_path(&dst_dir), scratch.path()).is_err());
    assert!(scratch_is_empty(scratch.path()));
}

#[test]
fn a_hot_rollback_journal_is_applied_to_the_copy_only() {
    // A crash mid-transaction in rollback-journal mode leaves `-journal`; the copy is rolled
    // back (the half-written row disappears), the source and its journal stay as they were.
    let live = tempfile::tempdir().unwrap();
    let live_db = live.path().join("j.db");
    let dir = tempfile::tempdir().unwrap();
    {
        let conn = Connection::open(&live_db).unwrap();
        write_legacy(&conn, 8);
        conn.execute_batch(
            "PRAGMA journal_mode = DELETE; PRAGMA cache_size = 1; BEGIN;
             INSERT INTO messages (msg_id, thread_id, text, ts, is_outgoing) VALUES ('half', 'u1', 'x', 1, 0);",
        )
        .unwrap();
        for i in 0..200 {
            conn.execute(
                "INSERT INTO messages (msg_id, thread_id, text, ts, is_outgoing) VALUES (?1, 'u1', ?2, 2, 0)",
                rusqlite::params![format!("h{i}"), "y".repeat(800)],
            )
            .unwrap();
        }
        // Snapshot while the transaction is open and has spilled to the main file.
        std::fs::copy(&live_db, dir.path().join("j.db")).unwrap();
        std::fs::copy(live.path().join("j.db-journal"), dir.path().join("j.db-journal")).unwrap();
        conn.execute_batch("ROLLBACK").unwrap();
    }
    let src = dir.path().join("j.db");
    let before = snapshot(dir.path());
    let dst_dir = tempfile::tempdir().unwrap();
    let dst = dst_path(&dst_dir);
    let report = import_history_from_path(&src, &dst).unwrap();
    assert_unchanged(&before, dir.path());
    assert_eq!(report.messages_imported, 1);
    assert_eq!(imported_text(&dst, "half"), None);
}

#[test]
fn a_read_only_source_is_imported_and_stays_read_only() {
    let (dir, src) = source_dir_with("ro.db", |p| write_legacy(&Connection::open(p).unwrap(), 8));
    let mut perms = std::fs::metadata(&src).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&src, perms).unwrap();
    check_untouched_import(dir.path(), &src);
    assert!(std::fs::metadata(&src).unwrap().permissions().readonly());
    let mut perms = std::fs::metadata(&src).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    std::fs::set_permissions(&src, perms).unwrap();
}

#[test]
fn a_json_backup_with_no_threads_is_not_an_error() {
    let (_dir, src) = source_dir_with("export.json", |p| std::fs::write(p, br#"{"threads": []}"#).unwrap());
    let dst_dir = tempfile::tempdir().unwrap();
    let report = import_history_from_path(&src, &dst_path(&dst_dir)).unwrap();
    assert_eq!(report.messages_imported, 0);
}

#[test]
fn a_json_import_does_not_need_a_scratch_directory() {
    let (_dir, src) = source_dir_with("export.json", |p| std::fs::write(p, b"[]").unwrap());
    let dst_dir = tempfile::tempdir().unwrap();
    let missing_root = dst_dir.path().join("no-such-temp");
    import_history_from_path_with_scratch(&src, &dst_path(&dst_dir), &missing_root).unwrap();
    assert!(!missing_root.exists());
}

#[test]
fn picking_the_active_database_itself_says_so_in_vietnamese() {
    let dir = tempfile::tempdir().unwrap();
    let dst = dst_path(&dir);
    drop(MessageStore::open(&dst).unwrap());
    let err = import_history_from_path(Path::new(&dst), &dst).unwrap_err();
    assert!(format!("{err}").contains("đang dùng"), "{err}");
}

#[test]
fn stale_scratch_directories_of_a_killed_import_are_swept_and_fresh_ones_kept() {
    let root = tempfile::tempdir().unwrap();
    let stale = root.path().join("ctdozlite-import-1-0-0");
    let fresh = root.path().join("ctdozlite-import-2-0-0");
    let foreign = root.path().join("someone-else");
    for d in [&stale, &fresh, &foreign] {
        std::fs::create_dir(d).unwrap();
        std::fs::write(d.join("source.db"), b"x").unwrap();
    }
    let two_days_ago = SystemTime::now() - std::time::Duration::from_secs(2 * 24 * 3600);
    for d in [&stale, &foreign] {
        let Ok(handle) = std::fs::File::open(d) else {
            return; // Opening a directory is not supported here (Windows): nothing to age.
        };
        if handle.set_modified(two_days_ago).is_err() {
            return;
        }
    }
    let (_dir, src) = source_dir_with("export.json", |p| std::fs::write(p, b"[]").unwrap());
    let dst_dir = tempfile::tempdir().unwrap();
    import_history_from_path_with_scratch(&src, &dst_path(&dst_dir), root.path()).unwrap();
    assert!(!stale.exists(), "a day-old import directory is removed");
    assert!(fresh.exists(), "a recent one may belong to a running import");
    assert!(foreign.exists(), "only our own prefix is touched");
}
