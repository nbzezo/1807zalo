//! Motion of the chat list: when a row, the typing bubble or the list itself moves, and by how
//! much at a given time. Pure logic; the chat view applies it.
//!
//! Only messages the app announces ([`AppearTracker::announce`]) are animated: a message just
//! sent here, or one that arrived live. Opening a chat, older history, a sync and the server's
//! answer to a send never announce anything, so they never move.
//!
//! The list ([`Follow`]), the typing bubble ([`TypingTail`]) and the incoming fade share one
//! duration and one easing curve. A message that takes the place of the typing bubble then moves
//! the list one way only.
//!
//! Times are seconds on a clock of the caller.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long the list takes to follow new content, and the typing bubble to open or close.
pub const FOLLOW_SECS: f32 = 0.26;
/// How long a message sent here takes to rise into place.
pub const SENT_SECS: f32 = 0.32;
/// How far a message sent here travels, in points.
pub const SENT_RISE: f32 = 56.0;
/// Height of the typing bubble with the gaps around it.
pub const TYPING_ROW_H: f32 = 44.0;
/// Time one typing dot takes to hop up and come back down.
pub const DOT_PERIOD_SECS: f64 = 1.2;
/// How high a typing dot hops, in points.
pub const DOT_HOP: f32 = 5.0;
/// Redraws per second while the typing dots hop.
pub const DOT_FPS: f32 = 30.0;
/// How long "Đã xem" takes to light up when the other side reads the message.
pub const READ_SECS: f32 = 0.6;
/// How long the jump-to-latest button takes to appear or go away.
pub const JUMP_BUTTON_SECS: f32 = 0.2;
/// The highlight of a message jumped to appears and goes away over these times.
pub const HIGHLIGHT_IN_SECS: f32 = 0.2;
pub const HIGHLIGHT_OUT_SECS: f32 = 0.9;
/// The context menu slides down into place over this time, from this far above.
pub const MENU_SECS: f32 = 0.16;
pub const MENU_SLIDE: f32 = 6.0;
/// Each reaction of the menu rises into place over this time, this long after the previous one.
pub const REACTION_SECS: f32 = 0.14;
pub const REACTION_DELAY_SECS: f32 = 0.035;
pub const REACTION_RISE: f32 = 8.0;
/// The knob of a switch crosses its track over this time.
pub const KNOB_SECS: f32 = 0.22;
/// The mark of the chosen tab or segment slides to the next one over this time.
pub const TAB_SECS: f32 = 0.32;
/// The fill of the open conversation moves to another row over this time.
pub const ROW_FILL_SECS: f32 = 0.2;
/// A reaction just given swells to this many times its size and back over this time.
pub const POP_SECS: f32 = 0.3;
pub const POP_SIZE: f32 = 1.25;
/// The quick switcher appears over this time, from this share of its size.
pub const SWITCHER_SECS: f32 = 0.2;
pub const SWITCHER_FROM: f32 = 0.96;
/// More messages than this announced at once are a catch-up, not a conversation.
pub const MAX_LIVE_BATCH: usize = 4;
/// An announcement not drawn within this time is dropped (hidden window, other page).
const ANNOUNCE_TTL: Duration = Duration::from_millis(500);

pub fn ease_out_cubic(p: f32) -> f32 {
    1.0 - (1.0 - p.clamp(0.0, 1.0)).powi(3)
}

pub fn ease_out_quart(p: f32) -> f32 {
    1.0 - (1.0 - p.clamp(0.0, 1.0)).powi(4)
}

/// Goes about a tenth past the end before it settles there.
pub fn ease_out_back(p: f32) -> f32 {
    const PULL: f32 = 1.7;
    let left = p.clamp(0.0, 1.0) - 1.0;
    1.0 + left * left * ((PULL + 1.0) * left + PULL)
}

/// Progress `0.0..=1.0` of a motion of `secs` seconds; `1.0` when it has no duration.
pub fn progress(started: f64, now: f64, secs: f32) -> f32 {
    if !secs.is_finite() || secs <= 0.0 {
        return 1.0;
    }
    (((now - started) / f64::from(secs)) as f32).clamp(0.0, 1.0)
}

