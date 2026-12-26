use anyhow::{Context, Result};
use chrono::{NaiveDate, TimeZone, Utc};
use zalo_rust::{
    labels::Labels,
    personal_notes::{ChecklistItem, MessageSource, NoteAttachment},
    personal_tasks::{
        PersonalTask, PersonalTasks, TaskFilter, TaskKind, TaskPriority, TaskRepeat, TaskState,
    },
    store::MessageStore,
    task_work::{self, TaskJob, TaskReply, TaskWork},
};

fn task(account: &str) -> Result<PersonalTask> {
    let mut task = PersonalTask::new(account, TaskKind::Work)?;
    task.content.title = "Báo cáo tiếng Việt".into();
    task.content.description = "Nội dung giữ nguyên".into();
    Ok(task)
}

fn stamp(day: u32, hour: u32) -> Result<i64> {
    Ok(Utc
        .with_ymd_and_hms(2026, 12, day, hour, 0, 0)
        .single()
        .context("fixture date")?
        .timestamp_millis())
}

#[test]
fn completion_reads_fresh_preserves_metadata_and_rejects_stale_snapshot() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&store.conn, "1001")?;
    let label = Labels::new(&store.conn, "1001")?.create("Cá nhân", [20, 60, 100])?;
    let mut task = task("1001")?;
    task.label_ids.push(label);
    task.content.checklist.push(ChecklistItem {
        text: "Kiểm tra".into(),
        checked: true,
    });
    task.content.source = Some(MessageSource {
        thread_id: "thread".into(),
        message_id: "message".into(),
        file_id: None,
        display_name: "Nguồn".into(),
    });
    task.attachments.push(NoteAttachment::Conversation {
        source: task.content.source.clone().context("source")?,
    });
    let saved = tasks.save(&task, stamp(16, 9)?)?;
    let id = saved.id.context("id")?;
    let mut work = TaskWork::default();
    let request = work.begin("1001", 9);
    let TaskReply::Saved(completed) = (TaskJob::Complete {
        id,
        revision: saved.revision,
        completed: true,
    })
    .execute(&store, &request, stamp(17, 10)?)?
    else {
        anyhow::bail!("expected saved");
    };
    let mut expected = completed.clone();
    expected.content.state = saved.content.state;
    expected.revision = saved.revision;
    expected.updated_at_ms = saved.updated_at_ms;
    assert_eq!(expected, saved);
    assert_eq!(completed.content.state, TaskState::Completed);
    assert!((TaskJob::Complete {
        id,
        revision: saved.revision,
        completed: false
    })
    .execute(&store, &request, stamp(17, 11)?)
    .is_err());
    let TaskReply::Saved(reopened) = (TaskJob::Complete {
        id,
        revision: completed.revision,
        completed: false,
    })
    .execute(&store, &request, stamp(17, 11)?)?
    else {
        anyhow::bail!("expected saved");
    };
    assert_eq!(reopened.content.state, TaskState::Todo);
    assert_eq!(reopened.label_ids, saved.label_ids);
    Ok(())
}

#[test]
fn failed_completion_rolls_back_and_same_revision_retries() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&store.conn, "1001")?;
    let saved = tasks.save(&task("1001")?, 100)?;
    let mut work = TaskWork::default();
    let request = work.begin("1001", 1);
    let job = TaskJob::Complete {
        id: saved.id.context("id")?,
        revision: saved.revision,
        completed: true,
    };
    store.conn.execute_batch("CREATE TRIGGER fail_task BEFORE UPDATE ON personal_tasks BEGIN SELECT RAISE(ABORT, 'fixture'); END;")?;
    assert!(job.execute(&store, &request, 200).is_err());
    assert_eq!(tasks.load(saved.id.context("id")?)?, Some(saved.clone()));
    store.conn.execute_batch("DROP TRIGGER fail_task;")?;
    assert!(matches!(
        job.execute(&store, &request, 200)?,
        TaskReply::Saved(_)
    ));
    Ok(())
}

#[test]
fn cancelled_repeating_missing_and_foreign_tasks_cannot_be_toggled() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&store.conn, "1001")?;
    let mut work = TaskWork::default();
    let request = work.begin("1001", 1);
    let mut repeating = task("1001")?;
    repeating.content.due_at_ms = Some(stamp(17, 9)?);
    repeating.content.repeat = TaskRepeat::Monthly;
    let mut cancelled = task("1001")?;
    cancelled.content.state = TaskState::Cancelled;
    for task in [repeating, cancelled] {
        let saved = tasks.save(&task, 100)?;
        assert!((TaskJob::Complete {
            id: saved.id.context("id")?,
            revision: saved.revision,
            completed: true
        })
        .execute(&store, &request, 200)
        .is_err());
        assert_eq!(tasks.load(saved.id.context("id")?)?, Some(saved));
    }
    let saved = PersonalTasks::new(&store.conn, "2002")?.save(&task("2002")?, 100)?;
    assert!((TaskJob::Complete {
        id: saved.id.context("id")?,
        revision: saved.revision,
        completed: true
    })
    .execute(&store, &request, 200)
    .is_err());
    let TaskReply::Listed(list) = TaskJob::List.execute(&store, &request, 200)? else {
        anyhow::bail!("expected list");
    };
    assert_eq!(list.len(), 2);
    assert!(list.iter().all(|t| t.account_id == "1001"));
    work.cancel();
    assert!(TaskJob::List.execute(&store, &request, 200).is_err());
    Ok(())
}

