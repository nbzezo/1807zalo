//! P3: every table goes through the `user_version` ladder; a file database is backed up before a
//! data-rewriting step; a failed step rolls the whole run back. Temp files only, no network.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use zalo_rust::store::MessageStore;
use zalo_rust::store_migration::{self, MigrationReport, SCHEMA_VERSION, STEPS};

type Schema = BTreeMap<String, (String, Vec<String>)>;

/// Every schema object (type and, for tables, the sorted column names), keyed by name.
fn schema_of(conn: &Connection) -> Schema {
    let mut stmt = conn
        .prepare("SELECT type, name FROM sqlite_master WHERE name NOT LIKE 'sqlite_autoindex%'")
        .unwrap();
    let objects: Vec<(String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut out = Schema::new();
    for (kind, name) in objects {
        let mut cols = Vec::new();
        if kind == "table" {
            let mut stmt = conn
                .prepare("SELECT name FROM pragma_table_info(?1)")
                .unwrap();
            cols = stmt
                .query_map([&name], |r| r.get::<_, String>(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            cols.sort();
        }
        out.insert(name, (kind, cols));
    }
    out
}

fn fresh_schema() -> Schema {
    let store = MessageStore::open(":memory:").unwrap();
    schema_of(&store.conn)
}

fn user_version(conn: &Connection) -> i64 {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap()
}

fn table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |r| r.get(0),
    )
    .unwrap()
}

fn has_column(conn: &Connection, table: &str, column: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
        [table, column],
        |r| r.get(0),
    )
    .unwrap()
}

/// The shape a database had when an older app left it at `version` (tables that version knew,
/// without the auxiliary tables of later releases), with one ordinary 1-1 message.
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
    if version >= 7 {
        conn.execute_batch(
            r#"CREATE TRIGGER clear_inactive_backup_media
               AFTER UPDATE OF raw_json, msg_type, text ON messages
               WHEN NEW.raw_json = '{"vanished":true}'
                  OR (NEW.is_outgoing = 1 AND (NEW.msg_type IN ('chat.undo', 'undo')
                      OR TRIM(NEW.text) = '[Tin nhắn đã thu hồi]'))
               BEGIN
                   DELETE FROM backup_media WHERE msg_id = NEW.msg_id;
               END;"#,
        )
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

/// A version-9 database as the previous release left it: every table it knew, but none of the
/// late additions (`message_reminders.claimed_at`, scheduled sends) and no auxiliary module tables.
fn write_released_v9(path: &Path) {
    let store = MessageStore::open(path.to_str().unwrap()).unwrap();
    store
        .conn
        .execute_batch(
            "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
                 VALUES ('m1', 'u1', 'u1', 'An', 'xin chào', 'webchat', 1700000000000, 0, '');
             DROP TABLE personal_task_reminder_deliveries;
             DROP TABLE personal_task_save_operations;
             DROP TABLE personal_task_attachments;
             DROP TABLE personal_task_related;
             DROP TABLE personal_tasks;
             DROP TABLE personal_note_stickies;
             DROP TABLE personal_note_reminder_deliveries;
             DROP TABLE personal_note_attachments;
             DROP TABLE personal_notes;
             DROP TABLE shared_label_links;
             DROP TABLE shared_labels;
             DROP TABLE shared_label_migrations;
             DROP TABLE outbox;
             DROP TABLE outbox_meta;
             DROP TABLE scheduled_messages;
             ALTER TABLE message_reminders DROP COLUMN claimed_at;
             PRAGMA user_version = 9;",
        )
        .unwrap();
}

fn message_text(conn: &Connection, msg_id: &str) -> Option<String> {
    conn.query_row("SELECT text FROM messages WHERE msg_id = ?1", [msg_id], |r| r.get(0))
        .ok()
}

fn bak_files(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().contains(".bak"))
        .collect();
    out.sort();
    out
}

#[test]
fn every_legacy_version_upgrades_to_the_fresh_schema_and_keeps_its_rows() {
    let fresh = fresh_schema();
    for version in 0..=8 {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.db");
        write_legacy(&Connection::open(&path).unwrap(), version);
        let store = MessageStore::open(path.to_str().unwrap()).unwrap();
        assert_eq!(user_version(&store.conn), SCHEMA_VERSION, "from v{version}");
        assert_eq!(schema_of(&store.conn), fresh, "schema after upgrading from v{version}");
        assert_eq!(message_text(&store.conn, "m1").as_deref(), Some("xin chào"), "from v{version}");
    }
}

