//! Time limits for handling the events of the worker.
//!
//! A burst of live batches (a busy group, a reconnect catching up) would otherwise hold the window
//! for as long as all of their handling put together. Handling stops once [`EVENT_BUDGET`] has
//! passed and goes on after the window was drawn; events left in the queue keep their order.

use std::time::{Duration, Instant};

/// Time one frame may spend handling events: half of a 60 Hz frame, leaving the rest for layout
/// and painting.
pub const EVENT_BUDGET: Duration = Duration::from_millis(8);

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