/// Strength `0.0..=1.0` of the highlight of a message jumped to, `left` seconds before it ends
/// out of `total`. A fade of zero seconds is skipped.
pub fn highlight_strength(left: f32, total: f32, fade_in: f32, fade_out: f32) -> f32 {
    let share = |secs: f32, of: f32| if of > 0.0 { (secs / of).clamp(0.0, 1.0) } else { 1.0 };
    if left <= 0.0 {
        return 0.0;
    }
    share(total - left, fade_in).min(share(left, fade_out))
}

/// Offset of the context menu from its place, `age` seconds after it opened. `scale` stretches
/// the times to the user's animation speed; zero turns the motion off.
pub fn menu_slide(age: f64, scale: f32) -> f32 {
    -MENU_SLIDE * (1.0 - ease_out_cubic(progress(0.0, age, MENU_SECS * scale)))
}

/// Opacity and offset of the menu's reaction number `index`, see [`menu_slide`].
pub fn reaction_motion(index: usize, age: f64, scale: f32) -> RowMotion {
    let start = f64::from(REACTION_DELAY_SECS * scale) * index as f64;
    let shown = ease_out_cubic(progress(start, age, REACTION_SECS * scale));
    RowMotion { opacity: shown, rise: REACTION_RISE * (1.0 - shown) }
}

/// The menu and its `reactions` still move `age` seconds after it opened.
pub fn menu_moving(reactions: usize, age: f64, scale: f32) -> bool {
    let last = REACTION_DELAY_SECS * reactions.saturating_sub(1) as f32 + REACTION_SECS;
    age < f64::from(last.max(MENU_SECS) * scale)
}

/// The user's animation settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    enabled: bool,
    speed: f32,
}

impl Motion {
    pub fn new(enabled: bool, speed: f32) -> Self {
        let speed = if speed.is_finite() { speed.clamp(0.5, 2.0) } else { 1.0 };
        Self { enabled, speed }
    }

    pub fn enabled(self) -> bool {
        self.enabled
    }

    /// `base` seconds at the chosen speed, or zero when animations are off.
    pub fn secs(self, base: f32) -> f32 {
        if self.enabled {
            base / self.speed
        } else {
            0.0
        }
    }
}

/// A number on its way to another one, such as the place of a knob.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Travel {
    from: f32,
    to: f32,
    since: Option<Instant>,
}

impl Travel {
    pub fn resting(at: f32) -> Self {
        Self { from: at, to: at, since: None }
    }

    /// The number at `now` on its way to `to`, and whether it still moves. A new `to` starts from
    /// where the number is. `secs` is the time of the whole way; zero arrives at once.
    pub fn toward(&mut self, to: f32, now: Instant, secs: f32, ease: fn(f32) -> f32) -> (f32, bool) {
        let at = self.at(now, secs, ease);
        if to != self.to {
            *self = Self { from: at, to, since: Some(now) };
        }
        let at = self.at(now, secs, ease);
        if self.done(now, secs) {
            *self = Self::resting(to);
        }
        (at, self.since.is_some())
    }

    fn at(&self, now: Instant, secs: f32, ease: fn(f32) -> f32) -> f32 {
        match self.since {
            Some(since) if !self.done(now, secs) => {
                let p = now.saturating_duration_since(since).as_secs_f32() / secs;
                self.from + (self.to - self.from) * ease(p)
            }
            _ => self.to,
        }
    }

    fn done(&self, now: Instant, secs: f32) -> bool {
        self.since.is_none_or(|since| now.saturating_duration_since(since).as_secs_f32() >= secs)
    }
}

/// How much of place `index` a mark at `place` covers when it slides from one place to another.
pub fn covered(index: usize, place: f32) -> f32 {
    (1.0 - (place - index as f32).abs()).clamp(0.0, 1.0)
}

