//! Local echo of outgoing messages: shown at once, then matched with the server's answer.
//!
//! An echo is an ordinary [`ChatMessage`] whose `id` is `out_<client id>` and whose delivery is
//! `Pending`. The server answer and the socket copy both carry the client ID, so they replace
//! the echo instead of adding a second bubble.

use crate::chat::{ChatMessage, Thread};
use crate::message_model::DeliveryState;

const ECHO_PREFIX: &str = "out_";

/// What [`mark_unsent`] found for a failed request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureOutcome {
    /// The echo now shows the failure.
    Marked,
    /// The socket already delivered the message, so the error is not a failure to send.
    AlreadyConfirmed,
    /// The message was sent from a place that shows no echo.
    NotShown,
}

/// Local ID of the echo for `client_id`.
pub fn echo_id(client_id: &str) -> String {
    format!("{ECHO_PREFIX}{client_id}")
}

/// True for an echo the server has not accepted: it is neither read nor stored.
pub fn is_unconfirmed(message: &ChatMessage) -> bool {
    message.is_outgoing
        && message.id.starts_with(ECHO_PREFIX)
        && matches!(
            message.delivery,
            DeliveryState::Pending | DeliveryState::Failed | DeliveryState::DeliveryUnknown
        )
}

/// True when the message can be recalled by a server id the server has confirmed, which an edit
/// (recall, then send) needs: otherwise the recall cannot succeed and the edit would duplicate.
pub fn can_edit(message: &ChatMessage) -> bool {
    let Ok(id) = message.action_message_id() else {
        return false;
    };
    let id = id.trim();
    // Recall sends this id; when it is the client id the server cannot match it, whatever server id
    // the wire record holds.
    let client_id = message.client_message_id.trim();
    let is_client_id = !client_id.is_empty() && id == client_id;
    !id.is_empty()
        && id != "0"
        && !is_client_id
        && !id.starts_with(ECHO_PREFIX)
        && !id.starts_with("local_")
        && !matches!(
            message.delivery,
            DeliveryState::Pending | DeliveryState::Failed | DeliveryState::DeliveryUnknown
        )
}

/// True for an echo the user may send again or drop.
pub fn can_retry(message: &ChatMessage) -> bool {
    is_unconfirmed(message) && message.delivery != DeliveryState::Pending
}

/// Build an outgoing text or reply. An empty `server_id` keeps the local echo ID.
pub fn sent_message(
    client_id: &str,
    server_id: &str,
    text: String,
    quoted: Option<&ChatMessage>,
) -> ChatMessage {
    let mut message = ChatMessage {
        id: if server_id.is_empty() {
            echo_id(client_id)
        } else {
            server_id.to_string()
        },
        client_message_id: client_id.to_string(),
        sender: "Tôi".into(),
        text,
        time: crate::ui::clock(),
        is_outgoing: true,
        ts: crate::login::unix_now() * 1000,
        ..Default::default()
    };
    if let Some(quoted) = quoted {
        let preview = crate::chat::quote_preview_text(quoted);
        message.reply_to_id = Some(quoted.id.clone());
        message.reply_to_sender = Some(quoted.sender.clone());
        message.reply_to_text = Some(if preview.trim().is_empty() {
            quoted.text.clone()
        } else {
            preview
        });
        message.reply_to_thumb = quoted
            .link_thumb
            .clone()
            .filter(|u| !u.is_empty())
            .or_else(|| {
                quoted
                    .link_url
                    .clone()
                    .filter(|u| crate::chat::is_zalo_photo_cdn_url(u))
            });
    }
    message
}

/// Show `message` at the end of `thread` as "being sent".
///
/// The timestamp is pushed past the newest message, so a local clock that runs behind the
/// server cannot put the new bubble above messages the user has already read.
pub fn insert_echo(thread: &mut Thread, mut message: ChatMessage) {
    message.delivery = DeliveryState::Pending;
    let newest = thread.messages.iter().map(|m| m.ts).max().unwrap_or(0);
    message.ts = message.ts.max(newest.saturating_add(1));
    thread.preview = message.text.replace('\n', " ");
    thread.time = message.time.clone();
    thread.messages.push(message);
}

