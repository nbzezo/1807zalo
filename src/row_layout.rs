//! Row model of the chat list: what a row is, how it is named and how high it probably is.
//!
//! A *row* is what the chat list draws as one unit: an optional date divider, then one
//! bubble, a whole photo album, or a system notice with its poll card, then the gap below it.

use std::collections::HashSet;
use std::hash::{Hash, Hasher};

/// Extra height drawn above and below the viewport.
pub const OVERSCAN_PT: f32 = 400.0;

/// Stable identity of a message row: the client message id, else the server id.
///
/// A pending outgoing message is created with a client id and an `out_…` id that the
/// server id later replaces in place; keying by the client id keeps it the same row, so its
/// measured height survives the ack.
pub fn stable_row_key<'a>(client_message_id: &'a str, id: &'a str) -> &'a str {
    if client_message_id.trim().is_empty() {
        id
    } else {
        client_message_id
    }
}

/// What a row shows, for the height estimate of a row never drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RowShape {
    /// Plain text: characters and hard line breaks.
    Text { chars: usize, lines: usize },
    /// One photo or video, with the declared pixel size when known.
    Image { size: Option<[u32; 2]> },
    /// Several photos drawn as one grid.
    Album { count: usize },
    Sticker,
    File,
    /// Link, OA or location card.
    Card,
    /// System notice pill, with a poll card under it or not.
    System { poll_card: bool },
}

/// One row handed to [`RowLayout::rebuild`].
#[derive(Debug, Clone, PartialEq)]
pub struct RowSpec {
    /// Stable key, see [`stable_row_key`]. Duplicates are made unique by the layout.
    pub key: String,
    /// Position of the row's first message in the visible (filtered or windowed) list.
    pub pos: usize,
    /// Index into the conversation's message list of each message the row draws, oldest first.
    pub messages: Vec<usize>,
    pub shape: RowShape,
    /// A date divider is drawn above the row.
    pub divider: bool,
    /// Extra lines under the bubble: quote, reactions, translation.
    pub extra_lines: u8,
    /// Hash of everything that changes the row's height (content, grouping with its
    /// neighbours, badges). A cached height is reused only while it stays the same.
    pub signature: u64,
}

/// Hashes the parts of a row that change its height.
pub fn signature_of(parts: &impl Hash) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    parts.hash(&mut hasher);
    hasher.finish()
}

/// Estimated height of a row never drawn, from its shape and the text wrap width.
pub fn estimate_height(spec: &RowSpec, wrap_width: f32) -> f32 {
    const LINE: f32 = 20.0;
    const BUBBLE_PAD: f32 = 18.0;
    const GAP: f32 = 8.0;
    let wrap = wrap_width.max(120.0);
    let body = match spec.shape {
        RowShape::Text { chars, lines } => {
            let per_line = ((wrap * 0.72) / 7.5).max(8.0) as usize;
            let wrapped = chars.div_ceil(per_line.max(1)).max(1);
            BUBBLE_PAD + LINE * wrapped.max(lines.max(1)) as f32
        }
        RowShape::Image { size } => {
            let (w, h) = size.map_or((240.0, 180.0), |[w, h]| (w.max(1) as f32, h.max(1) as f32));
            let scale = (420.0 / w).min(320.0 / h).min(1.0);
            (h * scale).max(48.0) + 8.0
        }
        RowShape::Album { count } => {
            let rows = count.div_ceil(3).max(1) as f32;
            rows * 104.0 + 8.0
        }
        RowShape::Sticker => 130.0,
        RowShape::File => 72.0,
        RowShape::Card => 132.0,
        RowShape::System { poll_card } => {
            if poll_card {
                34.0 + 190.0
            } else {
                34.0
            }
        }
    };
    let divider = if spec.divider { 44.0 } else { 0.0 };
    divider + body + LINE * f32::from(spec.extra_lines) + GAP
}

/// `key`, or `key` with a number when another row is already named so.
fn unused_key(key: String, used: impl Fn(&str) -> bool) -> String {
    if !used(&key) {
        return key;
    }
    let mut n = 1usize;
    loop {
        let numbered = format!("{key}#{n}");
        if !used(&numbered) {
            return numbered;
        }
        n += 1;
    }
}

/// Give rows with the same key different ones.
pub fn name_rows_apart(rows: &mut [RowSpec]) {
    let mut used = HashSet::with_capacity(rows.len());
    for row in rows {
        row.key = unused_key(std::mem::take(&mut row.key), |key| used.contains(key));
        used.insert(row.key.clone());
    }
}

/// Received messages newer than `seen`, counting from the newest down to it. Each item is a row
/// key and whether the message is the account's own; own messages (also those sent from the
/// phone) are not news. Returns `cap` when `seen` is not among the first `cap + 1` keys.
pub fn newer_than<'a>(newest_first: impl Iterator<Item = (&'a str, bool)>, seen: &str, cap: usize) -> usize {
    let mut count = 0;
    for (key, own) in newest_first.take(cap + 1) {
        if key == seen {
            return count;
        }
        count += usize::from(!own);
    }
    cap
}
