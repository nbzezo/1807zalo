//! P10 (D5): the persist writer coalesces thread-list file writes. A batch stages the list; it
//! reaches `accounts/<uin>_threads.json` when due (every few seconds), on `wait_settled`, or when
//! a reader loads the file. Direct writers, deletes and the local-data wipe drop an older staged
//! list; a superseded account turn is never flushed; a failed write is logged and retried.
//!
//! `write_from` opens the account database by path and the working directory, the active
//! account and the staged list are process-global, so the cases share a lock and each runs in
//! its own temporary data directory.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::persist_queue::{
    discard_thread_list, flush_due_thread_list_at, flush_thread_list, serve, thread_list_flush_in, wait_settled,
    write_from, PersistBatch, PersistJob, SummaryCache, THREAD_LIST_FLUSH_EVERY,
};

static SERIAL: Mutex<()> = Mutex::new(());
const UIN: &str = "123456789";
/// Other accounts the cases switch to.
const OTHER_UINS: [&str; 2] = ["987654321", "555666777"];

struct Workspace {
    _dir: tempfile::TempDir,
    _guard: std::sync::MutexGuard<'static, ()>,
}

fn enter() -> Workspace {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for uin in [UIN, OTHER_UINS[0], OTHER_UINS[1]] {
        discard_thread_list(uin);
    }
    let dir = tempfile::tempdir().unwrap();
    std::env::set_current_dir(dir.path()).unwrap();
    std::fs::create_dir_all("accounts").unwrap();
    zalo_rust::account_manager::set_active_uin(UIN);
    Workspace { _dir: dir, _guard: guard }
}

fn thread(id: &str, name: &str) -> Thread {
    Thread {
        id: id.into(),
        name: name.into(),
        messages: vec![ChatMessage {
            id: format!("{id}01"),
            sender: "5550001".into(),
            text: format!("tin của {id}"),
            ts: 1_700_000_000_000,
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn list_file(uin: &str) -> PathBuf {
    zalo_rust::account_manager::threads_snapshot_path(uin)
}

/// `(id, name)` of every entry in the file, `None` when it does not exist.
fn on_disk(uin: &str) -> Option<Vec<(String, String)>> {
    let text = std::fs::read_to_string(list_file(uin)).ok()?;
    let threads: Vec<Thread> = serde_json::from_str(&text).unwrap();
    Some(threads.into_iter().map(|t| (t.id, t.name)).collect())
}

fn pair(id: &str, name: &str) -> (String, String) {
    (id.into(), name.into())
}

fn write_batch(batch: PersistBatch, cache: &mut SummaryCache) {
    let mut slot = Some(batch);
    write_from(&mut slot, cache).unwrap();
    assert!(slot.is_none());
}

/// Poll `done` every 20 ms until it holds or `limit` passes; whether it held.
fn wait_for(done: impl Fn() -> bool, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    while !done() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

fn epoch() -> u64 {
    zalo_rust::account_manager::account_epoch()
}

#[test]
fn a_batch_stages_the_list_and_writes_it_once_due() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    let before = Instant::now();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An"), thread("200", "Bình")]), &mut cache);
    assert_eq!(on_disk(UIN), None, "the batch does not write the file at once");
    let left = thread_list_flush_in().expect("a list is staged");
    assert!(left <= THREAD_LIST_FLUSH_EVERY);
    assert!(THREAD_LIST_FLUSH_EVERY >= Duration::from_secs(1) && THREAD_LIST_FLUSH_EVERY <= Duration::from_secs(5));

    assert!(!flush_due_thread_list_at(before + THREAD_LIST_FLUSH_EVERY / 2), "not due yet");
    assert_eq!(on_disk(UIN), None);
    assert!(flush_due_thread_list_at(Instant::now() + THREAD_LIST_FLUSH_EVERY), "due");
    assert_eq!(on_disk(UIN), Some(vec![pair("100", "An"), pair("200", "Bình")]));
    assert_eq!(thread_list_flush_in(), None, "nothing left to write");
}

#[test]
fn batches_inside_the_window_are_written_once_with_the_latest_list_and_the_due_time_does_not_move() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An"), thread("200", "Bình")]), &mut cache);
    let first_left = thread_list_flush_in().unwrap();
    std::thread::sleep(Duration::from_millis(60));
    let order = vec!["200".to_string(), "100".to_string()];
    write_batch(PersistBatch::changed(UIN.into(), epoch(), vec![thread("200", "Bình (mới)")], order), &mut cache);
    let second_left = thread_list_flush_in().unwrap();
    assert!(second_left + Duration::from_millis(50) <= first_left, "a later batch does not push the due time back");
    assert_eq!(on_disk(UIN), None);
    assert!(flush_due_thread_list_at(Instant::now() + THREAD_LIST_FLUSH_EVERY));
    assert_eq!(on_disk(UIN), Some(vec![pair("200", "Bình (mới)"), pair("100", "An")]));
}

#[test]
fn a_reader_of_the_file_sees_the_staged_list() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An")]), &mut cache);
    let loaded = zalo_rust::chat::load_threads_cache_for(UIN);
    assert_eq!(loaded.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["100"]);
    assert_eq!(on_disk(UIN), Some(vec![pair("100", "An")]));
    assert_eq!(thread_list_flush_in(), None);
}

#[test]
fn wait_settled_writes_the_staged_list() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An")]), &mut cache);
    assert!(wait_settled(Duration::from_secs(3)));
    assert_eq!(on_disk(UIN), Some(vec![pair("100", "An")]), "switch and exit write the list");
}

#[test]
fn a_direct_write_drops_the_older_staged_list() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "lô cũ")]), &mut cache);
    zalo_rust::chat::save_threads_cache_for(UIN, &[thread("100", "ghi thẳng")]);
    assert_eq!(on_disk(UIN), Some(vec![pair("100", "ghi thẳng")]));
    assert_eq!(thread_list_flush_in(), None, "the older staged list is dropped");
    flush_thread_list();
    assert_eq!(on_disk(UIN), Some(vec![pair("100", "ghi thẳng")]), "the direct write stays");
}

