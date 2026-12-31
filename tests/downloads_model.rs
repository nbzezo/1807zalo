//! What the user is told about files saved from conversations, whichever screen asked for them.

use std::path::{Path, PathBuf};

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::app_core::model::downloads::{link_to_open, not_fetched, Downloads, Reveal, Told};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::download::DownloadError;
use zalo_rust::downloaded_files::{on_machine, OnMachine};
use zalo_rust::drive_fetch::Wanted;
use zalo_rust::store::{MessageStore, StoredMessage};
use zalo_rust::{drive_local, drive_store};

const PHOTO: &str = "https://photo-stal-1.zdn.vn/1.jpg";
const FILE: &str = "https://files.zdn.vn/1";

fn settings(dir: &tempfile::TempDir) -> AppSettings {
    serde_json::from_value(serde_json::json!({ "download_dir": dir.path() })).unwrap()
}

fn me() -> AccountStamp {
    AccountStamp::new("1000000000001", 3)
}

#[test]
fn a_photo_is_saved_once_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let (mut downloads, settings) = (Downloads::default(), settings(&dir));
    let mut asked = Vec::new();
    let mut save = |downloads: &mut Downloads| {
        downloads.save_media(PHOTO.into(), "Biển".into(), None, &settings, |command| {
            asked.push(matches!(command, WorkerCmd::SaveMedia { url, .. } if url == PHOTO));
            true
        })
    };
    assert_eq!(save(&mut downloads), Told::Info("Đang lưu tập tin về máy…".into()));
    assert_eq!(save(&mut downloads), Told::Info("Đang tải, vui lòng chờ…".into()));
    let told = downloads.media_saved(PHOTO, Err("mất mạng".into()));
    assert_eq!(told, Told::Failed("Lỗi tải về: mất mạng".into()));
    save(&mut downloads);
    assert_eq!(asked, [true, true], "after a failure it can be asked again");

    let place = dir.path().join("Biển.jpg").display().to_string();
    let told = downloads.media_saved(PHOTO, Ok(("Biển.jpg".into(), place.clone())));
    assert_eq!(told, Told::Saved { text: format!("Đã lưu \"Biển.jpg\" tại {place}"), path: place.clone() });
    assert_eq!(downloads.path_for(PHOTO), Some(place.as_ref()));
}

#[test]
fn a_photo_that_could_not_be_asked_for_can_be_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let told = Downloads::default().save_media(PHOTO.into(), "Biển".into(), None, &settings(&dir), |_| false);
    let Told::NotSaved { url, file_name, .. } = told else { panic!("{told:?}") };
    assert_eq!((url.as_str(), file_name.as_str()), (PHOTO, "Biển"));
}

#[test]
fn a_file_that_is_not_on_the_machine_is_saved_before_it_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let (mut downloads, settings) = (Downloads::default(), settings(&dir));
    let nowhere = OnMachine::default;
    let shown = downloads.reveal(FILE, "Bảng.xlsx", false, nowhere(), &settings, |_| {
        panic!("a file is saved where the user picks")
    });
    assert_eq!(shown, Reveal::AskWhere);
    let mut asked = 0;
    let shown = downloads.reveal(PHOTO, "Biển.jpg", true, nowhere(), &settings, |_| {
        asked += 1;
        true
    });
    assert!(matches!(shown, Reveal::Saving { .. }) && asked == 1, "{shown:?}");

    std::fs::write(dir.path().join("Bảng.xlsx"), b"1").unwrap();
    let shown = downloads.reveal(FILE, "Bảng.xlsx", false, nowhere(), &settings, |_| false);
    assert_eq!(shown, Reveal::At(dir.path().join("Bảng.xlsx")));
}

