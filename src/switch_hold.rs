//! F-T7-3: thread batches of the current account that arrive while an account switch is in
//! flight are held, not dropped. A failed switch replays them; a completed switch discards them.
//!
//! The worker deduplicates live batches by fingerprint before the GUI sees them, so a dropped
//! batch was never sent again: holding it is the only way a failed switch loses nothing.

/// Most batches held during one switch; the oldest is dropped past it.
pub const MAX_HELD: usize = 64;

/// Whether a batch for `account`/`epoch` belongs to the account the GUI still shows, so it must
/// be held while a switch is in flight (a batch of any other activation is stale and dropped).
pub fn holds(account: &str, epoch: u64, active_uin: &str, active_epoch: u64, worker_epoch: u64) -> bool {
    !account.is_empty() && account == active_uin && epoch == active_epoch && epoch == worker_epoch
}

/// Batches held during one switch, oldest first.
#[derive(Debug)]
pub struct SwitchHold<T> {
    held: std::collections::VecDeque<T>,
    dropped: usize,
}

impl<T> Default for SwitchHold<T> {
    fn default() -> Self {
        Self {
            held: std::collections::VecDeque::new(),
            dropped: 0,
        }
    }
}

impl<T> SwitchHold<T> {
    /// Hold one batch; past [`MAX_HELD`] the oldest is dropped and counted.
    pub fn push(&mut self, item: T) {
        if self.held.len() == MAX_HELD {
            self.held.pop_front();
            self.dropped += 1;
        }
        self.held.push_back(item);
    }

    /// Everything held, oldest first, for replay after a failed switch; also reports how many
    /// batches were dropped for space.
    pub fn take(&mut self) -> (Vec<T>, usize) {
        let dropped = std::mem::take(&mut self.dropped);
        (self.held.drain(..).collect(), dropped)
    }

    /// Forget everything held (the switch completed or the session ended).
    pub fn clear(&mut self) {
        self.held.clear();
        self.dropped = 0;
    }

    pub fn len(&self) -> usize {
        self.held.len()
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }
}