/// The fill of the open conversation, which moves to the row of the next one.
#[derive(Debug, Default)]
pub struct RowFill {
    open: Option<String>,
    from: f32,
    since: Option<Instant>,
}

impl RowFill {
    /// Where the fill is, or `None` while it rests on the row of `open`. `top` tells where the row
    /// of a conversation starts, `None` out of sight: the fill moves only between two rows in
    /// sight.
    pub fn follow(
        &mut self,
        open: Option<&str>,
        top: impl Fn(&str) -> Option<f32>,
        now: Instant,
        secs: f32,
    ) -> Option<f32> {
        if self.open.as_deref() == open && self.since.is_none() {
            return None;
        }
        let to = open.and_then(&top);
        if self.open.as_deref() != open {
            let left = self.open.as_deref().and_then(&top);
            let from = self.place(left, now, secs).or(left);
            self.since = to.and(from).map(|_| now);
            self.from = from.unwrap_or_default();
            self.open = open.map(str::to_owned);
        }
        let place = self.place(to, now, secs);
        if place.is_none() {
            self.since = None;
        }
        place
    }

    fn place(&self, to: Option<f32>, now: Instant, secs: f32) -> Option<f32> {
        let age = now.saturating_duration_since(self.since?).as_secs_f64();
        let part = progress(0.0, age, secs);
        to.filter(|_| part < 1.0).map(|to| self.from + (to - self.from) * ease_out_quart(part))
    }
}

/// Size of a reaction `p` of the way through its pop.
pub fn pop_size(p: f32) -> f32 {
    let swell = (std::f32::consts::PI * ease_out_cubic(p)).sin().max(0.0);
    1.0 + (POP_SIZE - 1.0) * swell
}

/// Reactions just given to messages of the open conversation.
#[derive(Debug, Default)]
pub struct ReactionPops {
    /// Row key of the message, the emoji and when it started.
    started: Vec<(String, String, f64)>,
}

impl ReactionPops {
    pub fn start(&mut self, key: &str, emoji: &str, time: f64) {
        self.started.retain(|(row, shown, _)| row != key || shown != emoji);
        self.started.push((key.to_owned(), emoji.to_owned(), time));
    }

    /// Forget the finished ones. Returns whether any still moves.
    pub fn moving(&mut self, time: f64, motion: Motion) -> bool {
        self.started.retain(|(.., since)| progress(*since, time, motion.secs(POP_SECS)) < 1.0);
        !self.started.is_empty()
    }

    /// Emoji on the message `key` that swell now, with their sizes.
    pub fn of(&self, key: &str, time: f64, motion: Motion) -> Vec<(String, f32)> {
        let here = self.started.iter().filter(|(row, ..)| row == key);
        here.map(|(_, emoji, since)| (emoji.clone(), pop_size(progress(*since, time, motion.secs(POP_SECS))))).collect()
    }
}

/// How a new message enters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Appear {
    /// Sent from this window: rises from the composer.
    Sent,
    /// Arrived live, from the peer or from another device of the account: fades in.
    Received,
}

#[derive(Debug, Clone, Copy)]
struct Entrance {
    kind: Appear,
    announced: Instant,
    started: Option<f64>,
}

/// Look of an entering row in one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowMotion {
    pub opacity: f32,
    /// Distance below the row's place, in points.
    pub rise: f32,
}

/// Which announced messages started moving in this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Started {
    pub sent: bool,
    pub received: bool,
}

impl Started {
    pub fn any(self) -> bool {
        self.sent || self.received
    }
}

/// Messages entering the open conversation, by [`crate::row_layout::stable_row_key`].
#[derive(Debug, Default)]
pub struct AppearTracker {
    entries: HashMap<String, Entrance>,
}

impl AppearTracker {
    /// `key` was just sent here or arrived live, and the list does not show it yet.
    pub fn announce(&mut self, key: &str, kind: Appear) {
        self.announce_at(key, kind, Instant::now());
    }

