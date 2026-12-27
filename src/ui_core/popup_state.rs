//! State and text rules of the corner popup for new messages. Pure logic, no UI framework dependency, so
//! `tests/corner_popup_regressions.rs` can check it directly.
//!
//! A popup the user is typing in or has expanded is "held": later notifications wait behind it
//! instead of replacing it, so a half-written reply is never lost or sent to another chat.

use std::time::Instant;

/// Longest message text kept for the expanded view, in characters.
pub const MAX_FULL_CHARS: usize = 4000;
/// Longest one-paragraph preview handed to the text layout, in characters.
pub const MAX_PREVIEW_CHARS: usize = 240;

/// One notification shown (or waiting to be shown) in the corner popup.
#[derive(Debug, Clone)]
pub struct IncomingPopupState {
    /// Empty when the popup belongs to a background account and cannot be replied to.
    pub thread_id: String,
    /// Conversation name (or the app name for masked and count-only popups).
    pub title: String,
    /// Group member who wrote the message; empty in 1-1 chats and for other notices.
    pub sender: String,
    /// Message text with its original line breaks.
    pub text: String,
    pub avatar_url: Option<String>,
    pub is_group: bool,
    pub unread_total: usize,
    /// `false` for reaction banners, which do not add an unread message.
    pub is_message: bool,
    /// Sender and content are masked (locked app or locked hidden chat).
    pub private: bool,
    /// When the notification came in; never changes.
    pub arrived_at: Instant,
    /// Start of the auto-dismiss countdown; pushed forward while the popup is in use.
    pub created_at: Instant,
    pub reply_draft: String,
    pub reply_focused: bool,
    pub expanded: bool,
    /// Notification that came in while this one was held.
    pub waiting: Option<Box<IncomingPopupState>>,
}

impl IncomingPopupState {
    pub fn new(
        thread_id: String,
        title: String,
        text: String,
        avatar_url: Option<String>,
        is_group: bool,
        unread_total: usize,
    ) -> Self {
        let now = Instant::now();
        Self {
            thread_id,
            title,
            sender: String::new(),
            text: clip(text.trim(), MAX_FULL_CHARS),
            avatar_url,
            is_group,
            unread_total: unread_total.max(1),
            is_message: true,
            private: false,
            arrived_at: now,
            created_at: now,
            reply_draft: String::new(),
            reply_focused: false,
            expanded: false,
            waiting: None,
        }
    }

    pub fn has_draft(&self) -> bool {
        !self.reply_draft.trim().is_empty()
    }

    /// Whether the user is replying in or reading this popup, so it must stay on screen.
    pub fn is_held(&self) -> bool {
        self.expanded || self.reply_focused || self.has_draft()
    }

    /// Whether the reply box has a conversation of the active account to send to.
    pub fn can_reply(&self) -> bool {
        !self.thread_id.is_empty()
    }

    /// Whether there is an answer to send and somebody to send it to.
    pub fn can_send(&self) -> bool {
        self.can_reply() && self.has_draft()
    }

    /// Take out names and text of the conversations that `is_secret` by now, such as one that was
    /// hidden behind the PIN after it wrote. An unfinished reply stays.
    pub fn conceal_if(&mut self, is_secret: impl Fn(&str) -> bool) {
        let mut next = Some(self);
        while let Some(popup) = next {
            if !popup.private && popup.can_reply() && is_secret(&popup.thread_id) {
                let count = popup.unread_total;
                (popup.title, popup.text) = crate::app_lock::mask_notification_content(true, true, "", "", count);
                popup.sender.clear();
                popup.avatar_url = None;
                popup.expanded = false;
                popup.private = true;
            }
            next = popup.waiting.as_deref_mut();
        }
    }

    fn same_thread(&self, other: &Self) -> bool {
        self.can_reply() && self.thread_id == other.thread_id
    }

    /// Text and button label of the line announcing the waiting notification.
    pub fn waiting_line(&self) -> Option<(String, &'static str)> {
        let next = self.waiting.as_deref()?;
        if next.has_draft() {
            return Some((format!("Đang trả lời dở {}", next.title), "Quay lại"));
        }
        let text = if next.private {
            "Có tin nhắn mới".to_string()
        } else if !next.is_message {
            format!("Thông báo mới từ {}", next.title)
        } else {
            let who = if next.sender.is_empty() { &next.title } else { &next.sender };
            if self.same_thread(next) {
                format!("{who} vừa nhắn thêm")
            } else if next.sender.is_empty() {
                format!("{who} vừa nhắn tin")
            } else {
                format!("{who} vừa nhắn trong {}", next.title)
            }
        };
        Some((text, "Xem"))
    }

