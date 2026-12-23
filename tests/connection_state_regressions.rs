//! E3 (U2): the connection banner follows the socket of the account and sign-in generation on
//! screen, does not flicker, keeps up without events, never shows another account's or an
//! older link's state, ignores late HTTP verdicts, only offers a retry that can help, and
//! stays one compact line.

use std::time::{Duration, Instant};

use eframe::egui;
use zalo_rust::account_manager::AccountStamp;
use zalo_rust::connection_state::{
    banner, effective_state, next_change_in, observe, retry_applies, BannerView, ConnEvent,
    ConnectionBoard, ConnectionState, RetryTicket, RunningLink, Snapshot, Tone, OFFLINE_AFTER,
    SHOW_AFTER, TEXT_CHECKING, TEXT_OFFLINE, TEXT_RECONNECTING, TEXT_RETRY,
};
use zalo_rust::gui::connection_banner::{self, BANNER_HEIGHT};
use zalo_rust::socket::LinkStatus;

fn link(s: LinkStatus) -> ConnEvent {
    ConnEvent::Link(s)
}

fn reconnecting(a: u32) -> ConnEvent {
    link(LinkStatus::Reconnecting { attempt: a, wait: 100 + u64::from(a) })
}

fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}

#[test]
fn thresholds_match_the_design() {
    assert_eq!(SHOW_AFTER, secs(3));
    assert_eq!(OFFLINE_AFTER, secs(10));
}

#[test]
fn texts_are_vietnamese_and_honest() {
    assert_eq!(TEXT_RECONNECTING, "Đang kết nối lại…");
    assert_eq!(TEXT_OFFLINE, "Kết nối thời gian thực bị gián đoạn. Tin nhắn có thể đến chậm.");
    assert_eq!(TEXT_CHECKING, "Đang kiểm tra phiên đăng nhập…");
    assert_eq!(TEXT_RETRY, "Thử lại");
}

#[test]
fn banner_appears_only_after_three_seconds() {
    let t0 = Instant::now();
    let s = observe(None, &reconnecting(1), t0);
    assert_eq!(banner(&s, t0 + Duration::from_millis(2_999)), None);
    let b = banner(&s, t0 + Duration::from_millis(3_000)).expect("visible");
    assert_eq!(b.text, TEXT_RECONNECTING);
    assert_eq!(b.tone, Tone::Warning);
    assert!(b.retry, "the socket waits in backoff: retry can help");
}

#[test]
fn outage_start_survives_attempts_and_state_changes() {
    let t0 = Instant::now();
    let s1 = observe(None, &reconnecting(1), t0);
    let s2 = observe(Some(&s1), &reconnecting(2), t0 + secs(1));
    let s3 = observe(Some(&s2), &link(LinkStatus::Connecting), t0 + secs(2));
    let s4 = observe(Some(&s3), &reconnecting(3), t0 + secs(4));
    for s in [&s2, &s3, &s4] {
        assert_eq!(s.outage_since, Some(t0));
    }
    assert!(banner(&s4, t0 + secs(4)).is_some());
}

#[test]
fn an_attempt_in_progress_offers_no_retry() {
    let t0 = Instant::now();
    let s1 = observe(None, &reconnecting(1), t0);
    assert_eq!(s1.retry_wait, Some(101), "the backoff's wait id, not its attempt number");
    let s2 = observe(Some(&s1), &link(LinkStatus::Connecting), t0 + secs(4));
    assert_eq!(s2.retry_wait, None);
    let b = banner(&s2, t0 + secs(4)).expect("still disrupted");
    assert!(!b.retry, "a handshake in progress has no backoff to cut");
}

#[test]
fn a_visible_banner_does_not_disappear_when_it_turns_into_offline() {
    let t0 = Instant::now();
    let s = observe(None, &reconnecting(1), t0);
    assert_eq!(banner(&s, t0 + secs(5)).map(|b| b.text), Some(TEXT_RECONNECTING));
    assert_eq!(effective_state(&s, t0 + OFFLINE_AFTER), ConnectionState::Offline);
    let b = banner(&s, t0 + secs(10)).expect("still visible");
    assert_eq!(b.text, TEXT_OFFLINE);
    assert_eq!(b.tone, Tone::Danger);
    assert!(b.retry);
}