#[test]
fn the_local_data_wipe_drops_the_staged_list() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An")]), &mut cache);
    discard_thread_list(UIN);
    assert_eq!(thread_list_flush_in(), None);
    flush_thread_list();
    assert_eq!(on_disk(UIN), None, "a wiped list is not written back");
}

#[test]
fn a_wipe_of_another_account_keeps_this_accounts_staged_list() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An")]), &mut cache);
    discard_thread_list(OTHER_UINS[0]);
    assert!(thread_list_flush_in().is_some(), "the list of the account not wiped is kept");
    flush_thread_list();
    assert_eq!(on_disk(UIN), Some(vec![pair("100", "An")]));
    let order = vec!["100".to_string()];
    write_batch(PersistBatch::changed(UIN.into(), epoch(), vec![thread("100", "An 2")], order), &mut cache);
    assert!(thread_list_flush_in().is_some(), "a wipe of another account does not refuse this account's batches");
}

#[test]
fn wait_settled_keeps_one_budget_for_the_batches_and_the_list() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An")]), &mut cache);
    let budget = Duration::from_millis(1_000);
    zalo_rust::persist_queue::note_submitted(1);
    let settler = std::thread::spawn(move || {
        std::thread::sleep(budget / 2);
        zalo_rust::persist_queue::note_settled(1);
    });
    let (held_tx, held_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let holder = std::thread::spawn(move || {
        zalo_rust::chat::with_account_storage_lock(|| {
            held_tx.send(()).unwrap();
            let _ = release_rx.recv();
        });
    });
    held_rx.recv().unwrap();
    let start = Instant::now();
    assert!(!wait_settled(budget), "the list could not be written in time");
    let waited = start.elapsed();
    release_tx.send(()).unwrap();
    holder.join().unwrap();
    settler.join().unwrap();
    assert!(
        waited < budget + budget / 4,
        "waiting for the batches and then the list stays within one budget: {waited:?}"
    );
}

#[test]
fn a_newer_turn_of_the_same_account_drops_the_older_list() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An")]), &mut cache);
    zalo_rust::account_manager::set_active_uin("987654321");
    zalo_rust::account_manager::set_active_uin(UIN);
    flush_thread_list();
    assert_eq!(on_disk(UIN), None, "the old turn does not write over the newer turn of its account");
    assert_eq!(thread_list_flush_in(), None);
}

#[test]
fn after_a_sign_out_the_list_still_reaches_its_own_account_file() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An")]), &mut cache);
    zalo_rust::account_manager::set_active_uin("");
    assert!(flush_due_thread_list_at(Instant::now() + THREAD_LIST_FLUSH_EVERY));
    assert_eq!(on_disk(UIN), Some(vec![pair("100", "An")]), "the committed batch's list is not lost");
}

