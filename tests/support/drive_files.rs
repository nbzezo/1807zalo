//! Chat files on Drive (`drive_store`, `drive_sync`), against the fake Google of the parent module.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use rusqlite::Connection;
use serde_json::json;
use zalo_rust::drive_fetch::{self, Wanted};
use zalo_rust::drive_local::{self, Sweep, Swept};
use zalo_rust::drive_store::{self, Choice, FileState, FileStore, Inbox, Item, Keep, Kind, Large, Origin, Row, RowState, Rule, Scope, When};
use zalo_rust::drive_sync::{is_due, FetchError, Sync, EXPIRED};
use zalo_rust::local_backup::{apply_pending_in, restore};
use zalo_rust::store::{MessageStore, StoredMessage};

use super::{load, runtime, update, Destination, FakeGoogle, Machine, PASSWORD, REFRESH, UIN};

const EMAIL: &str = "an@example.com";
/// 15 March 2026.
const TS: i64 = 1_773_532_800_000;

fn message(id: &str, thread: &str, kind: &str, ts: i64) -> StoredMessage {
    StoredMessage {
        msg_id: id.into(),
        thread_id: thread.into(),
        sender_id: thread.into(),
        sender_name: "An".into(),
        text: "[Tệp]".into(),
        msg_type: kind.into(),
        ts,
        is_outgoing: false,
        raw_json: format!(r#"{{"link_url":"https://file.zdn.vn/{id}"}}"#),
    }
}

fn store() -> FileStore {
    let mut store = FileStore::default();
    store.enable(EMAIL, false, 0).unwrap();
    store
}

fn store_with(change: impl FnOnce(&mut FileStore)) -> FileStore {
    let mut store = store();
    change(&mut store);
    store
}

fn memory(messages: &[StoredMessage]) -> MessageStore {
    let mut db = MessageStore::open(":memory:").unwrap();
    receive(&mut db, messages);
    db
}

/// Store messages of one-to-one chats, and the chats.
fn receive(db: &mut MessageStore, messages: &[StoredMessage]) {
    for message in messages {
        db.upsert_message(message).unwrap();
        db.conn
            .execute("INSERT OR IGNORE INTO threads(thread_id, name, is_group) VALUES (?1, 'An', 0)", [&message.thread_id])
            .unwrap();
    }
}

type Contents = HashMap<String, Result<Vec<u8>, FetchError>>;

/// Zalo as far as the store sees it, and what was asked of it.
#[derive(Default)]
struct Zalo {
    files: Contents,
    asked: Mutex<Vec<String>>,
}

impl Zalo {
    fn with(files: &[(&str, &[u8])]) -> Self {
        let files = files.iter().map(|(id, data)| ((*id).into(), Ok(data.to_vec()))).collect();
        Self { files, ..Default::default() }
    }

    fn get(&self, item: &Item, origin: &Origin, dir: &Path, limit: u64) -> Result<PathBuf, FetchError> {
        self.asked.lock().unwrap().push(item.msg_id.clone());
        assert_eq!(origin.urls, [format!("https://file.zdn.vn/{}", item.msg_id)]);
        let data = self.files[&item.msg_id].clone()?;
        if data.len() as u64 > limit {
            return Err(FetchError::TooLarge(data.len() as u64));
        }
        let path = dir.join("tải về.bin");
        std::fs::write(&path, data).unwrap();
        Ok(path)
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }
}

impl Machine {
    fn db(&self) -> PathBuf {
        self.accounts().join(format!("{UIN}_history.db"))
    }

    fn conn(&self) -> Connection {
        Connection::open(self.db()).unwrap()
    }

    fn receive(&self, messages: &[StoredMessage]) {
        receive(&mut MessageStore::open(self.db().to_str().unwrap()).unwrap(), messages);
    }

    fn keep_files(&self) {
        self.enable(Destination::Drive);
        update(&self.accounts(), UIN, |c| c.files = store()).unwrap();
    }

    fn sync(&self, google: &FakeGoogle, zalo: &Zalo, all: bool) -> anyhow::Result<usize> {
        let drive = google.drive(REFRESH);
        let work = self.root.path().join("work");
        let done = runtime().block_on(
            Sync {
                drive: &drive,
                db: &self.db(),
                uin: UIN,
                work: &work,
                settings: &|| Some((load(&self.accounts(), UIN).unwrap().files, Inbox::default())),
                all,
                cancelled: &AtomicBool::new(false),
                progress: &|_| {},
            }
            .run(&|item, origin, dir, limit| Box::pin(async move { zalo.get(&item, &origin, &dir, limit) })),
        );
        assert!(!work.exists(), "no unsealed copy may stay behind");
        done
    }

    /// Fetch the file of a message back from Drive.
    fn fetch(&self, google: &FakeGoogle, msg_id: &str) -> anyhow::Result<Vec<u8>> {
        let stored = drive_store::find(&self.conn(), msg_id)?.expect("on Drive");
        let (sealed, plain) = (self.root.path().join("sealed"), self.root.path().join("plain"));
        let _ = (std::fs::remove_file(&sealed), std::fs::remove_file(&plain));
        runtime().block_on(google.drive(REFRESH).download(&stored.drive_id, &sealed, &|_, _| {}))?;
        let keys = load(&self.accounts(), UIN)?.files;
        drive_store::open(&keys, &sealed, &plain, &stored.hash, &AtomicBool::new(false))?;
        Ok(std::fs::read(plain)?)
    }
}

fn states(conn: &Connection, thread: &str) -> HashMap<String, FileState> {
    drive_store::thread_files(conn, thread).unwrap().files
}

#[test]
fn files_go_up_sealed_once_and_come_back() {
    let (google, machine) = (FakeGoogle::start(), Machine::new());
    machine.keep_files();
    machine.receive(&[
        message("1", "an", "share.file", TS),
        message("2", "an", "chat.photo", TS + 1),
        message("3", "binh", "chat.photo", TS + 2),
        message("4", "an", "webchat", TS + 3),
    ]);
    let text = "hợp đồng thuê nhà ".repeat(5000).into_bytes();
    let photo: Vec<u8> = (0..50_000u32).flat_map(|n| n.wrapping_mul(2_654_435_761).to_le_bytes()).collect();
    let zalo = Zalo::with(&[("1", &text), ("2", &photo), ("3", &photo)]);
    assert_eq!(machine.sync(&google, &zalo, false).unwrap(), 3);
    assert_eq!(zalo.asked(), ["3", "2", "1"], "newest first");

    let stored: Vec<_> = google.backups();
    assert_eq!(stored.len(), 2, "the same photo is stored once");
    let sizes: Vec<usize> = stored.iter().map(|f| f.data.len()).collect();
    assert!(sizes[0] > photo.len() && sizes[1] < text.len() / 10, "{sizes:?}");
    for file in &stored {
        let name = file.meta["name"].as_str().unwrap();
        assert!(name.len() == 32 + ".1807file".len() && name.ends_with(".1807file"), "{name}");
        assert!(!file.meta.to_string().contains(UIN));
        assert!(!file.data.windows(12).any(|w| text.starts_with(w) || photo.starts_with(w)));
    }
    let folders: Vec<_> = {
        let state = google.state.lock().unwrap();
        let folders = state.files.iter().filter(|f| !f.meta["mimeType"].is_null());
        folders.map(|f| (f.id.clone(), f.meta["name"].as_str().unwrap().to_owned(), f.meta["parents"][0].clone())).collect()
    };
    assert_eq!(folders.len(), 4);
    assert_eq!((folders[0].1.as_str(), folders[1].1.as_str(), folders[3].1.as_str()), ("1807zalo Backup", "Kho file", "2026-03"));
    assert!(folders.windows(2).all(|pair| pair[1].2 == pair[0].0.as_str()), "nested");
    assert_eq!(stored[0].meta["parents"][0], folders[3].0.as_str());

    assert_eq!(machine.fetch(&google, "1").unwrap(), text);
    assert_eq!(machine.fetch(&google, "3").unwrap(), photo);
    assert_eq!(machine.sync(&google, &zalo, false).unwrap(), 0);
    let drive = google.drive(REFRESH);
    assert!(runtime().block_on(drive.list(UIN, None)).unwrap().is_empty(), "never taken for a backup");
    assert!(runtime().block_on(drive.has_stored(UIN)).unwrap());
    assert!(!runtime().block_on(drive.has_stored("999")).unwrap());
}

#[test]
fn a_new_machine_opens_the_files_after_a_restore_only() {
    let (google, old, new) = (FakeGoogle::start(), Machine::new(), Machine::new());
    old.keep_files();
    old.receive(&[message("1", "an", "share.file", TS)]);
    drive_store::set_choice(&old.conn(), "nhom", Some(Choice::Never)).unwrap();
    old.sync(&google, &Zalo::with(&[("1", b"noi dung")]), false).unwrap();
    old.run(Some(&google), false).unwrap();

    let refused = FileStore::default().enable(EMAIL, true, 0).unwrap_err().to_string();
    assert!(refused.contains("khôi phục"), "{refused}");

    let backup = runtime().block_on(google.drive(REFRESH).list(UIN, None)).unwrap().remove(0);
    let file = new.root.path().join("tải.1807backup");
    runtime().block_on(google.drive(REFRESH).download(&backup.id, &file, &|_, _| {})).unwrap();
    let done = restore(&new.paths(), UIN, &file, PASSWORD, &AtomicBool::new(false), &|_| {}).unwrap();
    assert!(done.threads > 0 && done.drive_files > 0, "{done:?}");
    let key = serde_json::to_value(load(&old.accounts(), UIN).unwrap().files).unwrap()["keys"][0].to_string();
    for entry in walk(new.root.path()) {
        let raw = std::fs::read(&entry).unwrap();
        assert!(entry.ends_with("auto_backup.json") || !contains(&raw, key.trim_matches('"')), "{}", entry.display());
    }
    assert_eq!(apply_pending_in(new.root.path()), 1);
    assert_eq!(new.fetch(&google, "1").unwrap(), b"noi dung");
    assert_eq!(drive_store::choices(&new.conn()).unwrap()["nhom"], Choice::Never);
    let mut files = load(&new.accounts(), UIN).unwrap().files;
    assert!(files.enabled && files.has_key());
    files.enable(EMAIL, true, 0).unwrap();
    assert!(files.enable("khac@example.com", false, 0).unwrap_err().to_string().contains(EMAIL));
}

fn contains(raw: &[u8], text: &str) -> bool {
    raw.windows(text.len()).any(|w| w == text.as_bytes())
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(walk(&path));
        } else {
            found.push(path);
        }
    }
    found
}

