use anyhow::{Context, Result};
use chrono::{TimeZone, Utc};
use zalo_rust::{
    note_reminder_work::{ReminderJob, ReminderReply, ReminderWork},
    note_reminders::ReminderTarget,
    personal_notes::{NoteReminder, NoteRepeat, PersonalNote, PersonalNotes},
    personal_tasks::{PersonalTask, PersonalTasks, TaskKind, TaskPeriod, TaskRepeat, TaskState},
    store::MessageStore,
};

fn at(day: u32, hour: u32) -> Result<i64> {
    Ok(Utc
        .with_ymd_and_hms(2026, 12, day, hour, 0, 0)
        .single()
        .context("fixture time")?
        .timestamp_millis())
}
fn fixture(store: &MessageStore) -> Result<PersonalTask> {
    let mut task = PersonalTask::new("owner", TaskKind::Work)?;
    task.content.title = "Nhắc công việc".into();
    task.content.description = "Nội dung".into();
    task.content.due_at_ms = Some(at(1, 9)?);
    task.content.repeat = TaskRepeat::Daily;
    task.content.remind_before_ms = Some(3_600_000);
    PersonalTasks::new(&store.conn, "owner")?.save(&task, 1)
}

#[test]
fn durable_pending_retry_ack_skips_backlog_without_changing_revision() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let task = fixture(&store)?;
    let tasks = PersonalTasks::new(&store.conn, "owner")?;
    assert!(tasks.claim_due_reminders(at(1, 7)?, &Utc)?.is_empty());
    let claim = tasks.claim_due_reminders(at(1, 8)?, &Utc)?.remove(0);
    assert_eq!(claim.target, ReminderTarget::Task);
    assert_eq!(
        tasks.claim_due_reminders(at(5, 8)?, &Utc)?,
        vec![claim.clone()]
    );
    assert_eq!(tasks.load(task.id.context("id")?)?, Some(task.clone()));
    store.conn.execute_batch("CREATE TRIGGER fail_ack BEFORE UPDATE ON personal_task_reminder_deliveries BEGIN SELECT RAISE(ABORT,'fixture'); END;")?;
    assert!(tasks.acknowledge_reminder(&claim, at(5, 10)?).is_err());
    assert!(tasks.load_reminder_delivery(&claim)?.is_some());
    store.conn.execute_batch("DROP TRIGGER fail_ack")?;
    assert!(tasks.acknowledge_reminder(&claim, at(5, 10)?)?);
    assert!(!tasks.acknowledge_reminder(&claim, at(5, 11)?)?);
    assert!(tasks.claim_due_reminders(at(5, 11)?, &Utc)?.is_empty());
    let next = tasks.claim_due_reminders(at(6, 8)?, &Utc)?.remove(0);
    assert!(next.delivery_id > claim.delivery_id);
    assert!(tasks.load_reminder_delivery(&claim)?.is_none());
    assert_eq!(tasks.load(task.id.context("id")?)?, Some(task));
    Ok(())
}

#[test]
fn schedule_edit_rollback_and_terminal_period_veto_old_delivery() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let mut task = fixture(&store)?;
    let tasks = PersonalTasks::new(&store.conn, "owner")?;
    let old = tasks.claim_due_reminders(at(1, 8)?, &Utc)?.remove(0);
    task.content.remind_before_ms = Some(900_000);
    task.label_ids.push(999);
    assert!(tasks.save(&task, 2).is_err());
    assert!(tasks.load_reminder_delivery(&old)?.is_some());
    task.label_ids.clear();
    task = tasks.save(&task, 3)?;
    assert!(!tasks.acknowledge_reminder(&old, at(1, 9)?)?);
    let new = tasks.claim_due_reminders(at(1, 9)?, &Utc)?.remove(0);
    assert!(new.delivery_id > old.delivery_id);
    task.content.periods.push(TaskPeriod {
        at_ms: at(1, 9)?,
        state: TaskState::Completed,
    });
    task = tasks.save(&task, 4)?;
    assert!(tasks.load_reminder_delivery(&new)?.is_none());
    assert!(!tasks.acknowledge_reminder(&new, at(1, 10)?)?);
    assert!(tasks.claim_due_reminders(at(1, 10)?, &Utc)?.is_empty());
    let next = tasks.claim_due_reminders(at(2, 9)?, &Utc)?.remove(0);
    assert!(next.delivery_id > new.delivery_id);
    task.content.state = TaskState::Cancelled;
    tasks.save(&task, 5)?;
    assert!(tasks.load_reminder_delivery(&next)?.is_none());
    assert!(tasks.claim_due_reminders(at(3, 9)?, &Utc)?.is_empty());
    Ok(())
}

