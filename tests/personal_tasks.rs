use anyhow::{Context, Result};
use chrono::{NaiveDate, TimeZone, Utc};
use zalo_rust::{
    labels::{LabelTarget, Labels},
    personal_notes::{ChecklistItem, MessageSource, NoteAttachment, PersonalNote, PersonalNotes},
    personal_tasks::{
        self, PersonalTask, PersonalTasks, RelatedKind, RelatedParty, TaskDraft, TaskFilter,
        TaskKind, TaskPriority, TaskRepeat, TaskState,
    },
    store::MessageStore,
    task_calendar::{self, CalendarView, TaskBucket},
};

fn work() -> Result<PersonalTask> {
    let mut task = PersonalTask::new("1001", TaskKind::Work)?;
    task.content.title = "Chuẩn bị báo cáo".into();
    Ok(task)
}
fn id(task: &PersonalTask) -> Result<i64> {
    task.id.context("missing task id")
}
fn at(y: i32, m: u32, d: u32, h: u32) -> Result<i64> {
    Ok(Utc
        .with_ymd_and_hms(y, m, d, h, 0, 0)
        .single()
        .context("invalid fixture date")?
        .timestamp_millis())
}
fn source() -> MessageSource {
    MessageSource {
        thread_id: "group1".into(),
        message_id: "message1".into(),
        file_id: None,
        display_name: "Tài liệu.pdf".into(),
    }
}

#[test]
fn roundtrip_typed_people_groups_checklist_files_and_shared_labels() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let labels = Labels::new(&db.conn, "1001")?;
    let a = labels.create("Dự án", [1, 2, 3])?;
    let mut task = work()?;
    task.content.description = "Nội dung\nTiếng Việt".into();
    task.content.state = TaskState::Waiting;
    task.content.priority = TaskPriority::Urgent;
    task.content.checklist = vec![
        ChecklistItem {
            text: "Một".into(),
            checked: true,
        },
        ChecklistItem {
            text: "Hai".into(),
            checked: false,
        },
    ];
    task.content.source = Some(source());
    task.related = vec![
        RelatedParty {
            kind: RelatedKind::Person,
            id: "same-id".into(),
            display_name: "Trùng tên".into(),
        },
        RelatedParty {
            kind: RelatedKind::Group,
            id: "same-id".into(),
            display_name: "Trùng tên".into(),
        },
    ];
    task.attachments = vec![
        NoteAttachment::Conversation { source: source() },
        NoteAttachment::LocalCopy {
            relative_path: "0123456789abcdef0123456789abcdef.png".into(),
            display_name: "Ảnh.png".into(),
            is_image: true,
        },
    ];
    task.label_ids = vec![a, a];
    let before = task.clone();
    let saved = tasks.save(&task, 100)?;
    assert_eq!(task, before);
    assert_eq!(saved.label_ids, vec![a]);
    assert_eq!(saved.progress(), Some((1, 2)));
    personal_tasks::ensure_schema(&db.conn)?;
    assert_eq!(
        PersonalTasks::new(&db.conn, "1001")?.load(id(&saved)?)?,
        Some(saved.clone())
    );
    let mut edited = saved.clone();
    edited.related.remove(0);
    let edited = tasks.save(&edited, 50)?;
    assert_eq!(edited.updated_at_ms, 100);
    assert_eq!(edited.created_at_ms, 100);
    assert_eq!(edited.content.source, saved.content.source);
    assert_eq!(edited.related.len(), 1);
    assert_eq!(edited.related[0].kind, RelatedKind::Group);
    labels.edit(a, "Tên mới", [4, 5, 6])?;
    assert_eq!(
        tasks.load(id(&saved)?)?.context("missing")?.label_ids,
        vec![a]
    );
    labels.delete(a)?;
    assert!(tasks
        .load(id(&saved)?)?
        .context("missing")?
        .label_ids
        .is_empty());
    assert_eq!(tasks.list()?.len(), 1);
    Ok(())
}