#[test]
fn a_restore_keeps_what_went_up_since_the_backup() {
    let (google, machine) = (FakeGoogle::start(), Machine::new());
    machine.keep_files();
    machine.receive(&[message("1", "an", "share.file", TS)]);
    machine.run(Some(&google), false).unwrap();
    machine.sync(&google, &Zalo::with(&[("1", b"moi")]), false).unwrap();
    drive_store::set_choice(&machine.conn(), "nhom", Some(Choice::Always)).unwrap();
    let backup = runtime().block_on(google.drive(REFRESH).list(UIN, None)).unwrap().remove(0);
    let file = machine.root.path().join("tải.1807backup");
    runtime().block_on(google.drive(REFRESH).download(&backup.id, &file, &|_, _| {})).unwrap();
    restore(&machine.paths(), UIN, &file, PASSWORD, &AtomicBool::new(false), &|_| {}).unwrap();
    assert_eq!(apply_pending_in(machine.root.path()), 1);
    assert_eq!(machine.fetch(&google, "1").unwrap(), b"moi");
    assert_eq!(drive_store::choices(&machine.conn()).unwrap()["nhom"], Choice::Always);
}

#[test]
fn the_tab_decides_unless_the_user_did() {
    let store = store();
    let split = |known| Inbox {
        uin: UIN.into(),
        split: true,
        known,
        other: HashSet::from(["g77".to_owned(), "55".to_owned()]),
    };
    let of = |inbox: &Inbox, choice, thread, group| inbox.scope(&store, choice, thread, group);
    let tabs = split(true);
    assert_eq!(of(&tabs, None, "11", false), Scope::New);
    assert_eq!(of(&tabs, None, "22", true), Scope::New);
    assert_eq!(of(&tabs, None, "77", true), Scope::Ask);
    assert_eq!(of(&tabs, None, "55", false), Scope::Ask);
    assert_eq!(of(&tabs, Some(Choice::Later), "55", false), Scope::Ask);
    assert_eq!(of(&tabs, Some(Choice::Always), "77", true), Scope::All);
    assert_eq!(of(&tabs, Some(Choice::Never), "11", false), Scope::Never);
    assert_eq!(of(&split(false), None, "11", false), Scope::Ask, "the tabs are not known yet");
    assert_eq!(of(&split(false), Some(Choice::Always), "11", false), Scope::All);
    let plain = Inbox::default();
    assert_eq!(of(&plain, None, "11", false), Scope::New);
    assert_eq!(of(&plain, None, "22", true), Scope::Ask);
    let closed = store_with(|s| (s.priority, s.other) = (Rule::Never, Rule::Auto));
    assert_eq!(tabs.scope(&closed, None, "11", false), Scope::Never);
    assert_eq!(tabs.scope(&closed, None, "77", true), Scope::New);
}

#[test]
fn only_wanted_files_are_next() {
    let db = memory(&[
        message("cũ", "an", "share.file", 100),
        message("mới", "an", "share.file", 300),
        message("ảnh", "an", "chat.photo", 400),
        message("hỏi", "nhom", "share.file", 500),
        message("trước", "luon", "share.file", 50),
    ]);
    let store = store_with(|s| (s.photos, s.since_ms) = (false, 200));
    let scope = |thread: &str, _| match thread {
        "nhom" => Scope::Ask,
        "luon" => Scope::All,
        _ => Scope::New,
    };
    let next = |now| drive_store::next_item(&db.conn, &store, now, &scope).unwrap().map(|i| i.msg_id);
    assert_eq!(drive_store::totals(&db.conn, &store, &scope).unwrap().waiting, 2);
    assert_eq!(next(0).as_deref(), Some("mới"));
    db.conn.execute("DELETE FROM threads WHERE thread_id = 'an'", []).unwrap();
    assert_eq!(next(0).as_deref(), Some("trước"), "a chat the app does not list yet is left alone");
    db.conn.execute("INSERT INTO threads(thread_id, name, is_group) VALUES ('an', 'An', 0)", []).unwrap();
    drive_store::record_failure(&db.conn, "mới", "lỗi", 0, true).unwrap();
    assert_eq!(next(0).as_deref(), Some("trước"), "a failed file waits its turn");
    assert_eq!(next(60).as_deref(), Some("mới"));
    drive_store::note_size(&db.conn, "mới", 101 * 1024 * 1024).unwrap();
    assert_eq!(next(60).as_deref(), Some("trước"), "a large file waits for the user");
    assert!(drive_store::request(&db.conn, "hỏi").unwrap());
    assert_eq!(next(60).as_deref(), Some("hỏi"), "asked for: first, whatever the conversation");
    drive_store::give_up(&db.conn, "hỏi", "").unwrap();
    assert_eq!(states(&db.conn, "nhom")["hỏi"], FileState::Skipped { error: String::new() });
    for _ in 0..6 {
        drive_store::record_failure(&db.conn, "trước", "không đọc được", 0, true).unwrap();
        drive_store::record_failure(&db.conn, "mới", "hết chỗ", 0, false).unwrap();
    }
    assert_eq!(states(&db.conn, "luon")["trước"], FileState::Skipped { error: "không đọc được".into() });
    assert!(matches!(states(&db.conn, "an")["mới"], FileState::Waiting { .. }), "Drive's fault never counts");
    assert!(drive_store::request(&db.conn, "trước").unwrap(), "the user may try again");
}