/// The database of an account with the file message `7`, whose client id is `c7`.
fn with_file() -> MessageStore {
    let mut db = MessageStore::open(":memory:").unwrap();
    let message = StoredMessage {
        msg_id: "7".into(),
        thread_id: "an".into(),
        sender_id: "an".into(),
        sender_name: "An".into(),
        text: "Bảng.xlsx".into(),
        msg_type: "share.file".into(),
        ts: 1_773_532_800_000,
        is_outgoing: false,
        raw_json: format!(r#"{{"link_url":"{FILE}"}}"#),
    };
    db.upsert_message(&message).unwrap();
    db.conn.execute("UPDATE messages SET cli_msg_id = 'c7' WHERE msg_id = '7'", []).unwrap();
    db
}

fn wanted() -> Wanted {
    Wanted { url: FILE.into(), msg_id: Some("7".into()) }
}

fn here(db: &MessageStore, media: &Path) -> OnMachine {
    on_machine(&db.conn, media, &wanted()).unwrap()
}

/// Ask for the folder in a session that has saved nothing so far. Nothing may be downloaded.
fn reveal_later(here: OnMachine, is_media: bool, dir: &tempfile::TempDir) -> (Downloads, Reveal) {
    let mut downloads = Downloads::default();
    let shown = downloads.reveal(FILE, "Bảng.xlsx", is_media, here, &settings(dir), |_| panic!("no new copy"));
    (downloads, shown)
}

/// The copy that "Mở" makes of the file of message `7`, which is on Drive.
fn keep_copy(db: &MessageStore, media: &Path, content: &[u8]) -> PathBuf {
    const HASH: &str = "0123456789abcdef0123";
    db.conn
        .execute(
            "INSERT INTO drive_files(hash, drive_id, bytes, stored_bytes, uploaded_at) VALUES (?1, 'd', ?2, 9, 1)",
            (HASH, content.len() as i64),
        )
        .unwrap();
    let stored = db.conn.execute("UPDATE drive_items SET state = 1, hash = ?1 WHERE msg_id = '7'", [HASH]).unwrap();
    assert_eq!(stored, 1);
    let copy = drive_local::copy_dir(media, HASH).join("Bảng.xlsx");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::write(&copy, content).unwrap();
    copy
}

#[test]
fn a_file_saved_before_a_restart_is_shown_where_it_is() {
    let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let db = with_file();
    let media = dir.path().join("media");
    assert_eq!(here(&db, &media), OnMachine::default());

    let place = other.path().join("Tên khác.xlsx");
    std::fs::write(&place, b"1").unwrap();
    drive_store::remember_source(&db.conn, &[FILE], &place).unwrap();
    std::fs::write(&place, "đã sửa").unwrap();
    std::fs::write(dir.path().join("Bảng.xlsx"), b"another file of that name").unwrap();
    keep_copy(&db, &media, b"12345");
    let (downloads, shown) = reveal_later(here(&db, &media), false, &dir);
    assert_eq!(shown, Reveal::At(place.clone()), "its own place comes before a file of the same name");
    assert_eq!(downloads.path_for(FILE), Some(place.as_path()), "the card tells the folder again");

    std::fs::remove_file(&place).unwrap();
    assert_eq!(here(&db, &media).saved, None, "it was deleted");
}

#[test]
fn a_file_the_user_sent_is_shown_where_it_was_sent_from() {
    let dir = tempfile::tempdir().unwrap();
    let (first, own) = (dir.path().join("gốc.xlsx"), dir.path().join("đã lưu.xlsx"));
    std::fs::write(&first, b"1").unwrap();
    std::fs::write(&own, b"1").unwrap();
    for key in ["7", "c7"] {
        let db = with_file();
        drive_store::remember_source(&db.conn, &[key, "", "0"], &first).unwrap();
        assert_eq!(here(&db, dir.path()).saved.as_ref(), Some(&first), "known by {key}");
        drive_store::remember_source(&db.conn, &[FILE], &own).unwrap();
        assert_eq!(here(&db, dir.path()).saved.as_ref(), Some(&own), "saved later");
    }
    let db = with_file();
    drive_store::remember_source(&db.conn, &["8"], &first).unwrap();
    assert_eq!(here(&db, dir.path()).saved, None, "another message");
}

#[test]
fn the_copy_of_the_app_is_shown_before_a_new_one_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let (db, media) = (with_file(), dir.path().join("media"));
    let copy = keep_copy(&db, &media, b"12345");
    let (downloads, shown) = reveal_later(here(&db, &media), false, &dir);
    assert_eq!(shown, Reveal::Kept(copy.clone()));
    assert_eq!(downloads.path_for(FILE), None, "the user did not save it");

    std::fs::write(&copy, b"12").unwrap();
    assert_eq!(here(&db, &media), OnMachine::default(), "only a part of it");
    let (_, shown) = reveal_later(here(&db, &media), false, &dir);
    assert_eq!(shown, Reveal::AskWhere);
}

