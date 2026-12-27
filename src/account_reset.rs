//! Which groups of account-scoped GUI state each kind of account transition clears.
//!
//! The GUI applies this table in `ZaloGuiApp::reset_account_scoped_state`; keeping the decision
//! here makes it testable without a window.

/// The worker deletes the data of the account that is signed in, so somebody has to be.
pub const WIPE_NEEDS_LOGIN: &str = "Phiên đăng nhập đã hết hạn. Hãy đăng nhập lại rồi xoá dữ liệu cục bộ.";
/// Told when something would write while the stored messages are being deleted.
pub const BEING_WIPED: &str = "Đang xoá dữ liệu cục bộ, vui lòng chờ.";

/// Why account-scoped state is being reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetKind {
    /// Another account becomes active (switch, sign-in of a different account, or a sign-in
    /// after the previous activation ended).
    IdentityChanged,
    /// The account is signed out or parked (add-account screen).
    SignedOut,
    /// The local database of the still-active account was wiped.
    LocalDataWiped,
    /// The active account refreshed its own session or profile.
    SameAccountRefresh,
}

/// A group of fields cleared together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetGroup {
    /// Threads, unread state, hydration/history bookkeeping and per-thread caches.
    ThreadData,
    /// Server-side account data that survives a local wipe: friends, cloud thread id, labels,
    /// forward categories, social feed.
    AccountProfile,
    /// Composer drafts per thread.
    Drafts,
    /// The composer itself: text, reply target, attachments, message being edited, mentions,
    /// voice recording.
    Composer,
    /// Dialogs, pickers and pending actions that point at one account's data.
    OpenDialogs,
    /// Group workspace (notes, watch, stats, scripts) and document previews.
    Workspace,
    /// Map tiles and texture uploads queued for the previous data.
    MediaCaches,
    /// Saved messages, scheduled messages and reminders.
    SavedAndScheduled,
    /// Personal notes and tasks panels.
    Notes,
}

/// Every group, in the order the GUI clears them.
pub const ALL_GROUPS: [ResetGroup; 9] = [
    ResetGroup::ThreadData,
    ResetGroup::AccountProfile,
    ResetGroup::Drafts,
    ResetGroup::Composer,
    ResetGroup::OpenDialogs,
    ResetGroup::Workspace,
    ResetGroup::MediaCaches,
    ResetGroup::SavedAndScheduled,
    ResetGroup::Notes,
];

/// `true` when `kind` clears `group`.
///
/// A same-account refresh clears nothing (drafts, composer and pending attachments survive).
/// A local wipe keeps the server-side [`ResetGroup::AccountProfile`] because the account stays
/// signed in. Identity changes and sign-outs clear everything.
pub fn clears(kind: ResetKind, group: ResetGroup) -> bool {
    match kind {
        ResetKind::SameAccountRefresh => false,
        ResetKind::LocalDataWiped => group != ResetGroup::AccountProfile,
        ResetKind::IdentityChanged | ResetKind::SignedOut => true,
    }
}
