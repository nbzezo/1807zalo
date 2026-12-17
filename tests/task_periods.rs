use anyhow::{Context, Result};
use chrono::{TimeZone, Utc};
use zalo_rust::{
    personal_tasks::{PersonalTask, PersonalTasks, TaskKind, TaskRepeat, TaskState},
    store::MessageStore,
    task_calendar::{self, period_state},
    task_work::{TaskJob, TaskReply, TaskWork},
};

fn at(month: u32, day: u32, hour: u32) -> Result<i64> {
    Ok(Utc
        .with_ymd_and_hms(2026, month, day, hour, 0, 0)
        .single()
        .context("fixture time")?
        .timestamp_millis())
}

fn recurring() -> Result<PersonalTask> {
    let mut task = PersonalTask::new("1001", TaskKind::Work)?;
    task.content.title = "Lịch tháng".into();
    task.content.due_at_ms = Some(at(1, 31, 9)?);
    task.content.repeat = TaskRepeat::Monthly;
    Ok(task)
}

#[test]
fn calendar_expands_original_month_day_and_half_open_appointments() -> Result<()> {
    let task = recurring()?;
    let events = task_calendar::occurrences(&task, at(2, 1, 0)?, at(4, 1, 0)?, &Utc)?;
    assert_eq!(events, vec![at(2, 28, 9)?, at(3, 31, 9)?]);
    let mut appointment = task.clone();
    appointment.content.kind = TaskKind::Appointment;
    appointment.content.repeat = TaskRepeat::Daily;
    appointment.content.start_at_ms = Some(at(1, 1, 23)?);
    appointment.content.due_at_ms = Some(at(1, 2, 0)?);
    assert_eq!(
        task_calendar::occurrences(&appointment, at(1, 2, 0)?, at(1, 3, 0)?, &Utc)?,
        vec![at(1, 2, 23)?]
    );
    let projected = task_calendar::project(&appointment, at(1, 2, 23)?)?;
    assert_eq!(projected.content.due_at_ms, Some(at(1, 3, 0)?));
    let mut start_only = task;
    start_only.content.start_at_ms = start_only.content.due_at_ms.take();
    assert!(task_calendar::occurrences(&start_only, at(2, 1, 0)?, at(3, 1, 0)?, &Utc)?.is_empty());
    Ok(())
}

#[test]
fn completion_and_cancellation_are_per_period_durable_and_revision_guarded() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&store.conn, "1001")?;
    let saved = tasks.save(&recurring()?, 1)?;
    let id = saved.id.context("fixture id")?;
    let mut work = TaskWork::default();
    let request = work.begin("1001", 1);
    let job = TaskJob::Period {
        id,
        revision: saved.revision,
        at_ms: at(2, 28, 9)?,
        state: Some(TaskState::Completed),
    };
    let TaskReply::Saved(done) = job.execute(&store, &request, 2)? else {
        anyhow::bail!("reply");
    };
    assert_eq!(done.content.state, TaskState::Todo);
    assert_eq!(period_state(&done, at(2, 28, 9)?), TaskState::Completed);
    assert_eq!(period_state(&done, at(3, 31, 9)?), TaskState::Todo);
    assert_eq!(
        task_calendar::next_occurrence(&done, at(2, 28, 9)?, &Utc)?,
        Some(at(3, 31, 9)?)
    );
    assert!(job.execute(&store, &request, 3).is_err());
    let reopen = TaskJob::Period {
        id,
        revision: done.revision,
        at_ms: at(2, 28, 9)?,
        state: None,
    };
    store.conn.execute_batch("CREATE TRIGGER fail_period BEFORE UPDATE ON personal_tasks BEGIN SELECT RAISE(ABORT,'fixture'); END;")?;
    assert!(reopen.execute(&store, &request, 3).is_err());
    assert_eq!(
        period_state(&tasks.load(id)?.context("task")?, at(2, 28, 9)?),
        TaskState::Completed
    );
    store.conn.execute_batch("DROP TRIGGER fail_period")?;
    let TaskReply::Saved(open) = reopen.execute(&store, &request, 4)? else {
        anyhow::bail!("reply");
    };
    assert!(open.content.periods.is_empty());
    let cancel = TaskJob::Period {
        id,
        revision: open.revision,
        at_ms: at(3, 31, 9)?,
        state: Some(TaskState::Cancelled),
    };
    cancel.execute(&store, &request, 5)?;
    let loaded = PersonalTasks::new(&store.conn, "1001")?
        .load(id)?
        .context("task")?;
    assert_eq!(period_state(&loaded, at(3, 31, 9)?), TaskState::Cancelled);
    assert_eq!(period_state(&loaded, at(4, 30, 9)?), TaskState::Todo);
    let invalid = TaskJob::Period {
        id,
        revision: loaded.revision,
        at_ms: at(3, 30, 9)?,
        state: Some(TaskState::Completed),
    };
    assert!(invalid.execute(&store, &request, 6).is_err());
    let foreign = work.begin("1002", 2);
    assert!(cancel.execute(&store, &foreign, 6).is_err());
    Ok(())
}