#[test]
fn account_isolation_stale_content_and_ambient_transaction_veto() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let other = PersonalTasks::new(&db.conn, "2002")?;
    let saved = tasks.save(&work()?, 10)?;
    assert!(other.load(id(&saved)?)?.is_none());
    assert!(other.list()?.is_empty());
    assert!(other.save(&saved, 20).is_err());
    let mut changed = saved.clone();
    changed.content.title = "Mới".into();
    let current = tasks.save(&changed, 20)?;
    assert!(tasks.save(&saved, 30).is_err());
    assert_eq!(tasks.load(id(&saved)?)?, Some(current));
    assert!(tasks.save(&work()?, -1).is_err());
    assert!(PersonalTask::new("../other", TaskKind::Work).is_err());
    db.conn.execute_batch("BEGIN")?;
    assert!(tasks.save(&work()?, 30).is_err());
    assert!(tasks.load(id(&saved)?).is_err());
    assert!(tasks.list().is_err());
    db.conn.execute_batch("ROLLBACK")?;
    Ok(())
}

#[test]
fn failed_save_keeps_draft_and_rolls_back_all_children_then_retry() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let mut draft = TaskDraft::new(work()?);
    draft.task.content.description = "Giữ bản nháp".into();
    draft.task.related.push(RelatedParty {
        kind: RelatedKind::Group,
        id: "g".into(),
        display_name: "Nhóm".into(),
    });
    draft
        .task
        .attachments
        .push(NoteAttachment::Conversation { source: source() });
    let before = draft.task.clone();
    db.conn.execute_batch("CREATE TRIGGER fail_task_file BEFORE INSERT ON personal_task_attachments BEGIN SELECT RAISE(ABORT,'fixture'); END;")?;
    assert!(draft.save(&tasks, 10).is_err());
    assert_eq!(draft.task, before);
    assert!(draft.dirty());
    assert!(!draft.can_close());
    assert!(draft.error.is_some());
    assert!(tasks.list()?.is_empty());
    let child_count: i64 =
        db.conn
            .query_row("SELECT count(*) FROM personal_task_related", [], |r| {
                r.get(0)
            })?;
    assert_eq!(child_count, 0);
    db.conn.execute_batch("DROP TRIGGER fail_task_file")?;
    draft.save(&tasks, 20)?;
    assert!(!draft.dirty());
    assert!(draft.can_close());
    assert!(draft.error.is_none());
    assert_eq!(tasks.list()?.len(), 1);
    let saved = draft.task.clone();
    let foreign_label = Labels::new(&db.conn, "2002")?.create("Ngoài", [1, 1, 1])?;
    draft.task.label_ids = vec![foreign_label];
    draft.task.content.title = "Chưa lưu".into();
    assert!(draft.save(&tasks, 30).is_err());
    assert_eq!(tasks.load(id(&saved)?)?, Some(saved.clone()));
    draft.task.label_ids.clear();
    draft.save(&tasks, 40)?;
    assert_eq!(draft.task.revision, saved.revision + 1);
    assert_eq!(tasks.list()?.len(), 1);
    Ok(())
}

#[test]
fn title_time_recurrence_and_related_validation() -> Result<()> {
    let mut task = work()?;
    task.content.title = " \n ".into();
    assert!(task.validate().is_err());
    task.content.title = "Tiêu đề".into();
    task.content.repeat = TaskRepeat::Monthly;
    assert!(task.validate().is_err());
    task.content.repeat = TaskRepeat::Once;
    task.content.remind_before_ms = Some(300_000);
    assert!(task.validate().is_err());
    task.content.start_at_ms = Some(600_000);
    assert!(task.validate().is_ok());
    task.content.due_at_ms = Some(500_000);
    assert!(task.validate().is_err());
    task.content.due_at_ms = Some(600_000);
    task.validate()?;
    task.content.kind = TaskKind::Appointment;
    assert!(task.validate().is_err());
    task.content.due_at_ms = Some(600_001);
    task.validate()?;
    task.content.remind_before_ms = Some(-1);
    assert!(task.validate().is_err());
    task.content.remind_before_ms = Some(600_001);
    assert!(task.validate().is_err());
    task.content.remind_before_ms = None;
    task.content.start_at_ms = Some(-1);
    assert!(task.validate().is_err());
    task.content.start_at_ms = Some(600_000);
    task.related = vec![
        RelatedParty {
            kind: RelatedKind::Person,
            id: "id".into(),
            display_name: "A".into()
        };
        2
    ];
    assert!(task.validate().is_err());
    task.related[1].kind = RelatedKind::Group;
    task.validate()?;
    task.related[1].id.clear();
    assert!(task.validate().is_err());
    Ok(())
}

