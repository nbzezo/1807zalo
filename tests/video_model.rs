//! What a click on a video does, and what its picture shows meanwhile.

use zalo_rust::app_core::model::videos::{Click, VideoState, Videos};

const URL: &str = "https://video.example/a.mp4";

/// A click long after the last one.
fn click(videos: &mut Videos, is_here: bool) -> Click {
    static NOW: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    videos.click(URL, is_here, NOW.fetch_add(1000, std::sync::atomic::Ordering::SeqCst))
}

fn fetch(videos: &mut Videos) -> std::sync::Arc<zalo_rust::app_core::model::videos::Transfer> {
    match click(videos, false) {
        Click::Fetch(transfer) => transfer,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_video_is_downloaded_once_and_played_at_once_later() {
    let mut videos = Videos::default();
    assert_eq!(videos.state(URL, || false), VideoState::Idle);
    let transfer = fetch(&mut videos);
    assert_eq!(videos.state(URL, || false), VideoState::Coming(None));
    assert!(!transfer.report(5, 0), "nobody told how large it is");
    assert!(transfer.report(62, 100) && !transfer.report(62, 100));
    assert_eq!(videos.state(URL, || false), VideoState::Coming(Some(62)));
    assert!(videos.ended(URL, transfer.stopped(), true));
    assert_eq!(videos.state(URL, || unreachable!()), VideoState::Here);
    assert!(matches!(click(&mut videos, true), Click::Play));
}

#[test]
fn another_click_stops_it_and_nothing_is_played() {
    let mut videos = Videos::default();
    let transfer = fetch(&mut videos);
    assert!(matches!(click(&mut videos, false), Click::Stopped));
    assert!(transfer.stopped().load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(videos.state(URL, || false), VideoState::Idle);
    assert!(!videos.ended(URL, transfer.stopped(), true), "it came although it was stopped");
    assert_eq!(videos.state(URL, || false), VideoState::Here);
}

#[test]
fn a_video_that_was_stopped_can_be_asked_for_again_at_once() {
    let mut videos = Videos::default();
    let first = fetch(&mut videos);
    assert!(matches!(click(&mut videos, false), Click::Stopped));
    let second = fetch(&mut videos);
    assert!(!videos.ended(URL, first.stopped(), false), "the end of the first is not that of the second");
    assert_eq!(videos.state(URL, || false), VideoState::Coming(None));
    assert!(videos.ended(URL, second.stopped(), true));
}

#[test]
fn a_failed_video_is_tried_again() {
    let mut videos = Videos::default();
    let transfer = fetch(&mut videos);
    assert!(videos.ended(URL, transfer.stopped(), false));
    assert_eq!(videos.state(URL, || false), VideoState::Failed);
    let _ = fetch(&mut videos);
    assert_eq!(videos.state(URL, || false), VideoState::Coming(None));
}

#[test]
fn a_double_click_is_one_click() {
    let mut videos = Videos::default();
    assert!(matches!(videos.click(URL, false, 1000), Click::Fetch(_)));
    assert!(matches!(videos.click(URL, false, 1200), Click::Repeated));
    assert_eq!(videos.state(URL, || false), VideoState::Coming(None));
    assert!(matches!(videos.click("https://video.example/b.mp4", true, 1300), Click::Play));
    assert!(matches!(videos.click(URL, false, 1400), Click::Stopped), "another video was clicked between");
}

#[test]
fn nothing_is_played_once_something_is_locked() {
    let mut videos = Videos::default();
    let transfer = fetch(&mut videos);
    videos.stop_all();
    assert!(transfer.stopped().load(std::sync::atomic::Ordering::SeqCst));
    assert!(!videos.ended(URL, transfer.stopped(), true));
}