#[test]
fn a_batch_of_the_next_account_writes_the_previous_accounts_list_and_stages_its_own() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An")]), &mut cache);
    let other = "555666777";
    zalo_rust::account_manager::set_active_uin(other);
    write_batch(PersistBatch::full(other.into(), epoch(), vec![thread("900", "Khác")]), &mut cache);
    assert_eq!(on_disk(UIN), Some(vec![pair("100", "An")]), "the previous account's list goes to its own file");
    assert_eq!(on_disk(other), None, "the new account's list is staged");
    flush_thread_list();
    assert_eq!(on_disk(other), Some(vec![pair("900", "Khác")]));
}

#[test]
fn wait_settled_is_bounded_when_the_storage_lock_is_held() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An")]), &mut cache);
    let (held_tx, held_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let holder = std::thread::spawn(move || {
        zalo_rust::chat::with_account_storage_lock(|| {
            held_tx.send(()).unwrap();
            let _ = release_rx.recv();
        });
    });
    held_rx.recv().unwrap();
    let start = Instant::now();
    assert!(!wait_settled(Duration::from_millis(200)), "an unwritten list is reported as not settled");
    assert!(start.elapsed() < Duration::from_secs(2), "the caller does not wait for the lock");
    release_tx.send(()).unwrap();
    holder.join().unwrap();
    assert!(wait_for(|| on_disk(UIN).is_some(), Duration::from_secs(10)));
    assert_eq!(on_disk(UIN), Some(vec![pair("100", "An")]), "the flush still completes afterwards");
}

#[test]
fn a_failed_write_is_logged_and_retried_on_the_next_flush() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    std::fs::create_dir_all(list_file(UIN).join("chặn")).unwrap();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An")]), &mut cache);
    assert!(!flush_thread_list(), "the write failed");
    let log = std::fs::read_to_string("sync_debug.log").unwrap_or_default();
    assert!(log.contains("thread list"), "the failure is logged: {log:?}");
    assert!(!log.contains(UIN), "the log line carries no account number");
    assert!(!flush_due_thread_list_at(Instant::now() + THREAD_LIST_FLUSH_EVERY), "fails again");
    let again = std::fs::read_to_string("sync_debug.log").unwrap_or_default();
    assert_eq!(again.matches("thread list").count(), 1, "a lasting failure is logged to the file once");
    assert!(thread_list_flush_in().is_some(), "the list is kept for the next try");
    std::fs::remove_dir_all(list_file(UIN)).unwrap();
    assert!(flush_thread_list());
    assert_eq!(on_disk(UIN), Some(vec![pair("100", "An")]));
}

#[test]
fn a_failed_sqlite_write_stages_nothing() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An")]), &mut cache);
    flush_thread_list();
    let conn = rusqlite::Connection::open(zalo_rust::store::db_path_for_account(UIN)).unwrap();
    conn.execute_batch("CREATE TRIGGER p10_fail BEFORE UPDATE ON threads BEGIN SELECT RAISE(ABORT, 'disk full'); END;")
        .unwrap();
    let mut slot = Some(PersistBatch::changed(UIN.into(), epoch(), vec![thread("100", "An mới")], vec!["100".into()]));
    assert!(write_from(&mut slot, &mut cache).is_err());
    assert_eq!(thread_list_flush_in(), None, "no list is staged for an uncommitted batch");
    assert_eq!(on_disk(UIN), Some(vec![pair("100", "An")]));
}

#[test]
fn a_delete_drops_the_staged_list_that_still_holds_the_conversation() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An"), thread("200", "Bình")]), &mut cache);
    let job = zalo_rust::persist_queue::DeleteJob {
        origin: zalo_rust::account_manager::active_stamp(),
        op_id: 1,
        thread_id: "200".into(),
        is_group: false,
        order: vec!["100".into()],
        held: Default::default(),
    };
    zalo_rust::persist_queue::delete(&job, &mut cache).unwrap();
    assert_eq!(on_disk(UIN), Some(vec![pair("100", "An")]));
    flush_thread_list();
    assert_eq!(on_disk(UIN), Some(vec![pair("100", "An")]), "the deleted conversation does not come back");
}

