//! The frontend-neutral waker behind `GuiTx`: every queued event must wake the UI thread.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};

use zalo_rust::app_core::UiWaker;
use zalo_rust::gui::{GuiEvent, GuiTx};

#[test]
fn every_send_wakes_the_frontend_once_after_queueing() {
    let (tx, rx) = mpsc::channel();
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    let gui_tx = GuiTx::new(
        tx,
        UiWaker::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }),
    );

    let other = gui_tx.clone();
    let sender = std::thread::spawn(move || other.send(GuiEvent::StatusUpdate("x".into())).is_ok());
    assert!(matches!(sender.join(), Ok(true)));
    assert!(matches!(rx.try_recv(), Ok(GuiEvent::StatusUpdate(_))));
    assert_eq!(wakes.load(Ordering::SeqCst), 1);

    gui_tx.wake();
    assert_eq!(wakes.load(Ordering::SeqCst), 2);
    assert!(rx.try_recv().is_err(), "wake queues no event");
}

#[test]
fn an_egui_context_is_woken_through_the_neutral_waker() {
    let ctx = eframe::egui::Context::default();
    let repaints = Arc::new(AtomicUsize::new(0));
    let counter = repaints.clone();
    ctx.set_request_repaint_callback(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    UiWaker::from(&ctx).wake();
    assert_eq!(repaints.load(Ordering::SeqCst), 1);
}

#[test]
fn decoders_follow_the_texture_limit_of_the_frontend() {
    assert_eq!(zalo_rust::app_core::max_texture_side(), 2048);
    zalo_rust::app_core::set_max_texture_side(1024);
    assert_eq!(zalo_rust::app_core::max_texture_side(), 1024);
}

/// Background code must not learn about a UI framework again.
#[test]
fn background_code_takes_no_egui_context() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for file in [
        "src/app_core/mod.rs",
        "src/app_core/waker.rs",
        "src/call.rs",
        "src/media.rs",
        "src/single_instance.rs",
        "src/gui/tray.rs",
        "src/gui/windows_tray.rs",
        "src/gui/worker.rs",
    ] {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else {
            panic!("missing {file}");
        };
        assert!(!text.contains("egui::Context"), "{file} takes an egui::Context");
        assert!(!text.contains("request_repaint"), "{file} repaints directly");
    }
}