#[test]
fn a_released_v9_database_gains_every_late_table_and_column() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v9.db");
    write_released_v9(&path);
    let store = MessageStore::open(path.to_str().unwrap()).unwrap();
    assert_eq!(user_version(&store.conn), SCHEMA_VERSION);
    assert!(has_column(&store.conn, "message_reminders", "claimed_at"));
    assert!(table_exists(&store.conn, "scheduled_messages"));
    assert_eq!(schema_of(&store.conn), fresh_schema());
    assert_eq!(message_text(&store.conn, "m1").as_deref(), Some("xin chào"));
}

#[test]
fn a_new_database_has_the_scheduled_sends_table_without_calling_the_scheduler() {
    let store = MessageStore::open(":memory:").unwrap();
    assert!(table_exists(&store.conn, "scheduled_messages"));
    assert!(table_exists(&store.conn, "shared_labels"));
    assert!(table_exists(&store.conn, "personal_tasks"));
}

#[test]
fn the_steps_are_ordered_and_end_at_the_current_version() {
    let versions: Vec<i64> = STEPS.iter().map(|s| s.version).collect();
    assert!(versions.windows(2).all(|w| w[0] < w[1]), "{versions:?}");
    assert_eq!(versions.last().copied(), Some(SCHEMA_VERSION));
    assert_eq!(SCHEMA_VERSION, 24, "the documents opened with Google add exactly one step");
    assert!(!store_migration::needs_backup(23), "v23 -> v24 only adds a table and a trigger");
    assert!(!store_migration::needs_backup(22), "v22 -> v23 only adds tables");
    assert!(!store_migration::needs_backup(18), "v18 -> v19 only adds a column");
    assert!(!store_migration::needs_backup(17), "v17 -> v18 only adds tables and triggers");
    assert!(!store_migration::needs_backup(16), "v16 -> v17 only adds a trigger");
    assert!(!store_migration::needs_backup(15), "v15 -> v16 only adds a column");
    assert!(!store_migration::needs_backup(14), "v14 -> v15 only adds tables and a trigger");
    assert!(!store_migration::needs_backup(13), "v13 -> v14 only adds a table, indexes and triggers");
    assert!(!store_migration::needs_backup(10), "v10 -> v11 only adds tables");
    assert!(!store_migration::needs_backup(11), "v11 -> v12 only adds columns");
    assert!(!store_migration::needs_backup(12), "v12 -> v13 only adds a table");
    // Step 2 also reruns for databases left at 3 or 4 by an older heal.
    assert!(store_migration::step_applies(2, 3) && store_migration::step_applies(2, 4));
    assert!(!store_migration::step_applies(2, 5));
    assert!(store_migration::needs_backup(8));
    assert!(!store_migration::needs_backup(9), "v9 -> v10 only adds tables");
    assert!(!store_migration::needs_backup(SCHEMA_VERSION));
}

#[test]
fn rerunning_on_a_current_database_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("current.db");
    let name = path.to_str().unwrap();
    let first = store_migration::migrate_db_file(name).unwrap();
    assert_eq!(first.from, 0);
    assert_eq!(first.to, SCHEMA_VERSION);
    let before = schema_of(&MessageStore::open_no_migrate(name).unwrap().conn);

    let again = store_migration::migrate_db_file(name).unwrap();
    assert_eq!(
        again,
        MigrationReport { from: SCHEMA_VERSION, to: SCHEMA_VERSION, backup: None }
    );
    assert!(!again.ran());
    let store = MessageStore::open_no_migrate(name).unwrap();
    assert_eq!(schema_of(&store.conn), before);
    assert!(bak_files(dir.path()).is_empty(), "a new database is never backed up");

    // At the current version an open runs no per-module table creation: a table removed behind
    // the ladder's back stays removed (FTS and delete marks are the documented exceptions).
    store
        .conn
        .execute_batch("DROP TABLE shared_label_migrations; DROP TABLE scheduled_messages;")
        .unwrap();
    drop(store);
    let reopened = MessageStore::open(name).unwrap();
    assert!(!table_exists(&reopened.conn, "shared_label_migrations"));
    assert!(!table_exists(&reopened.conn, "scheduled_messages"));
    assert!(table_exists(&reopened.conn, "messages_fts"));
    assert!(table_exists(&reopened.conn, "thread_cuts"));
}