#[test]
fn a_friend_outlives_the_deleted_conversation_and_later_deletes() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    let friend = |id: &str, name: &str| {
        let mut known = thread(id, name);
        known.presentation.is_friend = Some(true);
        known
    };
    let all = vec![thread("100", "An"), friend("200", "Bình"), thread("300", "Chi")];
    write_batch(PersistBatch::full(UIN.into(), epoch(), all), &mut cache);
    let delete = |id: &str, order: &[&str], cache: &mut SummaryCache| {
        let job = zalo_rust::persist_queue::DeleteJob {
            origin: zalo_rust::account_manager::active_stamp(),
            op_id: 3,
            thread_id: id.into(),
            is_group: false,
            order: order.iter().map(|id| id.to_string()).collect(),
            held: Default::default(),
        };
        zalo_rust::persist_queue::delete(&job, cache).unwrap();
    };
    delete("200", &["100", "300"], &mut cache);
    let contact = zalo_rust::thread_delete::left_contact(&friend("200", "Bình")).unwrap();
    let order = ["100", "300", "200"].map(String::from).to_vec();
    write_batch(PersistBatch::changed(UIN.into(), epoch(), vec![contact], order), &mut cache);
    flush_thread_list();
    let stored = || on_disk(UIN).unwrap().into_iter().map(|(id, _)| id).collect::<Vec<_>>();
    assert_eq!(stored(), ["100", "300", "200"]);
    delete("300", &["100", "200"], &mut cache);
    assert_eq!(stored(), ["100", "200"], "another delete does not drop the friend");
    let shown = zalo_rust::chat::load_gui_thread_summaries(UIN, "").unwrap();
    let back = shown.iter().find(|known| known.id == "200").expect("listed after a restart");
    assert!(back.messages.is_empty() && back.preview.is_empty());
    assert_eq!((back.name.as_str(), back.presentation.is_friend), ("Bình", Some(true)));
}