#[test]
fn large_expired_and_offline_files() {
    let (google, machine) = (FakeGoogle::start(), Machine::new());
    machine.keep_files();
    update(&machine.accounts(), UIN, |c| c.files.large_mb = 1).unwrap();
    machine.receive(&[
        message("lớn", "an", "chat.video", TS + 2),
        message("hết", "an", "share.file", TS + 1),
        message("nhỏ", "an", "share.file", TS),
    ]);
    let big = vec![7u8; 2 * 1024 * 1024];
    let mut zalo = Zalo::with(&[("lớn", &big), ("nhỏ", b"abc")]);
    zalo.files.insert("hết".into(), Err(FetchError::Gone));
    assert_eq!(machine.sync(&google, &zalo, false).unwrap(), 1);
    assert_eq!(zalo.asked(), ["lớn", "hết", "nhỏ"]);
    let conn = machine.conn();
    let seen = states(&conn, "an");
    assert_eq!(seen["lớn"], FileState::Waiting { bytes: Some(big.len() as u64), error: String::new() });
    assert_eq!(seen["hết"], FileState::Skipped { error: EXPIRED.into() });
    assert_eq!(seen["nhỏ"], FileState::Stored { bytes: 3 });
    assert!(load(&machine.accounts(), UIN).unwrap().files.is_large(big.len() as u64));
    assert_eq!(machine.sync(&google, &zalo, true).unwrap(), 0, "it is not fetched again and again");
    assert!(zalo.asked().is_empty());
    drive_store::request(&conn, "lớn").unwrap();
    assert_eq!(machine.sync(&google, &zalo, false).unwrap(), 1);

}

#[test]
fn a_lost_connection_ends_the_run_but_one_dead_link_does_not() {
    let (google, machine) = (FakeGoogle::start(), Machine::new());
    machine.keep_files();
    let ids = ["a", "b", "c", "d"];
    machine.receive(&ids.map(|id| message(id, "an", "share.file", TS)));
    let mut zalo = Zalo::default();
    for id in ids {
        zalo.files.insert(id.into(), Err(FetchError::Offline));
    }
    machine.sync(&google, &zalo, false).unwrap_err();
    assert_eq!(zalo.asked().len(), 3, "without a connection the run ends");
    let attempts = |id: &str| -> i64 {
        machine.conn().query_row("SELECT attempts FROM drive_items WHERE msg_id = ?1", [id], |r| r.get(0)).unwrap()
    };
    assert_eq!(ids.map(attempts), [0; 4]);

    drive_store::retry_now(&machine.conn()).unwrap();
    machine.conn().execute("UPDATE drive_items SET ts = ts + 1 WHERE msg_id = 'a'", []).unwrap();
    for id in ["b", "c", "d"] {
        zalo.files.insert(id.into(), Ok(id.into()));
    }
    assert_eq!(machine.sync(&google, &zalo, false).unwrap(), 3);
    assert_eq!(attempts("a"), 1);
}

#[test]
fn a_full_drive_stops_the_run_and_loses_nothing() {
    let (google, machine) = (FakeGoogle::start(), Machine::new());
    machine.keep_files();
    machine.receive(&[message("1", "an", "share.file", TS), message("2", "an", "share.file", TS + 1)]);
    let zalo = Zalo::with(&[("1", b"mot"), ("2", b"hai")]);
    google.state.lock().unwrap().quota_full = true;
    let error = machine.sync(&google, &zalo, false).unwrap_err().to_string();
    assert!(error.contains("hết dung lượng"), "{error}");
    assert_eq!(zalo.asked(), ["2"]);
    google.state.lock().unwrap().quota_full = false;
    machine.conn().execute("UPDATE drive_items SET next_try = 0", []).unwrap();
    assert_eq!(machine.sync(&google, &zalo, false).unwrap(), 2);
    google.state.lock().unwrap().corrupt = true;
    machine.receive(&[message("3", "an", "share.file", TS + 2)]);
    assert_eq!(machine.sync(&google, &Zalo::with(&[("3", b"ba")]), false).unwrap(), 0);
    assert!(drive_store::find(&machine.conn(), "3").unwrap().is_none(), "an unchecked copy does not count");
}

#[test]
fn asked_for_files_go_up_although_the_settings_wait() {
    let (google, machine) = (FakeGoogle::start(), Machine::new());
    machine.keep_files();
    update(&machine.accounts(), UIN, |c| c.files.when = When::Manual).unwrap();
    machine.receive(&[message("1", "an", "share.file", TS), message("2", "an", "share.file", TS + 1)]);
    let zalo = Zalo::with(&[("1", b"mot"), ("2", b"hai")]);
    assert_eq!(machine.sync(&google, &zalo, false).unwrap(), 0);
    drive_store::request(&machine.conn(), "1").unwrap();
    assert_eq!(machine.sync(&google, &zalo, false).unwrap(), 1);
    assert_eq!(machine.sync(&google, &zalo, true).unwrap(), 1);
    let daily = store_with(|s| (s.when, s.last_run) = (When::Daily, 1_000_000));
    assert!(!is_due(&daily, 1_000_000 + 3600) && is_due(&daily, 1_000_000 + 86_400) && is_due(&daily, 5));
}

#[test]
fn recalled_files_leave_drive_and_deleted_rows_keep_theirs() {
    let (google, machine) = (FakeGoogle::start(), Machine::new());
    machine.keep_files();
    machine.receive(&[
        message("1", "an", "share.file", TS),
        message("2", "an", "share.file", TS + 1),
        message("3", "an", "share.file", TS + 2),
    ]);
    let zalo = Zalo::with(&[("1", b"chung"), ("2", b"chung"), ("3", b"rieng")]);
    machine.sync(&google, &zalo, false).unwrap();
    let conn = machine.conn();
    let vanish = |id: &str| {
        conn.execute(r#"UPDATE messages SET raw_json = '{"vanished":true}' WHERE msg_id = ?1"#, [id]).unwrap();
    };
    vanish("1");
    machine.sync(&google, &zalo, false).unwrap();
    assert_eq!(google.backups().len(), 2, "the other message still uses it");
    vanish("2");
    conn.execute("DELETE FROM messages WHERE msg_id = '3'", []).unwrap();
    machine.sync(&google, &zalo, false).unwrap();
    assert_eq!(google.backups().len(), 1);
    machine.receive(&[message("3", "an", "share.file", TS + 2)]);
    assert_eq!(machine.fetch(&google, "3").unwrap(), b"rieng", "history loaded again finds its file");
}

#[test]
fn the_list_follows_the_messages() {
    let mut db = memory(&[message("tạm", "an", "share.file", 5), message("chữ", "an", "webchat", 6)]);
    db.conn.execute("UPDATE messages SET msg_id = 'thật' WHERE msg_id = 'tạm'", []).unwrap();
    db.conn.execute("UPDATE messages SET msg_type = 'chat.photo' WHERE msg_id = 'chữ'", []).unwrap();
    db.upsert_message(&message("xóa", "an", "chat.voice", 7)).unwrap();
    db.conn.execute("DELETE FROM messages WHERE msg_id = 'xóa'", []).unwrap();
    let mut listed: Vec<String> = states(&db.conn, "an").into_keys().collect();
    listed.sort();
    assert_eq!(listed, ["chữ", "thật"]);
}

#[test]
fn an_older_database_lists_its_files_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cũ.db");
    let mut db = MessageStore::open(path.to_str().unwrap()).unwrap();
    db.upsert_message(&message("1", "an", "chat.video.msg", 5)).unwrap();
    db.upsert_message(&message("2", "an", "webchat", 6)).unwrap();
    db.conn
        .execute_batch("DROP TABLE drive_items; DROP TABLE drive_files; DROP TABLE drive_threads; PRAGMA user_version = 17;")
        .unwrap();
    drop(db);
    let db = MessageStore::open(path.to_str().unwrap()).unwrap();
    assert_eq!(states(&db.conn, "an").into_keys().collect::<Vec<_>>(), ["1"]);
}

