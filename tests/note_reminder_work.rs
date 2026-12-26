use anyhow::{Context, Result};
use zalo_rust::{
    note_reminder_work::{
        ReminderJob, ReminderPreview, ReminderReply, ReminderRequest, ReminderWork,
    },
    personal_notes::{NoteReminder, NoteRepeat, PersonalNote, PersonalNotes},
    store::MessageStore,
};

fn fixture() -> Result<(MessageStore, PersonalNote)> {
    let store = MessageStore::open(":memory:")?;
    let notes = PersonalNotes::new(&store.conn, "owner")?;
    let mut note = PersonalNote::new("owner")?;
    note.title = "Lịch riêng".into();
    note.body = "Nội dung đang sửa".into();
    note.reminder = Some(NoteReminder {
        due_at_ms: 1000,
        repeat: NoteRepeat::Once,
        last_delivered_at_ms: None,
    });
    let note = notes.save(&note, 500)?;
    Ok((store, note))
}

fn poll(store: &MessageStore, request: &ReminderRequest, now: i64) -> Result<Vec<ReminderPreview>> {
    match ReminderJob::Poll.execute(store, request, now)? {
        ReminderReply::Pending(pending) => Ok(pending),
        _ => anyhow::bail!("Unexpected reminder reply"),
    }
}

#[test]
fn receipt_is_required_and_ack_failure_retries_without_redisplay() -> Result<()> {
    let (store, note) = fixture()?;
    let mut work = ReminderWork::default();
    let request = work.request("owner", 7);
    let pending = poll(&store, &request, 2000)?;
    let claim = &pending.first().context("Missing delivery")?.claim;
    assert!(work.needs_display(claim));
    assert!(!work.begin_ack(claim));
    assert_eq!(
        PersonalNotes::new(&store.conn, "owner")?.load(note.id.context("Missing note")?)?,
        Some(note.clone())
    );
    work.displayed(claim);
    assert!(!work.needs_display(claim));
    assert!(work.begin_ack(claim));
    assert!(!work.begin_ack(claim));
    store.conn.execute_batch("CREATE TRIGGER fail_ack BEFORE UPDATE ON personal_note_reminder_deliveries BEGIN SELECT RAISE(ABORT,'fake failure'); END;")?;
    assert!(ReminderJob::Acknowledge(claim.clone())
        .execute(&store, &request, 3000)
        .is_err());
    work.finish_ack(claim);
    let retry = poll(&store, &request, 6000)?;
    let retry_claim = &retry.first().context("Missing retry")?.claim;
    assert_eq!(claim, retry_claim);
    assert!(!work.needs_display(retry_claim));
    assert!(work.begin_ack(retry_claim));
    store.conn.execute_batch("DROP TRIGGER fail_ack;")?;
    assert!(matches!(
        ReminderJob::Acknowledge(retry_claim.clone()).execute(&store, &request, 7000)?,
        ReminderReply::Acknowledged(_, true)
    ));
    work.finish_ack(retry_claim);
    assert!(poll(&store, &request, 8000)?.is_empty());
    assert_eq!(
        PersonalNotes::new(&store.conn, "owner")?.load(note.id.context("Missing note")?)?,
        Some(note)
    );
    Ok(())
}

#[test]
fn local_cancel_invalidates_queued_reply_and_fresh_read_vetoes_old_token() -> Result<()> {
    let (store, mut note) = fixture()?;
    let mut work = ReminderWork::default();
    let request = work.request("owner", 1);
    let pending = poll(&store, &request, 2000)?;
    let claim = &pending.first().context("Missing delivery")?.claim;
    note.reminder = None;
    PersonalNotes::new(&store.conn, "owner")?.save(&note, 3000)?;
    work.invalidate();
    assert!(!request.matches("owner", 1, true, false));
    assert!(PersonalNotes::new(&store.conn, "owner")?
        .load_reminder_delivery(claim)?
        .is_none());
    let next = work.request("owner", 1);
    assert!(poll(&store, &next, 4000)?.is_empty());
    assert!(matches!(
        ReminderJob::Acknowledge(claim.clone()).execute(&store, &next, 4000)?,
        ReminderReply::Acknowledged(_, false)
    ));
    Ok(())
}

#[test]
fn account_epoch_login_switch_and_invalidation_gate_results() -> Result<()> {
    let mut work = ReminderWork::default();
    let request = work.request("owner", 9);
    assert!(request.matches("owner", 9, true, false));
    for (owner, epoch, logged_in, switching) in [
        ("other", 9, true, false),
        ("owner", 10, true, false),
        ("owner", 9, false, false),
        ("owner", 9, true, true),
    ] {
        assert!(!request.matches(owner, epoch, logged_in, switching));
    }
    work.polling = true;
    work.opening = true;
    work.reset();
    assert!(!work.polling && !work.opening);
    assert!(!request.matches("owner", 9, true, false));
    let (store, _) = fixture()?;
    assert!(ReminderJob::Poll.execute(&store, &request, 2000).is_err());
    assert!(poll(&store, &work.request("other", 10), 2000)?.is_empty());
    Ok(())
}

