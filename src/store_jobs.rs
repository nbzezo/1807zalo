//! Small SQLite writes requested by the UI thread, run in order on one background thread.
//!
//! Opening the store costs several milliseconds, a visible hitch inside a frame. One queue
//! (instead of a thread per write) keeps "save draft" and "delete draft" in the order asked.
//!
//! A job that panics is contained: the writer logs it under the job's label and keeps running.
//! Each job opens its own connection, which is dropped (rolling back any open transaction) when
//! the job ends, so a panic cannot leave state behind for the next job.

use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use std::time::Duration;

use crate::store::MessageStore;

/// A queued job. It receives the opened store, or the error that prevented opening it (or queuing
/// the job at all), so a reply-carrying job can always report back.
type Work = Box<dyn FnOnce(anyhow::Result<&mut MessageStore>) -> anyhow::Result<()> + Send>;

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
                            let done = run_contained(label, move || match MessageStore::open(&db) {
                                Ok(mut store) => work(Ok(&mut store)),
                                Err(error) => work(Err(error)),
                            });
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
        self.enqueue(db, label, Box::new(move |store| work(store?)));
    }

    /// Queue `work` like [`StoreJobs::submit`] and hand its outcome to `reply`.
    ///
    /// `reply` runs exactly once: with the error when the job cannot be queued (on the calling
    /// thread) or the store cannot be opened (`work` is then skipped), otherwise with the result of
    /// `work` (on the writer thread), or an error when `work` panics. Replies come in submit
    /// order. Errors are also logged under `label`.
    pub fn submit_with_reply<T: Send + 'static>(
        &self,
        db: String,
        label: &'static str,
        work: impl FnOnce(&mut MessageStore) -> anyhow::Result<T> + Send + 'static,
        reply: impl FnOnce(anyhow::Result<T>) + Send + 'static,
    ) {
        self.enqueue(
            db,
            label,
            Box::new(move |store| {
                let result = store.and_then(|store| run_contained(label, move || work(store)));
                if let Err(error) = &result {
                    crate::logger::log_error(label, &error.to_string());
                }
                reply(result);
                Ok(())
            }),
        );
    }

    fn enqueue(&self, db: String, label: &'static str, work: Work) {
        if let Err(failed) = self.tx.send(Job::Write { db, label, work }) {
            if let Job::Write { work, .. } = failed.0 {
                if let Err(error) = work(Err(anyhow::anyhow!("store writer is not running"))) {
                    crate::logger::log_error(label, &error.to_string());
                }
            }
        }
    }

    /// Wait until every job queued so far has run. Returns `false` after `timeout`.
    pub fn flush(&self, timeout: Duration) -> bool {
        let (reply, done) = channel();
        self.tx.send(Job::Barrier(reply)).is_ok() && done.recv_timeout(timeout).is_ok()
    }
}

/// Run `job`, turning a panic into an error so the caller still gets a result. The caller logs it.
fn run_contained<T>(label: &'static str, job: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(job))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("store job panicked ({label})")))
}

/// Title of the warning shown when writes did not land before exit.
pub const EXIT_UNSAVED_TITLE: &str = "Chưa lưu xong";

/// Shown after exit when queued writes (thread list, drafts, settings, privacy switches) did not
/// land in time.
pub const EXIT_UNSAVED_TEXT: &str = "Một số thay đổi vừa làm chưa kịp lưu trước khi ứng dụng đóng (ví dụ bản nháp, danh sách hội thoại hoặc cài đặt). Lần mở sau, hãy kiểm tra lại các thay đổi đó.";

/// What exit must report, as the English log line: `None` when the thread writes settled and
/// the store jobs flushed in time.
#[must_use]
pub fn exit_report(threads_settled: bool, jobs_flushed: bool) -> Option<&'static str> {
    match (threads_settled, jobs_flushed) {
        (true, true) => None,
        (false, true) => Some("thread writes not settled before exit"),
        (true, false) => Some("store jobs not flushed before exit"),
        (false, false) => Some("thread writes not settled and store jobs not flushed before exit"),
    }
}

/// The writer shared by the whole app.
pub fn shared() -> &'static StoreJobs {
    static SHARED: OnceLock<StoreJobs> = OnceLock::new();
    SHARED.get_or_init(StoreJobs::start)
}