#[test]
fn filters_are_unicode_or_labels_and_independent_from_related_parties() -> Result<()> {
    let mut task = work()?;
    task.content.description = "HỌP NHÓM".into();
    task.label_ids = vec![1, 3];
    task.content.source = Some(source());
    let mut filter = TaskFilter {
        query: "họp nhóm".into(),
        labels: vec![2, 3],
        thread_id: Some("group1".into()),
        ..Default::default()
    };
    assert!(filter.matches(&task));
    filter.states = vec![TaskState::Doing];
    assert!(!filter.matches(&task));
    task.content.state = TaskState::Doing;
    assert!(filter.matches(&task));
    filter.priorities = vec![TaskPriority::High];
    assert!(!filter.matches(&task));
    task.content.priority = TaskPriority::High;
    assert!(filter.matches(&task));
    task.content.source = None;
    assert!(!filter.matches(&task));
    task.related.push(RelatedParty {
        kind: RelatedKind::Group,
        id: "group1".into(),
        display_name: "Nhóm".into(),
    });
    assert!(!filter.matches(&task));
    task.attachments
        .push(NoteAttachment::Conversation { source: source() });
    assert!(filter.matches(&task));
    filter.labels = vec![4];
    assert!(!filter.matches(&task));
    Ok(())
}

#[test]
fn monthly_recurrence_restores_original_day_and_skips_backlog() -> Result<()> {
    let mut task = work()?;
    task.content.due_at_ms = Some(at(2025, 1, 31, 9)?);
    task.content.repeat = TaskRepeat::Monthly;
    task.content.remind_before_ms = Some(900_000);
    let feb = task_calendar::next_occurrence(&task, at(2025, 1, 31, 9)?, &Utc)?
        .context("missing occurrence")?;
    assert_eq!(feb, at(2025, 2, 28, 9)?);
    assert_eq!(
        task_calendar::next_occurrence(&task, feb, &Utc)?,
        Some(at(2025, 3, 31, 9)?)
    );
    assert_eq!(
        task_calendar::next_occurrence(&task, at(2025, 6, 10, 0)?, &Utc)?,
        Some(at(2025, 6, 30, 9)?)
    );
    assert_eq!(
        task_calendar::next_occurrence(&task, at(2025, 12, 31, 9)?, &Utc)?,
        Some(at(2026, 1, 31, 9)?)
    );
    assert_eq!(
        task_calendar::next_reminder(&task, at(2025, 2, 1, 0)?, &Utc)?,
        Some(feb - 900_000)
    );
    assert_eq!(
        task_calendar::next_reminder(&task, feb - 900_000, &Utc)?,
        Some(at(2025, 3, 31, 9)? - 900_000)
    );
    task.content.due_at_ms = Some(at(2024, 1, 31, 9)?);
    assert_eq!(
        task_calendar::next_occurrence(&task, at(2024, 1, 31, 9)?, &Utc)?,
        Some(at(2024, 2, 29, 9)?)
    );
    task.content.state = TaskState::Completed;
    assert_eq!(task_calendar::next_reminder(&task, feb, &Utc)?, None);
    task.content.state = TaskState::Cancelled;
    assert_eq!(task_calendar::next_occurrence(&task, feb, &Utc)?, None);
    Ok(())
}

