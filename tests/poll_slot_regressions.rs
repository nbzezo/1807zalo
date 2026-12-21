//! F-T7-8: a new account turn neither waits for nor is skipped behind the previous turn's 35 s
//! long poll. The message poll slot belongs to a turn (an ended turn loses it at once and cannot
//! free the new turn's slot), and both long polls race their request against the turn changing.
//! Pure slot logic, a paused-clock tokio test, and source scans; no network.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::poll_slot::{until_changed, until_ended, PollSlot, TURN_CHECK_INTERVAL};

fn turn(uin: &str, epoch: u64) -> AccountStamp {
    AccountStamp::new(uin, epoch)
}

#[test]
fn one_poll_per_active_turn() {
    static SLOT: PollSlot = PollSlot::new();
    let a1 = turn("A", 1);
    let held = SLOT.try_take(&a1, &a1).unwrap();
    assert!(SLOT.try_take(&a1, &a1).is_none(), "a second poll of the same turn waits");
    drop(held);
    assert_eq!(SLOT.holder(), None, "the owner frees the slot");
    assert!(SLOT.try_take(&a1, &a1).is_some());
}

#[test]
fn a_new_turn_takes_the_slot_from_an_ended_one_at_once() {
    static SLOT: PollSlot = PollSlot::new();
    let (a1, b2) = (turn("A", 1), turn("B", 2));
    let old = SLOT.try_take(&a1, &a1).unwrap();
    let new = SLOT.try_take(&b2, &b2).expect("the old turn's poll does not block the new turn");
    assert_eq!(SLOT.holder(), Some(b2.clone()));
    drop(old);
    assert_eq!(SLOT.holder(), Some(b2.clone()), "the ended turn cannot free the new turn's slot");
    assert!(SLOT.try_take(&b2, &b2).is_none(), "still one poll for the new turn");
    drop(new);
    assert_eq!(SLOT.holder(), None);
}

#[test]
fn same_account_new_epoch_counts_as_a_new_turn() {
    static SLOT: PollSlot = PollSlot::new();
    let (a1, a2) = (turn("A", 1), turn("A", 2));
    let _old = SLOT.try_take(&a1, &a1).unwrap();
    assert!(SLOT.try_take(&a2, &a2).is_some());
}

#[test]
fn an_ended_turn_cannot_take_the_slot() {
    static SLOT: PollSlot = PollSlot::new();
    assert!(SLOT.try_take(&turn("A", 1), &turn("B", 2)).is_none());
    assert_eq!(SLOT.holder(), None);
}

#[tokio::test(start_paused = true)]
async fn until_changed_resolves_soon_after_the_turn_changes() {
    let epoch = Arc::new(AtomicU64::new(1));
    let seen = epoch.clone();
    let active = move || turn("A", seen.load(Ordering::SeqCst));
    let wait = tokio::spawn(async move { until_changed(&turn("A", 1), active).await });
    tokio::time::sleep(TURN_CHECK_INTERVAL * 8).await;
    assert!(!wait.is_finished(), "nothing changes while the turn is the same");
    epoch.store(2, Ordering::SeqCst);
    tokio::time::sleep(TURN_CHECK_INTERVAL).await;
    for _ in 0..4 {
        tokio::task::yield_now().await;
    }
    assert!(wait.is_finished(), "an ended turn is noticed within one check interval");
    assert!(TURN_CHECK_INTERVAL.as_secs() < 1, "far shorter than the 35 s long poll");
}

