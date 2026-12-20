//! Connection state shown to the user (E3, U2).
//!
//! The GUI's WebSocket supervisor records what it observes on a shared board; the GUI reads
//! the board every frame and draws a banner only for the account and sign-in generation it is
//! showing. Keeping the latest snapshot (instead of sending events) means nothing is lost while
//! the GUI is still applying an account switch. No egui types here.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::account_manager::AccountStamp;
use crate::socket::LinkStatus;

/// A disruption shorter than this never shows a banner (no flicker on quick reconnects).
pub const SHOW_AFTER: Duration = Duration::from_secs(3);
/// After this long without the socket, "reconnecting" becomes "interrupted".
pub const OFFLINE_AFTER: Duration = Duration::from_secs(10);

/// What the user is told about the real-time connection of one account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    Online,
    /// The socket is connecting or waiting to reconnect.
    Reconnecting,
    /// The socket has been unavailable for [`OFFLINE_AFTER`] or the server keeps refusing it.
    Offline,
    /// The server refused the session over the socket; the HTTP check is pending.
    CheckingSession,
    /// The session expiry was confirmed. The login screen explains it, not this banner.
    SessionExpired,
}

/// What the supervisor observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnEvent {
    /// A new value of the socket's [`LinkStatus`].
    Link(LinkStatus),
    /// The socket refused the session; it is being checked over HTTP.
    CheckingSession,
    /// HTTP did not confirm the refusal: the socket waits out a cooldown.
    Unavailable,
    /// HTTP confirmed the session expired.
    SessionExpired,
}

/// The latest observation of one account's connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub state: ConnectionState,
    /// Start of the current disruption; kept across reconnect attempts, cleared when online.
    pub outage_since: Option<Instant>,
    /// The transport backoff wait the socket is in (its unique `Reconnecting` wait id), if any.
    /// "Thử lại" may cut exactly that wait short and no other.
    pub retry_wait: Option<u64>,
}

impl Snapshot {
    fn online() -> Self {
        Self { state: ConnectionState::Online, outage_since: None, retry_wait: None }
    }
}

/// Fold one observation into the previous snapshot of the same account activation.
///
/// The disruption start survives every intermediate state; only `Online` clears it. A
/// confirmed `SessionExpired` stays until the socket is online again.
pub fn observe(prev: Option<&Snapshot>, ev: &ConnEvent, now: Instant) -> Snapshot {
    if matches!(ev, ConnEvent::Link(LinkStatus::Online)) {
        return Snapshot::online();
    }
    let since = prev.and_then(|p| p.outage_since).unwrap_or(now);
    if prev.is_some_and(|p| p.state == ConnectionState::SessionExpired) {
        return Snapshot { state: ConnectionState::SessionExpired, outage_since: Some(since), retry_wait: None };
    }
    let (state, retry_wait) = match ev {
        ConnEvent::Link(LinkStatus::Online) => (ConnectionState::Online, None),
        ConnEvent::Link(LinkStatus::Connecting) => (ConnectionState::Reconnecting, None),
        ConnEvent::Link(LinkStatus::Reconnecting { wait, .. }) => (ConnectionState::Reconnecting, Some(*wait)),
        ConnEvent::Link(LinkStatus::AuthRejected { .. }) | ConnEvent::CheckingSession => {
            (ConnectionState::CheckingSession, None)
        }
        ConnEvent::Unavailable => (ConnectionState::Offline, None),
        ConnEvent::SessionExpired => (ConnectionState::SessionExpired, None),
    };
    Snapshot { state, outage_since: Some(since), retry_wait }
}

/// The state as of `now`: a long reconnect counts as offline even without a new event.
pub fn effective_state(s: &Snapshot, now: Instant) -> ConnectionState {
    match (s.state, s.outage_since) {
        (ConnectionState::Reconnecting, Some(since))
            if now.saturating_duration_since(since) >= OFFLINE_AFTER =>
        {
            ConnectionState::Offline
        }
        (state, _) => state,
    }
}

/// How serious a banner is; the GUI maps it to palette colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Warning,
    Danger,
}

/// A banner to draw above the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Banner {
    pub text: &'static str,
    pub tone: Tone,
    /// Offer "Thử lại" (only while the socket waits in transport backoff).
    pub retry: bool,
}

pub const TEXT_RECONNECTING: &str = "Đang kết nối lại…";
pub const TEXT_OFFLINE: &str = "Kết nối thời gian thực bị gián đoạn. Tin nhắn có thể đến chậm.";
pub const TEXT_CHECKING: &str = "Đang kiểm tra phiên đăng nhập…";
pub const TEXT_RETRY: &str = "Thử lại";