#[test]
fn once_daily_weekly_and_appointment_start_reminder() -> Result<()> {
    let mut task = work()?;
    task.content.start_at_ms = Some(at(2025, 1, 1, 9)?);
    task.content.due_at_ms = Some(at(2025, 1, 1, 10)?);
    task.content.remind_before_ms = Some(300_000);
    assert_eq!(
        task_calendar::next_reminder(&task, at(2025, 1, 1, 8)?, &Utc)?,
        Some(at(2025, 1, 1, 10)? - 300_000)
    );
    task.content.kind = TaskKind::Appointment;
    assert_eq!(
        task_calendar::next_reminder(&task, at(2025, 1, 1, 8)?, &Utc)?,
        Some(at(2025, 1, 1, 9)? - 300_000)
    );
    assert_eq!(
        task_calendar::next_occurrence(&task, at(2025, 1, 1, 9)?, &Utc)?,
        None
    );
    task.content.repeat = TaskRepeat::Daily;
    assert_eq!(
        task_calendar::next_occurrence(&task, at(2025, 1, 5, 12)?, &Utc)?,
        Some(at(2025, 1, 6, 9)?)
    );
    task.content.repeat = TaskRepeat::Weekly;
    assert_eq!(
        task_calendar::next_occurrence(&task, at(2025, 1, 5, 12)?, &Utc)?,
        Some(at(2025, 1, 8, 9)?)
    );
    assert!(task_calendar::next_occurrence(&task, -1, &Utc).is_err());
    assert!(task_calendar::next_reminder(&task, i64::MAX, &Utc).is_err());
    Ok(())
}

#[test]
fn calendar_ranges_midnight_overlap_buckets_and_overdue_count() -> Result<()> {
    let day = NaiveDate::from_ymd_opt(2025, 1, 1).context("date")?;
    assert_eq!(
        task_calendar::visible_dates(day, CalendarView::Day)?,
        vec![day]
    );
    let week = task_calendar::visible_dates(day, CalendarView::Week)?;
    assert_eq!(week.len(), 7);
    assert_eq!(week.first().copied(), NaiveDate::from_ymd_opt(2024, 12, 30));
    let month = task_calendar::visible_dates(day, CalendarView::Month)?;
    assert_eq!(month.len(), 42);
    assert!(month.contains(&day));
    let mut task = work()?;
    let today = at(2025, 1, 1, 12)?;
    assert_eq!(
        task_calendar::bucket(&task, today, &Utc)?,
        TaskBucket::NoDeadline
    );
    task.content.start_at_ms = Some(at(2025, 1, 1, 9)?);
    assert_eq!(
        task_calendar::bucket(&task, today, &Utc)?,
        TaskBucket::NoDeadline
    );
    assert!(!task_calendar::intersects(
        &task,
        at(2025, 1, 1, 0)?,
        at(2025, 1, 2, 0)?
    ));
    task.content.due_at_ms = Some(at(2025, 1, 1, 13)?);
    assert_eq!(
        task_calendar::bucket(&task, today, &Utc)?,
        TaskBucket::Today
    );
    assert!(!task.overdue(today));
    task.content.due_at_ms = Some(at(2025, 1, 1, 11)?);
    assert!(task.overdue(today));
    assert_eq!(
        task_calendar::bucket(&task, today, &Utc)?,
        TaskBucket::Overdue
    );
    task.content.state = TaskState::Completed;
    assert!(!task.overdue(today));
    task.content.state = TaskState::Cancelled;
    assert!(!task.overdue(today));
    task.content.state = TaskState::Todo;
    task.content.due_at_ms = Some(at(2025, 1, 2, 0)?);
    assert_eq!(
        task_calendar::bucket(&task, today, &Utc)?,
        TaskBucket::Tomorrow
    );
    task.content.due_at_ms = Some(at(2025, 1, 3, 0)?);
    assert_eq!(
        task_calendar::bucket(&task, today, &Utc)?,
        TaskBucket::Upcoming
    );
    task.content.kind = TaskKind::Appointment;
    task.content.start_at_ms = Some(at(2025, 1, 1, 11)?);
    task.content.due_at_ms = Some(at(2025, 1, 1, 13)?);
    assert_eq!(
        task_calendar::bucket(&task, today, &Utc)?,
        TaskBucket::Today
    );
    assert!(!task.overdue(today));
    task.content.start_at_ms = Some(at(2024, 12, 31, 23)?);
    task.content.due_at_ms = Some(at(2025, 1, 1, 0)?);
    assert!(!task_calendar::intersects(
        &task,
        at(2025, 1, 1, 0)?,
        at(2025, 1, 2, 0)?
    ));
    assert!(task_calendar::intersects(
        &task,
        at(2024, 12, 31, 0)?,
        at(2025, 1, 1, 0)?
    ));
    task.content.due_at_ms = Some(at(2025, 1, 1, 1)?);
    assert!(task_calendar::intersects(
        &task,
        at(2025, 1, 1, 0)?,
        at(2025, 1, 2, 0)?
    ));
    Ok(())
}

