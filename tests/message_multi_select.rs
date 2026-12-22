//! Multi-select delete, "Mở thư mục" lookup and clipboard image encoding.

use std::path::{Path, PathBuf};

use zalo_rust::chat::ChatMessage;
use zalo_rust::clipboard_image_copy::{encode_dib, prepare_clipboard_payloads, MAX_SIDE};
use zalo_rust::downloaded_files::{
    locate_saved_file, save_dialog_start_dir, settle_saved_file, DownloadedFiles, SaveTarget,
};
use zalo_rust::message_selection::{batch_delete_summary, MessageSelection};

fn msg(id: &str, ts: i64) -> ChatMessage {
    ChatMessage { id: id.into(), ts, text: format!("tin {id}"), ..Default::default() }
}

#[test]
fn toggle_picks_and_unpicks_by_id_and_ts() {
    let mut sel = MessageSelection::new("t1");
    let a = msg("a", 1);
    assert!(sel.is_empty());
    assert!(sel.toggle(&a));
    assert!(sel.contains(&a));
    assert!(!sel.contains(&msg("a", 2)), "same id at another ts is another message");
    assert!(!sel.toggle(&a));
    assert!(sel.is_empty());
    assert_eq!(sel.thread_id(), "t1");
}

#[test]
fn album_row_toggles_as_one() {
    let mut sel = MessageSelection::new("t1");
    let (a, b) = (msg("a", 1), msg("b", 2));
    sel.select(&a);
    sel.toggle_group([&a, &b]);
    assert!(sel.contains(&a) && sel.contains(&b), "partly picked row becomes fully picked");
    sel.toggle_group([&a, &b]);
    assert!(sel.is_empty(), "fully picked row is unpicked");
}

#[test]
fn picked_keeps_conversation_order_and_drops_missing() {
    let messages = vec![msg("a", 1), msg("b", 2), msg("c", 3)];
    let mut sel = MessageSelection::new("t1");
    sel.select(&messages[2]);
    sel.select(&messages[0]);
    sel.select(&msg("gone", 9));
    let ids: Vec<&str> = sel.picked(&messages).iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["a", "c"]);
    assert_eq!(sel.len(), 3);
    sel.retain_present(&messages);
    assert_eq!(sel.len(), 2);
}

#[test]
fn batch_summary_texts() {
    assert_eq!(batch_delete_summary(3, 3), "Đã xóa 3 tin nhắn ở phía bạn");
    assert_eq!(batch_delete_summary(0, 2), "Xóa 2 tin nhắn thất bại");
    assert_eq!(batch_delete_summary(1, 3), "Đã xóa 1/3 tin nhắn, 2 tin xóa thất bại");
}

#[test]
fn remembered_path_wins_when_it_still_exists() {
    let mut files = DownloadedFiles::default();
    files.record("https://f/x", "C:/dl/x (1).pdf");
    let found = locate_saved_file(files.path_for("https://f/x"), Path::new("C:/dl"), "x.pdf", |_| true);
    assert_eq!(found, Some(PathBuf::from("C:/dl/x (1).pdf")));
}

#[test]
fn falls_back_to_download_dir_name_when_remembered_is_gone() {
    let remembered = PathBuf::from("C:/old/x.pdf");
    let expected = Path::new("C:/dl").join("x.pdf");
    let found = locate_saved_file(Some(&remembered), Path::new("C:/dl"), "x.pdf", |p| p == expected);
    assert_eq!(found, Some(expected));
    assert_eq!(locate_saved_file(None, Path::new("C:/dl"), "x.pdf", |_| false), None);
}

#[test]
fn unsafe_names_are_not_guessed() {
    for name in ["", "  ", "..", "../x.pdf", "a\\b.pdf"] {
        assert_eq!(locate_saved_file(None, Path::new("C:/dl"), name, |_| true), None, "{name:?}");
    }
}

#[test]
fn reveal_request_fires_once_and_can_be_cancelled() {
    let mut files = DownloadedFiles::default();
    files.reveal_when_done("u1");
    assert!(files.take_reveal("u1"));
    assert!(!files.take_reveal("u1"));
    files.reveal_when_done("u2");
    files.cancel_reveal("u2");
    assert!(!files.take_reveal("u2"));
    files.record("", "C:/x");
    assert_eq!(files.path_for(""), None, "blank URL is never remembered");
    files.record("u3", "C:/x");
    files.forget("u3");
    assert_eq!(files.path_for("u3"), None);
}

