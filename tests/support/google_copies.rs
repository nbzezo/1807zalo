//! Documents opened with Google (`google_copy`), against the fake Google of the parent module.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::Connection;
use serde_json::Value;
use zalo_rust::google_copy::{self, Editor, GoogleCopy};
use zalo_rust::local_backup::{apply_pending_in, restore, CANCELLED};
use zalo_rust::store::MessageStore;

use super::{runtime, Destination, FakeGoogle, Machine, StoredFile, PASSWORD, REFRESH, UIN};

pub const LINK: &str = "https://docs.google.com/document/d/{id}/edit?usp=drivesdk";
const EMAIL: &str = "an+viec@example.com";
const MB: u64 = 1024 * 1024;

fn copy(file_id: &str) -> GoogleCopy {
    GoogleCopy { file_id: file_id.into(), link: LINK.replace("{id}", file_id), account: EMAIL.into() }
}

fn file(data: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tải về");
    std::fs::write(&path, data).unwrap();
    (dir, path)
}

fn send(google: &FakeGoogle, name: &str, data: &[u8]) -> anyhow::Result<GoogleCopy> {
    let (_dir, path) = file(data);
    let drive = google.drive(REFRESH);
    runtime().block_on(google_copy::send(&drive, (UIN, EMAIL), &path, name, &AtomicBool::new(false), &|_, _| {}))
}

fn stored(google: &FakeGoogle, id: &str) -> StoredFile {
    google.state.lock().unwrap().files.iter().find(|file| file.id == id).expect("on Drive").clone()
}

/// Documents that a user would find on Drive.
fn documents(google: &FakeGoogle) -> usize {
    let google = google.state.lock().unwrap();
    let shown = |file: &&StoredFile| file.meta["appProperties"]["shown1807"].is_string() && file.meta["trashed"] != true;
    google.files.iter().filter(shown).count()
}

#[test]
fn a_document_becomes_one_of_google_in_its_own_folder() {
    let google = FakeGoogle::start();
    let made = send(&google, "Hợp đồng.v2.DOCX", b"noi dung").unwrap();
    assert_eq!((made.account.as_str(), made.link.as_str()), (EMAIL, &*LINK.replace("{id}", &made.file_id)));
    let document = stored(&google, &made.file_id);
    assert_eq!(document.data, b"noi dung", "Google has to read it");
    assert_eq!(document.meta["name"], "Hợp đồng.v2");
    assert_eq!(document.meta["mimeType"], "application/vnd.google-apps.document");
    assert_eq!(document.meta["permissions"], Value::Null, "it is shared with nobody");
    let folder = stored(&google, document.meta["parents"][0].as_str().unwrap());
    assert_eq!(folder.meta["name"], "Mở từ 1807zalo");

    let second = send(&google, "Hóa đơn.pdf", b"%PDF").unwrap();
    let second = stored(&google, &second.file_id);
    assert_eq!((&second.meta["name"], &second.meta["mimeType"]), (&"Hóa đơn.pdf".into(), &"application/pdf".into()));
    assert_eq!(second.meta["parents"][0], folder.id, "one folder for all");
    assert_ne!(second.meta["appProperties"]["shown1807"], UIN, "Google does not learn the account");
}

#[test]
fn a_document_is_no_backup() {
    let (google, machine) = (FakeGoogle::start(), Machine::new());
    machine.enable(Destination::Drive);
    machine.run(Some(&google), false).unwrap();
    let made = send(&google, "a.xlsx", b"x").unwrap();
    let listed = runtime().block_on(google.drive(REFRESH).list(UIN, None)).unwrap();
    assert_eq!(listed.len(), 1);
    assert_ne!(listed[0].id, made.file_id);
}

#[test]
fn only_what_google_opens_is_offered() {
    let google = FakeGoogle::start();
    for (name, editor) in [
        ("a.docx", Some(Editor::Docs)),
        ("a.DOC", Some(Editor::Docs)),
        ("a.csv", Some(Editor::Sheets)),
        ("a.xls", Some(Editor::Sheets)),
        ("a.pptx", Some(Editor::Slides)),
        ("a.pdf", Some(Editor::Viewer)),
        ("a.zip", None),
        ("docx", None),
        ("a.docx.exe", None),
        ("", None),
    ] {
        assert_eq!(Editor::of(name), editor, "{name}");
        assert_eq!(send(&google, name, b"x").is_ok(), editor.is_some(), "{name}");
    }
}

#[test]
fn a_document_too_large_for_google_stays_here() {
    let google = FakeGoogle::start();
    let (_dir, path) = file(b"");
    std::fs::File::options().write(true).open(&path).unwrap().set_len(50 * MB + 1).unwrap();
    let drive = google.drive(REFRESH);
    let stopped = AtomicBool::new(false);
    let sent = google_copy::send(&drive, (UIN, EMAIL), &path, "a.docx", &stopped, &|_, _| {});
    let error = runtime().block_on(sent).unwrap_err().to_string();
    assert_eq!(error, "Google Docs chỉ nhận tệp tới 50 MB");
    assert!(google.state.lock().unwrap().files.is_empty());
}

