//! Message reminders the worker claimed and the GUI has not yet really drawn (E7/W3).
//!
//! The worker claims due reminders without deleting them. The GUI keeps their ids here and
//! sends the acknowledgement only after a frame that actually drew the reminder banner for the
//! same account (not while locked, parked in the tray, minimized or on a discarded frame). Ids
//! dropped here (account switched, same UIN signed in again) stay claimed in the database and
//! are claimed again after `REMINDER_RECLAIM_SECS`.

use crate::account_manager::AccountStamp;
use eframe::egui;

/// Show the reminder banner in a foreground `Area` at `pos` and return true only when this
/// frame really painted it: not the invisible sizing pass of a newly created area, not an
/// invisible UI, not a frame egui will discard.
pub fn show_banner_area(
    ctx: &egui::Context,
    id: egui::Id,
    pos: egui::Pos2,
    contents: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut painted = false;
    egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            contents(ui);
            painted = ui.is_visible() && !ui.is_sizing_pass();
        });
    painted && !ctx.will_discard()
}

/// Reminder ids of one account waiting to be drawn before they are acknowledged.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ReminderAcks {
    origin: Option<AccountStamp>,
    ids: Vec<i64>,
}

impl ReminderAcks {
    /// Take a claim from `origin` (a reclaim adds nothing new). A claim from another account
    /// (or epoch) replaces what was held.
    pub fn claimed(&mut self, origin: AccountStamp, ids: &[i64]) {
        if self.origin.as_ref() != Some(&origin) {
            self.origin = Some(origin);
            self.ids.clear();
        }
        for id in ids {
            if !self.ids.contains(id) {
                self.ids.push(*id);
            }
        }
    }

    /// After a frame for `uin`/`epoch`: when `drawn` is true, the waiting ids among `shown_ids`
    /// (the reminders on the banner) leave and are returned with their account for the
    /// acknowledgement. Nothing is returned for a frame that drew nothing; ids of another
    /// account are dropped (the worker claims them again later).
    pub fn take_drawn(
        &mut self,
        drawn: bool,
        shown_ids: &[i64],
        uin: &str,
        epoch: u64,
    ) -> Option<(AccountStamp, Vec<i64>)> {
        let origin = self.origin.clone()?;
        if !crate::account_bind::result_applies(&origin, uin, epoch) {
            self.clear();
            return None;
        }
        if !drawn {
            return None;
        }
        let (ack, keep): (Vec<i64>, Vec<i64>) =
            self.ids.iter().copied().partition(|id| shown_ids.contains(id));
        self.ids = keep;
        if ack.is_empty() {
            None
        } else {
            Some((origin, ack))
        }
    }

    /// Forget every waiting id (identity reset); the database keeps them claimed.
    pub fn clear(&mut self) {
        self.origin = None;
        self.ids.clear();
    }

    /// True when no reminder waits to be drawn.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
}
