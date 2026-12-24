//! Chat files on Drive (`drive_store`, `drive_sync`), against the fake Google of the parent module.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use rusqlite::Connection;
use zalo_rust::drive_store::{self, Choice, FileState, FileStore, Inbox, Item, Large, Origin, Rule, Scope, When};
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
    restore(&new.paths(), UIN, &file, PASSWORD, &AtomicBool::new(false), &|_| {}).unwrap();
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
    assert_eq!(urls("4").len(), 1);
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
