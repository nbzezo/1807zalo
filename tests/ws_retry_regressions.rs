//! E3 (U2): "Thử lại" cuts short only the backoff wait it names (every wait has a unique id).
//! A stale press (during a handshake, while online, after recovery, or for a wait that ended
//! before delivery) or a second press for the same wait never shortens a later backoff; every attempt after a backoff is published as `Connecting`; a refused session,
//! a closed receiver or a superseded socket still stops the loop. In-memory websockets,
//! paused clock.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::sync::{mpsc, watch, Notify};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{accept_async, client_async, WebSocketStream};

use zalo_rust::socket::{
    encode_frame, reserve_active_owner, revoke_active_owner, run_link_loop_with_retry, LinkStatus,
    ReconnectSignal, SocketExit, SocketRole, WsEvent, CMD_AUTHEN,
};

type Ws = WebSocketStream<tokio::io::DuplexStream>;

/// The shortest first backoff (1 s base, jittered down to half).
const FIRST_BACKOFF_MIN: Duration = Duration::from_millis(500);
/// The shortest second backoff (2 s base, jittered down to half).
const SECOND_BACKOFF_MIN: Duration = Duration::from_millis(1000);
/// "At once" on the paused clock.
const AT_ONCE: Duration = Duration::from_millis(20);

async fn pair() -> (Ws, Ws) {
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    let server = tokio::spawn(async move { accept_async(server_io).await });
    let (client, _resp) = client_async("ws://fake.invalid/", client_io)
        .await
        .expect("in-memory handshake");
    let server = server.await.expect("join").expect("accept");
    (client, server)
}

fn authen(code: i64) -> Message {
    let envelope = json!({ "encrypt": 0, "data": json!({ "error_code": code }).to_string() });
    Message::Binary(encode_frame(CMD_AUTHEN, 1, 1, Some(&envelope)))
}

/// What the fake server does on one connection attempt.
#[derive(Clone, Copy)]
enum Step {
    /// The connection fails before the upgrade.
    Fail,
    /// Authenticate, then drop the connection.
    AuthClose,
    /// Hold the handshake until the gate opens, then authenticate and drop.
    GatedAuthClose,
    /// Authenticate, stay online until the gate opens, then drop.
    AuthHold,
    /// Never finish connecting.
    Hang,
}

struct Harness {
    attempts: watch::Receiver<Vec<Instant>>,
    status: watch::Receiver<LinkStatus>,
    retry: Arc<ReconnectSignal>,
    gate: Arc<Notify>,
    events: Option<mpsc::UnboundedReceiver<WsEvent>>,
    run: tokio::task::JoinHandle<SocketExit>,
}

fn start(script: Vec<Step>, role: SocketRole, owner: Option<u64>) -> Harness {
    let (attempts_tx, attempts) = watch::channel(Vec::new());
    let attempts_tx = Arc::new(attempts_tx);
    let gate = Arc::new(Notify::new());
    let server_gate = gate.clone();
    let connect = move |_idx: usize, _d: Instant| {
        let attempts_tx = attempts_tx.clone();
        let gate = server_gate.clone();
        let script = script.clone();
        async move {
            let mut n = 0usize;
            attempts_tx.send_modify(|v| {
                v.push(Instant::now());
                n = v.len();
            });
            match script.get(n - 1).copied().unwrap_or(Step::Hang) {
                Step::Fail => Err(SocketExit::Transport("refused".into())),
                Step::Hang => std::future::pending().await,
                step => {
                    if matches!(step, Step::GatedAuthClose) {
                        gate.notified().await;
                    }
                    let (client, mut server) = pair().await;
                    tokio::spawn(async move {
                        let _ = server.send(authen(0)).await;
                        if matches!(step, Step::AuthHold) {
                            gate.notified().await;
                        }
                        let _ = server.close(None).await;
                    });
                    Ok::<_, SocketExit>(client)
                }
            }
        }
    };
    let (tx, events) = mpsc::unbounded_channel();
    let (status_tx, status) = watch::channel(LinkStatus::Connecting);
    let retry = Arc::new(ReconnectSignal::new());
    let loop_retry = retry.clone();
    let run = tokio::spawn(async move {
        run_link_loop_with_retry(connect, &tx, role, owner, &status_tx, &loop_retry).await
    });
    Harness { attempts, status, retry, gate, events: Some(events), run }
}