/// The worker's pattern: a turn's poll holds the slot and the cursor lock while its request is
/// pending; when the turn changes the request is dropped, the lock and the slot are free at
/// once, and nothing of the old request is published.
#[tokio::test(start_paused = true)]
async fn an_ended_turns_pending_request_is_dropped_with_its_lock_and_slot() {
    static SLOT: PollSlot = PollSlot::new();
    struct Sentinel(Arc<std::sync::atomic::AtomicBool>);
    impl Drop for Sentinel {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let epoch = Arc::new(AtomicU64::new(1));
    let cursor = Arc::new(tokio::sync::Mutex::new(0_u32));
    let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let published = Arc::new(AtomicU64::new(0));
    let a1 = turn("A", 1);
    let held = SLOT.try_take(&a1, &a1).unwrap();
    let task = {
        let (epoch, cursor, dropped, published) = (epoch.clone(), cursor.clone(), dropped.clone(), published.clone());
        tokio::spawn(async move {
            let _held = held;
            let mut guard = cursor.lock().await;
            let sentinel = Sentinel(dropped);
            let request = async move {
                let _sentinel = sentinel;
                std::future::pending::<u32>().await
            };
            let mine = turn("A", 1);
            tokio::select! {
                next = request => {
                    *guard = next;
                    published.fetch_add(1, Ordering::SeqCst);
                }
                () = until_changed(&mine, move || turn("A", epoch.load(Ordering::SeqCst))) => {}
            }
        })
    };
    tokio::time::sleep(TURN_CHECK_INTERVAL * 4).await;
    assert!(SLOT.try_take(&a1, &a1).is_none(), "the turn's own second poll still waits");
    epoch.store(2, Ordering::SeqCst);
    let a2 = turn("A", 2);
    let new = SLOT.try_take(&a2, &a2).expect("the new turn polls at once");
    tokio::time::sleep(TURN_CHECK_INTERVAL).await;
    task.await.unwrap();
    assert!(dropped.load(Ordering::SeqCst), "the old request was dropped, not awaited");
    assert_eq!(published.load(Ordering::SeqCst), 0, "nothing of the old request is published");
    assert!(cursor.try_lock().is_ok(), "the cursor lock is free");
    assert_eq!(SLOT.holder(), Some(a2.clone()), "the old task's end leaves the new turn's slot alone");
    assert!(SLOT.try_take(&a2, &a2).is_none(), "and still one poll for the new turn");
    drop(new);
}

#[tokio::test]
async fn an_aborted_poll_task_frees_its_slot() {
    static SLOT: PollSlot = PollSlot::new();
    let a1 = turn("A", 1);
    let held = SLOT.try_take(&a1, &a1).unwrap();
    let task = tokio::spawn(async move {
        let _held = held;
        std::future::pending::<()>().await;
    });
    tokio::task::yield_now().await;
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    assert_eq!(SLOT.holder(), None);
}

fn src(rel: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn worker_long_polls_are_bound_to_the_turn() {
    let worker = src("src/gui/worker.rs");
    assert!(!worker.contains("IS_POLLING"), "no account-blind poll flag is left");
    let poll = worker
        .split("WorkerCmd::PollMessages {\n                            account_uin,")
        .nth(1)
        .and_then(|rest| rest.split("WorkerCmd::SyncHistory").next())
        .unwrap();
    assert!(poll.contains("static MESSAGE_POLL: crate::poll_slot::PollSlot<(crate::account_manager::AccountStamp, u64)>"));
    assert!(poll.contains("let (gen_id, gen) = POLL_STATE.current_with_id();"));
    assert!(poll.contains("&(turn.clone(), gen_id),\n                                &(crate::account_manager::active_stamp(), gen_id),"));
    let lock = poll.find("let g = session_clone.lock().await;").expect("session lock");
    let check = poll.find("if !POLL_STATE.is_current(&gen) {\n                                        return;").expect("generation check");
    assert!(lock < check && check < poll.find("g.clone()").expect("clone"), "a replaced generation never polls");
    assert!(poll.contains("crate::account_manager::active_stamp() == turn && POLL_STATE.is_current(&gen)"));
    assert!(poll.contains("let _poll_turn = poll_turn;"), "the slot lives as long as the poll task");
    assert!(poll.contains(
        "res = crate::chat::get_chat_from_polling(&s, &mut ps) => res,\n                                                () = crate::poll_slot::until_ended(turn_live) => break,"
    ));
    assert!(worker.contains(
        "res = crate::call::poll_control_events_raw(&s_snap, &mut st) => res,\n                                        () = crate::poll_slot::until_ended(|| {\n                                            crate::account_manager::active_stamp() == poll_stamp\n                                                && CTRL_POLL_STATE.is_current(&gen)\n                                        }) => continue,"
    ));
}

#[test]
fn a_same_account_relogin_takes_the_slot_at_once() {
    static SLOT: PollSlot<(AccountStamp, u64)> = PollSlot::new();
    let a = turn("A", 1);
    let old = SLOT.try_take(&(a.clone(), 5), &(a.clone(), 5)).unwrap();
    assert!(SLOT.try_take(&(a.clone(), 5), &(a.clone(), 5)).is_none(), "one poll per generation");
    let new = SLOT
        .try_take(&(a.clone(), 6), &(a.clone(), 6))
        .expect("same stamp, new generation: the old 35 s request does not block it");
    drop(old);
    assert_eq!(SLOT.holder(), Some((a.clone(), 6)), "the old generation cannot free the new slot");
    drop(new);
    assert_eq!(SLOT.holder(), None);
}

#[tokio::test(start_paused = true)]
async fn until_ended_notices_a_new_generation_with_the_same_stamp() {
    let live_gen = Arc::new(AtomicU64::new(5));
    let seen = live_gen.clone();
    let stamp = turn("A", 1);
    let wait = tokio::spawn(async move {
        until_ended(move || stamp == turn("A", 1) && seen.load(Ordering::SeqCst) == 5).await
    });
    tokio::time::sleep(TURN_CHECK_INTERVAL * 8).await;
    assert!(!wait.is_finished());
    live_gen.store(6, Ordering::SeqCst);
    tokio::time::sleep(TURN_CHECK_INTERVAL).await;
    for _ in 0..4 {
        tokio::task::yield_now().await;
    }
    assert!(wait.is_finished(), "a same-UIN relogin ends the old request within one interval");
}
