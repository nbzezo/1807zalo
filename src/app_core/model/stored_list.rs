//! The conversation list as this device keeps it, shown before anything comes from the server.

use std::collections::HashSet;

use super::own_names;
use crate::app_core::settings::AppSettings;
use crate::chat::{apply_pinned_threads, deduplicate_threads, Thread};
use crate::labels::LabelSet;
use crate::session::LoginInfo;
use crate::thread_draft::LoadedDrafts;
use crate::unread::apply_muted_settings_to_thread;

/// The signed-in account, as far as the interface shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Account {
    pub uin: String,
    pub name: String,
    pub avatar: Option<String>,
    /// Id of the account's own cloud conversation.
    pub send2me_id: String,
}

impl From<&LoginInfo> for Account {
    fn from(login: &LoginInfo) -> Self {
        Self {
            uin: login.uin.clone(),
            name: login.display_name.clone(),
            avatar: Some(login.avatar.clone()).filter(|url| !url.is_empty()),
            send2me_id: login.send2me_id.clone(),
        }
    }
}

/// What the list needs from the database of one account.
#[derive(Debug, Default)]
pub struct StoredList {
    pub account: Account,
    /// Account turn it was read for (see [`crate::account_manager::account_epoch`]).
    pub epoch: u64,
    pub threads: Vec<Thread>,
    /// `None` when they could not be read.
    pub labels: Option<LabelSet>,
    /// Unsent texts of the conversations.
    pub drafts: LoadedDrafts,
    /// Ids of the friends, if they are known better than from the conversations.
    pub friends: HashSet<String>,
}

/// Ids of the contacts among `threads` that are friends.
pub fn friend_ids(threads: &[Thread]) -> HashSet<String> {
    let friends = threads.iter().filter(|t| !t.is_group && t.presentation.is_friend == Some(true));
    friends.map(|t| t.id.clone()).collect()
}

/// Give `threads` of account `uin` the pins, muted marks and own names of `settings` and drop
/// doubled ones.
pub fn apply_settings(threads: &mut Vec<Thread>, settings: &AppSettings, uin: &str, now: i64) {
    apply_pinned_threads(threads, &settings.pinned_threads);
    for thread in threads.iter_mut() {
        apply_muted_settings_to_thread(&settings.muted_threads, thread, now);
    }
    deduplicate_threads(threads, None);
    own_names::show(settings, uin, threads);
}