#[test]
fn note_file_cleanup_references_include_tasks_and_corruption_fails_closed() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let path = "0123456789abcdef0123456789abcdef.pdf";
    let mut task = work()?;
    task.attachments.push(NoteAttachment::LocalCopy {
        relative_path: path.into(),
        display_name: "Bản sao.pdf".into(),
        is_image: false,
    });
    let saved = tasks.save(&task, 1)?;
    assert!(notes.local_copy_paths()?.contains(path));
    assert!(PersonalNotes::new(&db.conn, "2002")?
        .local_copy_paths()?
        .is_empty());
    db.conn.execute(
        "UPDATE personal_task_attachments SET payload_json='{}' WHERE task_id=?1",
        [id(&saved)?],
    )?;
    assert!(notes.local_copy_paths().is_err());
    assert!(tasks.load(id(&saved)?).is_err());
    assert!(PersonalNotes::new(&db.conn, "2002")?
        .local_copy_paths()?
        .is_empty());
    Ok(())
}

#[test]
fn task_and_note_storage_labels_and_source_remain_independent() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let labels = Labels::new(&db.conn, "1001")?;
    let label = labels.create("Chung", [1, 2, 3])?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let notes = PersonalNotes::new(&db.conn, "1001")?;
    let mut note = PersonalNote::new("1001")?;
    note.title = "Ghi chú".into();
    note.label_ids = vec![label];
    let note = notes.save(&note, 1)?;
    let mut task = work()?;
    task.label_ids = vec![label];
    task.content.source = Some(source());
    let task = tasks.save(&task, 2)?;
    labels.clear_links(LabelTarget::Task, &id(&task)?.to_string())?;
    assert!(tasks
        .load(id(&task)?)?
        .context("task")?
        .label_ids
        .is_empty());
    assert_eq!(notes.load(note.id.context("note id")?)?, Some(note));
    assert_eq!(
        tasks.load(id(&task)?)?.context("task")?.content.source,
        task.content.source
    );
    Ok(())
}

#[test]
fn delete_removes_task_links_and_tokens_but_refuses_a_changed_revision() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let labels = Labels::new(&db.conn, "1001")?;
    let label = labels.create("Khách hàng", [1, 2, 3])?;
    let mut task = work()?;
    task.label_ids = vec![label];
    task.related = vec![RelatedParty {
        kind: RelatedKind::Person,
        id: "p1".into(),
        display_name: "Lan".into(),
    }];
    let saved = tasks.save_once(&task, 1_000, "0123456789abcdef0123456789abcdef")?;
    let task_id = id(&saved)?;
    let mut edited = saved.clone();
    edited.content.title = "Đổi tên".into();
    let edited = tasks.save(&edited, 2_000)?;
    assert!(tasks.delete(task_id, saved.revision).is_err());
    assert!(tasks.load(task_id)?.is_some());
    let files = tasks.delete(task_id, edited.revision)?;
    assert!(files.is_empty());
    assert!(tasks.load(task_id)?.is_none());
    assert!(!labels.links(LabelTarget::Task)?.contains_key(&task_id.to_string()));
    assert!(!tasks.operation_committed("0123456789abcdef0123456789abcdef")?);
    assert!(tasks.delete(task_id, edited.revision).is_err());
    Ok(())
}
