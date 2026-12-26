//! What the corner popup tells besides new messages of the open account, which
//! [`super::delivery`] puts there, and the short answer typed in it.

use super::delivery::mask_notification;
use super::messages::ReactionNotice;
use super::sending::Outgoing;
use super::threads::ThreadDataState;
use crate::account_manager::AccountStamp;
use crate::app_core::settings::{format_simple_tray_notification, AppSettings, TrayBubbleMode};
use crate::ui_core::popup_state::{deliver, IncomingPopupState};

type Popup = Option<IncomingPopupState>;

/// A popup that only says how many messages there are.
#[must_use]
pub fn counting_popup(thread_id: String, is_group: bool, count: usize) -> IncomingPopupState {
    let text = format_simple_tray_notification(count);
    IncomingPopupState::new(thread_id, "1807zalo".to_string(), text, None, is_group, count)
}

/// Tell about the newest of some reactions. `is_masked`: neither name nor text may be shown.
pub fn announce_reactions(
    popup: &mut Popup,
    notices: &[ReactionNotice],
    settings: &AppSettings,
    is_masked: impl Fn(&ReactionNotice) -> bool,
) {
    let Some(newest) = notices.last() else { return };
    match settings.tray_bubble_mode {
        TrayBubbleMode::Off => {}
        TrayBubbleMode::Simple => {
            *popup = Some(counting_popup(newest.thread_id.clone(), newest.is_group, notices.len()));
        }
        TrayBubbleMode::Full => {
            let masked = is_masked(newest);
            let (title, body, avatar) =
                mask_notification(masked, &newest.title, &newest.body, newest.avatar.clone(), 1);
            let mut next = IncomingPopupState::new(newest.thread_id.clone(), title, body, avatar, newest.is_group, 1);
            next.is_message = false;
            next.private = masked;
            deliver(popup, next);
        }
    }
}

/// Tell about `incoming` messages of an account that is not open, with the notices made for the
/// desktop. `unread` counts every account.
pub fn announce_other_account(
    popup: &mut Popup,
    notices: &[(String, String)],
    settings: &AppSettings,
    incoming: usize,
    unread: usize,
    masked: bool,
) {
    match settings.tray_bubble_mode {
        TrayBubbleMode::Off => {}
        TrayBubbleMode::Simple => *popup = Some(counting_popup(String::new(), false, unread)),
        TrayBubbleMode::Full => {
            let Some((title, body)) = notices.last().cloned() else { return };
            let mut next = IncomingPopupState::new(String::new(), title, body, None, false, incoming);
            next.private = masked;
            deliver(popup, next);
        }
    }
}

/// An answer typed in the popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickReply {
    pub thread_id: String,
    pub is_group: bool,
    pub text: String,
}

impl QuickReply {
    #[must_use]
    pub fn of(popup: &IncomingPopupState) -> Self {
        let text = popup.reply_draft.trim().to_string();
        Self { thread_id: popup.thread_id.clone(), is_group: popup.is_group, text }
    }

    #[must_use]
    pub fn message(self) -> Outgoing {
        Outgoing::new(&self.thread_id, self.is_group, self.text, None, Vec::new())
    }
}

impl ThreadDataState {
    /// Send an answer from the popup like one from the message box. Its conversation counts as read.
    pub fn send_quick_reply(&mut self, message: Outgoing, origin: AccountStamp) {
        self.mark_read(&message.thread_id, &origin.uin);
        let echo = message.echo();
        self.send_text(message, echo, origin);
    }
}