    /// Swap the waiting notification in. A reply being typed follows its conversation: it stays
    /// in the box for the same chat, otherwise it waits with its own popup.
    pub fn show_waiting(&mut self) {
        let Some(mut next) = self.waiting.take() else {
            return;
        };
        next.created_at = Instant::now();
        let mut old = std::mem::replace(self, *next);
        if !old.has_draft() {
            return;
        }
        if old.same_thread(self) {
            self.reply_draft = old.reply_draft;
        } else {
            old.expanded = false;
            old.reply_focused = false;
            self.waiting = Some(Box::new(old));
        }
    }
}

/// The app is being locked or goes to the tray: empty `slot`, and keep an unfinished reply of it.
/// One kept before stays when there is none.
pub fn put_away(slot: &mut Option<IncomingPopupState>, kept: &mut Option<IncomingPopupState>) {
    if let Some(reply) = unfinished(slot.take()) {
        *kept = Some(reply);
    }
}

/// The unfinished replies of `closed`, without the news around them.
fn unfinished(closed: Option<IncomingPopupState>) -> Option<IncomingPopupState> {
    let mut closed = closed?;
    let waiting = closed.waiting.take().filter(|next| next.has_draft());
    if !closed.has_draft() {
        return waiting.map(|next| *next);
    }
    closed.waiting = waiting;
    closed.expanded = false;
    closed.reply_focused = false;
    Some(closed)
}

/// The user is back: show the reply that was `kept`. What came meanwhile waits behind it,
/// unless another unfinished reply does.
pub fn return_kept(slot: &mut Option<IncomingPopupState>, kept: &mut Option<IncomingPopupState>) {
    let Some(mut reply) = kept.take() else { return };
    reply.created_at = Instant::now();
    if reply.waiting.is_none() {
        reply.waiting = slot.take().map(Box::new);
    }
    *slot = Some(reply);
}

/// Show `next` now, or queue it behind a popup the user is busy with.
pub fn deliver(slot: &mut Option<IncomingPopupState>, mut next: IncomingPopupState) {
    let Some(current) = slot.as_mut() else {
        *slot = Some(next);
        return;
    };
    let parked_draft = current.waiting.take_if(|w| w.has_draft());
    if let Some(parked) = parked_draft {
        if parked.same_thread(&next) {
            next.reply_draft = parked.reply_draft;
        } else if current.is_held() {
            current.waiting = Some(parked);
            return;
        } else {
            next.waiting = Some(parked);
        }
    }
    if current.is_held() {
        current.waiting = Some(Box::new(next));
    } else {
        *slot = Some(next);
    }
}

/// Popup to show after `closed` goes away. A dismissal also drops an ordinary waiting
/// notification, whose line the user has just seen, but never an unfinished reply.
/// `still_unread` tells whether a conversation still has unread messages.
pub fn next_after_close(
    closed: IncomingPopupState,
    dismissed: bool,
    still_unread: impl Fn(&str) -> bool,
) -> Option<IncomingPopupState> {
    let mut next = *closed.waiting?;
    let relevant = !dismissed && (!next.is_message || !next.can_reply() || still_unread(&next.thread_id));
    if !next.has_draft() && !relevant {
        return None;
    }
    next.created_at = Instant::now();
    Some(next)
}

/// Join the lines of a message into one paragraph for the short preview. The flag tells
/// whether the text was cut.
pub fn collapsed_preview(text: &str) -> (String, bool) {
    let joined = text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let clipped = clip(&joined, MAX_PREVIEW_CHARS);
    let cut = clipped != joined;
    (clipped, cut)
}

/// Relative arrival time shown in the popup.
pub fn age_label(secs: u64) -> String {
    match secs / 60 {
        0 => "vừa xong".to_string(),
        minutes @ 1..=59 => format!("{minutes} phút"),
        minutes => format!("{} giờ", minutes / 60),
    }
}

/// Label with the number of unread messages, or `None` when it would say nothing new.
pub fn unread_label(unread: usize) -> Option<String> {
    match unread {
        0 | 1 => None,
        2..=99 => Some(format!("{unread} tin mới")),
        _ => Some("99+ tin mới".to_string()),
    }
}

fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_string(),
    }
}