#[test]
fn recovery_before_the_threshold_never_shows_a_banner() {
    let t0 = Instant::now();
    let s1 = observe(None, &reconnecting(1), t0);
    let s2 = observe(Some(&s1), &link(LinkStatus::Online), t0 + secs(2));
    assert_eq!(s2.state, ConnectionState::Online);
    assert_eq!(s2.outage_since, None);
    assert_eq!(banner(&s2, t0 + secs(60)), None);
    assert_eq!(next_change_in(&s2, t0 + secs(2)), None, "online needs no timed repaint");
}

#[test]
fn a_refused_session_offers_no_retry() {
    let t0 = Instant::now();
    let s1 = observe(None, &link(LinkStatus::AuthRejected { code: 600 }), t0);
    let b = banner(&s1, t0 + SHOW_AFTER).expect("visible");
    assert_eq!(b.text, TEXT_CHECKING);
    assert!(!b.retry, "retry must not bypass the rejection cooldown");
    let s2 = observe(Some(&s1), &ConnEvent::Unavailable, t0 + secs(5));
    let b = banner(&s2, t0 + secs(5)).expect("visible");
    assert_eq!(b.text, TEXT_OFFLINE);
    assert!(!b.retry);
}

#[test]
fn confirmed_expiry_is_left_to_the_login_screen_and_sticks() {
    let t0 = Instant::now();
    let s1 = observe(None, &ConnEvent::SessionExpired, t0);
    assert_eq!(banner(&s1, t0 + secs(30)), None);
    assert_eq!(next_change_in(&s1, t0), None);
    let s2 = observe(Some(&s1), &reconnecting(1), t0 + secs(1));
    assert_eq!(s2.state, ConnectionState::SessionExpired, "sticky until online");
    let s3 = observe(Some(&s2), &link(LinkStatus::Online), t0 + secs(2));
    assert_eq!(s3.state, ConnectionState::Online);
}

#[test]
fn the_next_repaint_is_due_at_each_threshold() {
    let t0 = Instant::now();
    let s = observe(None, &reconnecting(1), t0);
    assert_eq!(next_change_in(&s, t0 + secs(1)), Some(secs(2)), "until the banner appears");
    assert_eq!(next_change_in(&s, t0 + secs(5)), Some(secs(5)), "until it turns into offline");
    assert_eq!(next_change_in(&s, t0 + secs(10)), None, "offline changes only on an event");
    let c = observe(None, &ConnEvent::CheckingSession, t0);
    assert_eq!(next_change_in(&c, t0 + secs(2)), Some(secs(1)));
    assert_eq!(next_change_in(&c, t0 + secs(4)), None);
}

/// The reviewed race: the socket is refused, HTTP answers within a second, and then nothing
/// else happens (the supervisor only sleeps through the cooldown). The view of the last
/// painted frame still asks for a repaint when the banner is due, and that frame shows it.
#[test]
fn a_fast_http_verdict_during_cooldown_still_shows_the_banner_on_time() {
    let board = ConnectionBoard::new();
    let a = AccountStamp::new("111", 1);
    let t0 = Instant::now();
    board.record(&a, 7, &link(LinkStatus::AuthRejected { code: 600 }), t0);
    let token = board.pending_rejection(&a, 7).expect("awaiting the verdict");
    board
        .resolve_rejection(&a, 7, token, &ConnEvent::Unavailable, t0 + secs(1))
        .expect("the verdict is current");

    let idle = board.view_at("111", 1, 7, t0 + secs(1));
    assert_eq!(idle.banner, None, "not yet: no flicker");
    assert_eq!(idle.repaint_after, Some(secs(2)), "the GUI wakes itself when the banner is due");

    let due = board.view_at("111", 1, 7, t0 + secs(1) + idle.repaint_after.expect("due"));
    assert_eq!(due.banner.map(|b| b.text), Some(TEXT_OFFLINE));
    assert_eq!(due.repaint_after, None);
}

#[test]
fn a_reconnect_wakes_the_gui_again_when_it_turns_into_offline() {
    let board = ConnectionBoard::new();
    let a = AccountStamp::new("111", 1);
    let t0 = Instant::now();
    board.record(&a, 7, &reconnecting(1), t0);
    let shown = board.view_at("111", 1, 7, t0 + secs(4));
    assert_eq!(shown.banner.as_ref().map(|b| b.text), Some(TEXT_RECONNECTING));
    let after = shown.repaint_after.expect("the offline threshold is pending");
    assert_eq!(after, secs(6));
    let later = board.view_at("111", 1, 7, t0 + secs(4) + after);
    assert_eq!(later.banner.map(|b| b.text), Some(TEXT_OFFLINE));
}

