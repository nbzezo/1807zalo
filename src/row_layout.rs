//! Row model of the culled chat list (wave 4b): pure logic, no egui.
//!
//! A *row* is what the chat list draws as one unit: an optional date divider, then one
//! bubble, a whole photo album, or a system notice with its poll card, then the gap below
//! it. [`RowLayout`] keeps one height per row (measured when the row was drawn, estimated
//! by kind otherwise), prefix sums over them and lookups from a y coordinate, a stable row
//! key or a message index to the row. It is rebuilt when the conversation's data version,
//! the filter or the render window change, not on every frame.
//!
//! Coordinates are "row y": 0 is the top of the first row. The egui driver
//! (`gui::chat_culling`) adds the height of the list header to get content y.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

/// Extra height drawn above and below the viewport.
pub const OVERSCAN_PT: f32 = 400.0;

/// Corrections in a row before an oscillating anchor turns culling off for the conversation.
pub const MAX_ANCHOR_OSCILLATIONS: u32 = 3;

/// Smallest drift, in points, that the anchor corrects.
pub const ANCHOR_EPSILON: f32 = 0.5;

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

/// Everything that, when it changes, makes every measured height wrong.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutEpoch {
    /// Width the rows are laid out in, rounded to whole points.
    pub width: i32,
    pub pixels_per_point: f32,
    /// Body font size.
    pub font_size: f32,
    /// Density, markdown and similar display settings, hashed by the caller.
    pub display: u64,
}

#[derive(Debug, Clone)]
struct Row {
    key: String,
    pos: usize,
    messages: Vec<usize>,
    signature: u64,
    estimate: f32,
    measured: Option<f32>,
}

/// Rows of one conversation view with their heights and prefix sums.
#[derive(Debug, Default, Clone)]
pub struct RowLayout {
    rows: Vec<Row>,
    prefix: Vec<f32>,
    prefix_valid: usize,
    by_key: HashMap<String, usize>,
    by_message: HashMap<usize, usize>,
    /// Measured heights by key with the signature they were measured at; survives rebuilds.
    cache: HashMap<String, (u64, f32)>,
    epoch: Option<LayoutEpoch>,
    wrap_width: f32,
}

impl RowLayout {
    /// Sets the display epoch; a change drops every measured height. Returns `true` on change.
    pub fn set_epoch(&mut self, epoch: LayoutEpoch) -> bool {
        if self.epoch == Some(epoch) {
            return false;
        }
        self.epoch = Some(epoch);
        self.wrap_width = epoch.width as f32;
        self.cache.clear();
        for row in &mut self.rows {
            row.measured = None;
        }
        self.prefix_valid = 0;
        true
    }

