//! Display state of the per-group "LLM may read images/files" flag in the GUI.
//!
//! The flag defaults to off and the GUI only shows a new value once SQLite has stored it, because
//! showing "on" after a failed write would grant reads the user never saved. Reads and writes run
//! on the store writer; results come back stamped with the account activation and a request
//! sequence, and anything stale is dropped. Enforcement elsewhere still reads SQLite directly.

use std::collections::{HashMap, HashSet};

use crate::account_manager::AccountStamp;

/// What the toggle of one thread shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivacyFlagView {
    Loading,
    Known(bool),
    Saving { previous: bool, target: bool },
    /// Could not read; shown as off and disabled, with a retry.
    Failed,
}

/// Result of a write reported back to the GUI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    /// Stale sequence or another account: nothing changed.
    Ignored,
    /// The target value is stored and shown.
    Saved,
    /// The write failed, or the section was reopened meanwhile; read the flag again with this
    /// sequence.
    Reload(u64),
}

/// Per-thread toggle state with the latest request sequence of each thread.
#[derive(Debug, Default)]
pub struct PrivacyFlags {
    states: HashMap<String, (PrivacyFlagView, u64)>,
    next_seq: u64,
    /// Thread whose toggle was drawn, and the frame it was last drawn in.
    last_visible: Option<(String, u64)>,
    /// Threads reopened while a write was in flight: read again once it finishes.
    reload_after_save: HashSet<String>,
}

impl PrivacyFlags {
    pub fn view(&self, thread_id: &str) -> Option<&PrivacyFlagView> {
        self.states.get(thread_id).map(|(view, _)| view)
    }

    fn begin(&mut self, thread_id: &str, view: PrivacyFlagView) -> u64 {
        self.next_seq += 1;
        self.states.insert(thread_id.to_string(), (view, self.next_seq));
        self.next_seq
    }

    /// Record that the toggle of `thread_id` is drawn in `frame`. Returns the sequence of a read
    /// to start when the thread has no state yet or the section was not drawn in the previous
    /// frame (it was reopened, so the flag may have been changed through MCP or the TUI). Never
    /// starts a read while a write is in flight.
    pub fn observe_visible(&mut self, thread_id: &str, frame: u64) -> Option<u64> {
        let continuous = self
            .last_visible
            .as_ref()
            .is_some_and(|(tid, last)| tid == thread_id && last.saturating_add(1) >= frame);
        self.last_visible = Some((thread_id.to_string(), frame));
        match self.view(thread_id) {
            None => Some(self.begin(thread_id, PrivacyFlagView::Loading)),
            Some(PrivacyFlagView::Saving { .. }) => {
                if !continuous {
                    self.reload_after_save.insert(thread_id.to_string());
                }
                None
            }
            Some(_) if continuous => None,
            Some(_) => Some(self.begin(thread_id, PrivacyFlagView::Loading)),
        }
    }

    /// Read again after a failed read. Returns the new sequence.
    pub fn retry(&mut self, thread_id: &str) -> Option<u64> {
        matches!(self.view(thread_id), Some(PrivacyFlagView::Failed))
            .then(|| self.begin(thread_id, PrivacyFlagView::Loading))
    }

    fn is_current(&self, event: &AccountStamp, active: &AccountStamp, thread_id: &str, seq: u64) -> bool {
        event.matches(&active.uin, active.epoch)
            && self.states.get(thread_id).is_some_and(|(_, latest)| *latest == seq)
    }

    /// Apply a read result. `Err` means the store could not be read. Returns `true` when applied.
    pub fn on_loaded(
        &mut self,
        event: &AccountStamp,
        active: &AccountStamp,
        thread_id: &str,
        seq: u64,
        result: Result<bool, ()>,
    ) -> bool {
        if !self.is_current(event, active, thread_id, seq) {
            return false;
        }
        let view = match result {
            Ok(value) => PrivacyFlagView::Known(value),
            Err(()) => PrivacyFlagView::Failed,
        };
        self.states.insert(thread_id.to_string(), (view, seq));
        true
    }

    /// Start writing `target`; only possible from a known value. Returns the write's sequence.
    pub fn start_save(&mut self, thread_id: &str, target: bool) -> Option<u64> {
        let Some(PrivacyFlagView::Known(previous)) = self.view(thread_id).copied() else {
            return None;
        };
        Some(self.begin(thread_id, PrivacyFlagView::Saving { previous, target }))
    }

    /// Apply a write result. A failed write never shows the target: the flag is read again. A
    /// write that finished after the section was reopened is also followed by a read, since the
    /// flag may have been changed elsewhere meanwhile.
    pub fn on_saved(
        &mut self,
        event: &AccountStamp,
        active: &AccountStamp,
        thread_id: &str,
        seq: u64,
        ok: bool,
    ) -> SaveOutcome {
        if !self.is_current(event, active, thread_id, seq) {
            return SaveOutcome::Ignored;
        }
        let Some(PrivacyFlagView::Saving { target, .. }) = self.view(thread_id).copied() else {
            return SaveOutcome::Ignored;
        };
        let reload = self.reload_after_save.remove(thread_id);
        if ok && !reload {
            self.states.insert(thread_id.to_string(), (PrivacyFlagView::Known(target), seq));
            SaveOutcome::Saved
        } else {
            SaveOutcome::Reload(self.begin(thread_id, PrivacyFlagView::Loading))
        }
    }

    /// Forget every thread (account reset).
    /// Forget threads still waiting for a read (reads deferred during a wipe) so the next frame
    /// asks again. Writes in flight keep their state, so their result is still applied.
    pub fn drop_pending_reads(&mut self) {
        self.states.retain(|_, (view, _)| *view != PrivacyFlagView::Loading);
        self.last_visible = None;
    }

    pub fn clear(&mut self) {
        self.states.clear();
        self.last_visible = None;
        self.reload_after_save.clear();
    }
}

/// `(checked, clickable)` for the toggle in `view`. Only a known value can be clicked; loading
/// and failed show off; a write in flight keeps showing the previous value.
pub fn display(view: Option<&PrivacyFlagView>) -> (bool, bool) {
    match view {
        Some(PrivacyFlagView::Known(value)) => (*value, true),
        Some(PrivacyFlagView::Saving { previous, .. }) => (*previous, false),
        Some(PrivacyFlagView::Loading | PrivacyFlagView::Failed) | None => (false, false),
    }
}