#[test]
fn the_board_only_shows_the_activation_on_screen() {
    let board = ConnectionBoard::default();
    let t0 = Instant::now();
    let a1 = AccountStamp::new("111", 1);
    let b2 = AccountStamp::new("222", 2);
    let a3 = AccountStamp::new("111", 3);

    board.record(&a1, 0, &reconnecting(1), t0);
    assert!(board.get("111", 1, 0).is_some());
    assert!(board.get("222", 2, 0).is_none(), "another account never sees A's state");

    board.record(&b2, 0, &reconnecting(1), t0);
    assert!(board.get("111", 1, 0).is_none(), "A's GUI hides B's state");
    assert!(board.get("222", 2, 0).is_some(), "B's snapshot waits for the GUI to adopt B");

    board.record(&a1, 0, &ConnEvent::SessionExpired, t0);
    let s = board.record(&a3, 0, &reconnecting(1), t0 + secs(20));
    assert_eq!(s.state, ConnectionState::Reconnecting);
    assert_eq!(s.outage_since, Some(t0 + secs(20)));
    assert!(board.get("111", 1, 0).is_none(), "the old activation is gone");

    board.clear();
    assert!(board.get("111", 3, 0).is_none());
    assert!(board.get("", 0, 0).is_none(), "signed out shows nothing");
}

/// Same account, same activation epoch, new credentials: only the poll generation moves.
#[test]
fn a_same_uin_replacement_hides_the_old_links_banner_and_starts_fresh() {
    let board = ConnectionBoard::new();
    let a = AccountStamp::new("111", 4);
    let t0 = Instant::now();
    board.record(&a, 1, &reconnecting(2), t0);
    let old = board.view_at("111", 4, 1, t0 + secs(5));
    assert!(old.banner.is_some());

    assert_eq!(
        board.view_at("111", 4, 2, t0 + secs(5)),
        BannerView::default(),
        "the GUI on generation 2 never shows generation 1's socket"
    );

    let s = board.record(&a, 2, &link(LinkStatus::Connecting), t0 + secs(6));
    assert_eq!(s.outage_since, Some(t0 + secs(6)), "nothing carries over");
    assert_eq!(board.view_at("111", 4, 2, t0 + secs(6)).banner, None, "fresh: no flicker");
    assert!(board.get("111", 4, 1).is_none());
}

#[test]
fn the_retry_ticket_names_the_generation_and_the_backoff() {
    let board = ConnectionBoard::new();
    let a = AccountStamp::new("111", 4);
    let t0 = Instant::now();
    board.record(&a, 9, &reconnecting(3), t0);
    let v = board.view_at("111", 4, 9, t0 + secs(4));
    assert_eq!(v.retry, Some(RetryTicket { origin: a.clone(), generation: 9, wait: 103 }));

    board.record(&a, 9, &link(LinkStatus::Connecting), t0 + secs(5));
    assert_eq!(board.view_at("111", 4, 9, t0 + secs(5)).retry, None, "no backoff to cut");
}

fn running<'a>(stamp: &'a AccountStamp, generation: u64, status: &'a LinkStatus) -> RunningLink<'a> {
    RunningLink { stamp, generation, status }
}

#[test]
fn retry_only_cuts_the_backoff_the_press_was_about() {
    let a = AccountStamp::new("111", 4);
    let ticket = RetryTicket { origin: a.clone(), generation: 9, wait: 42 };
    let backoff = LinkStatus::Reconnecting { attempt: 2, wait: 42 };
    assert!(retry_applies(&ticket, &a, false, 9, &running(&a, 9, &backoff)));
    assert!(!retry_applies(&ticket, &a, true, 9, &running(&a, 9, &backoff)), "not while a switch is in flight");
    assert!(
        !retry_applies(&ticket, &AccountStamp::new("111", 5), false, 9, &running(&a, 9, &backoff)),
        "an older activation"
    );
    let other = AccountStamp::new("222", 4);
    assert!(!retry_applies(&ticket, &a, false, 9, &running(&other, 9, &backoff)), "another account's socket");
    assert!(
        !retry_applies(&ticket, &a, false, 10, &running(&a, 10, &backoff)),
        "a replacement link of the same account (new generation)"
    );
    assert!(
        !retry_applies(&ticket, &a, false, 10, &running(&a, 9, &backoff)),
        "the running link is already stale"
    );
    let later = LinkStatus::Reconnecting { attempt: 3, wait: 43 };
    assert!(!retry_applies(&ticket, &a, false, 9, &running(&a, 9, &later)), "a later backoff");
    let after_recovery = LinkStatus::Reconnecting { attempt: 2, wait: 57 };
    assert!(
        !retry_applies(&ticket, &a, false, 9, &running(&a, 9, &after_recovery)),
        "the same attempt number in a later outage is another wait"
    );
    for status in [LinkStatus::Online, LinkStatus::Connecting, LinkStatus::AuthRejected { code: 600 }] {
        assert!(!retry_applies(&ticket, &a, false, 9, &running(&a, 9, &status)), "{status:?}");
    }
}

