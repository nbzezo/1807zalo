//! The oldest-event stamp keeps the earliest send time, whatever order events stamp in.

use std::time::{Duration, Instant};
use zalo_rust::ui_perf::{keep_oldest_event, take_oldest_event_age};

#[test]
fn the_earliest_stamp_wins_and_is_cleared_on_take() {
    // Start the epoch and clear any stamp, so the times below come after it.
    keep_oldest_event(Instant::now());
    assert!(take_oldest_event_age(Instant::now()).is_some());
    let base = Instant::now();
    let early = base + Duration::from_millis(10);
    let late = base + Duration::from_millis(500);
    let now = base + Duration::from_secs(1);

    keep_oldest_event(late);
    keep_oldest_event(early);
    keep_oldest_event(late);
    let age = take_oldest_event_age(now).unwrap_or_default();
    assert!(age >= Duration::from_millis(989) && age <= Duration::from_millis(991), "{age:?}");
    assert_eq!(take_oldest_event_age(now), None, "taken once");

    keep_oldest_event(late);
    let age = take_oldest_event_age(now).unwrap_or_default();
    assert!(age >= Duration::from_millis(499) && age <= Duration::from_millis(501), "{age:?}");
}
