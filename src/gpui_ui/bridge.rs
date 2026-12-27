//! Carries worker events into the GPUI event loop.
//!
//! Background threads send through [`GuiTx`], which wakes [`pump`]. It hands the events to a view
//! on the interface thread, at most [`EVENT_BUDGET`] at a time so that a burst cannot freeze the
//! window.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, Task, Window};
use tokio::sync::Notify;

use crate::app_core::events::{GuiEvent, GuiTx};
use crate::app_core::model::arrivals::fold_live_batch;
use crate::app_core::UiWaker;
use crate::event_budget::{coalesce_following, EventBudget, EVENT_BUDGET, MAX_COALESCED};

/// Pause between two passes over a long queue, for the window to paint and take input.
const BREATHER: Duration = Duration::from_millis(1);

/// Receiving end of [`GuiTx`].
pub struct EventSource {
    events: Receiver<GuiEvent>,
    /// Taken out of `events` but still to be handled, before the rest.
    next: Cell<Option<GuiEvent>>,
    wake: Arc<Notify>,
    sender: GuiTx,
}

/// A sender for background threads and the source its events come out of.
pub fn event_channel() -> (GuiTx, EventSource) {
    let (tx, events) = channel();
    let wake = Arc::new(Notify::new());
    let waker = wake.clone();
    let sender = GuiTx::new(tx, UiWaker::new(move || waker.notify_one()));
    (sender.clone(), EventSource { events, next: Cell::default(), wake, sender })
}

impl EventSource {
    /// For work that the interface itself has done in the background.
    pub fn sender(&self) -> &GuiTx {
        &self.sender
    }

    /// Hand over queued events until `budget` has passed, at least one. Returns whether it
    /// stopped before the queue was empty.
    pub fn drain(&self, budget: Duration, mut handle: impl FnMut(GuiEvent)) -> bool {
        let budget = EventBudget::new(Instant::now(), budget);
        for handled in 0.. {
            if budget.exhausted(Instant::now(), handled) {
                return true;
            }
            let Some(event) = self.take() else {
                return false;
            };
            handle(event);
        }
        false
    }

    fn take(&self) -> Option<GuiEvent> {
        self.next.take().or_else(|| self.events.try_recv().ok())
    }

    /// `event` together with the live batches queued right behind it, when all of them concern
    /// conversations that are `listed`.
    pub fn with_followers(&self, mut event: GuiEvent, listed: impl Fn(&str) -> bool) -> GuiEvent {
        if matches!(event, GuiEvent::LiveThreadsUpdated { .. }) {
            let fold = |into: &mut GuiEvent, next| fold_live_batch(into, next, &listed);
            self.next.set(coalesce_following(&mut event, || self.take(), fold, MAX_COALESCED));
        }
        event
    }

    /// Wait until something was sent or woke the interface since the last call.
    pub async fn woken(&self) {
        self.wake.notified().await;
    }
}

/// Give `view` every event of `source`, and draw it again when woken without one, while its window is open and the returned task is kept.
pub fn pump<V: 'static>(
    source: Rc<EventSource>,
    handle: fn(&mut V, GuiEvent, &mut Window, &mut Context<V>),
    window: &Window,
    cx: &mut Context<V>,
) -> Task<()> {
    cx.spawn_in(window, async move |view, cx| loop {
        source.woken().await;
        loop {
            let pass = view.update_in(cx, |view, window, cx| {
                let mut bare = true;
                let more = source.drain(EVENT_BUDGET, |event| {
                    bare = false;
                    handle(view, event, window, cx);
                });
                if bare {
                    cx.notify();
                }
                more
            });
            match pass {
                Ok(true) => cx.background_executor().timer(BREATHER).await,
                Ok(false) => break,
                Err(_) => return,
            }
        }
    })
}