#[test]
fn a_full_drive_says_so() {
    let google = FakeGoogle::start();
    google.state.lock().unwrap().quota_full = true;
    assert!(send(&google, "a.docx", b"x").unwrap_err().to_string().contains("dung lượng"));
}

#[test]
fn a_stopped_document_does_not_stay_on_drive() {
    let google = FakeGoogle::start();
    let drive = google.drive(REFRESH);
    for (bytes, stop_at) in [(10, 0), (9 * MB, 0), (9 * MB, 4 * MB), (9 * MB, 8 * MB)] {
        let (_dir, path) = file(&vec![7; usize::try_from(bytes).unwrap()]);
        let stopped = AtomicBool::new(false);
        let progress = |done: u64, _| {
            if done >= stop_at {
                stopped.store(true, Ordering::SeqCst);
            }
        };
        let sent = google_copy::send(&drive, (UIN, EMAIL), &path, "a.docx", &stopped, &progress);
        let result = runtime().block_on(sent);
        assert!(stopped.into_inner(), "{bytes} {stop_at}");
        assert_eq!(result.unwrap_err().to_string(), CANCELLED, "{bytes} {stop_at}");
        assert_eq!(documents(&google), 0, "{bytes} {stop_at}");
    }
}

#[test]
fn only_pages_of_google_are_opened() {
    let google = FakeGoogle::start();
    let made = copy("abc");
    let address = made.address().unwrap();
    assert_eq!(address, "https://docs.google.com/document/d/abc/edit?usp=drivesdk&authuser=an%2Bviec%40example.com");
    for link in [
        "",
        "http://docs.google.com/document/d/abc",
        "https://docs.google.com.example.com/abc",
        "https://user@docs.google.com/abc",
        "https://docs.google.com:8443/abc",
        "file:///etc/passwd",
        "javascript:alert(1)",
    ] {
        assert_eq!(GoogleCopy { link: link.into(), ..made.clone() }.address(), None, "{link}");
        google.state.lock().unwrap().link = link.into();
        assert!(send(&google, "a.docx", b"x").is_err(), "{link}");
        assert_eq!(documents(&google), 0, "a document nobody can open does not stay");
    }
}

fn known(conn: &Connection) -> Vec<(String, String)> {
    let mut known: Vec<_> = google_copy::all(conn).unwrap().into_iter().map(|(id, copy)| (id, copy.file_id)).collect();
    known.sort();
    known
}

#[test]
fn a_copy_is_found_by_its_message() {
    let db = MessageStore::open(":memory:").unwrap();
    let conn = &db.conn;
    assert_eq!(google_copy::find(conn, "1").unwrap(), None);
    google_copy::remember(conn, "1", &copy("a")).unwrap();
    google_copy::remember(conn, "1", &copy("b")).unwrap();
    assert_eq!(google_copy::find(conn, "1").unwrap(), Some(copy("b")));
    google_copy::forget(conn, "1", "a").unwrap();
    assert_eq!(known(conn), [("1".into(), "b".into())], "the newer copy is another file");

    // A message that was just sent gets its number from Zalo later.
    conn.execute(
        "INSERT INTO messages(msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
             VALUES ('1', 'an', 'an', 'An', '', 'share.file', 1, 1, '{}')",
        [],
    )
    .unwrap();
    conn.execute("UPDATE messages SET msg_id = '77' WHERE msg_id = '1'", []).unwrap();
    assert_eq!(known(conn), [("77".into(), "b".into())]);
    google_copy::forget(conn, "77", "b").unwrap();
    assert!(known(conn).is_empty());
}

#[test]
fn a_restore_keeps_the_copies_made_since_the_backup() {
    let (google, machine) = (FakeGoogle::start(), Machine::new());
    machine.enable(Destination::Drive);
    let open = || Connection::open(machine.accounts().join(format!("{UIN}_history.db"))).unwrap();
    google_copy::remember(&open(), "1", &copy("cu")).unwrap();
    machine.run(Some(&google), false).unwrap();
    google_copy::remember(&open(), "1", &copy("moi")).unwrap();
    google_copy::remember(&open(), "2", &copy("hai")).unwrap();
    let backup = runtime().block_on(google.drive(REFRESH).list(UIN, None)).unwrap().remove(0);
    let file = machine.root.path().join("tải.1807backup");
    runtime().block_on(google.drive(REFRESH).download(&backup.id, &file, &|_, _| {})).unwrap();
    restore(&machine.paths(), UIN, &file, PASSWORD, &AtomicBool::new(false), &|_| {}).unwrap();
    assert_eq!(apply_pending_in(machine.root.path()), 1);
    assert_eq!(known(&open()), [("1".into(), "moi".into()), ("2".into(), "hai".into())]);
}