impl Harness {
    async fn status_is(&mut self, want: LinkStatus) {
        tokio::time::timeout(Duration::from_secs(120), self.status.wait_for(|s| *s == want))
            .await
            .unwrap_or_else(|_| panic!("status {want:?}"))
            .expect("status sender alive");
    }

    async fn attempt(&mut self, n: usize) -> Instant {
        let v = tokio::time::timeout(Duration::from_secs(120), self.attempts.wait_for(|v| v.len() >= n))
            .await
            .unwrap_or_else(|_| panic!("attempt {n}"))
            .expect("connector alive");
        v[n - 1]
    }

    /// Wait for a backoff newer than wait `after`; returns its attempt number and wait id.
    async fn backoff_after(&mut self, after: u64) -> (u32, u64) {
        let s = tokio::time::timeout(
            Duration::from_secs(120),
            self.status.wait_for(|s| matches!(s, LinkStatus::Reconnecting { wait, .. } if *wait > after)),
        )
        .await
        .unwrap_or_else(|_| panic!("a backoff after wait {after}"))
        .expect("status sender alive")
        .clone();
        match s {
            LinkStatus::Reconnecting { attempt, wait } => (attempt, wait),
            other => panic!("not a backoff: {other:?}"),
        }
    }
}

#[tokio::test(start_paused = true)]
async fn retry_starts_the_next_attempt_at_once_and_publishes_connecting() {
    let mut h = start(vec![Step::AuthClose, Step::Hang], SocketRole::Passive, None);
    let (attempt, wait) = h.backoff_after(0).await;
    assert_eq!(attempt, 1);
    let entered = Instant::now();
    h.retry.request(wait);
    let second = h.attempt(2).await;
    assert!(second - entered < AT_ONCE, "retry must not wait out the backoff: {:?}", second - entered);
    assert_eq!(
        *h.status.borrow(),
        LinkStatus::Connecting,
        "an attempt in progress is not a backoff: no retry offered"
    );
    h.run.abort();
}

#[tokio::test(start_paused = true)]
async fn without_retry_the_backoff_is_kept() {
    let mut h = start(vec![Step::AuthClose, Step::Hang], SocketRole::Passive, None);
    h.backoff_after(0).await;
    let entered = Instant::now();
    let second = h.attempt(2).await;
    assert!(second - entered >= FIRST_BACKOFF_MIN, "the backoff still applies: {:?}", second - entered);
    assert_eq!(*h.status.borrow(), LinkStatus::Connecting);
    h.run.abort();
}

#[tokio::test(start_paused = true)]
async fn a_press_during_the_handshake_does_not_skip_the_next_backoff() {
    let mut h = start(vec![Step::AuthClose, Step::GatedAuthClose, Step::Hang], SocketRole::Passive, None);
    let (_, first) = h.backoff_after(0).await;
    h.retry.request(first);
    h.attempt(2).await;
    assert_eq!(*h.status.borrow(), LinkStatus::Connecting);
    h.retry.request(first);
    h.retry.request(first);
    h.gate.notify_one();
    let (_, second_wait) = h.backoff_after(first).await;
    let entered = Instant::now();
    let third = h.attempt(3).await;
    assert!(
        third - entered >= FIRST_BACKOFF_MIN,
        "presses during the handshake must not end wait {second_wait}: {:?}",
        third - entered
    );
    h.run.abort();
}

/// The reviewed race: the attempt counter resets after a successful sign-in, so a ticket from
/// the earlier outage names the same attempt number as the new backoff. Only its wait id
/// tells them apart.
#[tokio::test(start_paused = true)]
async fn a_stale_ticket_after_recovery_does_not_cut_the_new_backoff() {
    let mut h = start(vec![Step::AuthClose, Step::AuthClose, Step::Hang], SocketRole::Passive, None);
    let (attempt1, old) = h.backoff_after(0).await;
    h.attempt(2).await;
    let (attempt2, new) = h.backoff_after(old).await;
    assert_eq!((attempt1, attempt2), (1, 1), "the attempt number repeats after recovery");
    assert_ne!(old, new);
    let entered = Instant::now();
    h.retry.request(old);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(h.attempts.borrow().len(), 2, "the stale ticket ended nothing");
    h.retry.request(new);
    let third = h.attempt(3).await;
    assert!(third - entered < Duration::from_millis(100) + AT_ONCE, "its own ticket still works: {:?}", third - entered);
    h.run.abort();
}