#[test]
fn changed_schedule_uses_new_token_and_replayed_snapshot_cannot_redisplay() -> Result<()> {
    let (store, mut note) = fixture()?;
    let mut work = ReminderWork::default();
    let request = work.request("owner", 1);
    let old = poll(&store, &request, 2000)?.remove(0).claim;
    work.displayed(&old);
    work.invalidate();
    assert!(!work.needs_display(&old));
    note.reminder
        .as_mut()
        .context("Missing reminder")?
        .due_at_ms = 3000;
    PersonalNotes::new(&store.conn, "owner")?.save(&note, 2500)?;
    let new = poll(&store, &work.request("owner", 1), 4000)?
        .remove(0)
        .claim;
    assert!(new.delivery_id > old.delivery_id);
    assert!(work.needs_display(&new));
    work.displayed(&new);
    assert!(!work.needs_display(&old));
    assert!(!work.begin_ack(&old));
    work.reset();
    assert!(work.needs_display(&new));
    Ok(())
}

#[test]
fn activation_reads_current_content_after_ack_and_refuses_trash_or_other_owner() -> Result<()> {
    let (store, mut note) = fixture()?;
    let work = ReminderWork::default();
    let request = work.request("owner", 1);
    let claim = poll(&store, &request, 2000)?.remove(0).claim;
    ReminderJob::Acknowledge(claim).execute(&store, &request, 3000)?;
    note.body = "Nội dung mới sau thông báo".into();
    note.archived = true;
    let notes = PersonalNotes::new(&store.conn, "owner")?;
    note = notes.save(&note, 4000)?;
    let id = note.id.context("Missing note")?;
    assert!(
        matches!(ReminderJob::Open(id).execute(&store, &request, 5000)?, ReminderReply::Opened(Some(ref opened)) if opened == &note)
    );
    assert!(matches!(
        ReminderJob::Open(id).execute(&store, &work.request("other", 1), 5000)?,
        ReminderReply::Opened(None)
    ));
    note.deleted_at_ms = Some(5000);
    notes.save(&note, 5000)?;
    assert!(matches!(
        ReminderJob::Open(id).execute(&store, &request, 6000)?,
        ReminderReply::Opened(None)
    ));
    Ok(())
}

#[tokio::test]
async fn blocking_result_is_discarded_when_owner_changes_during_read() -> Result<()> {
    let mut work = ReminderWork::default();
    let request = work.request("owner", 1);
    let permit = request.permit.clone();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let task = tokio::spawn(async move {
        permit
            .run(move |_| -> Result<_> {
                let (store, _) = fixture()?;
                let pending = poll(&store, &request, 2000)?;
                let _ = started_tx.send(());
                release_rx.recv()?;
                Ok(pending)
            })
            .await
    });
    started_rx.await?;
    work.reset();
    release_tx.send(())?;
    assert!(task.await?.is_none());
    Ok(())
}

#[test]
fn activation_survives_failed_save_and_retries_with_fresh_content_after_ack() -> Result<()> {
    let (store, note) = fixture()?;
    let notes = PersonalNotes::new(&store.conn, "owner")?;
    let mut work = ReminderWork::default();
    let request = work.request("owner", 7);
    let claim = poll(&store, &request, 2000)?.remove(0).claim;
    assert!(!work.begin_activation(&request, &claim));
    work.displayed(&claim);
    ReminderJob::Acknowledge(claim.clone()).execute(&store, &request, 2100)?;
    assert!(work.begin_activation(&request, &claim));
    let mut draft = zalo_rust::note_draft::NoteDraft::new(note);
    draft.note.body = "Bản nháp phải giữ khi lỗi".into();
    draft.changed(2200);
    let original = draft.note.clone();
    store.conn.execute_batch("CREATE TRIGGER fail_save BEFORE UPDATE ON personal_notes BEGIN SELECT RAISE(ABORT,'fake save failure'); END;")?;
    work.invalidate();
    assert!(draft.flush("owner", |n| notes.save(n, 2300)).is_err());
    assert_eq!(draft.note, original);
    assert!(draft.dirty && draft.error.is_some());
    assert!(!request.matches("owner", 7, true, false));
    let retry = work.request("owner", 7);
    assert_eq!(work.activation(&retry), Some(&claim));
    assert!(!work.needs_display(&claim));
    assert!(poll(&store, &retry, 2400)?.is_empty());
    store.conn.execute_batch("DROP TRIGGER fail_save;")?;
    work.invalidate();
    draft.flush("owner", |n| notes.save(n, 2500))?;
    assert!(!draft.dirty);
    let fresh = work.request("owner", 7);
    assert_eq!(work.activation(&fresh), Some(&claim));
    assert!(
        matches!(ReminderJob::Open(claim.item_id).execute(&store, &fresh, 2600)?,
        ReminderReply::Opened(Some(n)) if n.body == original.body)
    );
    work.cancel_activation();
    assert!(work.activation(&fresh).is_none());
    Ok(())
}

