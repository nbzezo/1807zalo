//! Quoted-message lookup by id for the open conversation, shared by the bubble (which shows
//! the original under a quote) and the click that jumps to it.
//!
//! The index holds every valid id of every loaded message: `id`, `client_message_id` and
//! the wire server/client ids, integers turned into text once at build time. Ids are stored
//! as 64-bit hashes of that text, so building allocates nothing per message; every unique
//! hit is checked against the message anyway, which also covers a hash collision. Validity
//! follows [`crate::message_navigation`]: ids are compared exactly as stored (leading zeros
//! kept), an empty or all-zero reference never matches, and a message carrying the same id
//! twice counts once. A reference resolves to [`QuoteLookup::Unique`] only when exactly one
//! message carries it; two or more give [`QuoteLookup::Duplicate`], so neither the bubble
//! nor the jump picks one at random.
//!
//! The index is rebuilt when the account, conversation or data version
//! ([`crate::thread_version`]) changes. Each hit is checked against the message at the
//! returned position; a mismatch falls back to a full scan and marks the index for rebuild.
//! [`USE_QUOTE_INDEX`] switches both callers back to the scans of
//! [`crate::message_navigation`].

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use crate::chat::ChatMessage;
use crate::message_navigation::{exact_id, message_matches_reference, valid_reference};

/// `false` sends the bubble back to the first matching message and the jump back to
/// [`crate::message_navigation::unique_reference_index`], as before the index existed.
pub const USE_QUOTE_INDEX: bool = true;

/// Result of looking a quote reference up among the loaded messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuoteLookup {
    /// Exactly one message carries the reference, at this index.
    Unique(usize),
    /// Several messages carry it; the original cannot be identified.
    Duplicate,
    /// No loaded message carries it, or the reference is empty or all zeros.
    Missing,
}