/// The banner for `s` at `now`, or `None` while online, during the first [`SHOW_AFTER`] of a
/// disruption, or once the expiry is confirmed (the login screen takes over).
pub fn banner(s: &Snapshot, now: Instant) -> Option<Banner> {
    let since = s.outage_since?;
    if now.saturating_duration_since(since) < SHOW_AFTER {
        return None;
    }
    let retry = s.retry_wait.is_some();
    match effective_state(s, now) {
        ConnectionState::Online | ConnectionState::SessionExpired => None,
        ConnectionState::Reconnecting => Some(Banner { text: TEXT_RECONNECTING, tone: Tone::Warning, retry }),
        ConnectionState::Offline => Some(Banner { text: TEXT_OFFLINE, tone: Tone::Danger, retry }),
        ConnectionState::CheckingSession => Some(Banner { text: TEXT_CHECKING, tone: Tone::Warning, retry: false }),
    }
}

/// How long until the banner of `s` changes on its own (it appears at [`SHOW_AFTER`], and a
/// reconnect turns into "interrupted" at [`OFFLINE_AFTER`]), or `None` when only a new event
/// can change it. The GUI schedules its next repaint with this, so the banner keeps up even
/// when no event arrives (for example during an authentication cooldown).
pub fn next_change_in(s: &Snapshot, now: Instant) -> Option<Duration> {
    let since = s.outage_since?;
    let elapsed = now.saturating_duration_since(since);
    match s.state {
        ConnectionState::Online | ConnectionState::SessionExpired => None,
        _ if elapsed < SHOW_AFTER => Some(SHOW_AFTER - elapsed),
        ConnectionState::Reconnecting if elapsed < OFFLINE_AFTER => Some(OFFLINE_AFTER - elapsed),
        _ => None,
    }
}

/// A "Thử lại" press: which socket backoff wait it is about. The supervisor forwards it only
/// while that same account activation and sign-in generation are current, and the socket ends
/// only the wait whose unique id is `wait`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryTicket {
    pub origin: AccountStamp,
    pub generation: u64,
    pub wait: u64,
}

/// What the GUI draws this frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BannerView {
    pub banner: Option<Banner>,
    /// Repaint after this long even without input: the banner changes on its own then.
    pub repaint_after: Option<Duration>,
    /// Sent with a "Thử lại" press; `None` when the banner offers no retry.
    pub retry: Option<RetryTicket>,
}

/// Latest snapshot per account activation and sign-in generation.
#[derive(Default)]
pub struct ConnectionBoard {
    slot: Mutex<Slot>,
}

#[derive(Default)]
struct Slot {
    entry: Option<Entry>,
    /// Source of rejection tokens; never reused.
    rejections: u64,
}

#[derive(Clone)]
struct Entry {
    origin: AccountStamp,
    generation: u64,
    snapshot: Snapshot,
    /// Token of the socket refusal awaiting its HTTP verdict, while in `CheckingSession`.
    rejection: Option<u64>,
}