#[test]
fn activation_rejects_stale_scope_and_close_or_suspend_cancels_queued_open() -> Result<()> {
    let (store, _) = fixture()?;
    let mut work = ReminderWork::default();
    let request = work.request("owner", 3);
    let claim = poll(&store, &request, 2000)?.remove(0).claim;
    work.displayed(&claim);
    assert!(!work.begin_activation(&work.request("other", 3), &claim));
    assert!(work.begin_activation(&request, &claim));
    assert!(work.activation(&work.request("other", 3)).is_none());
    assert!(work.activation(&work.request("owner", 4)).is_none());
    work.invalidate();
    assert!(work.activation(&request).is_none());
    assert!(!work.begin_activation(&request, &claim));
    let retry = work.request("owner", 3);
    assert!(work.activation(&retry).is_some());
    work.cancel_activation();
    work.invalidate();
    assert!(ReminderJob::Open(claim.item_id)
        .execute(&store, &retry, 3000)
        .is_err());
    assert!(work.activation(&work.request("owner", 3)).is_none());
    assert!(work.begin_activation(&work.request("owner", 3), &claim));
    work.reset();
    assert!(work.activation(&work.request("owner", 3)).is_none());
    Ok(())
}

#[test]
fn activation_read_is_invalid_after_new_dirty_save_and_retry_vetoes_trash() -> Result<()> {
    let (store, note) = fixture()?;
    let mut work = ReminderWork::default();
    let request = work.request("owner", 1);
    let claim = poll(&store, &request, 2000)?.remove(0).claim;
    work.displayed(&claim);
    assert!(work.begin_activation(&request, &claim));
    assert!(matches!(
        ReminderJob::Open(claim.item_id).execute(&store, &request, 2100)?,
        ReminderReply::Opened(Some(_))
    ));
    let notes = PersonalNotes::new(&store.conn, "owner")?;
    let mut draft = zalo_rust::note_draft::NoteDraft::new(note);
    draft.note.deleted_at_ms = Some(2200);
    draft.changed(2200);
    work.invalidate();
    draft.flush("owner", |n| notes.save(n, 2300))?;
    assert!(!request.matches("owner", 1, true, false));
    let retry = work.request("owner", 1);
    assert!(work.activation(&retry).is_some());
    assert!(matches!(
        ReminderJob::Open(claim.item_id).execute(&store, &retry, 2400)?,
        ReminderReply::Opened(None)
    ));
    work.cancel_activation();
    assert!(work.activation(&retry).is_none());
    Ok(())
}

#[test]
fn popup_wiring_keeps_owner_bound_worker_receipt_and_parked_window_paths() {
    let worker = include_str!("../src/app_core/worker.rs").replace("\r\n", "\n");
    let gui = include_str!("../src/gui.rs").replace("\r\n", "\n");
    let ui = include_str!("../src/gui/personal_notes.rs").replace("\r\n", "\n");
    let job = worker
        .split("WorkerCmd::NoteReminder { request, job } =>")
        .nth(1)
        .and_then(|s| s.split("WorkerCmd::NoteHistory").next())
        .unwrap_or_default();
    assert!(job.contains("open_for_backup_account(&read_request.account)"));
    assert!(job.contains("request.permit.run"));
    assert!(gui.contains("if parked && !self.allow_quit"));
    assert!(ui.contains(".with_active(false)"));
    assert!(
        ui.contains("rendered = class == egui::ViewportClass::Immediate && !vp_ctx.will_discard()")
    );
    assert!(ui.contains("if rendered && self.notes_ui.data.reminders.work.needs_display"));
    assert!(ui.contains("self.restore_windows_tray(ctx)"));
    assert!(ui.contains("!self.is_parked_in_windows_tray() && self.acct.thread_data.incoming_popup.is_some()"));
    assert!(ui.contains("self.flush_personal_note()"));
    assert!(ui.contains("|| self.notes_ui.data.reminders.is_over(&popup, ctx.input(|i| i.time))"));
    assert!(ui.contains("popup_window_visible(TITLE)"));
    assert!(gui.contains("get_window_rect(hwnd).is_some_and"));
    let activation = ui
        .split("ReminderReply::Opened(Some(note)) =>")
        .nth(1)
        .and_then(|s| s.split("ReminderReply::Opened(None)").next())
        .unwrap_or_default();
    let guard = activation.find("self.notes_ui.data.editor.picking.is_some()");
    let flush = activation.find("if !self.flush_personal_note()");
    let recheck = activation.find("if !self.note_reminder_request_current(&request)");
    let edit = activation.find("self.edit_personal_note(ctx, note)");
    assert!(guard < flush && flush < recheck && recheck < edit);
    assert!(guard.is_some() && flush.is_some() && recheck.is_some() && edit.is_some());
}
