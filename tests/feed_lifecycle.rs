#[path = "../src/app_core/feed_lifecycle.rs"]
mod feed_lifecycle;

use feed_lifecycle::{request_permit, FeedPermit};
use std::cell::Cell;

#[tokio::test]
async fn disabled_start_and_queued_command_do_no_work() {
    let mut current = None;
    let scans = Cell::new(0);
    let loads = Cell::new(0);
    let repaints = Cell::new(0);
    if request_permit(false, "a", 1, &mut current).is_some() {
        scans.set(scans.get() + 1);
    }
    assert!(current.is_none());
    let queued = request_permit(true, "a", 1, &mut current).expect("enabled request");
    assert!(request_permit(false, "a", 1, &mut current).is_none());
    let result = queued
        .run(async {
            loads.set(loads.get() + 1);
            repaints.set(repaints.get() + 1);
        })
        .await;
    assert!(result.is_none());
    assert_eq!((scans.get(), loads.get(), repaints.get()), (0, 0, 0));
}

#[tokio::test]
async fn cancellation_drops_inflight_work_before_later_steps() {
    let permit = FeedPermit::new("a".into(), 1);
    let loads = Cell::new(0);
    let repaints = Cell::new(0);
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let work = permit.run(async {
        loads.set(loads.get() + 1);
        let _ = started_tx.send(());
        std::future::pending::<()>().await;
        repaints.set(repaints.get() + 1);
    });
    let cancel = async {
        assert!(started_rx.await.is_ok());
        permit.cancel();
    };
    let (result, ()) = tokio::join!(work, cancel);
    assert!(result.is_none());
    assert_eq!((loads.get(), repaints.get()), (1, 0));
}

#[test]
fn rapid_reenable_never_accepts_an_old_result() {
    let mut current = None;
    let old = request_permit(true, "a", 1, &mut current).expect("old request");
    request_permit(false, "a", 1, &mut current);
    assert!(current.is_none());
    // Enabling a preference alone does not issue a request.
    let new = request_permit(true, "a", 1, &mut current).expect("new request");
    assert!(!old.matches(&new));
    assert!(new.matches(current.as_ref().expect("current request")));
}

#[test]
fn account_and_epoch_changes_revoke_old_requests() {
    let mut current = None;
    let a = request_permit(true, "a", 1, &mut current).expect("account a");
    let b = request_permit(true, "b", 2, &mut current).expect("account b");
    assert!(a.is_cancelled());
    assert!(!a.valid_for("b", 2));
    let b_next = request_permit(true, "b", 3, &mut current).expect("new activation");
    assert!(b.is_cancelled());
    assert!(!b.matches(&b_next));
    assert!(b_next.valid_for("b", 3));
    assert!(!b_next.valid_for("a", 3));
}

#[tokio::test]
async fn active_request_finishes_normally_and_cancel_is_sticky() {
    let permit = FeedPermit::new("a".into(), 1);
    assert_eq!(permit.run(async { 42 }).await, Some(42));
    permit.cancel();
    permit.cancel();
    assert_eq!(permit.run(async { 43 }).await, None);
}

#[test]
fn ui_gates_scan_and_render_before_feed_work() {
    let source = include_str!("../src/gui/modals.rs");
    let trigger = source
        .split("pub(super) fn trigger_feed_timeline_load")
        .nth(1)
        .expect("trigger");
    let guard = trigger.find("!self.feed_enabled()").expect("enabled guard");
    assert!(
        guard
            < trigger
                .find("collect_friend_shared_media_from_threads")
                .expect("scan")
    );
    let render = source
        .split("pub(super) fn render_feed_page")
        .nth(1)
        .expect("render");
    assert!(
        render.find("!self.feed_enabled()").expect("render guard")
            < render.find("root.available_rect_before_wrap()").expect("layout")
    );
}