#[test]
fn a_file_opens_from_this_machine_before_anywhere_else() {
    let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (db, media) = (with_file(), dir.path().join("media"));
    let open = |downloads: &mut Downloads| downloads.to_open(FILE, here(&db, &media));
    let mut downloads = Downloads::default();
    std::fs::write(dir.path().join("Bảng.xlsx"), b"another file of that name").unwrap();
    assert_eq!(open(&mut downloads), None, "a file of the same name is not taken for it");

    let copy = keep_copy(&db, &media, b"12345");
    assert_eq!(open(&mut downloads), Some(copy.clone()));
    assert_eq!(downloads.path_for(FILE), None, "the user did not save it");

    let sent = other.path().join("gốc.xlsx");
    std::fs::write(&sent, b"1").unwrap();
    drive_store::remember_source(&db.conn, &["7"], &sent).unwrap();
    assert_eq!(open(&mut downloads), Some(sent.clone()), "the original comes before the copy of the app");
    assert_eq!(downloads.path_for(FILE), Some(sent.as_path()));

    std::fs::remove_file(&sent).unwrap();
    assert_eq!(open(&mut downloads), Some(copy), "the original was deleted");
}

#[test]
fn only_a_web_address_of_the_sender_is_opened() {
    assert_eq!(link_to_open(" https://files.zdn.vn/1 "), Ok(FILE));
    for url in ["", "C:\\Windows\\System32\\calc.exe", "\\\\host\\a.exe", "/usr/bin/true", "file:///etc/hosts", "a.vn/b"] {
        assert!(matches!(link_to_open(url), Err(Told::Failed(_))), "{url}");
    }
}

#[test]
fn a_video_that_was_played_is_not_downloaded_again() {
    let dir = tempfile::tempdir().unwrap();
    let (db, media) = (with_file(), dir.path().join("media"));
    let played = media.join("videos").join(drive_local::video_name(FILE));
    std::fs::create_dir_all(played.parent().unwrap()).unwrap();
    std::fs::write(&played, b"").unwrap();
    assert_eq!(here(&db, &media).kept, None, "nothing came yet");
    std::fs::write(&played, b"1").unwrap();
    let (_, shown) = reveal_later(here(&db, &media), true, &dir);
    assert_eq!(shown, Reveal::Kept(played));
}

#[test]
fn only_the_downloads_of_the_account_on_screen_are_listed() {
    let mut downloads = Downloads::default();
    let other = AccountStamp::new("1000000000002", 1);
    downloads.started(1, me(), "Bảng.xlsx".into(), FILE.into());
    downloads.started(2, other.clone(), "Riêng.pdf".into(), PHOTO.into());
    downloads.progressed(1, &other, 7, Some(10));
    let before = downloads.progress(&me());
    downloads.progressed(1, &me(), 5, Some(10));
    let after = downloads.progress(&me());
    assert_eq!((before.len(), after.len(), after[0].0), (1, 1, 1));
    assert!(after[0].1.contains("Bảng.xlsx") && after[0].1 != before[0].1, "{before:?} {after:?}");

    assert!(downloads.finished(2, None).is_none());
    let stopped = Some(Err(DownloadError::Cancelled.to_string()));
    let (url, told) = downloads.finished(1, stopped).unwrap();
    assert!(url == FILE && matches!(told, Told::Info(_)), "stopping is not a failure: {told:?}");
    assert!(downloads.progress(&me()).is_empty() && downloads.progress(&other).is_empty());
}

#[test]
fn a_stopped_voice_message_is_no_error() {
    assert_eq!(not_fetched("Đã dừng tác vụ".into()), Told::Info("Đã dừng tải tệp".into()));
    assert_eq!(not_fetched("hết hạn".into()), Told::Failed("hết hạn".into()));
}