    pub fn announce_at(&mut self, key: &str, kind: Appear, now: Instant) {
        if key.is_empty() {
            return;
        }
        self.entries
            .retain(|_, e| e.started.is_some() || now.saturating_duration_since(e.announced) <= ANNOUNCE_TTL);
        self.entries.entry(key.to_owned()).or_insert(Entrance {
            kind,
            announced: now,
            started: None,
        });
    }

    /// Starts what was announced since the last frame and forgets what has finished.
    pub fn begin_frame(&mut self, time: f64, motion: Motion) -> Started {
        self.begin_frame_at(time, motion, Instant::now())
    }

    pub fn begin_frame_at(&mut self, time: f64, motion: Motion, now: Instant) -> Started {
        if self.entries.is_empty() {
            return Started::default();
        }
        if !motion.enabled() {
            self.entries.clear();
            return Started::default();
        }
        self.entries.retain(|_, e| match e.started {
            Some(started) => progress(started, time, duration(e.kind, motion)) < 1.0,
            None => now.saturating_duration_since(e.announced) <= ANNOUNCE_TTL,
        });
        let arrived = self
            .entries
            .values()
            .filter(|e| e.started.is_none() && e.kind == Appear::Received)
            .count();
        if arrived > MAX_LIVE_BATCH {
            self.entries.retain(|_, e| e.started.is_some() || e.kind == Appear::Sent);
        }
        let mut out = Started::default();
        for entry in self.entries.values_mut().filter(|e| e.started.is_none()) {
            entry.started = Some(time);
            match entry.kind {
                Appear::Sent => out.sent = true,
                Appear::Received => out.received = true,
            }
        }
        out
    }

    /// Look of row `key`, or `None` when it is not entering. `covered` is the distance the whole
    /// list already travels for it, which the row does not repeat.
    pub fn row(&self, key: &str, time: f64, motion: Motion, covered: f32) -> Option<RowMotion> {
        let entry = self.entries.get(key)?;
        let p = progress(entry.started?, time, duration(entry.kind, motion));
        if p >= 1.0 {
            return None;
        }
        Some(match entry.kind {
            Appear::Sent => RowMotion {
                opacity: 0.5 + 0.5 * ease_out_cubic(p / 0.4),
                rise: (SENT_RISE - covered.max(0.0)).max(0.0) * (1.0 - ease_out_quart(p)),
            },
            Appear::Received => RowMotion {
                opacity: ease_out_cubic(p),
                rise: 0.0,
            },
        })
    }

    /// A row is still entering, so the next frame must be drawn.
    pub fn active(&self) -> bool {
        !self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// `message` is not among `shown` yet, by server id or by client id.
pub fn is_new(shown: &[crate::chat::ChatMessage], message: &crate::chat::ChatMessage) -> bool {
    let client_id = message.client_message_id.trim();
    !shown.iter().rev().any(|m| {
        (!message.id.is_empty() && m.id == message.id)
            || (!client_id.is_empty() && m.client_message_id.trim() == client_id)
    })
}

fn duration(kind: Appear, motion: Motion) -> f32 {
    motion.secs(match kind {
        Appear::Sent => SENT_SECS,
        Appear::Received => FOLLOW_SECS,
    })
}

/// The list scrolling to its new end instead of jumping there.
///
/// The distance to cover is fixed in the frame it starts, once the new row has been measured;
/// later changes of the content height keep the remaining distance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Follow {
    started: f64,
    secs: f32,
    from: f32,
    gap: f32,
}

impl Follow {
    /// Starts at scroll offset `from`.
    pub fn start(from: f32, now: f64, secs: f32) -> Self {
        Self { started: now, secs, from, gap: 0.0 }
    }

    /// Offset to show at `now` when the end of the list is at offset `end`. At most `limit`
    /// points are travelled; anything further is skipped.
    pub fn offset(&mut self, end: f32, now: f64, limit: f32) -> f32 {
        if now <= self.started {
            self.gap = (end - self.from).min(limit).max(0.0);
        }
        let p = progress(self.started, now, self.secs);
        (end - self.gap * (1.0 - ease_out_cubic(p))).max(0.0)
    }

