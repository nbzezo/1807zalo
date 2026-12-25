//! Timing and geometry of the chat list's motion: which messages enter with motion, how the
//! list follows its end, and how the typing bubble opens and closes.

use std::time::{Duration, Instant};

use zalo_rust::chat::{ChatMessage, TypingEvent};
use zalo_rust::chat_motion::{
    dot_lift, dot_offset, highlight_strength, is_new, menu_moving, menu_slide, reaction_motion, Appear, AppearTracker, Follow,
    Motion, TypingPeer, TypingTail, FOLLOW_SECS, MAX_LIVE_BATCH, MENU_SLIDE, REACTION_RISE, SENT_RISE, SENT_SECS,
    TYPING_ROW_H,
};
use zalo_rust::typing_state::{TypingState, TYPING_TTL};

const ON: fn() -> Motion = || Motion::new(true, 1.0);
const OFF: fn() -> Motion = || Motion::new(false, 1.0);

fn peer(uid: &str) -> Option<TypingPeer> {
    Some(TypingPeer { uid: uid.into(), name: Some("An".into()) })
}

fn message(id: &str, client_id: &str) -> ChatMessage {
    ChatMessage { id: id.into(), client_message_id: client_id.into(), ..Default::default() }
}

#[test]
fn a_sent_message_rises_into_place_and_then_rests() {
    let mut rows = AppearTracker::default();
    rows.announce("c1", Appear::Sent);
    let started = rows.begin_frame(10.0, ON());
    assert!(started.sent && !started.received);

    let first = rows.row("c1", 10.0, ON(), 0.0).expect("entering");
    assert_eq!(first.rise, SENT_RISE);
    assert!((first.opacity - 0.5).abs() < 0.01);
    let mut last = first;
    for step in 1..=9 {
        let now = 10.0 + f64::from(SENT_SECS) * f64::from(step) / 10.0;
        let look = rows.row("c1", now, ON(), 0.0).expect("still entering");
        assert!(look.rise <= last.rise && look.opacity >= last.opacity, "never moves back");
        last = look;
    }
    assert!(last.rise < 1.0 && last.opacity > 0.99);
    assert_eq!(rows.row("c1", 10.0 + f64::from(SENT_SECS), ON(), 0.0), None);
    rows.begin_frame(11.0, ON());
    assert!(!rows.active(), "finished entries are dropped");
}

#[test]
fn the_row_does_not_repeat_the_distance_the_list_already_travels() {
    let mut rows = AppearTracker::default();
    rows.announce("c1", Appear::Sent);
    rows.begin_frame(0.0, ON());
    assert_eq!(rows.row("c1", 0.0, ON(), 40.0).expect("entering").rise, SENT_RISE - 40.0);
    assert_eq!(rows.row("c1", 0.0, ON(), 300.0).expect("entering").rise, 0.0);
}

#[test]
fn a_received_message_only_fades_in() {
    let mut rows = AppearTracker::default();
    rows.announce("m1", Appear::Received);
    assert!(rows.begin_frame(0.0, ON()).received);
    let look = rows.row("m1", 0.0, ON(), 0.0).expect("entering");
    assert_eq!((look.opacity, look.rise), (0.0, 0.0));
    assert_eq!(rows.row("other", 0.0, ON(), 0.0), None, "older rows stay as they are");
}

#[test]
fn nothing_moves_with_animations_off() {
    let mut rows = AppearTracker::default();
    rows.announce("c1", Appear::Sent);
    assert!(!rows.begin_frame(0.0, OFF()).any());
    assert_eq!(rows.row("c1", 0.0, OFF(), 0.0), None);

    let mut tail = TypingTail::default();
    tail.update(peer("1"), false, 0.0, OFF());
    assert_eq!(tail.height(), TYPING_ROW_H);
    assert!(!tail.moving());
    assert_eq!([dot_lift(0, 0.1, OFF()), dot_lift(2, 0.7, OFF())], [0.0; 2], "the dots rest");
    assert_eq!(dot_offset(0.0, OFF()), 0.0, "in the middle of the bubble");
}

#[test]
fn the_speed_setting_shortens_the_motion() {
    assert_eq!(Motion::new(true, 2.0).secs(0.3), 0.15);
    assert_eq!(Motion::new(true, f32::NAN).secs(0.3), 0.3);
    assert_eq!(OFF().secs(0.3), 0.0);
}

