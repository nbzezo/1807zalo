//! Large maps are looked at one at a time: loading one stops when the next is asked for, so zooming
//! through several levels does not wait for each of them.

use std::future::Future;

use tokio::sync::watch;

#[derive(Debug)]
pub struct MapTurns {
    latest: watch::Sender<u64>,
}

/// The right to load one large map until another is asked for.
#[derive(Debug)]
pub struct MapTurn {
    number: u64,
    latest: watch::Receiver<u64>,
}

impl Default for MapTurns {
    fn default() -> Self {
        Self { latest: watch::Sender::new(0) }
    }
}

impl MapTurns {
    /// Start a turn, which ends the one before.
    pub fn next(&self) -> MapTurn {
        let mut number = 0;
        self.latest.send_modify(|latest| {
            *latest = latest.wrapping_add(1);
            number = *latest;
        });
        MapTurn { number, latest: self.latest.subscribe() }
    }
}

impl MapTurn {
    /// Do `work`, or give it up with `None` once the turn is over.
    pub async fn during<T>(mut self, work: impl Future<Output = T>) -> Option<T> {
        let number = self.number;
        let over = async {
            if self.latest.wait_for(|latest| *latest != number).await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        tokio::select! {
            biased;
            () = over => None,
            done = work => Some(done),
        }
    }
}