fn refused(board: &ConnectionBoard, a: &AccountStamp, generation: u64, at: Instant) -> u64 {
    board.record(a, generation, &link(LinkStatus::AuthRejected { code: 600 }), at);
    board.pending_rejection(a, generation).expect("a refusal awaits its verdict")
}

#[test]
fn a_verdict_applies_once_to_its_own_refusal() {
    let board = ConnectionBoard::new();
    let a = AccountStamp::new("111", 1);
    let t0 = Instant::now();
    let token = refused(&board, &a, 3, t0);
    board.record(&a, 3, &link(LinkStatus::AuthRejected { code: 600 }), t0 + secs(1));
    assert_eq!(board.pending_rejection(&a, 3), Some(token), "the same refusal keeps its token");
    let s = board
        .resolve_rejection(&a, 3, token, &ConnEvent::Unavailable, t0 + secs(2))
        .expect("current");
    assert_eq!(s.state, ConnectionState::Offline);
    assert_eq!(s.outage_since, Some(t0));
    assert!(board.resolve_rejection(&a, 3, token, &ConnEvent::SessionExpired, t0 + secs(3)).is_none());
    assert_eq!(board.get("111", 1, 3).map(|s| s.state), Some(ConnectionState::Offline));
}

#[test]
fn a_late_verdict_never_overwrites_a_recovery() {
    let board = ConnectionBoard::new();
    let a = AccountStamp::new("111", 1);
    let t0 = Instant::now();
    let token = refused(&board, &a, 3, t0);
    board.record(&a, 3, &link(LinkStatus::Connecting), t0 + secs(30));
    board.record(&a, 3, &link(LinkStatus::Online), t0 + secs(31));
    assert!(board.resolve_rejection(&a, 3, token, &ConnEvent::Unavailable, t0 + secs(35)).is_none());
    assert_eq!(board.get("111", 1, 3).map(|s| s.state), Some(ConnectionState::Online));
}

#[test]
fn a_late_verdict_never_overwrites_a_newer_refusal() {
    let board = ConnectionBoard::new();
    let a = AccountStamp::new("111", 1);
    let t0 = Instant::now();
    let first = refused(&board, &a, 3, t0);
    board.record(&a, 3, &link(LinkStatus::Connecting), t0 + secs(30));
    let second = refused(&board, &a, 3, t0 + secs(31));
    assert_ne!(first, second);
    assert!(board.resolve_rejection(&a, 3, first, &ConnEvent::SessionExpired, t0 + secs(35)).is_none());
    assert_eq!(board.get("111", 1, 3).map(|s| s.state), Some(ConnectionState::CheckingSession));
    assert!(board.resolve_rejection(&a, 3, second, &ConnEvent::Unavailable, t0 + secs(36)).is_some());
}

#[test]
fn a_late_verdict_never_reaches_a_replacement_switch_or_sign_out() {
    let t0 = Instant::now();
    let a = AccountStamp::new("111", 1);

    let board = ConnectionBoard::new();
    let token = refused(&board, &a, 3, t0);
    board.record(&a, 4, &link(LinkStatus::Connecting), t0 + secs(1));
    assert!(board.resolve_rejection(&a, 3, token, &ConnEvent::Unavailable, t0 + secs(2)).is_none());
    assert_eq!(board.get("111", 1, 4).map(|s| s.state), Some(ConnectionState::Reconnecting));

    let board = ConnectionBoard::new();
    let token = refused(&board, &a, 3, t0);
    board.record(&AccountStamp::new("222", 2), 3, &link(LinkStatus::Connecting), t0 + secs(1));
    assert!(board.resolve_rejection(&a, 3, token, &ConnEvent::Unavailable, t0 + secs(2)).is_none());
    assert_eq!(board.get("222", 2, 3).map(|s| s.state), Some(ConnectionState::Reconnecting));

    let board = ConnectionBoard::new();
    let token = refused(&board, &a, 3, t0);
    board.clear();
    assert!(board.resolve_rejection(&a, 3, token, &ConnEvent::SessionExpired, t0 + secs(2)).is_none());
    assert!(board.get("111", 1, 3).is_none(), "signed out stays empty");
}

