//! Time limits for handling the events of the worker.
//!
//! A burst of live batches (a busy group, a reconnect catching up) would otherwise hold the window
//! for as long as all of their handling put together. Handling stops once [`EVENT_BUDGET`] has
//! passed and goes on after the window was drawn; events left in the queue keep their order.
//! Consecutive live batches of one account turn are folded into one first, so that the work done
//! once per batch (list order, dedupe, storing) runs once for the burst.

use std::time::{Duration, Instant};

/// Time one frame may spend handling events: half of a 60 Hz frame, leaving the rest for layout
/// and painting.
pub const EVENT_BUDGET: Duration = Duration::from_millis(8);

/// Most batches folded into one. Each still costs about 5 ms in an open conversation with thousands
/// of messages, so more of them would hold the window for too long.
pub const MAX_COALESCED: usize = 16;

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
/// back (`Some`). The first one handed back is returned, to be handled next, and nothing after it is
/// pulled.
pub fn coalesce_following<E>(
    first: &mut E,
    mut pull: impl FnMut() -> Option<E>,
    mut merge: impl FnMut(&mut E, E) -> Option<E>,
    max: usize,
) -> Option<E> {
    for _ in 0..max {
        if let Some(refused) = merge(first, pull()?) {
            return Some(refused);
        }
    }
    None
}