/// What the server sends for a file, photo, video and voice message, and for a text and a link.
fn live_messages() -> serde_json::Value {
    let msg = |id: &str, from: &str, to: &str, kind: &str, content: serde_json::Value| {
        json!({"msgId": id, "cliMsgId": format!("c{id}"), "uidFrom": from, "idTo": to, "dName": "An",
               "msgType": kind, "ts": format!("{}", TS + id.parse::<i64>().unwrap()), "content": content})
    };
    json!({"error_code": 0, "data": {"msgs": [
        msg("9001", "11", "0", "share.file", json!({"title": "Hợp đồng.docx", "href": "https://file-1.dlfl.vn/a"})),
        msg("9002", "0", "11", "share.file", json!({"title": "Báo giá.pdf", "href": "https://file-1.dlfl.vn/b"})),
        msg("9003", "11", "0", "chat.photo", json!({"title": "Nhà mới", "description": "Nhà mới", "href": "https://photo-stal-1.zdn.vn/c.jpg", "thumb": "https://photo-stal-1.zdn.vn/t.jpg"})),
        msg("9004", "11", "0", "chat.video.msg", json!({"href": "https://video-1.dlmd.me/d.mp4", "thumb": "https://photo-stal-1.zdn.vn/v.jpg"})),
        msg("9005", "11", "0", "chat.voice", json!({"href": "https://voice-1.dlfl.vn/e.m4a"})),
        msg("9006", "11", "0", "webchat", json!("[Tập tin] chỉ là chữ")),
        msg("9007", "11", "0", "chat.recommended", json!({"title": "Tin mới", "description": "x", "href": "https://example.com/tin"})),
    ]}})
}

fn kinds(conn: &Connection) -> Vec<(String, String)> {
    let mut found = conn.prepare("SELECT msg_id, kind FROM drive_items ORDER BY msg_id").unwrap();
    let rows = found.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    rows.map(Result::unwrap).collect()
}

/// Files, photos, videos and voice messages of a conversation as the app itself stores them.
const LIVE_KINDS: [(&str, &str); 5] =
    [("9001", "document"), ("9002", "document"), ("9003", "photo"), ("9004", "video"), ("9005", "voice")];

fn listed() -> Vec<(String, String)> {
    LIVE_KINDS.iter().map(|(id, kind)| ((*id).into(), (*kind).into())).collect()
}

/// Messages that come in or go out live are stored without their type, unlike those of a backup.
#[test]
fn files_of_live_messages_are_listed() {
    let mut threads = Vec::new();
    zalo_rust::chat::merge_previews_for_account(&mut threads, &live_messages(), Some("22"));
    let mut db = MessageStore::open(":memory:").unwrap();
    zalo_rust::store::persist_threads(&mut db, &threads).unwrap();
    assert_eq!(kinds(&db.conn), listed());
    let files = drive_store::thread_files(&db.conn, &threads[0].id).unwrap();
    for message in &threads[0].messages {
        let known = files.row(None, &[&message.id]).is_some();
        assert_eq!(known, LIVE_KINDS.iter().any(|(id, _)| *id == message.id), "{}", message.text);
    }
    assert_eq!(drive_store::origin(&db.conn, "9001").unwrap().urls, ["https://file-1.dlfl.vn/a"]);
    zalo_rust::store::persist_threads(&mut db, &threads).unwrap();
    assert_eq!(kinds(&db.conn), listed(), "saving again changes nothing");
}

/// The label of a file may only arrive with the server's copy of the message.
#[test]
fn a_file_is_listed_once_its_link_is_known_and_keeps_its_state() {
    let mut own = message("1", "an", "chat.text", 5);
    own.raw_json = String::new();
    let mut broken = message("2", "an", "chat.text", 6);
    broken.raw_json = "{".into();
    let db = memory(&[own, broken]);
    assert!(kinds(&db.conn).is_empty());
    let label = r#"{"link_src":"Tập tin Zalo","link_url":"https://file.zdn.vn/1"}"#;
    db.conn.execute("UPDATE messages SET raw_json = ?1 WHERE msg_id = '1'", [label]).unwrap();
    assert_eq!(kinds(&db.conn), [("1".to_owned(), "document".to_owned())]);
    db.conn.execute("UPDATE drive_items SET state = 1", []).unwrap();
    db.conn.execute("UPDATE OR REPLACE messages SET text = 'x' WHERE msg_id = '1'", []).unwrap();
    let state: i64 = db.conn.query_row("SELECT state FROM drive_items", [], |r| r.get(0)).unwrap();
    assert_eq!(state, 1);
}

