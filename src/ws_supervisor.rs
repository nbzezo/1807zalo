//! Decisions of the GUI's `zpw_ws` supervisor (E2), kept pure so they can be tested.
//!
//! The supervisor runs one socket per *link identity*: the signed-in account, its activation
//! epoch, the poll generation (replaced by every sign-in, switch, sign-out and expiry), a
//! fingerprint of its `zpw_sek` and a fingerprint of the proxy applied to the session (a
//! changed proxy replaces the running socket, so it never stays on the old route). When the
//! server refuses a session over the socket, the supervisor confirms over HTTP in a separate task and, meanwhile, holds off
//! reconnecting that same identity for a growing cooldown. Any other identity starts at once.

use std::hash::{Hash, Hasher};
use std::time::Duration;

use crate::account_manager::AccountStamp;
use crate::session::SessionStatus;

/// First cooldown after the socket refused a session that HTTP did not confirm expired.
pub const REJECTION_COOLDOWN: Duration = Duration::from_secs(30);
/// Upper bound of the doubling cooldown.
pub const MAX_REJECTION_COOLDOWN: Duration = Duration::from_secs(300);

/// Who a socket was started for. `Debug` prints no credential material.
#[derive(Clone, PartialEq, Eq)]
pub struct LinkIdentity {
    pub uin: String,
    pub epoch: u64,
    pub generation: u64,
    sek_fingerprint: u64,
    proxy_fingerprint: u64,
}

impl LinkIdentity {
    /// The fingerprint only detects a changed cookie; it is never logged or persisted.
    pub fn new(uin: impl Into<String>, epoch: u64, generation: u64, zpw_sek: &str) -> Self {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        zpw_sek.hash(&mut h);
        Self { uin: uin.into(), epoch, generation, sek_fingerprint: h.finish(), proxy_fingerprint: 0 }
    }

    /// The same identity bound to the proxy setting applied to the session (`None` or empty
    /// means direct). Two identities differing only in their proxy are different links.
    pub fn with_proxy(mut self, proxy_url: Option<&str>) -> Self {
        self.proxy_fingerprint = proxy_fingerprint(proxy_url);
        self
    }

    pub fn stamp(&self) -> AccountStamp {
        AccountStamp::new(self.uin.clone(), self.epoch)
    }
}

impl std::fmt::Debug for LinkIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkIdentity")
            .field("uin_len", &self.uin.len())
            .field("epoch", &self.epoch)
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

/// Fingerprint of an applied proxy setting; `0` for a direct route. Only detects a change; it
/// is never logged or persisted.
fn proxy_fingerprint(proxy_url: Option<&str>) -> u64 {
    let Some(proxy) = proxy_url.map(str::trim).filter(|p| !p.is_empty()) else {
        return 0;
    };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    proxy.hash(&mut h);
    h.finish().max(1)
}

/// The identity the GUI socket should serve, or `None` when no socket may run: signed out,
/// no cookie, or the session belongs to another account than the active one (e.g. the
/// add-account screen cleared the active account while the old session is still loaded).
pub fn wanted_identity(
    session_uin: Option<&str>,
    zpw_sek: &str,
    active: &AccountStamp,
    generation: u64,
) -> Option<LinkIdentity> {
    let uin = session_uin.filter(|u| !u.is_empty())?;
    if zpw_sek.is_empty() || active.uin != uin {
        return None;
    }
    Some(LinkIdentity::new(uin, active.epoch, generation, zpw_sek))
}

/// Reconnects of one identity are held off until `until`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cooldown {
    pub identity: LinkIdentity,
    pub until: tokio::time::Instant,
    pub strikes: u32,
}

/// Doubling cooldown for the `strikes`-th consecutive refusal (1-based), capped.
pub fn cooldown_after(strikes: u32) -> Duration {
    let shift = strikes.saturating_sub(1).min(16);
    REJECTION_COOLDOWN
        .saturating_mul(1u32 << shift)
        .min(MAX_REJECTION_COOLDOWN)
}

/// Record one more refusal of `identity` at `now`; strikes only accumulate for the same
/// identity.
pub fn next_cooldown(
    previous: Option<&Cooldown>,
    identity: &LinkIdentity,
    now: tokio::time::Instant,
) -> Cooldown {
    let strikes = previous
        .filter(|c| c.identity == *identity)
        .map_or(0, |c| c.strikes)
        .saturating_add(1);
    Cooldown { identity: identity.clone(), until: now + cooldown_after(strikes), strikes }
}

/// Whether to start a socket for `wanted` now.
///
/// `running` is the identity of the socket still running, if any. A socket for another
/// identity (account, activation, generation or cookie) is replaced at once; only the exact
/// identity under cooldown waits.
pub fn should_spawn(
    running: Option<&LinkIdentity>,
    wanted: &LinkIdentity,
    cooldown: Option<&Cooldown>,
    now: tokio::time::Instant,
) -> bool {
    if running.is_some_and(|r| r == wanted) {
        return false;
    }
    !cooldown.is_some_and(|c| c.identity == *wanted && now < c.until)
}

/// What to do with the HTTP verdict on a session the socket refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectionAction {
    /// The account, its credentials or its generation changed meanwhile: ignore the verdict.
    Discard,
    /// An account switch is still being applied by the GUI: decide again once it settles, so
    /// an expiry never overtakes the GUI's `AccountSwitched`.
    Defer,
    /// Confirmed: sign out through the generation-checked expiry path.
    Expire,
    /// Not confirmed (`Valid` or `Unreachable`): keep the credentials, retry after cooldown.
    Cooldown,
}

pub fn rejection_action(
    verdict: SessionStatus,
    still_current: bool,
    switch_in_flight: bool,
) -> RejectionAction {
    if !still_current {
        return RejectionAction::Discard;
    }
    if switch_in_flight {
        return RejectionAction::Defer;
    }
    match verdict {
        SessionStatus::Expired => RejectionAction::Expire,
        SessionStatus::Valid | SessionStatus::Unreachable => RejectionAction::Cooldown,
    }
}