#[test]
fn a_catch_up_batch_and_a_late_first_frame_are_not_animated() {
    let mut rows = AppearTracker::default();
    for i in 0..=MAX_LIVE_BATCH {
        rows.announce(&format!("m{i}"), Appear::Received);
    }
    assert!(!rows.begin_frame(0.0, ON()).any());
    assert!(!rows.active());

    let now = Instant::now();
    rows.announce_at("m", Appear::Received, now);
    let started = rows.begin_frame_at(5.0, ON(), now + Duration::from_secs(3));
    assert!(!started.any(), "the window was hidden when the message came");
}

#[test]
fn the_server_copy_of_a_sent_message_is_not_new() {
    let shown = [message("m1", ""), message("out_c1", "c1")];
    assert!(!is_new(&shown, &message("98765", "c1")), "same client id");
    assert!(!is_new(&shown, &message("m1", "")), "same server id");
    assert!(is_new(&shown, &message("m2", "")));
    assert!(is_new(&shown, &message("m3", "c2")));
}

#[test]
fn following_starts_where_the_list_was_and_ends_at_its_end() {
    let mut follow = Follow::start(1000.0, 0.0, 0.2);
    assert_eq!(follow.offset(1060.0, 0.0, 300.0), 1000.0);
    assert_eq!(follow.offset(1093.0, 0.0, 300.0), 1000.0, "the row was measured in the same frame");
    let mut last = 1000.0;
    for step in 1..=12 {
        let y = follow.offset(1093.0, f64::from(step) / 60.0, 300.0);
        assert!(y >= last, "moves one way");
        last = y;
    }
    assert_eq!(last, 1093.0);
    assert!(follow.done(0.2));
}

#[test]
fn following_a_far_end_skips_the_way_there() {
    let mut follow = Follow::start(0.0, 0.0, 0.2);
    assert_eq!(follow.offset(9000.0, 0.0, 300.0), 8700.0);
}

#[test]
fn an_image_loading_during_the_glide_keeps_the_remaining_distance() {
    let mut follow = Follow::start(1000.0, 0.0, 0.2);
    follow.offset(1093.0, 0.0, 300.0);
    let before = 1093.0 - follow.offset(1093.0, 0.1, 300.0);
    let after = 1293.0 - follow.offset(1293.0, 0.1, 300.0);
    assert!((before - after).abs() < 0.001);
}

#[test]
fn the_typing_bubble_opens_and_closes_gradually() {
    let mut tail = TypingTail::default();
    tail.update(None, false, 0.0, ON());
    assert_eq!(tail.height(), 0.0);
    tail.update(peer("1"), false, 1.0, ON());
    assert_eq!(tail.height(), 0.0, "starts from nothing");
    tail.update(peer("1"), false, 1.0 + f64::from(FOLLOW_SECS) / 2.0, ON());
    let half = tail.height();
    assert!(half > 0.0 && half < TYPING_ROW_H && tail.moving());
    tail.update(None, false, 1.0 + f64::from(FOLLOW_SECS) / 2.0, ON());
    assert_eq!(tail.height(), half, "turns around without a jump");
    assert!(tail.shown().is_some(), "stays visible while it closes");
    tail.update(None, false, 3.0, ON());
    assert_eq!(tail.height(), 0.0);
    assert!(tail.shown().is_none() && !tail.moving());
}

#[test]
fn the_message_takes_the_place_of_the_typing_bubble() {
    let mut tail = TypingTail::default();
    tail.update(peer("1"), false, 0.0, ON());
    tail.update(peer("1"), false, 1.0, ON());
    assert_eq!(tail.height(), TYPING_ROW_H);
    tail.update(None, true, 2.0, ON());
    assert!(tail.shown().is_none(), "the bubble is gone at once");
    assert_eq!(tail.height(), TYPING_ROW_H, "its space closes gradually");

    for row_h in [30.0_f32, 44.0, 90.0] {
        let mut tail = tail.clone();
        let old_end = 1000.0 + TYPING_ROW_H;
        let mut follow = Follow::start(old_end, 2.0, FOLLOW_SECS);
        let ys: Vec<f32> = (0..=20)
            .map(|i| {
                let now = 2.0 + f64::from(i) / 60.0;
                tail.update(None, false, now, ON());
                let end = 1000.0 + row_h + tail.height();
                follow.offset(end, now, 300.0).min(end)
            })
            .collect();
        assert!((ys[0] - old_end).abs() < 0.01);
        assert!((ys[20] - (1000.0 + row_h)).abs() < 0.01);
        let up = ys.windows(2).all(|w| w[1] >= w[0] - 0.01);
        let down = ys.windows(2).all(|w| w[1] <= w[0] + 0.01);
        assert!(up || down, "row {row_h}: the list turned around: {ys:?}");
    }
}