#[test]
fn request_gates_epoch_refresh_cancel_logout_and_switch() {
    let mut work = TaskWork::default();
    let request = work.begin("1001", 7);
    assert!(work.accepts(&request, "1001", 7, true, false));
    for (account, epoch, login, switching) in [
        ("2002", 7, true, false),
        ("1001", 8, true, false),
        ("1001", 7, false, false),
        ("1001", 7, true, true),
    ] {
        assert!(!work.accepts(&request, account, epoch, login, switching));
    }
    let fresh = work.begin("1001", 7);
    assert!(!work.accepts(&request, "1001", 7, true, false));
    assert!(work.accepts(&fresh, "1001", 7, true, false));
    work.cancel();
    assert!(!work.accepts(&fresh, "1001", 7, true, false));
}

#[test]
fn board_filters_dates_groups_and_midnight_appointments() -> Result<()> {
    let mut overdue = task("1001")?;
    overdue.content.due_at_ms = Some(stamp(16, 9)?);
    overdue.content.priority = TaskPriority::High;
    overdue.label_ids = vec![1];
    let mut today = task("1001")?;
    today.content.due_at_ms = Some(stamp(17, 12)?);
    today.label_ids = vec![2];
    let mut appointment = task("1001")?;
    appointment.content.kind = TaskKind::Appointment;
    appointment.content.start_at_ms = Some(stamp(17, 22)?);
    appointment.content.due_at_ms = Some(stamp(18, 0)?);
    let mut no_deadline = task("1001")?;
    no_deadline.content.start_at_ms = Some(stamp(17, 11)?);
    let tasks = vec![no_deadline, today, overdue, appointment];
    let now = stamp(17, 10)?;
    let filter = TaskFilter::default();
    assert_eq!(
        task_work::visible_indices(&tasks, &filter, None, now, &Utc),
        vec![2, 1, 3, 0]
    );
    let selected = NaiveDate::from_ymd_opt(2026, 12, 17).context("date")?;
    assert_eq!(
        task_work::visible_indices(&tasks, &filter, Some(selected), now, &Utc),
        vec![1, 3]
    );
    assert!(!task_work::on_date(
        &tasks[3],
        selected.succ_opt().context("next date")?,
        &Utc
    ));
    let mut filter = TaskFilter {
        query: "TIẾNG VIỆT".into(),
        labels: vec![1, 2],
        ..Default::default()
    };
    assert_eq!(
        task_work::visible_indices(&tasks, &filter, None, now, &Utc),
        vec![2, 1]
    );
    filter.priorities.push(TaskPriority::High);
    assert_eq!(
        task_work::visible_indices(&tasks, &filter, None, now, &Utc),
        vec![2]
    );
    let mut completed = tasks[2].clone();
    completed.content.state = TaskState::Completed;
    assert!(!completed.overdue(now));
    Ok(())
}

#[tokio::test]
async fn result_completed_after_identity_change_is_not_accepted() -> Result<()> {
    let mut work = TaskWork::default();
    let request = work.begin("1001", 3);
    let read_request = request.clone();
    let result = request
        .permit
        .run(move |_| -> Result<_> {
            let store = MessageStore::open(":memory:")?;
            PersonalTasks::new(&store.conn, "1001")?.save(&task("1001")?, 100)?;
            TaskJob::List.execute(&store, &read_request, 200)
        })
        .await
        .context("blocking result")??;
    assert!(matches!(result, TaskReply::Listed(_)));
    let _next = work.begin("2002", 4);
    assert!(!work.accepts(&request, "1001", 3, true, false));
    assert!(!work.accepts(&request, "2002", 4, true, false));
    Ok(())
}

#[test]
fn ui_wiring_uses_bound_worker_snapshot_and_both_navigation_layouts() {
    let ui = include_str!("../src/gui/personal_tasks.rs");
    let worker = include_str!("../src/app_core/worker.rs");
    let workspace = include_str!("../src/gui/workspace.rs");
    assert!(!ui.contains("MessageStore::"));
    assert!(ui.contains("note_board::page_range"));
    assert!(ui.contains("request.epoch == crate::account_manager::account_epoch()"));
    assert!(
        ui.contains("CalendarView::Day")
            && ui.contains("CalendarView::Week")
            && ui.contains("CalendarView::Month")
    );
    assert!(ui.contains("self.tasks_ui.data.leave_account()"));
    let task_worker = worker
        .split("WorkerCmd::PersonalTask { request, job } =>")
        .nth(1)
        .and_then(|s| s.split("WorkerCmd::NoteHistory").next())
        .unwrap_or_default();
    assert!(task_worker.contains("request.permit.run"));
    assert!(task_worker.contains("MessageStore::open_for_backup_account(&read_request.account)"));
    // The collapsed rail draws the entry once; the wide list places it by the feed setting.
    for entry in [
        "nav_rail_button(ui, pal, self.page == Page::Tasks,",
        "if self.feed_enabled() && nav_source_row(ui, pal, self.page == Page::Tasks,",
        "if !self.feed_enabled() && nav_source_row(ui, pal, self.page == Page::Tasks,",
    ] {
        assert_eq!(workspace.matches(entry).count(), 1, "{entry}");
    }
    assert_eq!(
        workspace.matches("personal_tasks::draw_icon_task").count(),
        3
    );
    // P9b (U8): Ctrl+K, Ctrl+/ and Ctrl+1..6 now work on the Tasks page; only the
    // conversation-list keys (Alt+arrows, Esc clearing the search) stay off there.
    assert!(workspace.contains("let steps_allowed = super::navigation::thread_steps_allowed(page);"));
}
