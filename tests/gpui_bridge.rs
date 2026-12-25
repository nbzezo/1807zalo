//! Events of background threads on their way into the GPUI frontend.
#![cfg(feature = "ui-gpui")]

use std::time::Duration;

use zalo_rust::app_core::events::GuiEvent;
use zalo_rust::gpui_ui::bridge::event_channel;

const LONG: Duration = Duration::from_secs(60);

fn text_of(event: GuiEvent) -> String {
    match event {
        GuiEvent::StatusUpdate(text) => text,
        _ => String::from("another event"),
    }
}

#[test]
fn events_come_out_in_order_and_empty_the_queue() {
    let (tx, source) = event_channel();
    for text in ["một", "hai", "ba"] {
        assert!(tx.send(GuiEvent::StatusUpdate(text.into())).is_ok());
    }
    let mut seen = Vec::new();
    assert!(!source.drain(LONG, |event| seen.push(text_of(event))));
    assert_eq!(seen, ["một", "hai", "ba"]);
}

#[test]
fn a_spent_budget_handles_one_event_and_reports_the_rest() {
    let (tx, source) = event_channel();
    for text in ["một", "hai"] {
        assert!(tx.send(GuiEvent::StatusUpdate(text.into())).is_ok());
    }
    let mut seen = Vec::new();
    assert!(source.drain(Duration::ZERO, |event| seen.push(text_of(event))));
    assert_eq!(seen, ["một"]);
    assert!(source.drain(Duration::ZERO, |event| seen.push(text_of(event))));
    assert!(!source.drain(Duration::ZERO, |event| seen.push(text_of(event))));
    assert_eq!(seen, ["một", "hai"]);
}

#[test]
fn a_wake_before_the_wait_is_not_lost() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    let (tx, source) = event_channel();
    let sender = std::thread::spawn(move || {
        tx.wake();
        tx.wake();
    });
    sender.join().unwrap();
    runtime.block_on(async {
        assert!(tokio::time::timeout(LONG, source.woken()).await.is_ok());
        let again = tokio::time::timeout(Duration::from_millis(20), source.woken()).await;
        assert!(again.is_err(), "many wake-ups before a pass count as one");
    });
}