impl ConnectionBoard {
    pub const fn new() -> Self {
        Self { slot: Mutex::new(Slot { entry: None, rejections: 0 }) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Record `ev` for `origin` in sign-in `generation`. Another activation or generation
    /// starts from a fresh state: nothing (outage start, expiry, pending refusal) carries over.
    pub fn record(&self, origin: &AccountStamp, generation: u64, ev: &ConnEvent, now: Instant) -> Snapshot {
        let mut g = self.lock();
        let prev = g
            .entry
            .as_ref()
            .filter(|e| e.origin == *origin && e.generation == generation)
            .cloned();
        let snapshot = observe(prev.as_ref().map(|e| &e.snapshot), ev, now);
        let rejection = if snapshot.state == ConnectionState::CheckingSession {
            match prev.and_then(|e| e.rejection) {
                Some(token) => Some(token),
                None => {
                    g.rejections = g.rejections.wrapping_add(1);
                    Some(g.rejections)
                }
            }
        } else {
            None
        };
        g.entry = Some(Entry { origin: origin.clone(), generation, snapshot: snapshot.clone(), rejection });
        snapshot
    }

    /// The token of the refusal of `origin`/`generation` still awaiting its HTTP verdict.
    pub fn pending_rejection(&self, origin: &AccountStamp, generation: u64) -> Option<u64> {
        self.lock()
            .entry
            .as_ref()
            .filter(|e| e.origin == *origin && e.generation == generation)
            .and_then(|e| e.rejection)
    }

    /// Apply the HTTP verdict `ev` on refusal `rejection`, only while that refusal is still the
    /// board's latest observation: a verdict arriving after a recovery, a newer refusal, a
    /// replacement link, a switch or a sign-out changes nothing. Returns the new snapshot when
    /// applied.
    pub fn resolve_rejection(
        &self,
        origin: &AccountStamp,
        generation: u64,
        rejection: u64,
        ev: &ConnEvent,
        now: Instant,
    ) -> Option<Snapshot> {
        let mut g = self.lock();
        let entry = g.entry.as_mut().filter(|e| {
            e.origin == *origin && e.generation == generation && e.rejection == Some(rejection)
        })?;
        let snapshot = observe(Some(&entry.snapshot), ev, now);
        entry.snapshot = snapshot.clone();
        entry.rejection = None;
        Some(snapshot)
    }

    /// Forget everything (signed out).
    pub fn clear(&self) {
        self.lock().entry = None;
    }

    /// The snapshot recorded for the account the GUI shows, if it is that activation and the
    /// live sign-in `generation`.
    pub fn get(&self, gui_uin: &str, gui_epoch: u64, generation: u64) -> Option<Snapshot> {
        let g = self.lock();
        g.entry
            .as_ref()
            .filter(|e| {
                e.generation == generation && crate::account_bind::result_applies(&e.origin, gui_uin, gui_epoch)
            })
            .map(|e| e.snapshot.clone())
    }

    /// What the GUI showing `gui_uin`/`gui_epoch` in the live sign-in `generation` draws at
    /// `now`.
    pub fn view_at(&self, gui_uin: &str, gui_epoch: u64, generation: u64, now: Instant) -> BannerView {
        let Some(s) = self.get(gui_uin, gui_epoch, generation) else {
            return BannerView::default();
        };
        let banner = banner(&s, now);
        let retry = banner
            .as_ref()
            .filter(|b| b.retry)
            .and(s.retry_wait)
            .map(|wait| RetryTicket {
                origin: AccountStamp::new(gui_uin.to_owned(), gui_epoch),
                generation,
                wait,
            });
        BannerView { banner, repaint_after: next_change_in(&s, now), retry }
    }

    /// [`view_at`](Self::view_at) as of now (keeps clock reads out of GUI code).
    pub fn view(&self, gui_uin: &str, gui_epoch: u64, generation: u64) -> BannerView {
        self.view_at(gui_uin, gui_epoch, generation, Instant::now())
    }

    /// [`record`](Self::record) at the current time.
    pub fn record_now(&self, origin: &AccountStamp, generation: u64, ev: &ConnEvent) -> Snapshot {
        self.record(origin, generation, ev, Instant::now())
    }

    /// [`resolve_rejection`](Self::resolve_rejection) at the current time.
    pub fn resolve_rejection_now(
        &self,
        origin: &AccountStamp,
        generation: u64,
        rejection: u64,
        ev: &ConnEvent,
    ) -> Option<Snapshot> {
        self.resolve_rejection(origin, generation, rejection, ev, Instant::now())
    }
}

/// The socket a retry press would act on, as the supervisor sees it when the press arrives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningLink<'a> {
    pub stamp: &'a AccountStamp,
    pub generation: u64,
    pub status: &'a LinkStatus,
}

/// Whether a "Thử lại" press may cut the running socket's backoff short: the press belongs to
/// the active activation, no switch is in flight, the running socket serves that activation in
/// the live sign-in generation, and it is still waiting out the very backoff the press was
/// about (never an authentication stop, a later backoff or a handshake in progress). The
/// socket checks the wait id again when it consumes the request (see
/// [`crate::socket::ReconnectSignal`]), so a wait that ends after this check is never confused
/// with the next one.
pub fn retry_applies(
    ticket: &RetryTicket,
    active: &AccountStamp,
    switch_in_flight: bool,
    live_generation: u64,
    link: &RunningLink<'_>,
) -> bool {
    !switch_in_flight
        && ticket.origin.matches(&active.uin, active.epoch)
        && ticket.origin == *link.stamp
        && ticket.generation == link.generation
        && link.generation == live_generation
        && matches!(link.status, LinkStatus::Reconnecting { wait, .. } if *wait == ticket.wait)
}

static BOARD: ConnectionBoard = ConnectionBoard::new();

/// The board shared by the worker's supervisor and the GUI.
pub fn board() -> &'static ConnectionBoard {
    &BOARD
}
