use zalo_rust::account_manager::migrate_legacy_history_in;

#[test]
fn migration_includes_wal_and_preserves_original_and_rowids() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("zalo_history.db");
    let conn = rusqlite::Connection::open(&source).unwrap();
    conn.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
        CREATE TABLE messages(id TEXT PRIMARY KEY, text TEXT);
        INSERT INTO messages(rowid,id,text) VALUES(7,'a','history');",
    )
    .unwrap();
    migrate_legacy_history_in(dir.path(), "123456").unwrap();
    let destination = dir.path().join("accounts/123456_history.db");
    let copy = rusqlite::Connection::open(destination).unwrap();
    assert_eq!(
        copy.query_row("SELECT rowid FROM messages WHERE id='a'", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        7
    );
    assert!(source.exists());
    assert_eq!(
        conn.query_row("SELECT text FROM messages", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "history"
    );
}

#[test]
fn invalid_database_does_not_delete_source_or_publish_destination() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("zalo_history.db");
    std::fs::write(&source, b"not a database").unwrap();
    assert!(migrate_legacy_history_in(dir.path(), "123456").is_err());
    assert_eq!(std::fs::read(&source).unwrap(), b"not a database");
    assert!(!dir.path().join("accounts/123456_history.db").exists());
}


#[test]
fn thread_copy_failure_keeps_history_and_does_not_publish_database() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("zalo_history.db");
    let conn = rusqlite::Connection::open(&source).unwrap();
    conn.execute_batch("CREATE TABLE messages(text TEXT); INSERT INTO messages VALUES('keep');").unwrap();
    std::fs::create_dir(dir.path().join("threads_cache.json")).unwrap();
    assert!(migrate_legacy_history_in(dir.path(), "123456").is_err());
    assert!(source.exists());
    assert!(!dir.path().join("accounts/123456_history.db").exists());
}
