//! P5: the UI thread drains its event queue within a per-frame budget, folds consecutive live
//! thread batches into one pass without dropping any item, and reads the saved-account list
//! from a cache refreshed off the UI thread instead of decrypting every session file per frame.

use std::time::{Duration, Instant};

use zalo_rust::event_budget::{coalesce_following, EventBudget, EVENT_BUDGET, MAX_COALESCED};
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

#[derive(Debug, PartialEq)]
enum Ev {
    Live(&'static str, Vec<u32>),
    Other(u32),
}

fn merge_live(into: &mut Ev, next: Ev) -> Option<Ev> {
    match (into, next) {
        (Ev::Live(a, items), Ev::Live(b, more)) if *a == b => {
            items.extend(more);
            None
        }
        (_, next) => Some(next),
    }
}

#[test]
fn consecutive_batches_fold_in_order_and_keep_every_item() {
    let mut queue = vec![Ev::Live("A", vec![2]), Ev::Live("A", vec![3, 4]), Ev::Other(9), Ev::Live("A", vec![5])]
        .into_iter();
    let mut first = Ev::Live("A", vec![1]);
    let (folded, stopped) = coalesce_following(&mut first, || queue.next(), merge_live, MAX_COALESCED);
    assert_eq!(folded, 2);
    assert_eq!(first, Ev::Live("A", vec![1, 2, 3, 4]));
    // The first event that cannot fold is handed back untouched, and nothing after it is pulled.
    assert_eq!(stopped, Some(Ev::Other(9)));
    assert_eq!(queue.next(), Some(Ev::Live("A", vec![5])));
}

#[test]
fn batches_of_another_account_turn_are_not_folded() {
    let mut queue = vec![Ev::Live("B", vec![2])].into_iter();
    let mut first = Ev::Live("A", vec![1]);
    let (folded, stopped) = coalesce_following(&mut first, || queue.next(), merge_live, MAX_COALESCED);
    assert_eq!(folded, 0);
    assert_eq!(first, Ev::Live("A", vec![1]));
    assert_eq!(stopped, Some(Ev::Live("B", vec![2])));
}

#[test]
fn folding_stops_at_the_cap_and_at_an_empty_queue() {
    let mut queue = (0..10u32).map(|i| Ev::Live("A", vec![i])).collect::<Vec<_>>().into_iter();
    let mut first = Ev::Live("A", vec![]);
    let (folded, stopped) = coalesce_following(&mut first, || queue.next(), merge_live, 3);
    assert_eq!(folded, 3);
    assert_eq!(stopped, None);
    assert_eq!(first, Ev::Live("A", vec![0, 1, 2]));
    assert_eq!(queue.len(), 7);

    let mut empty = std::iter::empty::<Ev>();
    let (folded, stopped) = coalesce_following(&mut first, || empty.next(), merge_live, 3);
    assert_eq!((folded, stopped), (0, None));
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

// ── The GUI glue: which live batches may fold ──────────────────────────────────────────

use zalo_rust::chat::Thread;
use zalo_rust::app_core::events::GuiEvent;
use zalo_rust::app_core::model::arrivals::fold_live_batch;

fn live(account: &str, epoch: u64, ids: &[&str]) -> GuiEvent {
    GuiEvent::LiveThreadsUpdated {
        account: account.into(),
        epoch,
        threads: ids.iter().map(|id| Thread { id: (*id).into(), ..Default::default() }).collect(),
    }
}

fn ids(event: &GuiEvent) -> Vec<String> {
    match event {
        GuiEvent::LiveThreadsUpdated { threads, .. } => threads.iter().map(|t| t.id.clone()).collect(),
        _ => Vec::new(),
    }
}

const LISTED: [&str; 3] = ["111", "222", "333"];

fn listed(id: &str) -> bool {
    LISTED.contains(&id)
}

#[test]
fn listed_batches_of_one_turn_fold_in_order() {
    let mut first = live("9", 4, &["111"]);
    assert!(fold_live_batch(&mut first, live("9", 4, &["222", "111"]), listed).is_none());
    // The same conversation twice stays twice: the merge loop handles each copy in order.
    assert_eq!(ids(&first), ["111", "222", "111"]);
}

#[test]
fn a_batch_with_an_unlisted_or_aliased_conversation_is_not_folded() {
    // `444` may be a new conversation or an alias of a listed one: the alias branch of the merge
    // decides with the ids of the whole batch, so folding would change its outcome.
    let mut first = live("9", 4, &["111"]);
    let back = fold_live_batch(&mut first, live("9", 4, &["222", "444"]), listed).unwrap();
    assert_eq!(ids(&back), ["222", "444"]);
    assert_eq!(ids(&first), ["111"]);
    // Nor is anything folded into a first batch that has one.
    let mut first = live("9", 4, &["444"]);
    assert!(fold_live_batch(&mut first, live("9", 4, &["111"]), listed).is_some());
    assert_eq!(ids(&first), ["444"]);
    let mut first = live("9", 4, &["111"]);
    assert!(fold_live_batch(&mut first, live("9", 4, &["0"]), listed).is_some());
}

#[test]
fn batches_of_another_account_or_turn_or_kind_are_not_folded() {
    let mut first = live("9", 4, &["111"]);
    assert!(fold_live_batch(&mut first, live("8", 4, &["111"]), listed).is_some());
    assert!(fold_live_batch(&mut first, live("9", 5, &["111"]), listed).is_some());
    let other = GuiEvent::ThreadsUpdated { account: "9".into(), epoch: 4, threads: Vec::new() };
    assert!(matches!(
        fold_live_batch(&mut first, other, listed),
        Some(GuiEvent::ThreadsUpdated { .. })
    ));
    let mut not_live = GuiEvent::ThreadsUpdated { account: "9".into(), epoch: 4, threads: Vec::new() };
    assert!(fold_live_batch(&mut not_live, live("9", 4, &["111"]), listed).is_some());
    assert_eq!(ids(&first), ["111"]);
}