/// Version 0.27.0 and before listed files by the message type alone.
#[test]
fn an_upgrade_lists_the_live_files_that_were_missed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cũ.db");
    let mut threads = Vec::new();
    zalo_rust::chat::merge_previews_for_account(&mut threads, &live_messages(), Some("22"));
    let mut db = MessageStore::open(path.to_str().unwrap()).unwrap();
    zalo_rust::store::persist_threads(&mut db, &threads).unwrap();
    db.conn
        .execute_batch(
            "DROP TRIGGER drive_items_added; DROP TRIGGER drive_items_typed;
             CREATE TRIGGER drive_items_added AFTER INSERT ON messages WHEN NEW.msg_type = 'chat.file' BEGIN SELECT 1; END;
             DELETE FROM drive_items WHERE msg_id != '9001'; UPDATE drive_items SET state = 1; PRAGMA user_version = 19;",
        )
        .unwrap();
    drop(db);
    let db = MessageStore::open(path.to_str().unwrap()).unwrap();
    assert_eq!(kinds(&db.conn), listed());
    let files = drive_store::thread_files(&db.conn, "11").unwrap().files;
    assert!(matches!(files["9001"], FileState::Stored { .. }), "what is on Drive stays so");
    db.conn
        .execute("INSERT INTO messages(msg_id, thread_id, msg_type, raw_json) VALUES ('9100', '11', 'chat.text', ?1)",
            [r#"{"link_src":"Tập tin Zalo"}"#])
        .unwrap();
    assert_eq!(kinds(&db.conn).len(), 6, "the new trigger replaced the old one");
}

/// A file the user sent or saved goes up from there; one that was changed since does not.
#[test]
fn the_users_own_copy_comes_first() {
    let dir = tempfile::tempdir().unwrap();
    let own = dir.path().join("nginx-audio.log");
    std::fs::write(&own, "gốc").unwrap();
    let mut photo = message("3", "an", "chat.photo", 3);
    photo.raw_json = r#"{"link_url":"https://file.zdn.vn/1"}"#.into();
    let db = memory(&[message("1", "an", "share.file", 1), message("2", "an", "share.file", 2), photo]);
    let local = |id| drive_store::origin(&db.conn, id).unwrap().local;
    assert!(local("1").is_none());
    drive_store::record_failure(&db.conn, "1", "lỗi", 1_000, true).unwrap();
    drive_store::remember_source(&db.conn, &["https://file.zdn.vn/1", ""], &own).unwrap();
    let next: i64 = db.conn.query_row("SELECT next_try FROM drive_items WHERE msg_id = '1'", [], |r| r.get(0)).unwrap();
    assert_eq!(next, 0, "a file that failed is tried again at once");
    let found = local("1").unwrap();
    assert_eq!((found.path.clone(), found.bytes), (own.clone(), 5));
    let copy = dir.path().join("bản sao");
    assert!(found.copy_to(&copy));
    assert_eq!(std::fs::read(&copy).unwrap(), "gốc".as_bytes());
    assert!(local("2").is_none(), "another message");
    assert!(local("3").is_none(), "a saved photo may be a smaller one");
    drive_store::remember_source(&db.conn, &["2"], &own).unwrap();
    assert!(local("2").is_some(), "a sent file is known by its message id");
    std::fs::write(&own, "đã sửa").unwrap();
    assert!(local("1").is_none() && local("2").is_none());
    let late = dir.path().join("muộn");
    assert!(!found.copy_to(&late) && !late.exists());
}

/// A server that sends every request on to `/tep`, on the same machine, which is not a Zalo host.
fn redirecting_server() -> String {
    use std::io::{Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0u8; 4096];
            let read = stream.read(&mut request).unwrap();
            let answer = if request[..read].starts_with(b"GET /tep ") {
                "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nlog"
            } else {
                "HTTP/1.1 302 Found\r\nLocation: /tep\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            };
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    address
}

/// A refused redirect is told apart from a missing connection; asking for the file follows it, as
/// opening the file does.
#[test]
fn another_host_is_only_followed_when_the_user_asked() {
    let session = zalo_rust::session::Session::new(false, false, false).unwrap();
    let address = redirecting_server();
    runtime().block_on(async {
        let refused = session.media_store_client(false).unwrap().get(&address).send().await.unwrap_err();
        assert_eq!(zalo_rust::endpoints::refused_redirect_host(&refused).as_deref(), Some("127.0.0.1"));
        let found = session.media_store_client(true).unwrap().get(&address).send().await.unwrap();
        assert_eq!(found.text().await.unwrap(), "log");
        let offline = session.media_store_client(true).unwrap().get("http://127.0.0.1:1/").send().await.unwrap_err();
        assert!(zalo_rust::endpoints::refused_redirect_host(&offline).is_none());
    });
}

#[test]
fn only_links_of_zalo_are_fetched_unasked() {
    let mut own = message("1", "an", "chat.photo", 1);
    own.raw_json = r#"{"link_url":"https://photo.zdn.vn/nho.jpg","photo_original_url":"https://photo.zdn.vn/goc.jpg"}"#.into();
    let mut foreign = message("2", "an", "share.file", 2);
    foreign.raw_json = r#"{"link_url":"https://zdn.vn.example.com/a"}"#.into();
    let mut plain = message("3", "an", "share.file", 3);
    plain.raw_json = r#"{"link_url":"http://file.zdn.vn/a"}"#.into();
    let mut video = message("4", "an", "chat.video", 4);
    video.raw_json = r#"{"link_url":"https://video-1.dlmd.me/a.mp4"}"#.into();
    let db = memory(&[own, foreign, plain, video]);
    let urls = |id| drive_store::origin(&db.conn, id).unwrap().urls;
    assert_eq!(urls("1"), ["https://photo.zdn.vn/goc.jpg", "https://photo.zdn.vn/nho.jpg"]);
    assert!(urls("2").is_empty() && urls("3").is_empty());
    let link = |id| drive_store::origin(&db.conn, id).unwrap().link;
    assert_eq!(link("2").as_deref(), Some("https://zdn.vn.example.com/a"), "known, for when the user asks");
    assert_eq!(urls("4").len(), 1);
    let known = zalo_rust::endpoints::is_zalo_media_url;
    for host in ["flchat.vn", "pchat.vn", "mdchat.me", "dlfl.info"] {
        assert!(known(&format!("https://file-stal-11.{host}/a")), "{host}");
    }
    for url in ["http://file-stal-11.flchat.vn/a", "https://flchat.vn.example.com/a", "https://xflchat.vn/a"] {
        assert!(!known(url), "{url}");
    }
    let cookies = zalo_rust::endpoints::is_trusted_zalo_cookie_host;
    assert!(!cookies("https://file-stal-11.flchat.vn/a"), "never gets the session");
}

/// Files refused because of a host that is known now wait again; others keep their state.
#[test]
fn an_upgrade_retries_files_of_a_host_known_since() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cũ.db");
    let mut db = MessageStore::open(path.to_str().unwrap()).unwrap();
    let files: Vec<_> = (1..=4).map(|n| message(&n.to_string(), "an", "share.file", n)).collect();
    receive(&mut db, &files);
    db.conn
        .execute_batch(
            "UPDATE drive_items SET state = 2, attempts = 6, next_try = 99, error = 'Tệp nằm ở máy chủ khác (file-stal-11.flchat.vn), bấm Thử lại để vẫn lưu' WHERE msg_id = '1';
             UPDATE drive_items SET state = 2, attempts = 6, next_try = 99, error = 'Tệp nằm ở máy chủ khác (a.example.com), bấm Thử lại để vẫn lưu' WHERE msg_id = '2';
             UPDATE drive_items SET state = 2 WHERE msg_id = '3';
             UPDATE drive_items SET state = 1 WHERE msg_id = '4';
             PRAGMA user_version = 21;",
        )
        .unwrap();
    drop(db);
    let db = MessageStore::open(path.to_str().unwrap()).unwrap();
    let rows: Vec<(i64, i64, i64)> = db.conn
        .prepare("SELECT state, attempts, next_try FROM drive_items ORDER BY msg_id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(rows, [(0, 0, 0), (2, 6, 99), (2, 0, 0), (1, 0, 0)]);
}

#[test]
fn a_damaged_or_foreign_file_does_not_open() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    std::fs::write(at("a"), b"abc").unwrap();
    let never = AtomicBool::new(false);
    let own = store();
    let sealed = drive_store::seal(&own, drive_store::Kind::Document, &at("a"), &at("s"), &never).unwrap();
    let foreign = drive_store::open(&store(), &at("s"), &at("p"), &sealed.hash, &never).unwrap_err().to_string();
    assert!(foreign.contains("chưa có khóa"), "{foreign}");
    let mut both = store();
    both.adopt(own.clone());
    drive_store::open(&both, &at("s"), &at("p"), &sealed.hash, &never).unwrap();
    std::fs::remove_file(at("p")).unwrap();
    let mut raw = std::fs::read(at("s")).unwrap();
    let last = raw.len() - 1;
    raw[last] ^= 1;
    std::fs::write(at("s"), raw).unwrap();
    assert!(drive_store::open(&own, &at("s"), &at("p"), &sealed.hash, &never).is_err());
    assert!(!at("p").exists());
    assert!(!store_with(|s| s.large = Large::Always).is_large(u64::from(u32::MAX)));
}

/// Bring the file behind `url` back to `target`, as a click on it does.
fn open_again(machine: &Machine, google: &FakeGoogle, wanted: &Wanted, target: &Path, stop: bool) -> anyhow::Result<()> {
    let found = drive_fetch::find(&machine.conn(), wanted)?.expect("on Drive");
    let keys = load(&machine.accounts(), UIN)?.files;
    let cancelled = std::sync::Arc::new(AtomicBool::new(stop));
    let drive = google.drive(REFRESH);
    runtime().block_on(drive_fetch::fetch(&drive, &keys, &found.stored, target, &cancelled, &|_, _| {}))
}

fn link(url: &str) -> Wanted {
    Wanted { url: url.into(), msg_id: None }
}

#[test]
fn a_file_is_found_by_every_link_of_its_message() {
    let (google, machine) = (FakeGoogle::start(), Machine::new());
    machine.keep_files();
    let mut photo = message("1", "an", "chat.photo", TS);
    photo.raw_json = r#"{"link_url":"https://file.zdn.vn/1","link_thumb":"https://file.zdn.vn/nho?a=1&b=2"}"#.into();
    let mut other = message("2", "an", "share.file", TS + 1);
    other.text = "https://file.zdn.vn/1 https://file.zdn.vn/khac".into();
    other.raw_json = r#"{"link_url":"https://file.zdn.vn/2","link_title":"https://file.zdn.vn/khac"}"#.into();
    machine.receive(&[photo, other, message("3", "an", "share.file", TS + 2)]);
    let mut zalo = Zalo::with(&[("1", b"anh"), ("2", b"tep")]);
    zalo.files.insert("3".into(), Err(FetchError::Gone));
    machine.sync(&google, &zalo, false).unwrap();

    let conn = machine.conn();
    let id = |wanted: &Wanted| drive_fetch::find(&conn, wanted).unwrap().map(|found| found.msg_id);
    assert_eq!(id(&link("https://file.zdn.vn/1")).as_deref(), Some("1"));
    assert_eq!(id(&link("https://file.zdn.vn/nho?a=1&b=2")).as_deref(), Some("1"));
    assert_eq!(id(&link("backup-media:2")).as_deref(), Some("2"));
    assert_eq!(id(&Wanted { url: String::new(), msg_id: Some("2".into()) }).as_deref(), Some("2"));
    for missing in ["https://file.zdn.vn/3", "https://file.zdn.vn/khac", "https://file.zdn.vn/", ""] {
        assert_eq!(id(&link(missing)), None, "{missing}");
    }
    let found = drive_fetch::find(&conn, &link("https://file.zdn.vn/1")).unwrap().unwrap();
    assert_eq!((found.kind, found.thumb.as_deref()), (Kind::Photo, Some("https://file.zdn.vn/nho?a=1&b=2")));
}

#[test]
fn only_a_whole_and_checked_file_reaches_its_place() {
    let (google, machine) = (FakeGoogle::start(), Machine::new());
    machine.keep_files();
    machine.receive(&[message("1", "an", "share.file", TS)]);
    machine.sync(&google, &Zalo::with(&[("1", b"noi dung")]), false).unwrap();
    let wanted = link("https://file.zdn.vn/1");
    let dir = machine.root.path().join("tệp");
    let target = dir.join("hợp đồng.pdf");
    let names = || walk(&dir).len();

    let stopped = open_again(&machine, &google, &wanted, &target, true).unwrap_err().to_string();
    assert_eq!(stopped, "Đã dừng tác vụ");
    assert_eq!(names(), 0);
    open_again(&machine, &google, &wanted, &target, false).unwrap();
    assert_eq!((std::fs::read(&target).unwrap().as_slice(), names()), (&b"noi dung"[..], 1));

    {
        let mut state = google.state.lock().unwrap();
        let file = state.files.iter_mut().find(|f| f.meta["name"].as_str().unwrap().ends_with(".1807file")).unwrap();
        let last = file.data.len() - 1;
        file.data[last] ^= 1;
    }
    open_again(&machine, &google, &wanted, &target, false).unwrap_err();
    assert_eq!((std::fs::read(&target).unwrap().as_slice(), names()), (&b"noi dung"[..], 1), "the good copy stays");

    google.state.lock().unwrap().files.clear();
    let gone = open_again(&machine, &google, &wanted, &target, false).unwrap_err().to_string();
    assert_eq!(gone, "Tệp không còn trên Google Drive");
}

#[test]
fn programs_are_not_started_by_opening_a_file() {
    for name in ["a.exe", "hoa don.pdf.EXE", "a.js", "a.lnk", "a.bat ", "a.scr.", "khong duoi"] {
        assert!(drive_fetch::may_run(name), "{name}");
    }
    for name in ["hợp đồng.pdf", "bang.xlsx", "anh.jpg", "ban ve.zip"] {
        assert!(!drive_fetch::may_run(name), "{name}");
    }
}

#[test]
fn a_voice_message_stores_the_copy_the_app_plays() {
    let mut voice = message("1", "an", "chat.voice", TS);
    voice.raw_json =
        r#"{"link_url":"https://file.zdn.vn/a.amr","history_source":{"content":{"m4a":"https://file.zdn.vn/a.m4a"},"m4a":"https://file.zdn.vn/a.m4a"}}"#
            .into();
    let origin = drive_store::origin(&memory(&[voice]).conn, "1").unwrap();
    assert_eq!(origin.urls, ["https://file.zdn.vn/a.m4a", "https://file.zdn.vn/a.amr"]);
}

#[test]
fn a_restored_file_without_a_link_is_offered_from_drive() {
    let machine = Machine::new();
    let mut lost = message("1", "an", "share.file", TS);
    lost.raw_json = "{}".into();
    machine.receive(&[lost]);
    let refs = || {
        let store = MessageStore::open(machine.db().to_str().unwrap()).unwrap();
        let mut threads = vec![zalo_rust::chat::Thread { id: "an".into(), ..Default::default() }];
        store.hydrate_threads(&mut threads, 10).unwrap();
        threads[0].messages[0].backup_media_ref.clone()
    };
    assert_eq!(refs(), None);
    machine
        .conn()
        .execute_batch(
            "INSERT INTO drive_files VALUES ('h', 'd', 1, 1, 0);
             UPDATE drive_items SET state = 1, hash = 'h' WHERE msg_id = '1';",
        )
        .unwrap();
    assert_eq!(refs().as_deref(), Some("backup-media:1"));
}

const DAY: i64 = 86_400;

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

/// A stored document of 8 bytes with its copy on this machine, opened `days` ago.
fn copy_here(machine: &Machine, msg_id: &str, days: i64) -> PathBuf {
    let stored = drive_store::find(&machine.conn(), msg_id).unwrap().expect("on Drive");
    let dir = drive_local::copy_dir(&machine.media(), &stored.hash);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hợp đồng.pdf");
    std::fs::write(&path, format!("noi dung{msg_id}")).unwrap();
    age(&path, days);
    path
}

fn age(path: &Path, days: i64) {
    let opened = std::time::SystemTime::now() - std::time::Duration::from_secs((days * DAY) as u64);
    std::fs::File::options().write(true).open(path).unwrap().set_modified(opened).unwrap();
}

/// A machine whose documents `ids` are on Drive.
fn stored_machine(google: &FakeGoogle, ids: &[&str]) -> Machine {
    let machine = Machine::new();
    machine.keep_files();
    let messages: Vec<_> = ids.iter().map(|id| message(id, "an", "share.file", TS)).collect();
    machine.receive(&messages);
    let mut zalo = Zalo::default();
    for id in ids {
        zalo.files.insert((*id).into(), Ok(format!("noi dung{id}").into_bytes()));
    }
    machine.sync(google, &zalo, false).unwrap();
    machine
}

impl Machine {
    fn media(&self) -> PathBuf {
        self.root.path().join("media").join(UIN)
    }

    fn sweep(&self, google: &FakeGoogle, keep: Keep, last_backup: i64) -> anyhow::Result<Swept> {
        let sweep = Sweep {
            drive: &google.drive(REFRESH),
            db: &self.db(),
            media: &self.media(),
            store: &store_with(|s| s.keep = keep),
            last_backup,
            now: now(),
            cancelled: &AtomicBool::new(false),
        };
        runtime().block_on(sweep.run())
    }
}

#[test]
fn copies_leave_this_machine_after_the_chosen_time() {
    let google = FakeGoogle::start();
    let machine = stored_machine(&google, &["1", "2", "3"]);
    let (old, recent, pinned) = (copy_here(&machine, "1", 31), copy_here(&machine, "2", 29), copy_here(&machine, "3", 99));
    drive_local::set_pinned(&machine.conn(), "3", true).unwrap();
    assert_eq!(machine.sweep(&google, Keep::Forever, now() + 1).unwrap(), Swept::default());
    assert!(old.exists());
    let swept = machine.sweep(&google, Keep::Month, now() + 1).unwrap();
    assert_eq!(swept, Swept { removed: 1, bytes: 9, needs_backup: false });
    assert!(!old.parent().unwrap().exists() && recent.exists() && pinned.exists());
    assert_eq!(machine.fetch(&google, "1").unwrap(), b"noi dung1", "it still opens from Drive");

    age(&recent, 60);
    drive_local::touch(&recent);
    assert_eq!(machine.sweep(&google, Keep::Week, now() + 1).unwrap().removed, 0, "opening it starts the time again");
    age(&recent, 8);
    assert_eq!(machine.sweep(&google, Keep::Week, now() + 1).unwrap().removed, 1);
    drive_local::set_pinned(&machine.conn(), "3", false).unwrap();
    assert_eq!(machine.sweep(&google, Keep::Now, now() + 1).unwrap().removed, 1);
}

#[test]
fn a_copy_stays_when_anything_is_in_doubt() {
    let google = FakeGoogle::start();
    let machine = stored_machine(&google, &["1", "2", "3", "4"]);
    let paths: Vec<_> = ["1", "2", "3", "4"].iter().map(|id| copy_here(&machine, id, 90)).collect();
    let swept = machine.sweep(&google, Keep::Month, now() - 10).unwrap();
    assert_eq!(swept, Swept { needs_backup: true, ..Default::default() }, "no backup knows these files yet");

    std::fs::write(&paths[0], "da  sua 1").unwrap();
    age(&paths[0], 90);
    let drive_id = |id: &str| drive_store::find(&machine.conn(), id).unwrap().unwrap().drive_id;
    let (gone, trashed) = (drive_id("2"), drive_id("3"));
    {
        let mut state = google.state.lock().unwrap();
        state.files.retain(|file| file.id != gone);
        state.files.iter_mut().find(|file| file.id == trashed).unwrap().meta["trashed"] = true.into();
    }
    machine.conn().execute("UPDATE drive_files SET stored_bytes = stored_bytes + 1 WHERE drive_id = ?1", [drive_id("4")]).unwrap();
    assert_eq!(machine.sweep(&google, Keep::Month, now() + 1).unwrap(), Swept::default());
    assert!(paths.iter().all(|path| path.exists()), "changed here, gone, in the trash, another size");
}

#[test]
fn only_copies_of_stored_files_are_looked_at() {
    let google = FakeGoogle::start();
    let machine = stored_machine(&google, &["1"]);
    let mut video = message("v", "an", "chat.video.msg", TS);
    video.raw_json = r#"{"link_url":"https://file.zdn.vn/v"}"#.into();
    let waiting = message("w", "an", "share.file", TS);
    machine.receive(&[video, message("71", "an", "chat.voice", TS), message("7", "an", "chat.voice", TS), waiting]);
    let zalo = Zalo::with(&[("v", b"phim"), ("71", b"tieng"), ("7", b"giong")]);
    let mut zalo = zalo;
    zalo.files.insert("w".into(), Err(FetchError::Other("lỗi".into())));
    machine.sync(&google, &zalo, false).unwrap();
    let write = |name: &str, data: &[u8]| {
        let path = machine.media().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, data).unwrap();
        age(&path, 90);
        path
    };
    let stored = [
        write(&format!("videos/{}", drive_local::video_name("https://file.zdn.vn/v")), b"phim"),
        write("voices/voice_71_thoai.m4a", b"tieng"),
        write("voices/voice_7.m4a", b"giong"),
    ];
    let others = [
        write("videos/khac.mp4", b"phim"),
        write("voices/voice_w.m4a", b"cho"),
        write("photos/anh.jpg", b"anh"),
        write("files/cua toi.pdf", b"noi dung1"),
        write("files/drive_0000000000000000/a.pdf", b"noi dung1"),
    ];
    let mut found: Vec<_> = drive_local::copies(&machine.conn(), &machine.media(), Some("an")).unwrap();
    found.sort_by(|a, b| a.msg_id.cmp(&b.msg_id));
    let found: Vec<_> = found.iter().map(|copy| (copy.msg_id.as_str(), copy.path.clone())).collect();
    assert_eq!(found, [("7", stored[2].clone()), ("71", stored[1].clone()), ("v", stored[0].clone())]);
    assert!(drive_local::copies(&machine.conn(), &machine.media(), Some("binh")).unwrap().is_empty());
    assert_eq!(machine.sweep(&google, Keep::Month, now() + 1).unwrap().removed, 3);
    assert!(others.iter().all(|path| path.exists()));
}

