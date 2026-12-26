//! New messages of the accounts that are signed in but not on screen: how many came, and what the
//! user is told.

use std::collections::HashMap;

use super::delivery::mask_notification;
use crate::app_core::settings::AppSettings;
use crate::background_accounts::BackgroundActivity;

/// What came for each account since it was last on screen.
#[derive(Default)]
pub struct OtherAccounts {
    unread: HashMap<String, usize>,
}

impl OtherAccounts {
    #[must_use]
    pub fn unread(&self, uin: &str) -> usize {
        self.unread.get(uin).copied().unwrap_or(0)
    }

    #[must_use]
    pub fn total(&self) -> usize {
        self.unread.values().sum()
    }

    /// Count what came. Returns title and text of each notice, or `None` when there is nothing to
    /// tell: every conversation is muted, or the account is the one on screen, whose listener had
    /// something left to say when it was opened. The listener knows what is muted there. A notice
    /// names nobody while the app is `masked`, or when its conversation is hidden behind the PIN.
    pub fn receive(
        &mut self,
        activity: &BackgroundActivity,
        on_screen: &str,
        masked: bool,
        settings: &AppSettings,
    ) -> Option<Vec<(String, String)>> {
        if activity.uin == on_screen || activity.banners.is_empty() {
            return None;
        }
        let count = activity.incoming.max(1);
        *self.unread.entry(activity.uin.clone()).or_insert(0) += count;
        let hidden = settings.hidden_threads_by_uin.get(&activity.uin);
        let is_hidden = |banner: &crate::background_accounts::BackgroundBanner| {
            banner.hidden || hidden.is_some_and(|hidden| hidden.contains(&banner.thread_id))
        };
        let notice = |banner: &crate::background_accounts::BackgroundBanner| {
            let title = format!("{} → {}", banner.title, activity.account_name);
            let masked = masked || (settings.has_hidden_chat_pin() && is_hidden(banner));
            let (title, body, _) = mask_notification(masked, &title, &banner.body, None, count);
            (title, body)
        };
        Some(activity.banners.iter().map(notice).collect())
    }

    /// The account is on screen now.
    pub fn opened(&mut self, uin: &str) {
        self.unread.remove(uin);
    }

    /// Nobody is signed in any more.
    pub fn signed_out(&mut self) {
        self.unread.clear();
    }
}