#[test]
fn a_data_rewriting_upgrade_backs_the_file_up_first() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("123_history.db");
    write_legacy(&Connection::open(&path).unwrap(), 8);
    let report = store_migration::migrate_db_file(path.to_str().unwrap()).unwrap();
    let expected = dir.path().join("123_history.db.v8.bak");
    assert_eq!(report.from, 8);
    assert_eq!(report.to, SCHEMA_VERSION);
    assert_eq!(report.backup.as_deref(), Some(expected.as_path()));
    assert_eq!(store_migration::backup_path_for(&path, 8), expected);
    assert_eq!(bak_files(dir.path()), vec![expected.clone()], "no .part file is left");

    let backup = Connection::open(&expected).unwrap();
    assert_eq!(user_version(&backup), 8, "the copy is the pre-upgrade state");
    assert_eq!(message_text(&backup, "m1").as_deref(), Some("xin chào"));
    assert!(!table_exists(&backup, "shared_labels"));
}

#[test]
fn a_schema_only_upgrade_takes_no_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v9.db");
    write_released_v9(&path);
    let report = store_migration::migrate_db_file(path.to_str().unwrap()).unwrap();
    assert_eq!((report.from, report.to, report.backup), (9, SCHEMA_VERSION, None));
    assert!(bak_files(dir.path()).is_empty());
}

#[test]
fn a_failed_backup_aborts_the_upgrade_and_leaves_the_file_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v8.db");
    write_legacy(&Connection::open(&path).unwrap(), 8);
    // A directory where the copy must go makes the backup fail.
    std::fs::create_dir(dir.path().join("v8.db.v8.bak")).unwrap();
    assert!(store_migration::migrate_db_file(path.to_str().unwrap()).is_err());
    assert!(MessageStore::open(path.to_str().unwrap()).is_err());
    let conn = Connection::open(&path).unwrap();
    assert_eq!(user_version(&conn), 8);
    assert!(!table_exists(&conn, "shared_labels"));
    assert_eq!(
        bak_files(dir.path()),
        vec![dir.path().join("v8.db.v8.bak")],
        "no staging file is left"
    );
}

#[test]
fn a_step_failing_midway_rolls_the_whole_run_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v6.db");
    {
        let conn = Connection::open(&path).unwrap();
        write_legacy(&conn, 6);
        conn.execute_batch(
            "INSERT INTO messages VALUES ('r1', 'g123', 'me', 'Tôi', 'Legacy recall', 'chat.undo', 1700000000001, 1, '');
             INSERT INTO threads VALUES ('g123', 'Nhóm', 1, 1700000000001);
             INSERT INTO backup_media (msg_id, data, extension) VALUES ('r1', X'02', 'jpg');
             CREATE TRIGGER trap_u BEFORE UPDATE ON threads WHEN OLD.thread_id = 'g123'
                 BEGIN SELECT RAISE(ABORT, 'trap'); END;
             CREATE TRIGGER trap_d BEFORE DELETE ON threads WHEN OLD.thread_id = 'g123'
                 BEGIN SELECT RAISE(ABORT, 'trap'); END;",
        )
        .unwrap();
    }
    // Step 7 deletes the recalled attachment, step 8 adds client ids, step 9 hits the trap.
    assert!(MessageStore::open(path.to_str().unwrap()).is_err());

    let conn = Connection::open(&path).unwrap();
    assert_eq!(user_version(&conn), 6);
    assert!(!has_column(&conn, "messages", "cli_msg_id"), "step 8 rolled back");
    let kept: bool = conn
        .query_row("SELECT EXISTS(SELECT 1 FROM backup_media WHERE msg_id = 'r1')", [], |r| r.get(0))
        .unwrap();
    assert!(kept, "step 7 rolled back");
    assert!(!table_exists(&conn, "shared_labels"), "table creation rolled back too");
    assert!(!table_exists(&conn, "storage_meta"));
    assert_eq!(message_text(&conn, "m1").as_deref(), Some("xin chào"));
    assert_eq!(message_text(&conn, "r1").as_deref(), Some("Legacy recall"));
    assert!(dir.path().join("v6.db.v6.bak").exists(), "the backup was taken before the steps");

    conn.execute_batch("DROP TRIGGER trap_u; DROP TRIGGER trap_d;").unwrap();
    drop(conn);
    let store = MessageStore::open(path.to_str().unwrap()).unwrap();
    assert_eq!(user_version(&store.conn), SCHEMA_VERSION);
    assert_eq!(schema_of(&store.conn), fresh_schema());
}