#[test]
fn shared_worker_receipts_distinguish_identical_note_task_ids_and_tokens() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let task = fixture(&store)?;
    let notes = PersonalNotes::new(&store.conn, "owner")?;
    let mut note = PersonalNote::new("owner")?;
    note.title = "Ghi chú riêng".into();
    note.reminder = Some(NoteReminder {
        due_at_ms: at(1, 8)?,
        repeat: NoteRepeat::Once,
        last_delivered_at_ms: None,
    });
    let note = notes.save(&note, 1)?;
    assert_eq!(note.id, task.id);
    let mut work = ReminderWork::default();
    let request = work.request("owner", 1);
    let ReminderReply::Pending(mut pending) =
        ReminderJob::Poll.execute(&store, &request, at(1, 8)?)?
    else {
        anyhow::bail!("reply");
    };
    assert_eq!(pending.len(), 2);
    let note = pending.remove(0).claim;
    let task = pending.remove(0).claim;
    assert_eq!(note.item_id, task.item_id);
    assert_eq!(note.delivery_id, task.delivery_id);
    assert_ne!(note.target, task.target);
    assert!(!work.begin_ack(&task));
    work.displayed(&note);
    assert!(work.begin_ack(&note));
    assert!(work.needs_display(&task));
    assert!(!work.begin_activation(&request, &task));
    work.displayed(&task);
    assert!(work.begin_ack(&task));
    assert!(work.begin_activation(&request, &task));
    assert_eq!(work.activation(&request), Some(&task));
    work.invalidate();
    assert!(!request.matches("owner", 1, true, false));
    let fresh = work.request("owner", 1);
    assert_eq!(work.activation(&fresh), Some(&task));
    assert!(notes.load_reminder_delivery(&task).is_err());
    assert!(PersonalTasks::new(&store.conn, "owner")?
        .load_reminder_delivery(&note)
        .is_err());
    assert!(matches!(
        ReminderJob::Acknowledge(task.clone()).execute(&store, &fresh, at(1, 8)?)?,
        ReminderReply::Acknowledged(_, true)
    ));
    assert!(matches!(
        ReminderJob::OpenTask(task.item_id).execute(&store, &fresh, at(1, 8)?)?,
        ReminderReply::OpenedTask(Some(_))
    ));
    work.reset();
    assert!(work.activation(&work.request("other", 2)).is_none());
    Ok(())
}

#[test]
fn claim_batch_failure_rolls_back_and_owner_isolation_holds() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    fixture(&store)?;
    fixture(&store)?;
    let tasks = PersonalTasks::new(&store.conn, "owner")?;
    store.conn.execute_batch("CREATE TRIGGER fail_second BEFORE INSERT ON personal_task_reminder_deliveries WHEN NEW.task_id=2 BEGIN SELECT RAISE(ABORT,'fixture'); END;")?;
    assert!(tasks.claim_due_reminders(at(1, 8)?, &Utc).is_err());
    assert_eq!(
        store.conn.query_row(
            "SELECT COUNT(*) FROM personal_task_reminder_deliveries",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        0
    );
    store.conn.execute_batch("DROP TRIGGER fail_second")?;
    let claims = tasks.claim_due_reminders(at(1, 8)?, &Utc)?;
    assert_eq!(claims.len(), 2);
    assert!(PersonalTasks::new(&store.conn, "other")?
        .claim_due_reminders(at(2, 8)?, &Utc)?
        .is_empty());
    assert!(PersonalTasks::new(&store.conn, "other")?
        .acknowledge_reminder(&claims[0], at(2, 8)?)
        .is_err());
    Ok(())
}

#[test]
fn nonterminal_state_and_text_edits_preserve_acknowledged_delivery() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let mut task = fixture(&store)?;
    let tasks = PersonalTasks::new(&store.conn, "owner")?;
    let claim = tasks.claim_due_reminders(at(1, 8)?, &Utc)?.remove(0);
    assert!(tasks.acknowledge_reminder(&claim, at(1, 8)?)?);
    for state in [TaskState::Doing, TaskState::Waiting, TaskState::Todo] {
        task.content.state = state;
        task.content.description.push_str(" Đã sửa");
        task = tasks.save(&task, 2)?;
        assert!(tasks.claim_due_reminders(at(1, 9)?, &Utc)?.is_empty());
    }
    assert_eq!(tasks.claim_due_reminders(at(2, 8)?, &Utc)?.len(), 1);
    Ok(())
}
