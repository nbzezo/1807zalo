//! The call on screen: its states, its buttons, who is in it, and where its window puts them.

use std::time::{Duration, Instant};

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::app_core::model::calls::{
    answer, camera_at_ring, camera_name, is_video_key, video_key, ActiveCall, Callee, CameraReadiness, Me, ANSWERING,
    IN_CALL, REMOTE_VIDEOS, RINGS,
};
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::chat::{SidebarMember, Thread};
use zalo_rust::ui_core::call_layout::{per_page, stage, window_size, Tile, MIN_SIZE, MOST_TILES, WIDE};

fn callee(name: &str, is_video: bool, is_group: bool) -> Callee {
    Callee { id: "101".into(), name: name.into(), is_video, is_group }
}

fn origin() -> AccountStamp {
    AccountStamp::new("900".to_owned(), 7)
}

fn member(id: &str, name: &str) -> SidebarMember {
    SidebarMember { id: id.into(), name: name.into(), ..SidebarMember::default() }
}

fn names(people: &[(String, Option<String>)]) -> Vec<&str> {
    people.iter().map(|(name, _)| name.as_str()).collect()
}

const ME: Me<'static> = Me { uin: "900", name: "Trần Bình", avatar: None };

#[test]
fn a_call_follows_the_engine() {
    let now = Instant::now();
    let mut call = ActiveCall::dialing(callee("An", true, false), "Đang kết nối…", false, now);
    assert!(!call.follow("calling"));
    assert_eq!(call.state_label, "Đang đổ chuông…");
    // Once connected the engine is told that the camera is off, but only once.
    assert!(call.follow("incall"));
    assert_eq!(call.state_label, IN_CALL);
    assert!(!call.follow("connected"));
    assert_eq!(call.timer(now + Duration::from_secs(125)), "02:05");
}

#[test]
fn the_caller_hears_a_tone_until_the_call_is_answered_or_fails() {
    let now = Instant::now();
    let mut call = ActiveCall::dialing(callee("An", false, false), "Đang kết nối…", false, now);
    assert!(!call.is_waiting_for_answer, "nobody is rung yet");
    for (state, waits) in [("calling", true), ("ringing", true), ("connecting", false), ("ringing", true)] {
        call.follow(state);
        assert_eq!(call.is_waiting_for_answer, waits, "{state}");
    }
    call.follow("connected");
    assert!(!call.is_waiting_for_answer);

    let mut call = ActiveCall::dialing(callee("An", false, false), "", false, now);
    call.follow("calling");
    call.refused(1, "Máy bận".into());
    assert!(!call.is_waiting_for_answer);
    call.follow("ringing");
    assert!(!call.is_waiting_for_answer, "a late answer of a call that failed");
    call.retry(false, now);
    call.follow("calling");
    assert!(call.is_waiting_for_answer);

    let mut call = ActiveCall::ringing(callee("An", false, false), false, now);
    call.follow("ringing");
    assert!(!call.is_waiting_for_answer, "the user is the one who is called");
}

#[test]
fn a_ringing_call_is_answered_with_or_without_the_camera() {
    let mut call = ActiveCall::ringing(callee("An", true, false), true, Instant::now());
    assert_eq!((call.state_label.as_str(), call.subtitle()), (RINGS, "Cuộc gọi video đến"));
    call.quick_reply_popover_open = true;
    call.answered(false);
    assert_eq!(call.state_label, ANSWERING);
    assert!(!call.is_incoming_ringing && !call.cam_enabled && !call.quick_reply_popover_open);
    let command = answer(origin(), Some(42), true, true);
    assert!(matches!(command, WorkerCmd::AnswerCall { call_id: Some(42), accept: true, cam_start_off: true, .. }));
}

#[test]
fn a_refused_call_says_why_and_can_be_tried_again() {
    let now = Instant::now();
    let mut call = ActiveCall::dialing(callee("An", true, false), "", true, now);
    assert!(call.has_stage());
    call.refused(-5, "Lỗi khởi tạo cuộc gọi (401): Máy bận".into());
    assert_eq!(call.error(), Some("Máy bận"));
    assert!(!call.is_live() && !call.has_stage());
    // A state that comes late does not hide the reason.
    call.follow("ringing");
    assert_eq!(call.state_label, "Không thể thực hiện cuộc gọi");
    call.retry(false, now);
    assert!(call.is_live() && call.error_code.is_none() && !call.cam_enabled);
    assert!(matches!(call.dial(origin()), WorkerCmd::StartCall { is_video: true, is_group: false, .. }));
}

