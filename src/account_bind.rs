//! Binding side-effecting actions to the account activation that started them.
//!
//! An action is stamped where it starts (a click, a timer tick, an API request). Before any
//! network call the worker asks [`may_act`]; the GUI applies a result only when
//! [`result_applies`]. These decisions are pure so they can be tested on their own.

use crate::account_manager::AccountStamp;

/// True when an action stamped `origin` may still run: it belongs to the active activation and
/// the session about to be used is logged in as the same account.
pub fn may_act(origin: &AccountStamp, session_uin: Option<&str>, active: &AccountStamp) -> bool {
    origin.matches(&active.uin, active.epoch) && session_uin == Some(origin.uin.as_str())
}

/// True when a result stamped `origin` belongs to the identity the GUI shows. Whether a switch
/// is in flight does not matter: until it completes the GUI still shows the old account.
pub fn result_applies(origin: &AccountStamp, gui_uin: &str, gui_epoch: u64) -> bool {
    origin.matches(gui_uin, gui_epoch)
}

/// New sends are refused while an account switch is in flight.
pub fn send_allowed(switch_in_flight: bool) -> bool {
    !switch_in_flight
}

/// Decision for one step of a multi-step action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Run,
    Stale,
}

/// Checks a multi-step action before every step. Once a step is stale, every later step is too,
/// and [`StepGate::remaining`] lists the steps that never ran so each can be reported.
#[derive(Debug)]
pub struct StepGate {
    total: usize,
    ran: usize,
    stale: bool,
}

impl StepGate {
    pub fn new(total: usize) -> Self {
        Self { total, ran: 0, stale: false }
    }

    /// Call right before the next step with whether the stamp still holds.
    pub fn before_step(&mut self, still_ok: bool) -> Step {
        if self.stale || !still_ok || self.ran >= self.total {
            self.stale = true;
            return Step::Stale;
        }
        self.ran += 1;
        Step::Run
    }

    /// Indices of the steps that have not run.
    pub fn remaining(&self) -> Vec<usize> {
        (self.ran..self.total).collect()
    }
}
