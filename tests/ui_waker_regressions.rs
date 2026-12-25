//! The frontend-neutral waker behind `GuiTx`: every queued event must wake the UI thread.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};

use zalo_rust::app_core::events::{GuiEvent, GuiTx};
use zalo_rust::app_core::UiWaker;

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

/// Background and shared code must not learn about a UI framework again.
#[test]
fn shared_code_does_not_depend_on_egui() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<_> = ["src/call.rs", "src/media.rs", "src/single_instance.rs"]
        .map(|file| root.join(file))
        .into();
    for folder in ["src/app_core", "src/app_core/model", "src/ui_core"] {
        let Ok(shared) = std::fs::read_dir(root.join(folder)) else {
            panic!("missing {folder}");
        };
        files.extend(shared.flatten().map(|entry| entry.path()).filter(|path| path.is_file()));
    }
    for expected in ["app_core/worker.rs", "app_core/model/lock.rs"] {
        assert!(files.iter().any(|file| file.ends_with(expected)));
    }
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else {
            panic!("cannot read {}", file.display());
        };
        assert!(!text.contains("egui"), "{} depends on egui", file.display());
        assert!(!text.contains("crate::gui"), "{} depends on the GUI", file.display());
    }
}