#[test]
fn a_delete_that_rolls_back_keeps_the_staged_list() {
    let _ws = enter();
    let mut cache = SummaryCache::default();
    write_batch(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An"), thread("200", "Bình")]), &mut cache);
    let conn = rusqlite::Connection::open(zalo_rust::store::db_path_for_account(UIN)).unwrap();
    conn.execute_batch("CREATE TRIGGER p10_no_delete BEFORE DELETE ON messages BEGIN SELECT RAISE(ABORT, 'disk full'); END;")
        .unwrap();
    let job = zalo_rust::persist_queue::DeleteJob {
        origin: zalo_rust::account_manager::active_stamp(),
        op_id: 2,
        thread_id: "200".into(),
        is_group: false,
        order: vec!["100".into()],
        held: Default::default(),
    };
    assert!(zalo_rust::persist_queue::delete(&job, &mut cache).is_err(), "the delete rolls back");
    assert!(thread_list_flush_in().is_some(), "the staged list of the other updates is kept");
}

/// Run [`serve`] on its own thread, writing each batch with `write_from`.
fn spawn_writer() -> (std::sync::mpsc::Sender<PersistJob>, std::thread::JoinHandle<()>) {
    let (tx, rx) = std::sync::mpsc::channel::<PersistJob>();
    let handle = std::thread::spawn(move || {
        let mut cache = SummaryCache::default();
        serve(&rx, |job| {
            if let PersistJob::Write(batch) = job {
                let mut slot = Some(batch);
                let _ = write_from(&mut slot, &mut cache);
            }
        });
    });
    (tx, handle)
}

#[test]
fn the_writer_wakes_up_to_write_a_due_list_while_idle() {
    let _ws = enter();
    let (tx, handle) = spawn_writer();
    tx.send(PersistJob::Write(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An")]))).unwrap();
    std::thread::sleep(THREAD_LIST_FLUSH_EVERY / 2);
    assert_eq!(on_disk(UIN), None, "not written before it is due");
    assert!(
        wait_for(|| on_disk(UIN).is_some(), THREAD_LIST_FLUSH_EVERY + Duration::from_secs(10)),
        "written once due, with no new job"
    );
    assert_eq!(on_disk(UIN), Some(vec![pair("100", "An")]));
    drop(tx);
    handle.join().unwrap();
}

#[test]
fn a_steady_stream_of_batches_still_writes_each_window_and_closing_writes_the_rest() {
    let _ws = enter();
    let (tx, handle) = spawn_writer();
    tx.send(PersistJob::Write(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An")]))).unwrap();
    let order = vec!["100".to_string()];
    let deadline = Instant::now() + THREAD_LIST_FLUSH_EVERY + Duration::from_secs(10);
    let mut n = 0;
    while on_disk(UIN).is_none() && Instant::now() < deadline {
        n += 1;
        let name = format!("An {n}");
        tx.send(PersistJob::Write(PersistBatch::changed(UIN.into(), epoch(), vec![thread("100", &name)], order.clone())))
            .unwrap();
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(on_disk(UIN).is_some(), "a list is written while jobs keep coming");
    n += 1;
    let last = format!("An {n}");
    tx.send(PersistJob::Write(PersistBatch::changed(UIN.into(), epoch(), vec![thread("100", &last)], order.clone())))
        .unwrap();
    drop(tx);
    handle.join().unwrap();
    assert_eq!(on_disk(UIN), Some(vec![pair("100", &last)]), "closing the queue writes the latest list");
}

#[test]
fn a_backlog_that_never_empties_does_not_hold_the_list_back() {
    let _ws = enter();
    let (tx, rx) = std::sync::mpsc::channel::<PersistJob>();
    tx.send(PersistJob::Write(PersistBatch::full(UIN.into(), epoch(), vec![thread("100", "An")]))).unwrap();
    let order = vec!["100".to_string()];
    for n in 0..60 {
        let name = format!("An {n}");
        tx.send(PersistJob::Write(PersistBatch::changed(UIN.into(), epoch(), vec![thread("100", &name)], order.clone())))
            .unwrap();
        tx.send(PersistJob::Clear(zalo_rust::persist_queue::ClearJob {
            origin: zalo_rust::account_manager::AccountStamp::new("0", 0),
            op_id: n,
            thread_id: "999".into(),
            kind: zalo_rust::persist_queue::ClearKind::History,
            is_group: false,
            held: Default::default(),
        }))
        .unwrap();
    }
    drop(tx);

    // Measured against the staged list's own due time, in jobs rather than milliseconds: the
    // first SQLite write (creating the database) may take any time on a slow runner, and it runs
    // before the list is staged, so it is not part of the window.
    #[derive(Default)]
    struct Seen {
        due: Option<Instant>,
        runs_after_due: usize,
        written: Option<(Instant, usize)>,
        runs_left: usize,
    }
    let seen = std::sync::Arc::new(Mutex::new(Seen::default()));
    let seen_in = std::sync::Arc::clone(&seen);
    let handle = std::thread::spawn(move || {
        let mut cache = SummaryCache::default();
        serve(&rx, |job| {
            let started = Instant::now();
            if let PersistJob::Write(batch) = job {
                let mut slot = Some(batch);
                let _ = write_from(&mut slot, &mut cache);
            }
            std::thread::sleep(Duration::from_millis(50));
            let mut s = seen_in.lock().unwrap();
            if s.written.is_some() {
                s.runs_left += 1;
                return;
            }
            if s.due.is_some_and(|due| started >= due) {
                s.runs_after_due += 1;
            }
            if on_disk(UIN).is_some() {
                let runs = s.runs_after_due;
                s.written = Some((Instant::now(), runs));
            } else if s.due.is_none() {
                s.due = thread_list_flush_in().map(|left| Instant::now() + left);
            }
        });
    });
    handle.join().unwrap();
    let s = seen.lock().unwrap();
    let due = s.due.expect("the first batch staged the list");
    let (written_at, runs) = s.written.expect("the list was written while jobs were still queued");
    assert!(s.runs_left > 0, "jobs were still queued when the list was written");
    assert!(written_at >= due, "the list is not written before it is due");
    // The writer checks the due list before taking each job; a write batch is held until the
    // next clear, which runs right after it, so the list shows by the second job started after
    // the due time at the latest.
    assert!(runs <= 2, "written by the second job after the due time, not after {runs}");
}

#[test]
fn the_worker_runs_the_tested_loop_and_the_wipe_drops_the_staged_list() {
    let worker = include_str!("../src/app_core/worker.rs");
    assert!(worker.contains("crate::persist_queue::serve(&persist_rx,"), "the writer runs the tested loop");
    let wipe = worker.find("WorkerCmd::WipeLocalData =>").unwrap();
    let removal = worker[wipe..].find("threads_snapshot_path(&cur_uin)").unwrap() + wipe;
    let discard = worker[wipe..].find("crate::persist_queue::discard_thread_list(&cur_uin)").expect("wipe drops the list") + wipe;
    assert!(discard < removal, "the staged list is dropped before the file is removed");
    let lock = worker[wipe..discard].rfind("crate::chat::with_account_storage_lock(|| {").expect("one storage lock") + wipe;
    assert!(!worker[lock..removal].contains("});\n"), "discard and removal run under one storage lock");
}
