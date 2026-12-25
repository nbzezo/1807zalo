//! Photos, videos and files in messages, by the rules both frontends draw by: no window, network or
//! account data.

use serde_json::json;
use zalo_rust::app_core::thumb_cache_key;
use zalo_rust::chat::{ChatMessage, MediaGroupLayout};
use zalo_rust::ui_core::media::{
    album_columns, album_order, album_rendered_width, album_tile, attachment_meta, image_file_url, is_sharper,
    photo_caption, photo_effective_url, photo_expired_width, photo_open_target, photo_placeholder_size, photo_title,
    video_thumb_url, video_title, voice_bars, voice_duration, voice_wave_width,
};
use zalo_rust::ui_core::message_kind::AttachmentKind;

const THUMB: &str = "https://photo-stal-1.zdn.vn/thumb/a.jpg";
const LARGE: &str = "https://photo-stal-1.zdn.vn/normal/a.jpg";
const ORIGINAL: &str = "https://photo-stal-1.zdn.vn/original/a.jpg";

fn photo(text: &str) -> ChatMessage {
    ChatMessage {
        id: "p1".into(),
        text: text.into(),
        link_thumb: Some(THUMB.into()),
        link_url: Some(LARGE.into()),
        photo_original_url: Some(ORIGINAL.into()),
        ..Default::default()
    }
}

#[test]
fn a_dead_photo_gives_way_to_its_other_copies() {
    let msg = photo("[Hình ảnh]");
    let shown = |dead: &[&str]| {
        let dead: Vec<_> = dead.iter().map(|url| thumb_cache_key(url)).collect();
        photo_effective_url(&msg, |key| dead.iter().any(|other| other == key))
    };
    assert_eq!(shown(&[]), Some(THUMB));
    assert_eq!(shown(&[THUMB]), Some(LARGE));
    assert_eq!(shown(&[THUMB, LARGE]), Some(ORIGINAL));
    assert_eq!(shown(&[THUMB, LARGE, ORIGINAL]), Some(ORIGINAL), "the last one tells the reader");
    assert_eq!(photo_effective_url(&ChatMessage::default(), |_| false), None);

    assert_eq!(photo_open_target(&msg, THUMB), LARGE);
    let restored = ChatMessage { backup_media_ref: Some("backup-media:1".into()), ..msg };
    assert_eq!(photo_open_target(&restored, THUMB), "backup-media:1");
}

#[test]
fn only_words_of_the_sender_are_a_caption() {
    let caption = |text: &str| photo_caption(&photo(text)).map(str::to_owned);
    assert_eq!(caption("[Hình ảnh]"), None);
    assert_eq!(caption("[Hình ảnh] Đẹp quá"), Some("Đẹp quá".into()));
    assert_eq!(caption("[Đã thu hồi] [Hình ảnh] Đẹp"), Some("Đẹp".into()));
    assert_eq!(caption(THUMB), None);
    assert_eq!(caption("[Hình ảnh] IMG_1.JPG"), None);
    let named = ChatMessage { link_desc: Some("a.png".into()), ..photo("[Hình ảnh] Đẹp") };
    assert_eq!(photo_caption(&named), Some("Đẹp"));
    let told = ChatMessage { link_desc: Some(" Ở kho ".into()), ..photo("[Hình ảnh]") };
    assert_eq!(photo_caption(&told), Some("Ở kho"));

    let titled = |title: &str| photo_title(&ChatMessage { link_title: Some(title.into()), ..photo("") }).to_owned();
    assert_eq!([titled("Kho"), titled(THUMB), titled(" ")], ["Kho", "Hình ảnh", "Hình ảnh"]);
}

#[test]
fn an_expired_link_is_not_a_sharper_photo() {
    assert!(is_sharper([1200, 600], [240, 120]));
    assert!(!is_sharper([240, 120], [240, 120]), "no larger");
    assert!(!is_sharper([600, 600], [240, 120]), "another picture");
}

