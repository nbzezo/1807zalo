//! Small SQLite writes requested by the UI thread, run in order on one background thread.
//!
//! Opening the store costs several milliseconds, a visible hitch inside a frame. One queue
//! (instead of a thread per write) keeps "save draft" and "delete draft" in the order asked.

use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use std::time::Duration;

use crate::store::MessageStore;

type Work = Box<dyn FnOnce(&mut MessageStore) -> anyhow::Result<()> + Send>;

enum Job {
    Write {
        db: String,
        label: &'static str,
        work: Work,
    },
    Barrier(Sender<()>),
}

/// Handle to the background writer.
pub struct StoreJobs {
    tx: Sender<Job>,
}

impl StoreJobs {
    /// Start a writer thread. It ends when the handle is dropped.
    pub fn start() -> Self {
        let (tx, rx) = channel::<Job>();
        let spawned = std::thread::Builder::new()
            .name("store-jobs".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    match job {
                        Job::Write { db, label, work } => {
                            let done = MessageStore::open(&db).and_then(|mut store| work(&mut store));
                            if let Err(error) = done {
                                crate::logger::log_error(label, &error.to_string());
                            }
                        }
                        Job::Barrier(reply) => {
                            let _ = reply.send(());
                        }
                    }
                }
            });
        if let Err(error) = spawned {
            crate::logger::log_error("store_jobs::start", &error.to_string());
        }
        Self { tx }
    }

    /// Queue `work` against the database at `db`. A failure is logged under `label`.
    pub fn submit(
        &self,
        db: String,
        label: &'static str,
        work: impl FnOnce(&mut MessageStore) -> anyhow::Result<()> + Send + 'static,
    ) {
        let job = Job::Write {
            db,
            label,
            work: Box::new(work),
        };
        if self.tx.send(job).is_err() {
            crate::logger::log_error(label, "store writer is not running");
        }
    }

    /// Wait until every job queued so far has run. Returns `false` after `timeout`.
    pub fn flush(&self, timeout: Duration) -> bool {
        let (reply, done) = channel();
        self.tx.send(Job::Barrier(reply)).is_ok() && done.recv_timeout(timeout).is_ok()
    }
}

/// The writer shared by the whole app.
pub fn shared() -> &'static StoreJobs {
    static SHARED: OnceLock<StoreJobs> = OnceLock::new();
    SHARED.get_or_init(StoreJobs::start)
}