#[test]
fn typing_dots_hop_one_after_another() {
    let highest = |t: f64| {
        (0..3)
            .max_by(|&a, &b| dot_lift(a, t, ON()).total_cmp(&dot_lift(b, t, ON())))
            .expect("three dots")
    };
    assert_eq!([highest(0.6), highest(1.0), highest(1.4)], [0, 1, 2]);
    for step in 0..60 {
        let lift = dot_lift(1, f64::from(step) / 12.0, ON());
        assert!((0.0..=1.0).contains(&lift));
        assert!(dot_offset(lift, ON()).abs() <= 3.0, "the dot stays inside the bubble");
    }
}

#[test]
fn the_typing_peer_is_known_until_the_signal_expires() {
    let now = Instant::now();
    let mut state = TypingState::default();
    let event = TypingEvent { thread_id: "g1".into(), uid: "7".into(), is_typing: true };
    state.apply(event, Some("An".into()), "me", now);
    assert_eq!(state.peer("g1", now), peer("7"));
    assert_eq!(state.peer("g1", now + TYPING_TTL), None);
    assert_eq!(state.peer("g2", now), None);
}

#[test]
fn the_highlight_of_a_message_jumped_to_fades_in_holds_and_fades_out() {
    let at = |elapsed: f32| highlight_strength(3.0 - elapsed, 3.0, 0.2, 0.9);
    assert_eq!(at(0.0), 0.0);
    assert!((at(0.1) - 0.5).abs() < 1e-4);
    assert_eq!(at(1.0), 1.0);
    assert!((at(2.55) - 0.5).abs() < 1e-4);
    assert_eq!(at(3.0), 0.0);
}

#[test]
fn without_animations_the_highlight_is_on_until_it_ends() {
    let at = |elapsed: f32| highlight_strength(3.0 - elapsed, 3.0, 0.0, 0.0);
    assert_eq!([at(0.0), at(1.5), at(2.99), at(3.0)], [1.0, 1.0, 1.0, 0.0]);
}

#[test]
fn the_menu_slides_into_place_and_its_reactions_follow_one_by_one() {
    assert_eq!(menu_slide(0.0, 1.0), -MENU_SLIDE);
    let (mut slide, mut rises) = (-MENU_SLIDE, [REACTION_RISE; 6]);
    let mut age = 0.0;
    while menu_moving(6, age, 1.0) {
        let next = menu_slide(age, 1.0);
        assert!(next >= slide && next <= 0.0);
        slide = next;
        for (i, rise) in rises.iter_mut().enumerate() {
            let now = reaction_motion(i, age, 1.0);
            assert!(now.rise <= *rise && now.rise >= 0.0 && (0.0..=1.0).contains(&now.opacity));
            *rise = now.rise;
        }
        assert!(rises.windows(2).all(|w| w[0] <= w[1]), "a later reaction overtook at {age}: {rises:?}");
        age += 1.0 / 240.0;
        assert!(age < 1.0, "never ends");
    }
    assert_eq!(menu_slide(age, 1.0), 0.0);
    assert!((0..6).all(|i| reaction_motion(i, age, 1.0).opacity == 1.0));
}

#[test]
fn without_animations_the_menu_is_in_place_at_once() {
    assert!(!menu_moving(6, 0.0, 0.0));
    assert_eq!(menu_slide(0.0, 0.0), 0.0);
    assert!((0..6).all(|i| reaction_motion(i, 0.0, 0.0).opacity == 1.0 && reaction_motion(i, 0.0, 0.0).rise == 0.0));
}

#[test]
fn the_typing_bubble_names_who_types_only_in_a_group() {
    use zalo_rust::chat_motion::typing_words;
    assert_eq!(typing_words("Lê Thị Mai", false), "Đang soạn tin");
    assert_eq!(typing_words("Lê Hùng", true), "Lê Hùng đang soạn tin");
}
