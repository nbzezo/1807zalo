//! F-T10b-3: the Telegram bridge keeps its cache per account and registers the TG→Zalo upload
//! buffer, so quota, conversation delete and the end of the upload all clean it up. SQLite
//! `:memory:` and temp dirs; no network.

use std::path::{Path, PathBuf};
use zalo_rust::persist_queue::delete_and_clean;
use zalo_rust::store::MessageStore;
use zalo_rust::tg_bridge::{account_bridge_root, bridge_dir, ensure_quota, finish_tg_upload, stage_tg_upload};

const A: &str = "100200300";
const B: &str = "400500600";

fn temp_root(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bridge_acct_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn rows(db: &MessageStore, thread: &str) -> i64 {
    db.conn
        .query_row("SELECT COUNT(*) FROM bridge_files WHERE thread_id = ?1", [thread], |r| r.get(0))
        .unwrap_or(0)
}

#[test]
fn each_account_has_its_own_bridge_root() {
    let data = Path::new("data");
    let a = account_bridge_root(data, A).unwrap();
    let b = account_bridge_root(data, B).unwrap();
    assert_ne!(bridge_dir(&a, "42"), bridge_dir(&b, "42"), "same conversation id, separate folders");
    assert!(bridge_dir(&a, "42").starts_with(data.join("accounts").join(A)));
    for bad in ["", "..", "a/b", "1 2"] {
        assert!(account_bridge_root(data, bad).is_none(), "{bad:?}");
    }
}

#[test]
fn a_staged_upload_is_registered_and_removed_when_done() {
    let data = temp_root("staged");
    let root = account_bridge_root(&data, A).unwrap();
    let mut db = MessageStore::open(":memory:").unwrap();
    let staged = stage_tg_upload(&mut db, &root, 1 << 20, "T", (-100, 7), "ảnh.jpg", b"abc").unwrap();
    assert!(staged.path.exists());
    assert_eq!(staged.path.parent().unwrap(), bridge_dir(&root, "T"));
    assert_eq!(rows(&db, "T"), 1, "registered for quota and conversation delete");
    finish_tg_upload(&mut db, &staged);
    assert!(!staged.path.exists(), "the buffer does not outlive the upload");
    assert_eq!(rows(&db, "T"), 0);
}

#[test]
fn a_hostile_file_name_stays_inside_the_conversation_folder() {
    let data = temp_root("hostile");
    let root = account_bridge_root(&data, A).unwrap();
    let mut db = MessageStore::open(":memory:").unwrap();
    for (i, name) in ["..\\..\\x.txt", "../x.txt", "C:x.txt", "a:b.txt", "", "."].iter().enumerate() {
        let staged = stage_tg_upload(&mut db, &root, 1 << 20, "T", (-100, i as i64), name, b"z").unwrap();
        assert_eq!(staged.path.parent().unwrap(), bridge_dir(&root, "T"), "{name:?}");
        finish_tg_upload(&mut db, &staged);
    }
    assert!(!data.join("x.txt").exists() && !root.join("x.txt").exists());
}

#[test]
fn an_upload_in_progress_is_never_evicted_by_the_quota() {
    let data = temp_root("quota");
    let root = account_bridge_root(&data, A).unwrap();
    let mut db = MessageStore::open(":memory:").unwrap();
    let staged = stage_tg_upload(&mut db, &root, 10, "T", (-100, 1), "a.bin", b"12345678").unwrap();
    assert!(ensure_quota(&mut db, 10, 5).is_err(), "no room while the upload runs");
    assert!(staged.path.exists());
    assert!(stage_tg_upload(&mut db, &root, 10, "T", (-100, 2), "b.bin", b"123456").is_err());
    assert_eq!(rows(&db, "T"), 1, "a refused stage registers nothing");
}

#[test]
fn deleting_the_conversation_removes_a_leftover_upload_buffer() {
    let data = temp_root("leftover");
    let root = account_bridge_root(&data, A).unwrap();
    let mut db = MessageStore::open(":memory:").unwrap();
    let staged = stage_tg_upload(&mut db, &root, 1 << 20, "T", (-100, 9), "a.jpg", b"abc").unwrap();
    let report = delete_and_clean(&mut db, &data, A, "T", false, || Ok(())).unwrap();
    assert_eq!(report.bridge_paths.len(), 1);
    assert!(!staged.path.exists(), "a buffer left by a crash goes with the conversation");
}

#[test]
fn delete_cleans_legacy_shared_files_but_never_another_accounts_folder() {
    let data = temp_root("legacy");
    let legacy = bridge_dir(&data, "T").join("old.jpg");
    let other = bridge_dir(&account_bridge_root(&data, B).unwrap(), "T").join("b.jpg");
    for p in [&legacy, &other] {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"x").unwrap();
    }
    let mut db = MessageStore::open(":memory:").unwrap();
    for (id, p) in [("l", &legacy), ("o", &other)] {
        db.conn
            .execute(
                "INSERT INTO bridge_files (msg_id, thread_id, path) VALUES (?1, 'T', ?2)",
                rusqlite::params![id, p.to_string_lossy()],
            )
            .unwrap();
    }
    delete_and_clean(&mut db, &data, A, "T", false, || Ok(())).unwrap();
    assert!(!legacy.exists(), "a file registered by an older version is still removed");
    assert!(other.exists(), "account B's folder is outside account A's cache");
}

#[test]
fn the_bridge_writes_through_the_account_root() {
    let src = std::fs::read_to_string("src/tg_bridge.rs").unwrap().replace("\r\n", "\n");
    assert!(!src.contains("format!(\"tg_{}_{fname}\""), "no unregistered TG→Z buffer");
    assert!(src.contains("stage_tg_upload(") && src.contains("finish_tg_upload("));
    assert!(!src.contains("bridge_dir(&data_dir, ztid)"), "TG→Z uses the account root");
    assert!(src.contains("forward_zalo_to_tg(&mut store, &cache_root,"), "Z→TG uses the account root");
    let pq = std::fs::read_to_string("src/persist_queue.rs").unwrap();
    assert!(pq.contains("remove_account_cache_files("), "delete cleans the account and legacy folders");
}
