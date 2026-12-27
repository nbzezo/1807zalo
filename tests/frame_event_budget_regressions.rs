//! P5: the UI thread drains its event queue within a per-frame budget, and reads the saved-account list
//! from a cache refreshed off the UI thread instead of decrypting every session file per frame.

use std::time::{Duration, Instant};

use zalo_rust::event_budget::{EventBudget, EVENT_BUDGET};
use zalo_rust::saved_accounts_cache::{SavedAccountsCache, REFRESH_EVERY};

#[test]
fn budget_always_lets_the_first_event_through() {
    let t0 = Instant::now();
    let budget = EventBudget::new(t0, EVENT_BUDGET);
    assert!(!budget.exhausted(t0 + Duration::from_secs(1), 0));
}

#[test]
fn budget_stops_after_the_deadline_once_something_was_handled() {
    let t0 = Instant::now();
    let budget = EventBudget::new(t0, Duration::from_millis(8));
    assert!(!budget.exhausted(t0 + Duration::from_millis(7), 5));
    assert!(budget.exhausted(t0 + Duration::from_millis(8), 1));
    assert!(budget.exhausted(t0 + Duration::from_millis(30), 40));
}

#[test]
fn default_budget_is_half_a_60hz_frame() {
    assert_eq!(EVENT_BUDGET, Duration::from_millis(8));
}

#[test]
fn cache_requests_one_load_and_serves_it() {
    let t0 = Instant::now();
    let mut cache: SavedAccountsCache<&str> = SavedAccountsCache::default();
    assert!(!cache.loaded());
    let ticket = cache.request("", t0).expect("first frame asks for a load");
    // A load in flight is not requested again by the next frames.
    assert!(cache.request("", t0 + Duration::from_millis(16)).is_none());
    assert!(cache.install(ticket, vec!["a", "b"], t0 + Duration::from_millis(20)));
    assert!(cache.loaded());
    assert_eq!(cache.list(), &["a", "b"]);
    assert!(cache.request("", t0 + Duration::from_millis(40)).is_none());
}

#[test]
fn cache_refreshes_after_the_interval() {
    let t0 = Instant::now();
    let mut cache: SavedAccountsCache<u8> = SavedAccountsCache::default();
    let ticket = cache.request("1", t0).unwrap();
    assert!(cache.install(ticket, vec![1], t0));
    assert!(cache.request("1", t0 + REFRESH_EVERY - Duration::from_millis(1)).is_none());
    let again = cache.request("1", t0 + REFRESH_EVERY).expect("stale list is reloaded");
    // The old list stays on screen while the refresh runs.
    assert_eq!(cache.list(), &[1]);
    assert!(cache.install(again, vec![1, 2], t0 + REFRESH_EVERY));
    assert_eq!(cache.list(), &[1, 2]);
}

#[test]
fn cache_drops_a_load_overtaken_by_an_invalidation() {
    let t0 = Instant::now();
    let mut cache: SavedAccountsCache<u8> = SavedAccountsCache::default();
    let old = cache.request("1", t0).unwrap();
    cache.invalidate();
    let new = cache.request("1", t0).expect("invalidation asks for a fresh load at once");
    assert!(!cache.install(old, vec![9], t0), "a load started before the change is stale");
    assert!(!cache.loaded());
    assert!(cache.install(new, vec![1], t0));
    assert_eq!(cache.list(), &[1]);
    // The ticket cannot be used twice.
    assert!(!cache.install(new, vec![7], t0));
    assert_eq!(cache.list(), &[1]);
}

#[test]
fn cache_reloads_when_the_current_account_changes() {
    let t0 = Instant::now();
    let mut cache: SavedAccountsCache<u8> = SavedAccountsCache::default();
    let a = cache.request("1", t0).unwrap();
    assert!(cache.install(a, vec![1], t0));
    let b = cache.request("2", t0).expect("is_current depends on the shown account");
    assert!(cache.install(b, vec![2], t0));
    assert_eq!(cache.list(), &[2]);
}

#[test]
fn cache_retries_after_a_lost_load() {
    let t0 = Instant::now();
    let mut cache: SavedAccountsCache<u8> = SavedAccountsCache::default();
    let _lost = cache.request("", t0).unwrap();
    // A load whose result never comes back (thread died) does not block reloads forever.
    assert!(cache.request("", t0 + REFRESH_EVERY).is_some());
}
