//! E7/W5: thread writes carry tickets; exit and account switch wait, with a bound, until every
//! write handed over before them is settled.

use std::time::Duration;
use zalo_rust::persist_queue::{note_settled, note_submitted, wait_settled, PersistBatch};

#[test]
fn tickets_follow_absorbed_batches_and_waits_are_bounded() {
    let mut a = PersistBatch::changed("1".into(), 1, Vec::new(), Vec::new());
    let b = PersistBatch::changed("1".into(), 1, Vec::new(), Vec::new());
    let c = PersistBatch::full("1".into(), 1, Vec::new());
    assert_eq!(a.tickets, 1);
    a.absorb(b);
    a.absorb(c);
    assert_eq!(a.tickets, 3, "a full batch replacing the rest keeps their tickets");

    assert!(wait_settled(Duration::from_millis(10)), "nothing pending");
    note_submitted(a.tickets);
    let started = std::time::Instant::now();
    assert!(!wait_settled(Duration::from_millis(50)), "not written yet");
    assert!(started.elapsed() < Duration::from_secs(2), "the wait is bounded");
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        note_settled(a.tickets);
    });
    assert!(wait_settled(Duration::from_secs(5)), "settled once the writer is done");
    writer.join().expect("writer");
}

fn src(path: &str) -> String {
    std::fs::read_to_string(path).expect("source").replace("\r\n", "\n")
}

/// These paths live in the eframe app and the worker loop, which have no seam a test can drive
/// without a window or a live session, so their order is checked in the source.
#[test]
fn every_path_settles_and_exit_and_switch_wait() {
    let gui = src("src/gui.rs");
    assert_eq!(gui.matches("WorkerCmd::PersistThreads(").count(), 0, "only through arrivals::save_threads");
    assert_eq!(src("src/app_core/model/arrivals.rs").matches("WorkerCmd::PersistThreads(").count(), 1);
    let exit = gui.split("fn on_exit(").nth(1).and_then(|r| r.split("std::process::exit(0);").next()).expect("exit");
    assert!(exit.contains("exit::settle_writes();"));
    assert!(src("src/app_core/exit.rs").contains("persist_queue::wait_settled("));
    let w = src("src/app_core/worker.rs");
    let arm = w.split("WorkerCmd::PersistThreads(batch) => {").nth(1).and_then(|r| r.split("WorkerCmd::DeleteThreadLocal").next()).expect("arm");
    assert_eq!(arm.matches("note_settled(tickets)").count(), 2, "dropped or unsendable batches settle");
    let writer = w.split("crate::persist_queue::PersistJob::Write(batch) => {").nth(1).and_then(|r| r.split("PersistJob::Delete(job)").next()).expect("writer");
    assert!(writer.contains("crate::persist_queue::note_settled(tickets);"));
    let switch = w.split("WorkerCmd::SwitchAccount {").last().and_then(|r| r.split("stage_and_load_switch(").next()).expect("switch");
    let wait = switch.find("crate::persist_queue::wait_settled(std::time::Duration::from_secs(5))").expect("switch waits");
    let helper = w.split("fn abort_pending_login_tasks(").nth(1).and_then(|r| r.split("\n}\n").next()).expect("abort helper");
    assert!(helper.contains("current_qr_task.take()") && helper.contains("current_password_task.take()"), "the helper aborts both login tasks");
    for task in ["abort_pending_login_tasks(", "QR_LOGIN_ACTIVE.store(false"] {
        let at = switch.find(task).expect(task);
        assert!(at < wait, "{task} is stopped before the wait, so a pending login cannot finish during it");
    }
}

/// The app quits only through eframe's shutdown, so `on_exit` (and its write barrier) runs on
/// every platform; the only `process::exit` left is the one at the end of `on_exit`.
#[test]
fn every_quit_path_goes_through_on_exit() {
    let modals = src("src/gui/modals.rs");
    assert!(!modals.contains("std::process::exit("), "the profile menu quit must not skip on_exit");
    let gui = src("src/gui.rs");
    assert_eq!(gui.matches("std::process::exit(").count(), 1);
    let exit = gui.split("fn on_exit(").nth(1).expect("on_exit");
    let wait = exit.find("exit::settle_writes();").expect("wait");
    let quit = exit.find("std::process::exit(0);").expect("exit");
    assert!(wait < quit);
}
