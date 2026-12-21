//! Per-frame limits for draining the GUI event queue.
//!
//! `check_events` used to drain every queued event in one frame. A burst of live batches (a busy
//! group, a reconnect catching up) then made one frame as long as all of their handling put
//! together. The drain now stops once [`EVENT_BUDGET`] has passed and asks for another frame;
//! events left in the queue keep their order. Consecutive live batches of the same account turn
//! are folded into one pass first, so the per-batch fixed work (list order, dedupe, persist
//! snapshot) runs once for the burst while every message of every batch is still merged.

use std::time::{Duration, Instant};

/// Time one frame may spend handling events: half of a 60 Hz frame, leaving the rest for layout
/// and painting.
pub const EVENT_BUDGET: Duration = Duration::from_millis(8);

/// Most batches folded into one, so a queue that never empties still yields to the frame.
pub const MAX_COALESCED: usize = 64;

/// Deadline of one drain pass.
#[derive(Clone, Copy, Debug)]
pub struct EventBudget {
    started: Instant,
    budget: Duration,
}

impl EventBudget {
    pub fn new(started: Instant, budget: Duration) -> Self {
        Self { started, budget }
    }

    /// Whether the drain should stop before pulling the next event. At least one event is always
    /// handled per frame, so a slow event cannot starve the queue.
    pub fn exhausted(&self, now: Instant, handled: u64) -> bool {
        handled > 0 && now.saturating_duration_since(self.started) >= self.budget
    }
}

/// Fold the events that follow `first` into it while `merge` accepts them, pulling at most `max`.
///
/// `merge` gets each pulled event and either absorbs it into `first` (returns `None`) or hands it
/// back (`Some`); the first refused event is returned so the caller handles it next, and nothing after
/// it is pulled. Returns how many events were folded.
pub fn coalesce_following<E>(
    first: &mut E,
    mut pull: impl FnMut() -> Option<E>,
    mut merge: impl FnMut(&mut E, E) -> Option<E>,
    max: usize,
) -> (usize, Option<E>) {
    let mut folded = 0;
    while folded < max {
        let Some(next) = pull() else {
            return (folded, None);
        };
        if let Some(refused) = merge(first, next) {
            return (folded, Some(refused));
        }
        folded += 1;
    }
    (folded, None)
}