#[test]
fn a_month_is_removed_from_drive_and_stays_removed() {
    let (google, machine) = (FakeGoogle::start(), Machine::new());
    machine.keep_files();
    let april = TS + 31 * DAY * 1000;
    machine.receive(&[
        message("1", "an", "share.file", TS),
        message("2", "binh", "chat.photo", TS + 1),
        message("3", "an", "share.file", TS + 2),
        message("4", "binh", "share.file", april),
    ]);
    let zalo = Zalo::with(&[("1", b"noi dung1"), ("2", b"anh"), ("3", b"chung"), ("4", b"chung")]);
    machine.sync(&google, &zalo, false).unwrap();
    machine.run(Some(&google), false).unwrap();
    let before = google.backups().len();
    let usage = drive_local::usage(&machine.conn()).unwrap();
    let months: Vec<_> = usage.months.iter().map(|m| (m.key.as_str(), m.files)).collect();
    assert_eq!(months, [("2026-04", 1), ("2026-03", 2)], "a shared file counts once, in its newest month");
    let totals: u64 = usage.months.iter().map(|m| m.bytes).sum();
    assert_eq!(totals, usage.kinds.iter().map(|(_, bytes)| bytes).sum::<u64>());
    assert_eq!(usage.kinds[0].0, Kind::Document);
    assert_eq!(usage.threads.len(), 2);

    let copy = copy_here(&machine, "1", 90);
    let mut files = drive_local::month_files(&machine.conn(), &machine.media(), "2026-03").unwrap();
    files.sort_by(|a, b| a.msg_id.cmp(&b.msg_id));
    assert_eq!(files.iter().map(|f| (f.msg_id.as_str(), f.here)).collect::<Vec<_>>(), [("1", true), ("2", false)]);
    let delete = |stop: bool| {
        let drive = google.drive(REFRESH);
        let cancelled = AtomicBool::new(stop);
        runtime().block_on(drive_local::delete_files(&drive, &machine.db(), &files, &cancelled, &|_| {}))
    };
    delete(true).unwrap_err();
    assert_eq!(google.backups().len(), before);
    delete(false).unwrap();
    assert_eq!(google.backups().len(), before - 2);
    assert!(drive_store::find(&machine.conn(), "1").unwrap().is_none());
    assert_eq!(machine.fetch(&google, "3").unwrap(), b"chung", "the file of another month stays");
    zalo.asked();
    machine.sync(&google, &zalo, true).unwrap();
    assert!(zalo.asked().is_empty(), "it does not go up again by itself");
    machine.sweep(&google, Keep::Now, now() + 1).unwrap();
    assert!(copy.exists(), "the last copy is never removed");

    drive_local::set_pinned(&machine.conn(), "3", true).unwrap();
    let backup = runtime().block_on(google.drive(REFRESH).list(UIN, None)).unwrap().remove(0);
    let file = machine.root.path().join("tải.1807backup");
    runtime().block_on(google.drive(REFRESH).download(&backup.id, &file, &|_, _| {})).unwrap();
    restore(&machine.paths(), UIN, &file, PASSWORD, &AtomicBool::new(false), &|_| {}).unwrap();
    assert_eq!(apply_pending_in(machine.root.path()), 1);
    assert!(drive_store::find(&machine.conn(), "1").unwrap().is_none(), "an older backup does not bring it back");
    assert!(drive_store::find(&machine.conn(), "3").unwrap().is_some());
    let pinned = machine.conn().query_row("SELECT pinned FROM drive_items WHERE msg_id = '3'", [], |r| r.get::<_, bool>(0));
    assert!(pinned.unwrap(), "nor does it undo a choice made since");
}

