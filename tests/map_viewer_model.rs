//! How the large map of a shared place is moved, zoomed and asked for.

use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::location::LocationData;
use zalo_rust::ui_core::map_viewer::{card_bottom, card_width, is_large, map_size, sharer, MapView, CARD_WIDTH};
use zalo_rust::ui_core::photo_viewer::WHEEL_NOTCH;

fn office() -> LocationData {
    LocationData {
        label: Some("Văn phòng".into()),
        address: Some("12 Đường số 5".into()),
        ..LocationData::new(10.77, 106.69).unwrap()
    }
}

fn map() -> MapView {
    MapView::new(&office(), "Đạt", "04:18").of_thread("101")
}

#[test]
fn the_card_tells_what_the_place_is_and_who_sent_it() {
    let map = map();
    assert_eq!((map.heading(), map.address()), ("Văn phòng", Some("12 Đường số 5")));
    assert_eq!((map.coords().as_str(), map.thread_id()), ("10.770000, 106.690000", "101"));
    assert_eq!(map.sent().as_deref(), Some("Đạt gửi lúc 04:18"));
    assert_eq!(map.google_url(), "https://www.google.com/maps?q=10.770000,106.690000");
    assert_eq!(map.directions_url(), "https://www.google.com/maps/dir/?api=1&destination=10.770000,106.690000");
    let bare = LocationData { label: Some(" ".into()), address: None, ..office() };
    let bare = MapView::new(&bare, "", "04:18");
    assert_eq!((bare.heading(), bare.address()), ("Bản đồ vị trí", None));
    assert_eq!(bare.sent().as_deref(), Some("Gửi lúc 04:18"));
    assert_eq!(MapView::new(&office(), "Đạt", "").sent().as_deref(), Some("Đạt gửi"));
}

#[test]
fn the_sender_of_a_place_has_a_name() {
    let mut msg = zalo_rust::chat::ChatMessage { sender: " ".into(), ..Default::default() };
    assert_eq!(sharer(&msg, "Lan"), "Lan");
    msg.sender = "Đạt".into();
    assert_eq!(sharer(&msg, "Lan"), "Đạt");
    msg.is_outgoing = true;
    assert_eq!(sharer(&msg, "Lan"), "Tôi");
}

#[test]
fn one_notch_of_the_wheel_is_one_level_however_it_is_spread() {
    let mut map = map();
    let start = map.zoom();
    for _ in 0..10 {
        map.wheel(WHEEL_NOTCH / 10.0);
    }
    assert_eq!(map.zoom(), start + 1);
    map.wheel(-2.0 * WHEEL_NOTCH);
    assert_eq!(map.zoom(), start - 1);
    map.zoom_by(100);
    assert_eq!(map.zoom(), 18);
    map.zoom_by(-100);
    assert_eq!(map.zoom(), 3);
}

#[test]
fn a_dragged_map_stays_where_it_was_let_go() {
    let mut map = map();
    map.drag((40.0, -30.0));
    assert_eq!(map.dragged(), (40.0, -30.0));
    let near = |(x, y): (f32, f32), (left, top): (f32, f32)| (x - left).abs() < 0.1 && (y - top).abs() < 0.1;
    assert!(near(map.pin(), (40.0, -30.0)));
    map.release();
    assert_eq!(map.dragged(), (0.0, 0.0));
    assert!(near(map.pin(), (40.0, -30.0)), "{:?}", map.pin());
    map.recenter();
    assert!(near(map.pin(), (0.0, 0.0)));
}

#[test]
fn the_pin_is_near_on_both_sides_of_the_date_line() {
    let place = LocationData::new(0.0, 179.999).unwrap();
    let mut map = MapView::new(&place, "", "");
    map.drag((-200.0, 0.0));
    map.release();
    assert!(map.pin().0.abs() < 201.0, "{:?}", map.pin());
}

#[test]
fn the_picture_before_is_shown_until_the_next_one_comes() {
    let mut map = map();
    let size = [640, 704];
    let (first, command) = map.picture(size);
    assert!(is_large(&first) && map.uses(&first) && map.drawn().is_none());
    let WorkerCmd::FetchMapPreview { key, width, height, .. } = command else { panic!("another command") };
    assert_eq!((key.as_str(), width, height), (first.as_str(), 640, 704));
    assert_eq!(map.came(size), None);
    map.zoom_by(1);
    let (second, _) = map.picture(size);
    let old = map.drawn().unwrap();
    assert_eq!((old.key, old.size, old.offset), (first.as_str(), (1280.0, 1408.0), (0.0, 0.0)));
    assert!(map.uses(&first) && map.uses(&second));
    assert_eq!(map.came(size), Some(first.clone()));
    assert_eq!(map.came(size), None, "it came already");
    assert_eq!(map.drawn().map(|drawn| drawn.key), Some(second.as_str()));
    assert!(!map.uses(&first));
}

#[test]
fn the_picture_covers_the_pane_and_the_card_leaves_room() {
    assert_eq!(map_size((608.0, 668.0)), [640, 704]);
    assert_eq!(map_size((640.0, 1.0)), [640, 64]);
    assert_eq!(map_size((9000.0, 0.0)), [4096, 64]);
    assert_eq!(card_width(608.0), CARD_WIDTH);
    assert_eq!(card_width(384.0), 300.0);
    assert!(card_bottom(502.0) > card_bottom(608.0), "the source of the map stays readable");
}