    /// Replaces the rows. Measured heights carry over by key while the row's signature is
    /// unchanged; a row whose signature changed (new content, or a neighbour that changes
    /// its grouping) keeps its old height only as the estimate until it is drawn again.
    pub fn rebuild(&mut self, specs: Vec<RowSpec>) {
        let wrap = if self.wrap_width > 0.0 { self.wrap_width } else { 480.0 };
        let mut rows = Vec::with_capacity(specs.len());
        let mut by_key = HashMap::with_capacity(specs.len());
        let mut by_message = HashMap::new();
        for spec in specs {
            let estimate = estimate_height(&spec, wrap);
            let key = unused_key(spec.key, |key| by_key.contains_key(key));
            let (measured, estimate) = match self.cache.get(&key) {
                Some(&(sig, h)) if sig == spec.signature => (Some(h), estimate),
                Some(&(_, h)) => (None, h),
                None => (None, estimate),
            };
            let index = rows.len();
            by_key.insert(key.clone(), index);
            for &m in &spec.messages {
                by_message.insert(m, index);
            }
            rows.push(Row {
                key,
                pos: spec.pos,
                messages: spec.messages,
                signature: spec.signature,
                estimate,
                measured,
            });
        }
        self.rows = rows;
        self.by_key = by_key;
        self.by_message = by_message;
        self.prefix.clear();
        self.prefix_valid = 0;
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn key(&self, row: usize) -> Option<&str> {
        self.rows.get(row).map(|r| r.key.as_str())
    }

    /// Position of `row`'s first message in the visible list.
    pub fn pos(&self, row: usize) -> usize {
        self.rows.get(row).map_or(0, |r| r.pos)
    }

    /// Message indices drawn by `row`, oldest first.
    pub fn messages(&self, row: usize) -> &[usize] {
        self.rows.get(row).map_or(&[][..], |r| r.messages.as_slice())
    }

    pub fn row_of_key(&self, key: &str) -> Option<usize> {
        self.by_key.get(key).copied()
    }

    /// The row drawing message `index`; every photo of an album maps to the album's row.
    pub fn row_of_message(&self, index: usize) -> Option<usize> {
        self.by_message.get(&index).copied()
    }

    pub fn is_measured(&self, row: usize) -> bool {
        self.rows.get(row).is_some_and(|r| r.measured.is_some())
    }

    /// Height used for `row`: measured, else estimated.
    pub fn height(&self, row: usize) -> f32 {
        self.rows
            .get(row)
            .map_or(0.0, |r| r.measured.unwrap_or(r.estimate))
    }

    /// Stores the height `row` had when drawn. Returns the change of its effective height.
    pub fn record(&mut self, row: usize, height: f32) -> f32 {
        if !height.is_finite() || height < 0.0 {
            return 0.0;
        }
        let Some(r) = self.rows.get_mut(row) else {
            return 0.0;
        };
        let before = r.measured.unwrap_or(r.estimate);
        r.measured = Some(height);
        self.cache.insert(r.key.clone(), (r.signature, height));
        let delta = height - before;
        if delta != 0.0 {
            self.prefix_valid = self.prefix_valid.min(row);
        }
        delta
    }

    fn ensure_prefix(&mut self) {
        let n = self.rows.len();
        if self.prefix.len() != n + 1 {
            self.prefix.resize(n + 1, 0.0);
            self.prefix_valid = 0;
        }
        if self.prefix_valid >= n {
            return;
        }
        let mut y = self.prefix[self.prefix_valid];
        for i in self.prefix_valid..n {
            self.prefix[i] = y;
            y += self.height(i);
        }
        self.prefix[n] = y;
        self.prefix_valid = n;
    }

    /// Top of `row` in row y. `row == len()` gives the total height.
    pub fn y_of(&mut self, row: usize) -> f32 {
        self.ensure_prefix();
        self.prefix
            .get(row.min(self.rows.len()))
            .copied()
            .unwrap_or(0.0)
    }

    pub fn total(&mut self) -> f32 {
        self.y_of(self.rows.len())
    }

    /// The row containing row y `y` (clamped to the first and last row). `None` when empty.
    pub fn row_at(&mut self, y: f32) -> Option<usize> {
        if self.rows.is_empty() {
            return None;
        }
        self.ensure_prefix();
        let n = self.rows.len();
        let after = self.prefix[1..=n].partition_point(|&bottom| bottom <= y);
        Some(after.min(n - 1))
    }

    /// Rows overlapping `[top, bottom]` in row y, as a half-open range.
    pub fn rows_between(&mut self, top: f32, bottom: f32) -> std::ops::Range<usize> {
        let (Some(first), Some(last)) = (self.row_at(top), self.row_at(bottom)) else {
            return 0..0;
        };
        first..last.max(first) + 1
    }

    /// Captures the reading position: the row at row y `top` plus up to three neighbours on
    /// each side, each with its own row y, nearest first.
    pub fn capture_anchor(&mut self, top: f32) -> Option<Anchor> {
        let row = self.row_at(top.max(0.0))?;
        let mut order = vec![row];
        for d in 1..=3 {
            if row + d < self.rows.len() {
                order.push(row + d);
            }
            if let Some(prev) = row.checked_sub(d) {
                order.push(prev);
            }
        }
        let entries = order
            .into_iter()
            .map(|r| (self.rows[r].key.clone(), self.y_of(r)))
            .collect();
        Some(Anchor { entries })
    }

    /// How far the anchored row moved since [`Self::capture_anchor`]: its row y now minus
    /// its row y then. A removed row is replaced by the nearest neighbour still present,
    /// compared with that neighbour's own old position. `None` when none survives.
    pub fn anchor_shift(&mut self, anchor: &Anchor) -> Option<f32> {
        anchor.entries.iter().find_map(|(key, old_y)| {
            let row = self.row_of_key(key)?;
            Some(self.y_of(row) - old_y)
        })
    }
}

/// Reading position: keys of the top visible row and its neighbours with their row y.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Anchor {
    pub entries: Vec<(String, f32)>,
}

impl Anchor {
    /// Key of the anchored row.
    pub fn key(&self) -> Option<&str> {
        self.entries.first().map(|(k, _)| k.as_str())
    }

    /// Moves every stored position by `dy` (after the scroll offset was corrected by it).
    pub fn shift(&mut self, dy: f32) {
        for (_, y) in &mut self.entries {
            *y += dy;
        }
    }
}

/// Detects an anchor that keeps being corrected back and forth.
///
/// A correction counts when it follows a re-measurement of rows already measured (not the
/// first measurement of rows scrolled into view, nor new data) and points the other way
/// from the previous one. More than [`MAX_ANCHOR_OSCILLATIONS`] such corrections in a row
/// trip the guard.
#[derive(Debug, Default, Clone)]
pub struct AnchorGuard {
    streak: u32,
    last_sign: f32,
    tripped: bool,
}

impl AnchorGuard {
    /// Feeds one displayed frame. Returns `true` on the frame the guard trips.
    pub fn observe(&mut self, correction: f32, remeasured: bool) -> bool {
        if self.tripped {
            return false;
        }
        if correction.abs() <= ANCHOR_EPSILON {
            self.streak = 0;
            self.last_sign = 0.0;
            return false;
        }
        let sign = correction.signum();
        if remeasured && (self.last_sign == 0.0 || sign != self.last_sign) {
            self.streak += 1;
        } else {
            self.streak = 0;
        }
        self.last_sign = sign;
        if self.streak > MAX_ANCHOR_OSCILLATIONS {
            self.tripped = true;
            return true;
        }
        false
    }

    pub fn tripped(&self) -> bool {
        self.tripped
    }
}

/// Merges the rows to draw: the band `[band.start, band.end)` plus pinned rows, sorted and
/// without duplicates. Rows at or past `len` are dropped.
pub fn draw_order(band: std::ops::Range<usize>, pinned: &[usize], len: usize) -> Vec<usize> {
    let mut out: Vec<usize> = band.filter(|&r| r < len).collect();
    out.extend(pinned.iter().copied().filter(|&r| r < len));
    out.sort_unstable();
    out.dedup();
    out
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