#[test]
fn an_album_fills_its_width_with_whole_tiles() {
    assert_eq!([1, 2, 3, 4, 5, 9].map(album_columns), [2, 2, 3, 2, 3, 3]);
    for count in 2..10 {
        for widest in [120.0, 257.3, 360.0, 500.0] {
            let (tile, width) = (album_tile(count, widest), album_rendered_width(count, widest));
            let columns = album_columns(count) as f32;
            assert_eq!(tile, tile.floor());
            assert_eq!(width, tile * columns + 3.0 * (columns - 1.0));
            assert!(width <= widest.min(360.0), "{count} photos in {widest}: {width}");
        }
    }
    let placed = |index| ChatMessage { media_group: Some(MediaGroupLayout::new("7", index, 3)), ..photo("") };
    let mut photos = [placed(2), placed(0), placed(1)];
    album_order(&mut photos, |photo| photo);
    assert_eq!(photos.map(|photo| photo.media_group.unwrap().index), [0, 1, 2]);
}

#[test]
fn empty_boxes_never_pass_the_width_they_have() {
    for widest in [60.0, 130.0, 300.0, 520.0] {
        assert!(photo_expired_width(widest) <= widest);
        assert!(photo_placeholder_size(140.0, widest)[0] <= widest);
    }
    assert_eq!(photo_placeholder_size(140.0, 520.0), [280.0, 150.0]);
}

#[test]
fn a_file_is_described_by_its_kind_and_extension() {
    assert_eq!(attachment_meta(AttachmentKind::Pdf, "a.pdf"), "Tài liệu PDF");
    assert_eq!(attachment_meta(AttachmentKind::Excel, "a.xlsx"), "Bảng tính Excel · XLSX");
    assert_eq!(attachment_meta(AttachmentKind::PowerPoint, "a.pptx"), "Bài thuyết trình PPTX");
    assert_eq!(attachment_meta(AttachmentKind::Image, "a.png"), "Hình ảnh · PNG");
    assert_eq!(attachment_meta(AttachmentKind::GenericFile, "Makefile"), "Tập tin");
}

#[test]
fn videos_and_image_files_skip_addresses_that_only_download() {
    let renew = "https://files.zdn.vn/renewMedia/1";
    let sent = |thumb: &str, url: &str| ChatMessage {
        link_thumb: Some(thumb.into()),
        link_url: Some(url.into()),
        ..Default::default()
    };
    assert_eq!(image_file_url(&sent(renew, THUMB)), Some(THUMB));
    assert_eq!(image_file_url(&sent("", renew)), None);
    assert_eq!(video_thumb_url(&sent(THUMB, renew)), Some(THUMB));
    assert_eq!(video_thumb_url(&sent("local://a.png", "https://v.zdn.vn/a.mp4")), None);

    let titled = |title: &str| ChatMessage { link_title: Some(title.into()), ..Default::default() };
    assert_eq!(video_title(&titled("Phim hè"), "a.mp4"), "Phim hè");
    assert_eq!(video_title(&titled("a81f3c5d7e9b1a2c4d6e8f"), "a.mp4"), "Video");
    assert_eq!(video_title(&titled(""), "a.mp4"), "a.mp4");
}

#[test]
fn a_voice_message_keeps_its_wave_and_says_only_a_known_length() {
    for width in [40.0, 160.0, 400.0].map(voice_wave_width) {
        let bars = voice_bars("m1", width);
        assert_eq!(bars, voice_bars("m1", width));
        assert_ne!(bars, voice_bars("m2", width));
        assert!(bars.len() as f32 * 5.0 <= width && bars.iter().all(|bar| (3.5..=14.0).contains(bar)));
    }
    let long = |source| voice_duration(&ChatMessage { history_source: Some(source), ..Default::default() });
    assert_eq!(long(json!({ "duration": 65000 })), "01:05");
    assert_eq!(long(json!({ "meta": { "attachsList": [{ "duration": 3000 }] } })), "00:03");
    assert_eq!(long(json!({})), "--:--");
}
