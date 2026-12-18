use std::sync::{Arc, Mutex};
use std::time::Duration;

use zalo_rust::store_jobs::StoreJobs;

const WAIT: Duration = Duration::from_secs(20);

#[test]
fn jobs_run_in_the_order_they_were_submitted() {
    let jobs = StoreJobs::start();
    let seen = Arc::new(Mutex::new(Vec::new()));
    for n in 0..20 {
        let seen = seen.clone();
        jobs.submit(":memory:".into(), "test", move |_| {
            seen.lock().expect("lock").push(n);
            Ok(())
        });
    }
    assert!(jobs.flush(WAIT));
    assert_eq!(*seen.lock().expect("lock"), (0..20).collect::<Vec<_>>());
}

#[test]
fn jobs_get_a_usable_store_and_survive_a_failed_one() {
    let jobs = StoreJobs::start();
    let found = Arc::new(Mutex::new(None));
    jobs.submit(":memory:".into(), "test", |_| anyhow::bail!("synthetic failure"));
    let slot = found.clone();
    jobs.submit(":memory:".into(), "test", move |store| {
        store.set_draft("100", "nháp", "", 1)?;
        *slot.lock().expect("lock") = store.get_draft("100").map(|d| d.text);
        store.delete_draft("100")?;
        anyhow::ensure!(store.get_draft("100").is_none());
        Ok(())
    });
    assert!(jobs.flush(WAIT));
    assert_eq!(found.lock().expect("lock").as_deref(), Some("nháp"));
}

#[test]
fn flush_gives_up_after_its_timeout() {
    let jobs = StoreJobs::start();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    jobs.submit(":memory:".into(), "test", move |_| {
        let _ = wait.recv_timeout(WAIT);
        Ok(())
    });
    assert!(!jobs.flush(Duration::from_millis(50)));
    release.send(()).expect("release");
    assert!(jobs.flush(WAIT));
}
