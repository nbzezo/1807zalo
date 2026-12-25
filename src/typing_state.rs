//! Who is typing in each conversation. Zalo repeats the signal while the peer types and sends
//! nothing when they stop, so an entry expires on its own.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::chat::{ChatMessage, Thread, TypingEvent};

/// How long one signal keeps the indicator on screen.
pub const TYPING_TTL: Duration = Duration::from_secs(6);

/// Shape of one `cmd 602` body for the log: how many actions it holds and how many were read as
/// typing. It never contains an id or any other value from the packet.
pub fn signal_shape(data: &Value, read: usize) -> String {
    let kind = match data {
        Value::Object(_) => "object",
        Value::Array(_) => "array",
        Value::String(_) => "string",
        _ => "other",
    };
    let count = |key: &str| data.get(key).and_then(Value::as_array).map_or(0, Vec::len);
    format!("data={kind} actions={} controls={} typing={read}", count("actions"), count("controls"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TypingPeer {
    uid: String,
    name: Option<String>,
    until: Instant,
}

/// The latest typing peer of each conversation, keyed by thread id.
#[derive(Debug, Default)]
pub struct TypingState {
    peers: HashMap<String, TypingPeer>,
}

impl TypingState {
    /// Apply one signal. `name` is `None` when the peer is not known yet. Signals from the
    /// account itself (`own_uid`, typing on another device) are ignored.
    pub fn apply(&mut self, event: TypingEvent, name: Option<String>, own_uid: &str, now: Instant) {
        if !event.uid.is_empty() && event.uid == own_uid {
            return;
        }
        self.peers.retain(|_, peer| peer.until > now);
        if event.is_typing {
            let peer = TypingPeer {
                uid: event.uid,
                name: name.filter(|n| !n.trim().is_empty()),
                until: now + TYPING_TTL,
            };
            self.peers.insert(event.thread_id, peer);
        } else {
            self.peers.remove(&event.thread_id);
        }
    }

    /// Words to show for a conversation, or `None` when nobody is typing there.
    pub fn label(&self, thread_id: &str, is_group: bool, now: Instant) -> Option<String> {
        let peer = self.peers.get(thread_id).filter(|peer| peer.until > now)?;
        Some(crate::chat_motion::typing_words(peer.name.as_deref().unwrap_or("Có người"), is_group))
    }

    /// When the next indicator ends by itself.
    pub fn next_end(&self, now: Instant) -> Option<Instant> {
        self.peers.values().map(|peer| peer.until).filter(|until| *until > now).min()
    }

    /// Who is typing in a conversation, for the bubble below its newest message.
    pub fn peer(&self, thread_id: &str, now: Instant) -> Option<crate::chat_motion::TypingPeer> {
        let peer = self.peers.get(thread_id).filter(|peer| peer.until > now)?;
        Some(crate::chat_motion::TypingPeer { uid: peer.uid.clone(), name: peer.name.clone() })
    }

    pub fn is_typing(&self, thread_id: &str, now: Instant) -> bool {
        self.peers.get(thread_id).is_some_and(|peer| peer.until > now)
    }

    /// Drop the indicator once the peer's message arrives. `update` is the live batch of one
    /// conversation; messages already in `known` (a reaction or an edit) do not count.
    pub fn message_arrived(&mut self, update: &Thread, known: &[ChatMessage]) {
        let Some(peer) = self.peers.get(&update.id) else {
            return;
        };
        let sent = update.messages.iter().any(|msg| {
            !msg.is_outgoing
                && (!update.is_group
                    || crate::chat::sidebar_sender_id(msg).is_some_and(|uid| uid == peer.uid))
                && !known.iter().any(|old| old.id == msg.id)
        });
        if sent {
            self.peers.remove(&update.id);
        }
    }
}
