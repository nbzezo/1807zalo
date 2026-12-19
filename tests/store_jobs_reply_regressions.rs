//! Regression tests for N1: `StoreJobs::submit_with_reply` calls `reply` exactly once, whatever
//! happens to the job.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

use zalo_rust::store_jobs::StoreJobs;

const WAIT: Duration = Duration::from_secs(10);

fn temp_db(dir: &tempfile::TempDir) -> String {
    dir.path().join("jobs.db").to_string_lossy().into_owned()
}

#[test]
fn success_replies_ok_with_the_value() {
    let dir = tempfile::tempdir().unwrap();
    let jobs = StoreJobs::start();
    let (tx, rx) = channel();
    jobs.submit_with_reply(
        temp_db(&dir),
        "test::ok",
        |st| {
            st.set_draft("t1", "nháp", "", 1)?;
            Ok(st.get_draft("t1").map(|d| d.text))
        },
        move |res| tx.send(res.map_err(|e| e.to_string())).unwrap(),
    );
    let got = rx.recv_timeout(WAIT).unwrap();
    assert_eq!(got, Ok(Some("nháp".to_string())));
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "reply called twice");
}

#[test]
fn work_error_replies_err() {
    let dir = tempfile::tempdir().unwrap();
    let jobs = StoreJobs::start();
    let (tx, rx) = channel();
    jobs.submit_with_reply(
        temp_db(&dir),
        "test::work_err",
        |_st| -> anyhow::Result<u32> { anyhow::bail!("work failed on purpose") },
        move |res| tx.send(res.map_err(|e| e.to_string())).unwrap(),
    );
    let got = rx.recv_timeout(WAIT).unwrap();
    assert_eq!(got, Err("work failed on purpose".to_string()));
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "reply called twice");
}

#[test]
fn open_failure_replies_err_without_running_work() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("no-such-dir").join("sub").join("jobs.db");
    let jobs = StoreJobs::start();
    let ran = Arc::new(AtomicUsize::new(0));
    let ran_in_work = Arc::clone(&ran);
    let (tx, rx) = channel();
    jobs.submit_with_reply(
        missing.to_string_lossy().into_owned(),
        "test::open_err",
        move |_st| {
            ran_in_work.fetch_add(1, Ordering::SeqCst);
            Ok(())
        },
        move |res: anyhow::Result<()>| tx.send(res.is_err()).unwrap(),
    );
    assert_eq!(rx.recv_timeout(WAIT), Ok(true));
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "reply called twice");
    assert_eq!(ran.load(Ordering::SeqCst), 0);
}

#[test]
fn replies_arrive_in_submit_order() {
    let dir = tempfile::tempdir().unwrap();
    let db = temp_db(&dir);
    let jobs = StoreJobs::start();
    let (tx, rx) = channel();
    for i in 0..20u32 {
        let tx = tx.clone();
        jobs.submit_with_reply(
            db.clone(),
            "test::order",
            move |st| {
                st.set_draft("t1", &format!("v{i}"), "", i64::from(i))?;
                Ok(i)
            },
            move |res| tx.send(res.map_err(|e| e.to_string())).unwrap(),
        );
    }
    drop(tx);
    let got: Vec<u32> = (0..20).map(|_| rx.recv_timeout(WAIT).unwrap().unwrap()).collect();
    assert_eq!(got, (0..20).collect::<Vec<_>>());
}

#[test]
fn plain_submit_still_runs_and_flush_waits() {
    let dir = tempfile::tempdir().unwrap();
    let db = temp_db(&dir);
    let jobs = StoreJobs::start();
    jobs.submit(db.clone(), "test::plain", |st| st.set_draft("t1", "giữ", "", 1));
    assert!(jobs.flush(WAIT));
    let (tx, rx) = channel();
    jobs.submit_with_reply(
        db,
        "test::read_back",
        |st| Ok(st.get_draft("t1").map(|d| d.text)),
        move |res| tx.send(res.map_err(|e| e.to_string())).unwrap(),
    );
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), Ok(Some("giữ".to_string())));
}

#[test]
fn panicking_work_replies_err_once_and_the_writer_survives() {
    let dir = tempfile::tempdir().unwrap();
    let db = temp_db(&dir);
    let jobs = StoreJobs::start();
    let (tx, rx) = channel();
    let panic_tx = tx.clone();
    jobs.submit_with_reply(
        db.clone(),
        "test::panic",
        |_st| -> anyhow::Result<u32> { panic!("work panicked on purpose") },
        move |res| panic_tx.send(res.map_err(|e| e.to_string())).unwrap(),
    );
    let got = rx.recv_timeout(WAIT).unwrap();
    assert!(got.is_err(), "panicking work must reply Err, got {got:?}");
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "reply called twice");

    jobs.submit_with_reply(
        db,
        "test::after_panic",
        |st| {
            st.set_draft("t1", "sau panic", "", 1)?;
            Ok(7u32)
        },
        move |res| tx.send(res.map_err(|e| e.to_string())).unwrap(),
    );
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), Ok(7));
}

#[test]
fn panicking_plain_submit_does_not_kill_the_writer() {
    let dir = tempfile::tempdir().unwrap();
    let db = temp_db(&dir);
    let jobs = StoreJobs::start();
    jobs.submit(db.clone(), "test::plain_panic", |_st| panic!("plain work panicked on purpose"));
    assert!(jobs.flush(WAIT), "writer thread died after a panic");
    let (tx, rx) = channel();
    jobs.submit_with_reply(
        db,
        "test::after_plain_panic",
        |st| Ok(st.get_draft("none").is_none()),
        move |res| tx.send(res.map_err(|e| e.to_string())).unwrap(),
    );
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), Ok(true));
}

#[test]
fn panicking_reply_does_not_kill_the_writer() {
    let dir = tempfile::tempdir().unwrap();
    let db = temp_db(&dir);
    let jobs = StoreJobs::start();
    jobs.submit_with_reply(
        db.clone(),
        "test::reply_panic",
        |_st| Ok(1u32),
        |_res| panic!("reply panicked on purpose"),
    );
    let (tx, rx) = channel();
    jobs.submit_with_reply(
        db,
        "test::after_reply_panic",
        |_st| Ok(2u32),
        move |res| tx.send(res.map_err(|e| e.to_string())).unwrap(),
    );
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), Ok(2));
}
