//! Optimistic pin / unpin of chat messages with one board call in flight per message.
//!
//! The GUI flips the pin flag at once and shows what the user asked for. Only one server call
//! runs per message: further toggles while it runs just change the wanted state, and the next
//! call (if any) is sent once the running one answers, with the board topic that answer gave.
//! When no call is left the message settles on the last state the server confirmed.

use std::collections::HashMap;

/// Pin flag and board topic of one message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PinState {
    pub pinned: bool,
    pub topic_id: String,
}

/// A board call to send to the worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinSend {
    pub seq: u64,
    pub pin: bool,
    pub topic_id: String,
}

/// What the GUI does with a board call's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settle {
    /// Stale, duplicate or forgotten answer: change nothing.
    Ignore,
    /// Send this follow-up call; keep showing the wanted state.
    Next(PinSend),
    /// No call left: show this confirmed state.
    Apply(PinState),
}

#[derive(Debug)]
struct Entry {
    in_flight: u64,
    base: PinState,
    desired: bool,
}

/// Pending board calls keyed by (thread id, message id).
#[derive(Debug, Default)]
pub struct PinTracker {
    next_seq: u64,
    map: HashMap<(String, String), Entry>,
}

impl PinTracker {
    fn seq(&mut self) -> u64 {
        self.next_seq += 1;
        self.next_seq
    }

    /// The user toggled the pin of a message currently showing `current`. Returns the call to
    /// send, or `None` when a call for this message is already running.
    pub fn toggle(&mut self, thread_id: &str, msg_id: &str, current: PinState) -> Option<PinSend> {
        let key = (thread_id.to_string(), msg_id.to_string());
        if let Some(entry) = self.map.get_mut(&key) {
            entry.desired = !entry.desired;
            return None;
        }
        let seq = self.seq();
        let send = PinSend { seq, pin: !current.pinned, topic_id: current.topic_id.clone() };
        self.map.insert(key, Entry { in_flight: seq, base: current, desired: send.pin });
        Some(send)
    }

    /// The wanted pin flag of a message with a call running, if any.
    #[must_use]
    pub fn desired(&self, thread_id: &str, msg_id: &str) -> Option<bool> {
        self.map.get(&(thread_id.to_string(), msg_id.to_string())).map(|e| e.desired)
    }

    /// The answer to call `seq`: `Ok` with the state the server now has, or `Err` when it refused
    /// (or the call never left).
    pub fn settle(&mut self, thread_id: &str, msg_id: &str, seq: u64, result: Result<PinState, ()>) -> Settle {
        let key = (thread_id.to_string(), msg_id.to_string());
        let Some(entry) = self.map.get(&key) else {
            return Settle::Ignore;
        };
        if entry.in_flight != seq {
            return Settle::Ignore;
        }
        match result {
            Ok(state) if entry.desired != state.pinned => {
                let next = self.seq();
                let send = PinSend { seq: next, pin: !state.pinned, topic_id: state.topic_id.clone() };
                if let Some(entry) = self.map.get_mut(&key) {
                    entry.in_flight = next;
                    entry.base = state;
                }
                Settle::Next(send)
            }
            Ok(state) => {
                self.map.remove(&key);
                Settle::Apply(state)
            }
            Err(()) => {
                let base = self.map.remove(&key).map(|e| e.base).unwrap_or_default();
                Settle::Apply(base)
            }
        }
    }

    /// The pin bar unpinned a message locally. A running call now aims at unpinned and its
    /// answer sends the unpin if needed; with nothing running there is nothing to track.
    pub fn want_unpinned(&mut self, thread_id: &str, msg_id: &str) {
        if let Some(entry) = self.map.get_mut(&(thread_id.to_string(), msg_id.to_string())) {
            entry.desired = false;
        }
    }

    /// Stop tracking a message whose pin was changed outside the board calls.
    pub fn forget(&mut self, thread_id: &str, msg_id: &str) {
        self.map.remove(&(thread_id.to_string(), msg_id.to_string()));
    }

    /// Drop every pending call (account reset): their answers are ignored.
    pub fn clear(&mut self) {
        self.map.clear();
    }
}