#[tokio::test(start_paused = true)]
async fn a_press_while_online_does_not_skip_the_backoff_after_the_next_drop() {
    let mut h = start(vec![Step::AuthClose, Step::AuthHold, Step::Hang], SocketRole::Passive, None);
    let (_, first) = h.backoff_after(0).await;
    h.retry.request(first);
    h.status_is(LinkStatus::Online).await;
    h.retry.request(first);
    h.gate.notify_one();
    h.backoff_after(first).await;
    let entered = Instant::now();
    let third = h.attempt(3).await;
    assert!(third - entered >= FIRST_BACKOFF_MIN, "recovered then dropped: {:?}", third - entered);
    h.run.abort();
}

/// The other reviewed race: the supervisor validated a ticket for wait N, but the socket
/// finished wait N and entered wait N+1 before the request was delivered.
#[tokio::test(start_paused = true)]
async fn a_request_for_a_wait_that_already_ended_does_not_cut_the_next_one() {
    let mut h = start(vec![Step::AuthClose, Step::Fail, Step::Hang], SocketRole::Passive, None);
    let (_, validated) = h.backoff_after(0).await;
    let (attempt, current) = h.backoff_after(validated).await;
    assert_eq!(attempt, 2);
    let entered = Instant::now();
    h.retry.request(validated);
    let third = h.attempt(3).await;
    assert!(
        third - entered >= SECOND_BACKOFF_MIN,
        "wait {current} must not end for a request about wait {validated}: {:?}",
        third - entered
    );
    h.run.abort();
}

#[tokio::test(start_paused = true)]
async fn repeated_presses_cut_one_backoff_only() {
    let mut h = start(vec![Step::AuthClose, Step::Fail, Step::Hang], SocketRole::Passive, None);
    let (_, wait) = h.backoff_after(0).await;
    let entered = Instant::now();
    h.retry.request(wait);
    h.retry.request(wait);
    h.retry.request(wait);
    let second = h.attempt(2).await;
    assert!(second - entered < AT_ONCE, "the first backoff is cut: {:?}", second - entered);
    let third = h.attempt(3).await;
    assert!(
        third - second >= SECOND_BACKOFF_MIN,
        "the extra presses must not cut the next backoff: {:?}",
        third - second
    );
    h.run.abort();
}

#[tokio::test(start_paused = true)]
async fn a_closed_receiver_wins_over_a_pending_retry() {
    let mut h = start(vec![Step::AuthClose, Step::Hang], SocketRole::Passive, None);
    let (_, wait) = h.backoff_after(0).await;
    drop(h.events.take());
    h.retry.request(wait);
    let exit = tokio::time::timeout(Duration::from_secs(5), h.run)
        .await
        .expect("the loop stops")
        .expect("join");
    assert_eq!(exit, SocketExit::Closed("receiver dropped".into()));
    assert_eq!(h.attempts.borrow().len(), 1, "no new attempt for a dropped receiver");
}

#[tokio::test(start_paused = true)]
async fn a_superseded_socket_ignores_a_pending_retry() {
    let owner = reserve_active_owner();
    let mut h = start(vec![Step::AuthClose, Step::Hang], SocketRole::Active, Some(owner));
    let (_, wait) = h.backoff_after(0).await;
    revoke_active_owner();
    h.retry.request(wait);
    let exit = tokio::time::timeout(Duration::from_secs(5), h.run)
        .await
        .expect("the loop stops")
        .expect("join");
    assert_eq!(exit, SocketExit::Superseded);
    assert_eq!(h.attempts.borrow().len(), 1, "no new attempt for a superseded socket");
}

#[tokio::test(start_paused = true)]
async fn retry_does_not_resume_a_refused_session() {
    let connect = move |_idx: usize, _d: Instant| async move {
        let (client, mut server) = pair().await;
        tokio::spawn(async move {
            let _ = server.send(authen(600)).await;
            while server.next().await.is_some() {}
        });
        Ok::<_, SocketExit>(client)
    };
    let (tx, _events) = mpsc::unbounded_channel();
    let (status_tx, status) = watch::channel(LinkStatus::Connecting);
    let retry = ReconnectSignal::new();
    retry.request(1);
    let exit = tokio::time::timeout(
        Duration::from_secs(30),
        run_link_loop_with_retry(connect, &tx, SocketRole::Passive, None, &status_tx, &retry),
    )
    .await
    .expect("a refused session stops");
    assert_eq!(exit, SocketExit::AuthRejected { code: 600 });
    assert_eq!(*status.borrow(), LinkStatus::AuthRejected { code: 600 });
}