#[test]
fn the_room_on_drive_is_read() {
    let google = FakeGoogle::start();
    assert_eq!(runtime().block_on(google.drive(REFRESH).room()).unwrap(), (9800, Some(15000)));
}

#[test]
fn days_left_count_down_to_the_cleanup() {
    let store = store();
    assert_eq!(store.keep, Keep::Month);
    assert_eq!(drive_local::days_left(&store, 1000, 1000), Some(30));
    assert_eq!(drive_local::days_left(&store, 1000, 1000 + 29 * DAY + 5), Some(1));
    assert_eq!(drive_local::days_left(&store, 1000, 1000 + 90 * DAY), Some(1));
    assert_eq!(drive_local::days_left(&store_with(|s| s.keep = Keep::Forever), 0, 0), None);
}

#[test]
fn the_files_of_one_conversation_go_up_without_waiting_for_the_schedule() {
    let (google, machine) = (FakeGoogle::start(), Machine::new());
    machine.keep_files();
    update(&machine.accounts(), UIN, |c| (c.files.when, c.files.large_mb) = (When::Manual, 1)).unwrap();
    machine.receive(&[
        message("1", "an", "share.file", TS),
        message("2", "an", "chat.photo", TS + 1),
        message("lớn", "an", "chat.video", TS + 2),
        message("4", "bình", "share.file", TS + 3),
    ]);
    let big = vec![7u8; 2 * 1024 * 1024];
    let zalo = Zalo::with(&[("1", b"mot"), ("2", b"hai"), ("lớn", &big), ("4", b"bon")]);
    let (conn, store) = (machine.conn(), load(&machine.accounts(), UIN).unwrap().files);
    let waiting = drive_store::queued(&conn, &store, "an", Scope::New).unwrap();
    assert_eq!(waiting.len(), 3);
    assert!(waiting.values().all(|asked| !asked), "nobody asked for them");
    assert!(drive_store::queued(&conn, &store, "an", Scope::Ask).unwrap().is_empty());

    drive_store::request_queued(&conn, &store, "an", Scope::New).unwrap();
    assert_eq!(machine.sync(&google, &zalo, false).unwrap(), 2);
    let seen = states(&conn, "an");
    assert_eq!(seen["lớn"], FileState::Waiting { bytes: Some(big.len() as u64), error: String::new() });
    assert!(drive_store::queued(&conn, &store, "an", Scope::New).unwrap().is_empty(), "a large file asks first");
    assert!(matches!(states(&conn, "bình")["4"], FileState::Waiting { .. }), "other conversations wait");
    let scope = |_: &str, _| Scope::Ask;
    assert_eq!(drive_store::totals(&conn, &store, &scope).unwrap().waiting, 0);

    drive_store::request(&conn, "lớn").unwrap();
    assert_eq!(drive_store::queued(&conn, &store, "an", Scope::Never).unwrap(), HashMap::from([("lớn".into(), true)]));
}

