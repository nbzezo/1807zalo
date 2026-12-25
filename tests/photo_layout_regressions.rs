//! Photo messages keep the shape of the photo, and a blurry thumbnail is replaced by a larger
//! version. Pure layout and URL choice: no window, network or account data.

use eframe::egui::Vec2;
use zalo_rust::chat::ChatMessage;
use zalo_rust::app_core::thumb_cache_key;
use zalo_rust::gui::{photo_display_size, photo_frame_size, sharper_photo_url};

const THUMB: &str = "https://photo-stal-1.zdn.vn/thumb/a.jpg";
const LARGE: &str = "https://photo-stal-1.zdn.vn/normal/a.jpg";
const ORIGINAL: &str = "https://photo-stal-1.zdn.vn/original/a.jpg";

fn photo(size: Option<[u32; 2]>) -> ChatMessage {
    ChatMessage {
        id: "p1".into(),
        text: "[Hình ảnh]".into(),
        link_thumb: Some(THUMB.into()),
        link_url: Some(LARGE.into()),
        photo_original_url: Some(ORIGINAL.into()),
        media_size: size,
        ..Default::default()
    }
}

#[test]
fn photos_are_never_stretched_or_upscaled() {
    for (w, h) in [(840, 156), (500, 1660), (1600, 701), (1080, 1920), (300, 300), (56, 56), (4000, 90)] {
        let src = Vec2::new(w as f32, h as f32);
        for max_width in [90.0, 256.0, 333.3, 496.0] {
            let shown = photo_display_size(src, max_width);
            assert!(shown.x <= max_width && shown.x <= 420.0 && shown.y <= 340.0, "{src:?} {shown:?}");
            assert!(shown.x <= src.x && shown.y <= src.y, "{src:?} upscaled to {shown:?}");
            // The short side follows the long one, up to rounding to whole points.
            let (long, short) = if src.x >= src.y {
                (shown.x / src.x, (shown.y, src.y))
            } else {
                (shown.y / src.y, (shown.x, src.x))
            };
            assert!((short.0 - short.1 * long).abs() <= 1.01, "{src:?} {shown:?}");
        }
    }
}

#[test]
fn small_and_narrow_photos_get_a_larger_frame_instead_of_stretching() {
    let strip = photo_display_size(Vec2::new(840.0, 156.0), 496.0);
    assert_eq!(strip, Vec2::new(420.0, 78.0));
    assert_eq!(photo_frame_size(strip, 140.0, 496.0), strip);

    let tall = photo_display_size(Vec2::new(500.0, 1660.0), 496.0);
    assert_eq!(photo_frame_size(tall, 140.0, 496.0), Vec2::new(140.0, 340.0));
    assert_eq!(photo_frame_size(tall, 280.0, 496.0), Vec2::new(280.0, 340.0));
    assert_eq!(photo_frame_size(tall, 280.0, 200.0).x, 200.0, "never wider than the chat allows");

    let icon = photo_display_size(Vec2::new(56.0, 56.0), 496.0);
    assert_eq!(icon, Vec2::new(56.0, 56.0));
    assert_eq!(photo_frame_size(icon, 140.0, 496.0), Vec2::new(140.0, 90.0));
}

#[test]
fn blurry_thumbnail_asks_for_the_larger_photo() {
    let need = Vec2::new(420.0, 184.0);
    let msg = photo(Some([1600, 701]));
    assert_eq!(sharper_photo_url(&msg, THUMB, [240, 105], need, |_| false), Some(LARGE));
    // A dead link moves on to the original, then gives up.
    let large_key = thumb_cache_key(LARGE);
    assert_eq!(sharper_photo_url(&msg, THUMB, [240, 105], need, |k| k == large_key), Some(ORIGINAL));
    assert_eq!(sharper_photo_url(&msg, THUMB, [240, 105], need, |_| true), None);
}

#[test]
fn no_extra_download_when_it_would_not_help() {
    let need = Vec2::new(420.0, 184.0);
    let msg = photo(Some([1600, 701]));
    assert_eq!(sharper_photo_url(&msg, THUMB, [420, 184], need, |_| false), None, "sharp already");
    // Previews are decoded to 720 px, however dense the screen is.
    assert_eq!(sharper_photo_url(&msg, THUMB, [720, 315], need * 3.0, |_| false), None);
    let small = photo(Some([240, 105]));
    assert_eq!(sharper_photo_url(&small, THUMB, [240, 105], need, |_| false), None, "full size");

    let mut same = photo(Some([1600, 701]));
    same.link_url = Some(THUMB.into());
    same.photo_original_url = None;
    assert_eq!(sharper_photo_url(&same, THUMB, [240, 105], need, |_| false), None, "same file");
    same.link_url = Some("http://192.168.1.5/a.jpg".into());
    assert_eq!(sharper_photo_url(&same, THUMB, [240, 105], need, |_| false), None, "unsafe host");

    let mut restored = photo(Some([1600, 701]));
    restored.backup_media_ref = Some("backup-media:1".into());
    assert_eq!(sharper_photo_url(&restored, "backup-media:1", [240, 105], need, |_| false), None);
}