/// Thread a send belongs to: by ID, else the one that shows its echo.
///
/// Merging two entries of the same contact can change the thread ID while a send is under way.
pub fn thread_of<'a>(
    threads: &'a mut [Thread],
    thread_id: &str,
    client_id: &str,
) -> Option<&'a mut Thread> {
    let index = owner_index(threads, thread_id, client_id)?;
    threads.get_mut(index)
}

/// Index of the thread a send belongs to, with the rules of [`thread_of`].
pub fn owner_index<T: std::borrow::Borrow<Thread>>(threads: &[T], thread_id: &str, client_id: &str) -> Option<usize> {
    threads.iter().position(|t| t.borrow().id == thread_id).or_else(|| {
        let echo = echo_id(client_id);
        threads
            .iter()
            .position(|t| t.borrow().messages.iter().rev().any(|m| m.id == echo))
    })
}

/// Apply the server's answer. Sends without an echo are added as before.
///
/// The bubble stays where it was shown until the server's own timestamp arrives. When the socket
/// copy came first without a usable client ID, the answer matches that copy by server ID; the
/// echo is then dropped, or it would stay "being sent" forever.
pub fn confirm(thread: &mut Thread, mut message: ChatMessage) {
    let echo = echo_id(&message.client_message_id);
    let confirmed_id = message.id.clone();
    if let Some(shown) = thread.messages.iter().find(|m| m.id == echo) {
        message.ts = shown.ts;
        message.time = shown.time.clone();
    }
    crate::chat::merge_sent_message(thread, message);
    if confirmed_id != echo && thread.messages.iter().any(|m| m.id == confirmed_id) {
        thread
            .messages
            .retain(|m| !(m.id == echo && is_unconfirmed(m)));
    }
}

/// Record a failed send on its echo.
pub fn mark_unsent(thread: &mut Thread, client_id: &str, state: DeliveryState) -> FailureOutcome {
    if client_id.is_empty() {
        return FailureOutcome::NotShown;
    }
    let echo = echo_id(client_id);
    let Some(message) = thread
        .messages
        .iter_mut()
        .rev()
        .find(|m| m.is_outgoing && (m.id == echo || m.client_message_id == client_id))
    else {
        return FailureOutcome::NotShown;
    };
    if !is_unconfirmed(message) {
        return FailureOutcome::AlreadyConfirmed;
    }
    message.delivery = state;
    FailureOutcome::Marked
}

/// Remove a failed echo, for sending it again or dropping it.
pub fn take_unsent(thread: &mut Thread, id: &str) -> Option<ChatMessage> {
    let index = thread
        .messages
        .iter()
        .position(|m| m.id == id && can_retry(m))?;
    let message = thread.messages.remove(index);
    if let Some(newest) = thread.messages.last() {
        thread.preview = newest.text.replace('\n', " ");
        thread.time = newest.time.clone();
    }
    Some(message)
}

/// True when a failed link send may be retried once as a plain text message: only when the
/// link certainly did not go through (a refusal by the server, or a request that never left
/// this machine). After a timeout, a dropped connection or a server fault the link may have
/// been delivered, so a text resend could reach the recipient twice.
pub fn link_fallback_allowed(error: &anyhow::Error) -> bool {
    failure_state(error) == DeliveryState::Failed
}

/// Tell a certain failure from one where the server may still have accepted the message.
///
/// Only a refusal by the server, or a request that never left this machine, is certain. After
/// a timeout or a dropped connection, sending again on our own could deliver the text twice.
pub fn failure_state(error: &anyhow::Error) -> DeliveryState {
    let transport = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<reqwest::Error>());
    let never_sent = transport.is_some_and(|e| e.is_connect() || e.is_builder());
    let server_fault = error.to_string().starts_with("HTTP 5");
    if (transport.is_some() && !never_sent) || server_fault {
        DeliveryState::DeliveryUnknown
    } else {
        DeliveryState::Failed
    }
}