#[test]
fn older_task_json_defaults_periods_and_corruption_fails_closed() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&store.conn, "1001")?;
    let saved = tasks.save(&recurring()?, 1)?;
    let mut content = serde_json::to_value(&saved.content)?;
    content
        .as_object_mut()
        .context("content")?
        .remove("periods");
    store.conn.execute(
        "UPDATE personal_tasks SET content_json=?1",
        [content.to_string()],
    )?;
    assert!(tasks
        .load(saved.id.context("id")?)?
        .context("task")?
        .content
        .periods
        .is_empty());
    content["periods"] = serde_json::json!([{"at_ms": -1, "state": "Completed"}]);
    store.conn.execute(
        "UPDATE personal_tasks SET content_json=?1",
        [content.to_string()],
    )?;
    assert!(tasks.load(saved.id.context("id")?).is_err());
    Ok(())
}

#[test]
fn editing_description_keeps_original_source_quote_and_roundtrips() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&store.conn, "1001")?;
    let mut task = recurring()?;
    task.content.source = Some(zalo_rust::personal_notes::MessageSource {
        thread_id: "thread".into(),
        message_id: "message".into(),
        file_id: None,
        display_name: "Tin nhắn văn bản".into(),
    });
    let original = "Nội dung gốc tiếng Việt ".repeat(30);
    task.content.source_quote = Some(zalo_rust::task_editor::message_quote(&original));
    let quote = task.content.source_quote.clone();
    assert_eq!(quote.as_ref().context("quote")?.chars().count(), 240);
    let task = tasks.save(&task, 1)?;
    let mut editor = zalo_rust::task_editor::TaskEditor::new(task);
    editor.task.content.description = "Mô tả người dùng đã sửa".into();
    let (token, payload) = editor.prepare_save()?;
    let saved = tasks.save_once(&payload, 2, &token)?;
    assert_eq!(saved.content.source_quote, quote);
    assert_eq!(saved.content.description, "Mô tả người dùng đã sửa");
    assert_eq!(tasks.load(saved.id.context("id")?)?, Some(saved));
    Ok(())
}

#[test]
fn overlapping_periods_are_individually_visible_and_filtered_by_their_state() -> Result<()> {
    let mut task = recurring()?;
    task.content.kind = TaskKind::Appointment;
    task.content.repeat = TaskRepeat::Daily;
    task.content.start_at_ms = Some(at(1, 1, 9)?);
    task.content.due_at_ms = Some(at(1, 3, 9)?);
    task.content
        .periods
        .push(zalo_rust::personal_tasks::TaskPeriod {
            at_ms: at(1, 1, 9)?,
            state: TaskState::Completed,
        });
    let date = chrono::NaiveDate::from_ymd_opt(2026, 1, 2).context("date")?;
    let filter = zalo_rust::personal_tasks::TaskFilter::default();
    let rows = zalo_rust::task_work::occurrence_rows(&[task.clone()], &filter, date, &Utc)?;
    assert_eq!(rows, vec![(0, at(1, 1, 9)?), (0, at(1, 2, 9)?)]);
    let mut filter = filter;
    filter.states.push(TaskState::Completed);
    assert_eq!(
        zalo_rust::task_work::occurrence_rows(&[task], &filter, date, &Utc)?,
        vec![(0, at(1, 1, 9)?)]
    );
    let mut zero = recurring()?;
    zero.content.due_at_ms = Some(0);
    zero.content.repeat = TaskRepeat::Daily;
    assert_eq!(task_calendar::occurrences(&zero, 0, 1, &Utc)?, vec![0]);
    Ok(())
}

#[test]
fn overdue_recurring_period_does_not_disappear_when_another_day_starts() -> Result<()> {
    let mut task = recurring()?;
    task.content.repeat = TaskRepeat::Daily;
    task.content.due_at_ms = Some(at(1, 1, 9)?);
    let first = zalo_rust::task_work::display_task(&task, None, &Utc)?;
    assert_eq!(first.content.due_at_ms, Some(at(1, 1, 9)?));
    assert!(first.overdue(at(1, 10, 8)?));
    task.content
        .periods
        .push(zalo_rust::personal_tasks::TaskPeriod {
            at_ms: at(1, 1, 9)?,
            state: TaskState::Completed,
        });
    task.content
        .periods
        .push(zalo_rust::personal_tasks::TaskPeriod {
            at_ms: at(1, 2, 9)?,
            state: TaskState::Cancelled,
        });
    let next = zalo_rust::task_work::display_task(&task, None, &Utc)?;
    assert_eq!(next.content.due_at_ms, Some(at(1, 3, 9)?));
    assert!(next.overdue(at(1, 10, 8)?));
    assert_eq!(task.content.due_at_ms, Some(at(1, 1, 9)?));
    Ok(())
}