impl QuoteLookup {
    /// The index of a unique match.
    pub fn unique(self) -> Option<usize> {
        match self {
            QuoteLookup::Unique(index) => Some(index),
            QuoteLookup::Duplicate | QuoteLookup::Missing => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    One(usize),
    Many,
}

/// Hash of an id's text: 8-byte words mixed FxHash-style, then a murmur3 finalizer.
fn id_hash(id: &[u8]) -> u64 {
    const K: u64 = 0x517c_c1b7_2722_0a95;
    let mut h = id.len() as u64;
    for chunk in id.chunks(8) {
        let mut word = [0_u8; 8];
        word[..chunk.len()].copy_from_slice(chunk);
        h = (h.rotate_left(5) ^ u64::from_le_bytes(word)).wrapping_mul(K);
    }
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^ (h >> 33)
}

/// Decimal text of an integer, written into `buf`; the same text as `Number::to_string`.
fn decimal(value: i128, buf: &mut [u8; 40]) -> &[u8] {
    let negative = value < 0;
    let mut rest = value.unsigned_abs();
    let mut at = buf.len();
    loop {
        at -= 1;
        buf[at] = b'0' + (rest % 10) as u8;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    if negative {
        at -= 1;
        buf[at] = b'-';
    }
    &buf[at..]
}

/// Hash of each valid id of `message`, each id once.
fn id_hashes(message: &ChatMessage) -> ([u64; 4], usize) {
    let mut out = [0_u64; 4];
    let mut count = 0;
    let mut push = |text: &[u8]| {
        let valid = std::str::from_utf8(text).is_ok_and(valid_reference);
        if valid {
            let hash = id_hash(text);
            if !out[..count].contains(&hash) {
                out[count] = hash;
                count += 1;
            }
        }
    };
    push(message.id.as_bytes());
    push(message.client_message_id.as_bytes());
    for value in [&message.wire_ref.server_id, &message.wire_ref.client_id]
        .into_iter()
        .flatten()
    {
        match value {
            serde_json::Value::String(id) if !id.is_empty() => push(id.as_bytes()),
            serde_json::Value::Number(n) => {
                let integer = n
                    .as_u64()
                    .map(i128::from)
                    .or_else(|| n.as_i64().map(i128::from));
                if let Some(integer) = integer {
                    let mut buf = [0_u8; 40];
                    push(decimal(integer, &mut buf));
                }
            }
            _ => {}
        }
    }
    (out, count)
}

/// Hasher for keys that already are hashes.
#[derive(Default)]
struct PassThrough(u64);

impl Hasher for PassThrough {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 << 8) | u64::from(*byte);
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
}

/// Valid ids of `message`, each once.
pub fn reference_ids(message: &ChatMessage) -> Vec<String> {
    let mut ids: Vec<String> = Vec::with_capacity(4);
    let wire = [&message.wire_ref.server_id, &message.wire_ref.client_id]
        .into_iter()
        .flatten()
        .filter_map(exact_id);
    for id in [message.id.clone(), message.client_message_id.clone()]
        .into_iter()
        .chain(wire)
    {
        if valid_reference(&id) && !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// Linear lookup with the same answer as the index: `Unique` exactly when
/// [`crate::message_navigation::unique_reference_index`] finds one message.
pub fn scan_lookup(messages: &[ChatMessage], reference: &str) -> QuoteLookup {
    if !valid_reference(reference) {
        return QuoteLookup::Missing;
    }
    let mut matches = messages
        .iter()
        .enumerate()
        .filter(|(_, m)| message_matches_reference(m, reference));
    match (matches.next(), matches.next()) {
        (None, _) => QuoteLookup::Missing,
        (Some((index, _)), None) => QuoteLookup::Unique(index),
        (Some(_), Some(_)) => QuoteLookup::Duplicate,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct IndexKey {
    account: String,
    thread: String,
    version: u64,
}

/// Id → message position for one conversation.
#[derive(Debug, Default)]
pub struct QuoteIndex {
    key: Option<IndexKey>,
    slots: HashMap<u64, Slot, BuildHasherDefault<PassThrough>>,
    stale: bool,
    builds: u64,
}

impl QuoteIndex {
    /// An index of `messages`, not tied to any conversation key.
    pub fn build(messages: &[ChatMessage]) -> Self {
        let mut index = QuoteIndex::default();
        index.rebuild(messages);
        index
    }

    fn rebuild(&mut self, messages: &[ChatMessage]) {
        self.slots.clear();
        self.slots.reserve(messages.len() * 2);
        for (position, message) in messages.iter().enumerate() {
            let (hashes, count) = id_hashes(message);
            for hash in &hashes[..count] {
                self.slots
                    .entry(*hash)
                    .and_modify(|slot| *slot = Slot::Many)
                    .or_insert(Slot::One(position));
            }
        }
        self.stale = false;
        self.builds += 1;
    }

    /// Rebuild unless the index already covers this account, conversation and data version.
    pub fn ensure(&mut self, account: &str, thread: &str, version: u64, messages: &[ChatMessage]) {
        let fresh = !self.stale
            && self.key.as_ref().is_some_and(|key| {
                key.version == version && key.thread == thread && key.account == account
            });
        if !fresh {
            self.rebuild(messages);
            self.key = Some(IndexKey {
                account: account.to_string(),
                thread: thread.to_string(),
                version,
            });
        }
    }

    /// Resolve `reference` among `messages` (the list the index was built from). A unique
    /// hit is re-checked; when the message there no longer carries the reference, the answer
    /// comes from a full scan and the index is marked for rebuild.
    pub fn lookup(&mut self, messages: &[ChatMessage], reference: &str) -> QuoteLookup {
        if !valid_reference(reference) {
            return QuoteLookup::Missing;
        }
        if self.stale {
            return scan_lookup(messages, reference);
        }
        match self.slots.get(&id_hash(reference.as_bytes())) {
            None => QuoteLookup::Missing,
            Some(Slot::Many) => QuoteLookup::Duplicate,
            Some(Slot::One(position)) => {
                let still_there = messages
                    .get(*position)
                    .is_some_and(|m| message_matches_reference(m, reference));
                if still_there {
                    QuoteLookup::Unique(*position)
                } else {
                    self.stale = true;
                    scan_lookup(messages, reference)
                }
            }
        }
    }

    /// [`Self::ensure`] for this key, then [`Self::lookup`]. The index is built only when a
    /// quote is actually resolved after the data changed.
    pub fn resolve(
        &mut self,
        account: &str,
        thread: &str,
        version: u64,
        messages: &[ChatMessage],
        reference: &str,
    ) -> QuoteLookup {
        self.ensure(account, thread, version, messages);
        self.lookup(messages, reference)
    }

    /// Whether a failed check asked for a rebuild on the next [`Self::ensure`].
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// How many times the index was built; tests use it to prove reuse.
    pub fn builds(&self) -> u64 {
        self.builds
    }

    /// Forget everything (account switch, logout).
    pub fn clear(&mut self) {
        self.key = None;
        self.slots = HashMap::default();
        self.stale = false;
    }
}
