//! How the photo viewer steps through photos, zooms and moves one.

use zalo_rust::chat::{ChatMessage, VANISH_EXPIRED_TEXT};
use zalo_rust::ui_core::photo_viewer::{
    clean_name, details, fitted_size, is_picture, photos_of, strip, Placing, LEAST_ZOOM, MOST_ZOOM, WHEEL_NOTCH,
};

fn photo(number: u32) -> ChatMessage {
    ChatMessage {
        id: number.to_string(),
        text: "[Hình ảnh]".into(),
        link_thumb: Some(format!("https://photo-stal-1.zdn.vn/{number}.jpg")),
        sender: "An".into(),
        time: "14:03".into(),
        ..ChatMessage::default()
    }
}

#[test]
fn the_photos_of_a_conversation_leave_out_texts_and_what_vanished() {
    let text = ChatMessage { text: "Chào".into(), ..ChatMessage::default() };
    let gone = ChatMessage { text: VANISH_EXPIRED_TEXT.into(), ..photo(2) };
    let mine = ChatMessage { is_outgoing: true, ..photo(3) };
    let photos = photos_of(&[photo(1), text, gone, mine]);
    let senders: Vec<_> = photos.iter().map(|photo| photo.sender.as_str()).collect();
    assert_eq!(senders, ["An", "Bạn"]);
    assert_eq!((photos[0].title.as_str(), photos[0].time.as_str()), ("Hình ảnh", "14:03"));
}

#[test]
fn the_strip_keeps_its_length_near_both_ends() {
    assert_eq!((strip(0, 0), strip(0, 1)), (0..0, 0..0));
    assert_eq!((strip(1, 3), strip(0, 30), strip(29, 30), strip(12, 30)), (0..3, 0..11, 19..30, 7..18));
}

#[test]
fn one_notch_of_the_wheel_doubles_the_photo_however_many_frames_it_takes() {
    let turned = |frames: i32| {
        let mut placing = Placing::default();
        (0..frames).for_each(|_| placing.wheel(WHEEL_NOTCH / frames as f32, None));
        placing.zoom
    };
    assert!((turned(1) - 2.0).abs() < 1e-3);
    assert!((turned(1) - turned(24)).abs() < 1e-3);
}

#[test]
fn what_is_under_the_pointer_stays_there_while_zooming() {
    let mut placing = Placing { zoom: 1.5, pan: (10.0, -20.0) };
    let at = (120.0, 60.0);
    let on_photo = |placing: &Placing| ((at.0 - placing.pan.0) / placing.zoom, (at.1 - placing.pan.1) / placing.zoom);
    let before = on_photo(&placing);
    placing.wheel(25.0, Some(at));
    let after = on_photo(&placing);
    assert!((before.0 - after.0).abs() < 0.01 && (before.1 - after.1).abs() < 0.01, "{before:?} {after:?}");
}

#[test]
fn the_zoom_has_ends_and_a_small_photo_goes_back_to_the_middle() {
    let mut placing = Placing::default();
    placing.wheel(10_000.0, None);
    assert_eq!(placing.zoom, MOST_ZOOM);
    placing.pan = (900.0, 900.0);
    placing.wheel(-10_000.0, None);
    assert_eq!(placing.zoom, LEAST_ZOOM);
    let (base, stage) = ((400.0, 300.0), (800.0, 600.0));
    placing.hold(placing.reach(base, stage));
    assert_eq!(placing.pan, (0.0, 0.0));

    placing = Placing::default();
    placing.toggle();
    assert_eq!(placing.zoom, 2.0);
    placing.pan = (500.0, -500.0);
    placing.hold(placing.reach(base, stage));
    assert_eq!(placing.pan, (20.0, -20.0));
    placing.toggle();
    assert_eq!(placing, Placing::default());
}

#[test]
fn a_photo_fits_the_stage_and_its_words_are_clean() {
    assert_eq!(fitted_size(Some([4000, 2000]), (1048.0, 836.0)), (1000.0, 500.0));
    assert_eq!(fitted_size(Some([100, 100]), (1048.0, 836.0)), (150.0, 150.0), "a small one grows half");
    assert_eq!(clean_name("Biển (1920×1080, 2 MB)"), "Biển");
    assert_eq!(clean_name("Biển (Đà Nẵng)"), "Biển (Đà Nẵng)");
    assert_eq!(details("An", "14:03", Some([10, 20])), "Gửi bởi An lúc 14:03 · 10×20 px");
    assert_eq!(details("An", "", None), "An");
    assert!(is_picture("https://photo-stal-1.zdn.vn/1.jpg") && is_picture("backup-media:1"));
    assert!(!is_picture("https://127.0.0.1/trang") && !is_picture(""));
}
