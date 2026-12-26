//! What the user is told about files saved from conversations, whichever screen asked for them.

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::app_core::model::downloads::{not_fetched, Downloads, Reveal, Told};
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::download::DownloadError;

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
    let shown =
        downloads.reveal(FILE, "Bảng.xlsx", false, &settings, |_| panic!("a file is saved where the user picks"));
    assert_eq!(shown, Reveal::AskWhere);
    let mut asked = 0;
    let shown = downloads.reveal(PHOTO, "Biển.jpg", true, &settings, |_| {
        asked += 1;
        true
    });
    assert!(matches!(shown, Reveal::Saving { .. }) && asked == 1, "{shown:?}");

    std::fs::write(dir.path().join("Bảng.xlsx"), b"1").unwrap();
    let shown = downloads.reveal(FILE, "Bảng.xlsx", false, &settings, |_| false);
    assert_eq!(shown, Reveal::At(dir.path().join("Bảng.xlsx")));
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