    /// Distance the list travels in total.
    pub fn gap(&self) -> f32 {
        self.gap
    }

    pub fn done(&self, now: f64) -> bool {
        progress(self.started, now, self.secs) >= 1.0
    }
}

/// Who the typing bubble shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypingPeer {
    pub uid: String,
    pub name: Option<String>,
}

/// The typing bubble below the newest message. It opens and closes gradually, so the messages
/// above it slide instead of jumping.
#[derive(Debug, Default, Clone)]
pub struct TypingTail {
    /// Kept while the bubble closes.
    peer: Option<TypingPeer>,
    open: bool,
    /// The peer's message took the bubble's place: only the gap closes.
    replaced: bool,
    from: f32,
    height: f32,
    started: f64,
}

impl TypingTail {
    /// `peer` is who types now; `replaced` says a message arrived in this frame.
    pub fn update(&mut self, peer: Option<TypingPeer>, replaced: bool, time: f64, motion: Motion) {
        let open = peer.is_some();
        if open != self.open {
            self.open = open;
            self.from = self.height;
            self.started = time;
            self.replaced = replaced && !open;
        }
        if open {
            self.peer = peer;
        }
        let to = if self.open { TYPING_ROW_H } else { 0.0 };
        let p = ease_out_cubic(progress(self.started, time, motion.secs(FOLLOW_SECS)));
        self.height = self.from + (to - self.from) * p;
        if !self.open && self.height <= 0.0 {
            self.peer = None;
        }
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    /// Who to draw, and how opaque.
    pub fn shown(&self) -> Option<(&TypingPeer, f32)> {
        let peer = self.peer.as_ref()?;
        let opacity = self.height / TYPING_ROW_H;
        (!self.replaced && opacity > 0.0).then_some((peer, opacity))
    }

    /// The bubble is opening or closing.
    pub fn moving(&self) -> bool {
        let to = if self.open { TYPING_ROW_H } else { 0.0 };
        self.height != to
    }
}

/// Size of a hopping dot next to words, and the space between two dots.
pub const DOTS: (f32, f32) = (5.0, 3.0);
/// The same on the badge of an avatar.
pub const BADGE_DOTS: (f32, f32) = (4.0, 3.0);
/// Space between the words and their dots in a list or header line.
pub const DOTS_AFTER_WORDS: f32 = 7.0;
/// Badge with the dots at the bottom right of an avatar: its size, and how far it reaches out.
pub const TYPING_BADGE: (f32, f32) = (22.0, 16.0);
pub const TYPING_BADGE_OUT: (f32, f32) = (3.0, 1.0);
/// Ring around the badge in the color of the row.
pub const TYPING_BADGE_RING: f32 = 2.0;

/// Width of three dots of a size and space.
pub fn dots_width((dot, gap): (f32, f32)) -> f32 {
    3.0 * dot + 2.0 * gap
}

/// Words that say who types. The person of a private chat is named by its header already.
pub fn typing_words(who: &str, is_group: bool) -> String {
    if is_group { format!("{who} đang soạn tin") } else { "Đang soạn tin".to_owned() }
}

/// How far typing dot `index` (0, 1 or 2) is into its hop at `time`: 0 at rest, 1 at the top.
/// The dots rest when animations are off.
pub fn dot_lift(index: usize, time: f64, motion: Motion) -> f32 {
    if !motion.enabled() {
        return 0.0;
    }
    let phase = (time / DOT_PERIOD_SECS - index as f64 / 3.0).rem_euclid(1.0) as f32;
    1.0 - (phase * 2.0 - 1.0).abs()
}

/// Vertical offset of a dot from the middle of the bubble, up being negative. The hop swings
/// around the middle; dots that rest because animations are off sit on it.
pub fn dot_offset(lift: f32, motion: Motion) -> f32 {
    if motion.enabled() { DOT_HOP * (0.4 - lift) } else { 0.0 }
}