#[test]
fn refusing_a_conversation_drops_what_was_asked_for_it() {
    let db = memory(&[message("1", "an", "share.file", TS), message("2", "an", "share.file", TS + 1)]);
    let store = store();
    drive_store::request(&db.conn, "1").unwrap();
    drive_store::request_queued(&db.conn, &store, "an", Scope::New).unwrap();
    assert_eq!(drive_store::queued(&db.conn, &store, "an", Scope::Never).unwrap().len(), 2);
    drive_store::set_choice(&db.conn, "an", Some(Choice::Never)).unwrap();
    let left = drive_store::queued(&db.conn, &store, "an", Scope::Never).unwrap();
    assert_eq!(left, HashMap::from([("1".into(), true)]), "a file asked for by itself still goes up");
}

#[test]
fn every_file_says_where_it_is() {
    let waiting = |bytes, error: &str| FileState::Waiting { bytes, error: error.into() };
    let skipped = |error: &str| FileState::Skipped { error: error.into() };
    let files = drive_store::ThreadFiles {
        files: HashMap::from([
            ("trên Drive".to_owned(), FileState::Stored { bytes: 5 }),
            ("mới".to_owned(), waiting(Some(7), "")),
            ("chờ".to_owned(), waiting(None, "")),
            ("đã hỏi".to_owned(), waiting(None, "")),
            ("lỗi".to_owned(), waiting(None, "mất kết nối")),
            ("bỏ qua".to_owned(), skipped("")),
            ("hết hạn".to_owned(), skipped(EXPIRED)),
            ("lớn".to_owned(), waiting(Some(200 * 1024 * 1024), "")),
        ]),
        queued: HashMap::from([("chờ".to_owned(), false), ("đã hỏi".to_owned(), true)]),
        ..Default::default()
    };
    let daily = store_with(|s| s.when = When::Daily);
    let state = |store: &FileStore, ids: &[&str]| files.row(Some(store), ids).map(|row| row.state);
    assert_eq!(state(&daily, &["trên Drive"]), Some(RowState::Stored));
    assert_eq!(state(&daily, &["mới"]), Some(RowState::Missing));
    assert_eq!(state(&daily, &["bỏ qua"]), Some(RowState::Missing));
    assert_eq!(state(&daily, &["chờ"]), Some(RowState::Queued { soon: false }));
    assert_eq!(state(&store(), &["chờ"]), Some(RowState::Queued { soon: true }));
    assert_eq!(state(&daily, &["đã hỏi"]), Some(RowState::Queued { soon: true }));
    assert_eq!(state(&daily, &["lỗi"]), Some(RowState::Failed("mất kết nối".into())));
    assert_eq!(state(&daily, &["hết hạn"]), Some(RowState::Expired));
    assert_eq!(state(&daily, &["lớn"]), Some(RowState::Large));
    assert_eq!(state(&daily, &["chữ"]), None, "a message without a file has no line");

    let album = files.row(Some(&daily), &["trên Drive", "mới", "hết hạn"]).unwrap();
    let wanted = Row { state: RowState::Missing, ids: vec!["mới".into()], stored: 1, total: 3, bytes: Some(7) };
    assert_eq!(album, wanted, "only what can still be stored is offered");
    assert_eq!(state(&daily, &["trên Drive", "hết hạn"]), Some(RowState::Expired));
    let off = files.row(None, &["lỗi"]).unwrap();
    assert_eq!((off.state, off.ids), (RowState::Missing, vec!["lỗi".to_owned()]), "the store is off");
    assert_eq!(files.row(None, &["trên Drive"]).unwrap().state, RowState::Stored);
}