#[test]
fn the_camera_turns_on_only_when_there_is_one() {
    let mut call = ActiveCall::dialing(callee("An", false, false), "", false, Instant::now());
    assert!(!call.turn_camera(|| CameraReadiness::NoCameraDevice));
    assert!(!call.cam_enabled && !call.is_video);
    assert!(call.turn_camera(|| CameraReadiness::Ready));
    assert!(call.cam_enabled && call.is_video, "a voice call becomes a video call");
    assert!(call.turn_camera(|| unreachable!("nothing is needed to turn it off")));
    assert!(!call.cam_enabled && call.is_video);
    let camera = ["Cam".to_owned()];
    assert_eq!(CameraReadiness::of(false, &camera), CameraReadiness::MissingFfmpeg);
    assert_eq!(CameraReadiness::of(true, &[]), CameraReadiness::NoCameraDevice);
    assert!(camera_at_ring(true, true, &[], true), "it may still be found");
    assert!(!camera_at_ring(true, true, &[], false) && !camera_at_ring(false, true, &camera, false));
    assert_eq!(camera_name("", &camera, false), "Cam");
}

#[test]
fn everybody_in_a_group_is_shown_once() {
    let call = ActiveCall::dialing(callee("Nhóm Lan", true, true), "", false, Instant::now());
    let members = [member("900", "Trần Bình"), member("1", "An"), member("2", "Chi")];
    let people = call.people(&ME, &[], Some(&members));
    assert_eq!(names(&people), ["Trần Bình (Bạn)", "Nhóm Lan", "An", "Chi"]);
    assert_eq!(names(&call.people(&ME, &[], None)).len(), 2);
    let friend = Thread { id: "5".into(), name: "An".into(), avatar: Some("a.jpg".into()), ..Thread::default() };
    let call = ActiveCall::dialing(callee("An, Trần Bình", true, true), "", false, Instant::now());
    let people = call.people(&ME, &[friend], None);
    assert_eq!(people[1], ("An".to_owned(), Some("a.jpg".to_owned())));
    assert_eq!(people.len(), 2, "the user is there already");
}

#[test]
fn only_people_who_are_not_in_the_call_can_be_asked() {
    let mut call = ActiveCall::dialing(callee("An", true, true), "", false, Instant::now());
    let members = [member("900", "Trần Bình"), member("1", "An"), member("2", "Đức"), member("3", "Chi")];
    let people = vec![("Trần Bình (Bạn)".to_owned(), None), ("An".to_owned(), None)];
    let ids = |call: &ActiveCall, people: &[_]| -> Vec<String> {
        call.invitable("900", people, &members).iter().map(|member| member.id.clone()).collect()
    };
    assert_eq!(ids(&call, &people), ["2", "3"]);
    call.invite_search_query = "duc".into();
    assert_eq!(ids(&call, &people), ["2"]);
    assert_eq!(call.invited("Đức"), "Đã gửi lời mời gọi nhóm tới Đức");
    call.invited("Đức");
    assert_eq!(call.partner_name, "An, Đức");
}

#[test]
fn the_names_of_the_pictures_match_the_places() {
    assert_eq!(video_key(1), REMOTE_VIDEOS[0]);
    assert_eq!(video_key(6), REMOTE_VIDEOS[5]);
    assert!((0..7).all(|place| is_video_key(&video_key(place))));
    assert!(!is_video_key("avatar"));
}

#[test]
fn every_person_on_a_page_has_a_tile_inside_the_stage() {
    for width in [400.0, 520.0, 860.0, 1600.0, 2600.0] {
        let count = per_page(width);
        // A page used to hold eight people of whom only six were drawn.
        assert!((1..=MOST_TILES).contains(&count), "{width}: {count}");
        for people in 1..=count {
            let tiles = stage(&vec![WIDE; people], None, Tile::new(12.0, 12.0, width, 300.0));
            assert_eq!(tiles.iter().flatten().count(), people, "{width}: {people}");
            for tile in tiles.into_iter().flatten() {
                assert!(tile.x >= 11.5 && tile.y >= 11.5 && tile.w > 0.0 && tile.h > 0.0);
                assert!(tile.x + tile.w <= width + 12.5 && tile.y + tile.h <= 312.5);
            }
        }
    }
    let (width, height) = window_size(true);
    assert!(width >= MIN_SIZE.0 && height >= MIN_SIZE.1);
}
