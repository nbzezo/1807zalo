//! A2 (F-T7-2): writes of a poll or refresh land only while the turn that fetched them is
//! still current.
//!
//! A turn is the account activation (`AccountStamp`) together with its poll generation; the
//! generation also changes on a same-UIN relogin, where the stamp does not. The check runs
//! inside the account storage lock, so it is linear with every other write: a write that passed
//! it finishes before any write of a newer turn starts, which then lands on top.

/// Run `write` under the account storage lock when `still_current` holds there; `None` (and
/// nothing written) for a write of a superseded turn.
pub fn write_if_current<T>(still_current: impl FnOnce() -> bool, write: impl FnOnce() -> T) -> Option<T> {
    crate::chat::with_account_storage_lock(|| still_current().then(write))
}

/// Whether a turn captured as `captured` (account stamp) is the `active` one; never while signed out.
pub fn stamp_is_active(
    captured: &crate::account_manager::AccountStamp,
    active: &crate::account_manager::AccountStamp,
) -> bool {
    captured.matches(&active.uin, active.epoch)
}
