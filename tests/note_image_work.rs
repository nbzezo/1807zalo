use anyhow::Result;
use std::future::Future;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};
use std::task::Poll;
use zalo_rust::note_image_work::ImageWork;

#[tokio::test]
async fn cancelled_queued_requests_never_start_and_reopen_is_independent() {
    let mut editor = ImageWork::default();
    let old = editor.permit();
    editor.reset();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    assert_eq!(
        old.run(move |_| counter.fetch_add(1, Ordering::SeqCst))
            .await,
        None
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(editor.permit().run(|_| 42).await, Some(42));
    drop(editor);
    assert!(old.is_cancelled());
}

#[tokio::test]
async fn reopen_waits_for_uninterruptible_decode_and_discards_old_result() -> Result<()> {
    let mut editor = ImageWork::default();
    let old = editor.permit();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let running = tokio::spawn(async move {
        old.run(move |_| {
            let _ = started_tx.send(());
            release_rx
                .recv_timeout(std::time::Duration::from_secs(5))
                .is_ok()
        })
        .await
    });
    started_rx.await?;
    editor.reset();
    let current = editor.permit();
    let mut next = Box::pin(current.run(|_| 7));
    std::future::poll_fn(|cx| {
        assert!(matches!(next.as_mut().poll(cx), Poll::Pending));
        Poll::Ready(())
    })
    .await;
    release_tx.send(())?;
    assert_eq!(running.await?, None);
    assert_eq!(next.await, Some(7));
    Ok(())
}

#[tokio::test]
async fn cancelling_waiter_does_not_wait_for_busy_decoder() -> Result<()> {
    let mut editor = ImageWork::default();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let permit = editor.permit();
    let running = tokio::spawn(async move {
        permit
            .run(move |_| {
                let _ = started_tx.send(());
                let _ = release_rx.recv_timeout(std::time::Duration::from_secs(5));
            })
            .await
    });
    started_rx.await?;
    let waiter = editor.permit();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let mut waiting = Box::pin(waiter.run(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    std::future::poll_fn(|cx| {
        assert!(matches!(waiting.as_mut().poll(cx), Poll::Pending));
        Poll::Ready(())
    })
    .await;
    editor.reset();
    assert_eq!(waiting.await, None);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    release_tx.send(())?;
    assert_eq!(running.await?, None);
    Ok(())
}

#[tokio::test]
async fn preview_batch_stops_between_images_and_preserves_failure_and_budget() -> Result<()> {
    let editor = Arc::new(Mutex::new(ImageWork::default()));
    let permit = editor
        .lock()
        .map_err(|_| anyhow::anyhow!("poisoned"))?
        .permit();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let owner = editor.clone();
    let result = permit
        .run(move |permit| {
            permit.previews(vec!["first".into(), "second".into()], |_| {
                counter.fetch_add(1, Ordering::SeqCst);
                if let Ok(mut editor) = owner.lock() {
                    editor.reset();
                }
                Ok::<_, ()>(1)
            })
        })
        .await;
    assert_eq!(result, None);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let current = editor
        .lock()
        .map_err(|_| anyhow::anyhow!("poisoned"))?
        .permit();
    let (images, failed) = current
        .run(|permit| {
            permit.previews((0..100).map(|n| n.to_string()).collect(), |path| {
                if path == "1" {
                    Err(())
                } else {
                    Ok(1)
                }
            })
        })
        .await
        .ok_or_else(|| anyhow::anyhow!("unexpected cancellation"))?;
    assert!(failed);
    assert_eq!(images.len(), zalo_rust::note_image::MAX_PREVIEWS - 1);
    drop(editor);
    assert!(current.is_cancelled());
    Ok(())
}

#[tokio::test]
async fn dropping_async_wait_keeps_admission_until_blocking_work_finishes() -> Result<()> {
    let editor = ImageWork::default();
    let permit = editor.permit();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let (finished_tx, finished_rx) = tokio::sync::oneshot::channel();
    let running = tokio::spawn(async move {
        permit
            .run(move |_| {
                let _ = started_tx.send(());
                let _ = release_rx.recv_timeout(std::time::Duration::from_secs(5));
                let _ = finished_tx.send(());
            })
            .await
    });
    started_rx.await?;
    running.abort();
    assert!(running.await.is_err());
    let current = editor.permit();
    let mut next = Box::pin(current.run(|_| 9));
    std::future::poll_fn(|cx| {
        assert!(matches!(next.as_mut().poll(cx), Poll::Pending));
        Poll::Ready(())
    })
    .await;
    release_tx.send(())?;
    finished_rx.await?;
    assert_eq!(next.await, Some(9));
    Ok(())
}

#[test]
fn gui_invalidates_image_work_only_at_editor_identity_boundaries() {
    use zalo_rust::app_core::model::notes::Notes;
    use zalo_rust::personal_notes::PersonalNote;
    let note = |account: &str| PersonalNote::new(account).unwrap();
    type Crossing = fn(&mut Notes);
    let boundaries: [(&str, Crossing); 5] = [
        ("the session ends", Notes::leave_account),
        ("another account is shown", |notes| notes.show_account("2002")),
        ("the editor closes", |notes| notes.close_editor("1001")),
        ("another note opens", |notes| notes.edit("1001", PersonalNote::new("1001").unwrap())),
        ("a task takes its place", Notes::suspend_editor),
    ];
    for (boundary, cross) in boundaries {
        let mut notes = Notes::default();
        notes.show_account("1001");
        notes.edit("1001", note("1001"));
        let permit = notes.editor.image_work.permit();
        notes.show_account("1001");
        assert!(!permit.is_cancelled(), "the same account is no boundary");
        cross(&mut notes);
        assert!(permit.is_cancelled(), "{boundary}");
    }
    let ui = include_str!("../src/gui/personal_notes.rs");
    assert!(ui.contains("permit: self.notes_ui.data.editor.image_work.permit()"));
    let viewer_close = ui
        .split("if let Some((key, focus)) = self.notes_ui.image_view.clone()")
        .nth(1)
        .and_then(|s| s.split("self.handle_note_file_input(ctx)").next())
        .unwrap_or_default();
    assert!(!viewer_close.is_empty() && !viewer_close.contains("stop_media()"));
}
