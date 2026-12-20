//! One long poll per account turn, and no wait on a request of a turn that already ended.
//!
//! A long poll holds the server for up to 35 s. A plain "one poll at a time" flag made a new
//! account turn wait until the previous turn's request came back (or skip its polls altogether).
//! [`PollSlot`] belongs to an account turn instead: a turn that is no longer active loses it at
//! once, and only the turn that holds the slot can free it. [`until_changed`] lets the request
//! of an ended turn be dropped as soon as the turn changes.

use std::sync::Mutex;
use std::time::Duration;

use crate::account_manager::AccountStamp;

/// How often [`until_changed`] looks at the active turn.
pub const TURN_CHECK_INTERVAL: Duration = Duration::from_millis(250);

/// Who may run the next long poll: free, or the account turn that runs it.
#[derive(Debug, Default)]
pub struct PollSlot {
    owner: Mutex<Option<AccountStamp>>,
}

impl PollSlot {
    #[must_use]
    pub const fn new() -> Self {
        Self { owner: Mutex::new(None) }
    }

    /// Take the slot for `turn` when `turn` is the `active` one and the slot is free or held by
    /// an ended turn. `None` for an ended turn, or while a poll of the active turn still runs.
    pub fn try_take(&'static self, turn: &AccountStamp, active: &AccountStamp) -> Option<PollTurn> {
        if turn != active {
            return None;
        }
        let mut owner = self.owner.lock().unwrap_or_else(|e| e.into_inner());
        if owner.as_ref().is_some_and(|held| held == active) {
            return None;
        }
        *owner = Some(turn.clone());
        Some(PollTurn { slot: self, turn: turn.clone() })
    }

    /// The turn holding the slot, if any.
    #[must_use]
    pub fn holder(&self) -> Option<AccountStamp> {
        self.owner.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// The slot held by one turn; dropping it frees the slot unless a newer turn took it meanwhile.
#[derive(Debug)]
pub struct PollTurn {
    slot: &'static PollSlot,
    turn: AccountStamp,
}

impl Drop for PollTurn {
    fn drop(&mut self) {
        let mut owner = self.slot.owner.lock().unwrap_or_else(|e| e.into_inner());
        if owner.as_ref() == Some(&self.turn) {
            *owner = None;
        }
    }
}

/// Resolve once `active()` no longer returns `turn`; race a long poll against it so the request
/// of an ended turn is dropped instead of awaited.
pub async fn until_changed(turn: &AccountStamp, active: impl Fn() -> AccountStamp) {
    while active() == *turn {
        tokio::time::sleep(TURN_CHECK_INTERVAL).await;
    }
}