#[test]
fn opening_runs_the_same_ladder_as_activation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v8.db");
    write_legacy(&Connection::open(&path).unwrap(), 8);
    let store = MessageStore::open_no_migrate(path.to_str().unwrap()).unwrap();
    let report = store.migrate().unwrap();
    assert_eq!((report.from, report.to), (8, SCHEMA_VERSION));
    assert!(report.backup.is_some());
    assert!(!store.migrate().unwrap().ran());
}

#[test]
fn deleting_an_account_or_its_history_removes_its_upgrade_backups() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = dir.path().join("accounts");
    std::fs::create_dir_all(&accounts).unwrap();
    for name in [
        "123_history.db",
        "123_history.db.v8.bak",
        "123_history.db.v5.bak",
        "123_history.db.v7.bak.part",
        "456_history.db.v8.bak",
        "1234_history.db.v8.bak",
        "123_history.db.v8.bak-wal",
        "123_history.db.v8.bak-shm",
        "123_history.db.v8.bak.part-77-3",
        "123_history.db.vX.bak",
    ] {
        std::fs::write(accounts.join(name), b"x").unwrap();
    }
    zalo_rust::account_manager::delete_saved_account_in(dir.path(), "123").unwrap();
    let left: Vec<String> = bak_files(&accounts)
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, vec!["1234_history.db.v8.bak", "123_history.db.vX.bak", "456_history.db.v8.bak"]);

    let db = accounts.join("456_history.db");
    std::fs::write(&db, b"x").unwrap();
    store_migration::remove_backups_for(&db).unwrap();
    assert!(!accounts.join("456_history.db.v8.bak").exists());
    assert!(db.exists(), "only the copies are removed");
}

#[test]
fn the_backup_includes_rows_still_in_the_write_ahead_log() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wal.db");
    let writer = Connection::open(&path).unwrap();
    writer
        .execute_batch("PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;")
        .unwrap();
    write_legacy(&writer, 8);
    for i in 0..300 {
        writer
            .execute(
                "INSERT INTO messages (msg_id, thread_id, text, ts, is_outgoing) VALUES (?1, 'u1', ?2, ?3, 0)",
                rusqlite::params![format!("w{i}"), "x".repeat(500), 1_700_000_000_000_i64 + i],
            )
            .unwrap();
    }
    // `writer` stays open, so nothing is checkpointed into the main file yet.
    let report = store_migration::migrate_db_file(path.to_str().unwrap()).unwrap();
    let backup = Connection::open(report.backup.unwrap()).unwrap();
    let rows: i64 = backup
        .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 301);
    assert_eq!(user_version(&backup), 8);
    let mode: String = backup.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
    assert_eq!(mode, "delete", "opening the copy leaves no -wal/-shm files");
    drop(writer);
}

#[test]
fn a_step_that_keeps_failing_does_not_copy_the_history_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v8.db");
    {
        let conn = Connection::open(&path).unwrap();
        write_legacy(&conn, 8);
        conn.execute_batch(
            "INSERT INTO threads VALUES ('g123', 'Nhóm', 1, 1700000000001);
             CREATE TRIGGER trap_u BEFORE UPDATE ON threads WHEN OLD.thread_id = 'g123'
                 BEGIN SELECT RAISE(ABORT, 'trap'); END;
             CREATE TRIGGER trap_d BEFORE DELETE ON threads WHEN OLD.thread_id = 'g123'
                 BEGIN SELECT RAISE(ABORT, 'trap'); END;",
        )
        .unwrap();
    }
    assert!(MessageStore::open(path.to_str().unwrap()).is_err());
    let copy = dir.path().join("v8.db.v8.bak");
    Connection::open(&copy)
        .unwrap()
        .execute_batch("CREATE TABLE sentinel (x);")
        .unwrap();
    assert!(MessageStore::open(path.to_str().unwrap()).is_err());
    assert!(
        table_exists(&Connection::open(&copy).unwrap(), "sentinel"),
        "the existing copy is reused, not rewritten"
    );
}

#[test]
fn wiping_legacy_root_history_removes_its_upgrade_backups() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("zalo_history.db.v7.bak"), b"x").unwrap();
    std::fs::write(dir.path().join("other.db.v7.bak"), b"x").unwrap();
    zalo_rust::account_manager::remove_legacy_shared_caches_in(dir.path());
    assert_eq!(bak_files(dir.path()), vec![dir.path().join("other.db.v7.bak")]);
}
