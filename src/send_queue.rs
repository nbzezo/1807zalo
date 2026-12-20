//! Per-(account, thread) send lanes (E5, A3).
//!
//! Every text send used to run in its own task, so two messages typed quickly into one
//! conversation could reach the server in the opposite order. Sends now queue on a lane keyed by
//! the account stamp and thread: one lane runs its jobs strictly one after another, in the
//! order they were submitted; different lanes run side by side. An idle lane ends by itself.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::FutureExt;
use tokio::sync::mpsc;

/// One queued send.
pub type Job = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// Which lane a send belongs to: the account (with its epoch) and the conversation.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LaneKey {
    pub uin: String,
    pub epoch: u64,
    pub thread_id: String,
}

impl LaneKey {
    pub fn new(origin: &crate::account_manager::AccountStamp, thread_id: &str) -> Self {
        Self {
            uin: origin.uin.clone(),
            epoch: origin.epoch,
            thread_id: thread_id.to_owned(),
        }
    }
}

type LaneMap = Arc<Mutex<HashMap<LaneKey, mpsc::UnboundedSender<Job>>>>;

/// The set of running lanes.
pub struct SendLanes {
    lanes: LaneMap,
    idle: Duration,
}

impl SendLanes {
    /// Lanes that end after `idle` without work.
    pub fn new(idle: Duration) -> Self {
        Self {
            lanes: Arc::new(Mutex::new(HashMap::new())),
            idle,
        }
    }

    /// Queue `job` behind everything already submitted for `key`. Must run inside a Tokio
    /// runtime. Submission order is run order, whatever the scheduler does afterwards.
    pub fn submit(&self, key: LaneKey, job: Job) {
        let mut lanes = self.lanes.lock().unwrap_or_else(|e| e.into_inner());
        let job = match lanes.get(&key) {
            Some(tx) => match tx.send(job) {
                Ok(()) => return,
                Err(mpsc::error::SendError(job)) => job,
            },
            None => job,
        };
        let (tx, rx) = mpsc::unbounded_channel();
        if tx.send(job).is_err() {
            return;
        }
        lanes.insert(key.clone(), tx);
        tokio::spawn(run_lane(key, rx, self.lanes.clone(), self.idle));
    }

    /// How many lanes are running (for tests and diagnostics).
    pub fn lane_count(&self) -> usize {
        self.lanes.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

async fn run_lane(key: LaneKey, mut rx: mpsc::UnboundedReceiver<Job>, lanes: LaneMap, idle: Duration) {
    loop {
        match tokio::time::timeout(idle, rx.recv()).await {
            Ok(Some(job)) => {
                if std::panic::AssertUnwindSafe(job).catch_unwind().await.is_err() {
                    crate::logger::log_error("send_queue", "a queued send panicked; the lane goes on");
                }
            }
            Ok(None) => break,
            Err(_) => {
                let mut map = lanes.lock().unwrap_or_else(|e| e.into_inner());
                if rx.is_empty() {
                    map.remove(&key);
                    break;
                }
            }
        }
    }
}

/// The app's send lanes; an idle lane ends after a minute.
pub fn lanes() -> &'static SendLanes {
    static LANES: std::sync::OnceLock<SendLanes> = std::sync::OnceLock::new();
    LANES.get_or_init(|| SendLanes::new(Duration::from_secs(60)))
}