#[test]
fn save_dialog_starts_in_the_last_folder_that_still_exists() {
    let downloads = Path::new("C:/dl");
    assert_eq!(save_dialog_start_dir("D:/hop dong", downloads, |_| true), Path::new("D:/hop dong"));
    assert_eq!(save_dialog_start_dir("D:/gone", downloads, |_| false), downloads);
    assert_eq!(save_dialog_start_dir("  ", downloads, |_| true), downloads);
}

#[test]
fn finished_download_lands_on_the_picked_path() {
    let dir = tempfile::tempdir().expect("temp dir");
    let write = |name: &str, body: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, body).expect("write");
        path
    };
    let read = |path: &Path| std::fs::read_to_string(path).expect("read");

    // Confirmed replacement: the old file is overwritten and no "(1)" copy stays behind.
    let old = write("a.docx", "old");
    let fresh = write("a (1).docx", "new");
    let target = SaveTarget { path: old.clone(), replace: true };
    assert_eq!(settle_saved_file(fresh.clone(), &target), old);
    assert_eq!(read(&old), "new");
    assert!(!fresh.exists());

    // A file that appeared after the dialog closed was never agreed to be replaced.
    let taken = write("b.docx", "other");
    let fresh = write("b (1).docx", "new");
    let target = SaveTarget { path: taken.clone(), replace: false };
    assert_eq!(settle_saved_file(fresh.clone(), &target), fresh);
    assert_eq!(read(&taken), "other");

    // A free name typed by the user is applied, and a file already in place is left alone.
    let fresh = write("server name.docx", "new");
    let target = SaveTarget { path: dir.path().join("typed.docx"), replace: false };
    assert_eq!(target.dir(), dir.path());
    assert_eq!(target.file_name(), "typed.docx");
    let placed = settle_saved_file(fresh, &target);
    assert_eq!(placed, target.path);
    assert_eq!(settle_saved_file(placed.clone(), &target), placed);
    assert_eq!(read(&placed), "new");
}

#[test]
fn dib_header_and_bottom_up_bgra_rows() {
    let mut img = image::RgbaImage::new(2, 2);
    img.put_pixel(0, 0, image::Rgba([10, 20, 30, 255]));
    img.put_pixel(1, 1, image::Rgba([1, 2, 3, 4]));
    let dib = encode_dib(&img).expect("encode");
    assert_eq!(dib.len(), 40 + 16);
    let word = |o: usize| u32::from_le_bytes(dib[o..o + 4].try_into().expect("4 bytes"));
    assert_eq!(word(0), 40);
    assert_eq!(word(4), 2);
    assert_eq!(word(8), 2, "positive height = bottom-up");
    assert_eq!(u16::from_le_bytes([dib[14], dib[15]]), 32);
    assert_eq!(word(16), 0, "BI_RGB");
    assert_eq!(word(20), 16);
    assert_eq!(&dib[40 + 4..40 + 8], &[3, 2, 1, 4], "first stored row is the bottom row, BGRA");
    assert_eq!(&dib[40 + 8..40 + 12], &[30, 20, 10, 255], "top-left pixel lands in the last row");
}

#[test]
fn dib_rejects_empty_and_oversized() {
    assert!(encode_dib(&image::RgbaImage::new(0, 0)).is_err());
    assert!(encode_dib(&image::RgbaImage::new(MAX_SIDE + 1, 1)).is_err());
}

#[test]
fn payloads_round_trip_png() {
    let mut img = image::RgbaImage::new(3, 1);
    img.put_pixel(2, 0, image::Rgba([200, 100, 50, 128]));
    let mut src = Vec::new();
    image::DynamicImage::ImageRgba8(img.clone())
        .write_to(&mut std::io::Cursor::new(&mut src), image::ImageFormat::Png)
        .expect("png");
    let (dib, png) = prepare_clipboard_payloads(&src).expect("payloads");
    assert_eq!(dib.len(), 40 + 12);
    let back = image::load_from_memory(&png).expect("decode").to_rgba8();
    assert_eq!(back, img);
    assert!(prepare_clipboard_payloads(b"not an image").is_err());
}