#[test]
fn snapshot_fields_are_plain_data() {
    let s = Snapshot { state: ConnectionState::Online, outage_since: None, retry_wait: None };
    assert_eq!(banner(&s, Instant::now()), None);
}

// Headless egui: the drawn banner.

fn offline_view(retry: bool, repaint_after: Option<Duration>) -> BannerView {
    let board = ConnectionBoard::new();
    let a = AccountStamp::new("111", 1);
    let t0 = Instant::now();
    board.record(&a, 1, &reconnecting(1), t0);
    let mut v = board.view_at("111", 1, 1, t0 + secs(12));
    assert_eq!(v.banner.as_ref().map(|b| b.text), Some(TEXT_OFFLINE));
    if !retry {
        v.retry = None;
    }
    v.repaint_after = repaint_after;
    v
}

fn input(width: f32, height: f32) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height))),
        ..Default::default()
    }
}

/// The banner's height when drawn in a `width` x `height` window.
fn drawn_height(width: f32, height: f32, view: &BannerView) -> f32 {
    let ctx = egui::Context::default();
    let mut drawn = 0.0;
    for _ in 0..2 {
        ctx.run_pass(input(width, height), |ctx| {
            ctx.root_ui(|root| egui::CentralPanel::default().show(root, |ui| {
                let top = ui.cursor().top();
                let _ = connection_banner::show(ui, false, view, true);
                drawn = ui.cursor().top() - top;
                ui.label("header below the banner");
            }));
        })
            .drop_without_applying_deltas();
    }
    drawn
}

#[test]
fn the_banner_is_one_line_of_fixed_height_in_any_window() {
    let view = offline_view(true, None);
    let spacing = egui::Context::default().global_style().spacing.item_spacing.y;
    for (w, h) in [(1200.0, 2000.0), (1200.0, 180.0), (220.0, 2000.0), (220.0, 120.0)] {
        let used = drawn_height(w, h, &view);
        assert!(
            (used - (BANNER_HEIGHT + spacing)).abs() < 0.5,
            "{w}x{h}: the banner took {used} px instead of {BANNER_HEIGHT}"
        );
    }
}

#[test]
fn no_banner_takes_no_space() {
    assert!(drawn_height(800.0, 600.0, &BannerView::default()) < 0.5);
}

fn root_repaint_delay(view: &BannerView) -> Duration {
    let ctx = egui::Context::default();
    let mut delay = Duration::MAX;
    for _ in 0..3 {
        let mut out = ctx.run_pass(input(800.0, 600.0), |ctx| {
            ctx.root_ui(|root| egui::CentralPanel::default().show(root, |ui| {
                let _ = connection_banner::show(ui, false, view, true);
            }));
        });
        out.textures_delta.clear();
        delay = out.viewport_output.get(&egui::ViewportId::ROOT).map_or(Duration::MAX, |v| v.repaint_delay);
    }
    delay
}

#[test]
fn an_idle_gui_schedules_the_next_threshold_itself() {
    let pending = BannerView { repaint_after: Some(secs(2)), ..BannerView::default() };
    let delay = root_repaint_delay(&pending);
    assert!(delay <= secs(2), "the hidden banner is due in 2 s: {delay:?}");
    assert!(delay > Duration::from_millis(1500), "not a busy repaint loop: {delay:?}");
    assert!(root_repaint_delay(&BannerView::default()) > secs(3600), "nothing pending: no wake-up");
    let visible = offline_view(true, Some(secs(4)));
    assert!(root_repaint_delay(&visible) <= secs(4));
}

fn has_retry_button(view: &BannerView, retry_enabled: bool) -> bool {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut found = false;
    for _ in 0..2 {
        let mut out = ctx.run_pass(input(800.0, 600.0), |ctx| {
            ctx.root_ui(|root| egui::CentralPanel::default().show(root, |ui| {
                let _ = connection_banner::show(ui, true, view, retry_enabled);
            }));
        });
        out.textures_delta.clear();
        let tree = out.platform_output.accesskit_update.expect("accesskit is enabled");
        found = format!("{tree:?}").contains(TEXT_RETRY);
    }
    found
}

#[test]
fn the_retry_button_follows_the_ticket_and_the_switch_guard() {
    assert!(has_retry_button(&offline_view(true, None), true));
    assert!(!has_retry_button(&offline_view(false, None), true), "no backoff to cut");
    assert!(!has_retry_button(&offline_view(true, None), false), "an account switch is in flight");
}
