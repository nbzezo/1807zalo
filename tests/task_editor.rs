use anyhow::{Context, Result};
use chrono::{TimeZone, Utc};
use zalo_rust::{
    personal_tasks::{PersonalTask, PersonalTasks, TaskKind, TaskState},
    store::MessageStore,
    task_editor::{parse_time, TaskEditor},
    task_work::{TaskJob, TaskReply, TaskWork},
};

fn draft() -> Result<PersonalTask> {
    let mut task = PersonalTask::new("1001", TaskKind::Work)?;
    task.content.title = "Việc cần làm".into();
    Ok(task)
}
fn saved(reply: TaskReply) -> Result<PersonalTask> {
    match reply {
        TaskReply::Saved(task) => Ok(task),
        _ => anyhow::bail!("expected saved"),
    }
}

#[test]
fn committed_create_with_lost_result_retries_without_duplicate() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let mut work = TaskWork::default();
    let request = work.begin("1001", 1);
    let mut editor = TaskEditor::new_import(draft()?);
    let (token, task) = editor.prepare_save()?;
    let job = TaskJob::Save {
        task: Box::new(task),
        token,
    };
    let first = saved(job.execute(&store, &request, 100)?)?;
    work.cancel();
    assert!(!work.accepts(&request, "1001", 1, true, false));
    assert!(job.execute(&store, &request, 101).is_err());
    let request = work.begin("1001", 3);
    let second = saved(job.execute(&store, &request, 200)?)?;
    assert_eq!(first, second);
    assert_eq!(PersonalTasks::new(&store.conn, "1001")?.list()?.len(), 1);
    assert!(editor.dirty());
    assert_eq!(
        editor.prepare_save()?.0,
        match job {
            TaskJob::Save { token, .. } => token,
            _ => String::new(),
        }
    );
    Ok(())
}

#[test]
fn retry_reads_current_content_and_never_overwrites_newer_revision() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&store.conn, "1001")?;
    let mut task = tasks.save(&draft()?, 100)?;
    task.content.title = "Sửa lần đầu".into();
    let token = "00112233445566778899aabbccddeeff";
    let saved = tasks.save_once(&task, 200, token)?;
    let mut external = saved.clone();
    external.content.description = "Thay đổi mới hơn".into();
    let external = tasks.save(&external, 300)?;
    assert_eq!(tasks.save_once(&task, 400, token)?, external);
    let mut mismatch = task.clone();
    mismatch.content.title = "Không được dùng lại token với nội dung khác".into();
    assert!(tasks.save_once(&mismatch, 500, token).is_err());
    assert!(tasks
        .save_once(&task, 500, "ffeeddccbbaa9988776655443322110000")
        .is_err());
    assert_eq!(tasks.load(external.id.context("id")?)?, Some(external));
    assert!(!PersonalTasks::new(&store.conn, "2002")?.operation_committed(token)?);
    Ok(())
}

#[test]
fn receipt_failure_rolls_back_task_and_retry_payload_is_unchanged() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let mut work = TaskWork::default();
    let request = work.begin("1001", 1);
    let mut editor = TaskEditor::new_import(draft()?);
    let (token, task) = editor.prepare_save()?;
    store.conn.execute_batch("CREATE TRIGGER fail_receipt BEFORE INSERT ON personal_task_save_operations BEGIN SELECT RAISE(FAIL,'receipt failure'); END;")?;
    let job = TaskJob::Save {
        task: Box::new(task.clone()),
        token: token.clone(),
    };
    assert!(matches!(
        job.execute(&store, &request, 100)?,
        TaskReply::SaveRejected(_)
    ));
    let tasks = PersonalTasks::new(&store.conn, "1001")?;
    assert!(tasks.list()?.is_empty());
    assert!(!tasks.operation_committed(&token)?);
    assert_eq!(editor.task, task);
    assert_eq!(editor.prepare_save()?, (token, task));
    store.conn.execute_batch("DROP TRIGGER fail_receipt;")?;
    let committed = saved(job.execute(&store, &request, 200)?)?;
    assert_eq!(committed.revision, 1);
    assert_eq!(tasks.list()?.len(), 1);
    Ok(())
}

#[test]
fn fresh_open_validates_scope_and_sqlite_content() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&store.conn, "1001")?;
    let original = tasks.save(&draft()?, 100)?;
    let mut work = TaskWork::default();
    let request = work.begin("1001", 1);
    let id = original.id.context("id")?;
    let job = TaskJob::Open { id };
    let mut updated = original.clone();
    updated.content.title = "Mới nhất".into();
    let updated = tasks.save(&updated, 200)?;
    let TaskReply::Opened(opened) = job.execute(&store, &request, 300)? else {
        anyhow::bail!("expected opened");
    };
    assert_eq!(opened, updated);
    let other = work.begin("2002", 2);
    assert!(job.execute(&store, &other, 300).is_err());
    let request = work.begin("1001", 3);
    store.conn.execute(
        "UPDATE personal_tasks SET content_json='{}' WHERE id=?1",
        [id],
    )?;
    assert!(job.execute(&store, &request, 300).is_err());
    Ok(())
}

#[test]
fn invalid_form_keeps_inputs_and_valid_form_uses_stable_operation() -> Result<()> {
    let mut editor = TaskEditor::new(PersonalTask::new("1001", TaskKind::Appointment)?);
    editor.task.content.title = "Lịch hẹn".into();
    editor.start = "17/12/2026 10:00".into();
    editor.due = "17/12/2026 09:00".into();
    assert!(editor.prepare_save().is_err());
    assert!(editor.operation.is_none());
    assert_eq!(editor.due, "17/12/2026 09:00");
    assert!(editor.task.content.start_at_ms.is_none());
    editor.due = "17/12/2026 11:00".into();
    let operation = editor.prepare_save()?;
    assert_eq!(operation.0.len(), 32);
    assert!(operation.1.content.due_at_ms > operation.1.content.start_at_ms);
    assert_eq!(editor.prepare_save()?, operation);
    assert!(editor.dirty());
    Ok(())
}

#[test]
fn time_parser_and_recurring_terminal_guard_are_explicit() -> Result<()> {
    assert_eq!(parse_time("", &Utc)?, None);
    assert_eq!(
        parse_time("17/12/2026 10:00", &Utc)?,
        Some(
            Utc.with_ymd_and_hms(2026, 12, 17, 10, 0, 0)
                .single()
                .context("date")?
                .timestamp_millis()
        )
    );
    assert!(parse_time("31/02/2026 10:00", &Utc).is_err());
    assert!(parse_time("01/01/1960 10:00", &Utc).is_err());
    let mut task = draft()?;
    task.content.start_at_ms = Some(1000);
    task.content.repeat = zalo_rust::personal_tasks::TaskRepeat::Monthly;
    let mut editor = TaskEditor::new(task);
    editor.task.content.state = TaskState::Completed;
    assert!(editor.prepare_save().is_err());
    assert!(editor.operation.is_none());
    Ok(())
}

#[test]
fn popup_wiring_has_real_actions_owner_recovery_and_fixed_controls() {
    let board = include_str!("../src/gui/personal_tasks.rs");
    let popup = include_str!("../src/gui/personal_task_editor.rs");
    let notes = include_str!("../src/gui/personal_notes.rs");
    let workspace = include_str!("../src/gui/workspace.rs");
    assert!(board.contains("self.send_task_job(TaskJob::Open { id })"));
    assert!(board.contains("self.tasks_ui.data.recovered(&self.user_uin, self.page == Page::Tasks)"));
    assert!(popup.contains("self.tasks_ui.data.detail.recovery.retain(editor)"));
    assert!(popup.contains("self.tasks_ui.data.settle_pane("));
    assert!(popup.contains("egui::Modifiers::COMMAND, egui::Key::S"));
    assert!(popup.contains("egui::Key::Escape"));
    assert!(popup.contains("close |= pane.closed;"));
    assert!(include_str!("../src/gui/controls.rs").contains("pal.scrim"));
    // Lưu and Hủy sit in a footer under the scrolling body, as in the approved design.
    let scroll = popup.find("egui::ScrollArea::vertical()").unwrap_or(usize::MAX);
    let cancel = popup.find("controls::secondary_button(ui, pal, \"Hủy\", true)").unwrap_or(0);
    assert!(scroll < cancel);
    assert!(!popup.contains("MessageStore::"));
    assert!(notes.contains("guard_task_editor(false)"));
    assert!(notes.contains("guard_task_editor(true)"));
    let modal = workspace
        .split("if self.tasks_ui.data.detail.editor.is_some() {")
        .nth(1)
        .unwrap_or_default()
        .split("return")
        .next()
        .unwrap_or_default();
    assert!(modal.contains("self.render_toast_overlay(ctx, pal);"));
    assert!(modal.contains("self.render_call_overlay(ctx, pal);"));
    assert!(!modal.contains("self.render_settings_modal"));
    assert!(workspace.contains("BubbleAction::CreateTask(kind)"));
}

#[test]
fn forced_expiry_recovers_raw_input_and_operation_only_for_its_owner() -> Result<()> {
    let mut recovery = zalo_rust::task_editor::TaskRecovery::default();
    let mut first = TaskEditor::new_import(draft()?);
    let operation = first.prepare_save()?;
    let mut second = TaskEditor::new(PersonalTask::new("2002", TaskKind::Appointment)?);
    second.task.content.title = "Tài khoản khác".into();
    second.start = "chưa nhập xong".into();
    recovery.retain(first);
    recovery.retain(second);
    assert!(recovery.has_pending());
    assert!(recovery.take("3003").is_none());
    let mut first = recovery.take("1001").context("first recovery")?;
    assert_eq!(first.prepare_save()?, operation);
    assert!(recovery.take("1001").is_none());
    let second = recovery.take("2002").context("second recovery")?;
    assert_eq!(second.start, "chưa nhập xong");
    assert_eq!(second.task.account_id, "2002");
    assert!(!recovery.has_pending());
    recovery.retain(TaskEditor::new(draft()?));
    assert!(!recovery.has_pending());
    Ok(())
}

#[test]
fn worker_vetoes_terminal_recurring_edit_and_preserves_unedited_time_precision() -> Result<()> {
    let store = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&store.conn, "1001")?;
    let mut task = draft()?;
    task.content.start_at_ms = Some(1800000000123);
    task.content.repeat = zalo_rust::personal_tasks::TaskRepeat::Monthly;
    let original = tasks.save(&task, 100)?;
    let mut editor = TaskEditor::new(original.clone());
    editor.task.content.description = "Chỉ sửa nội dung".into();
    let (_, payload) = editor.prepare_save()?;
    assert_eq!(payload.content.start_at_ms, original.content.start_at_ms);
    let mut terminal = original.clone();
    terminal.content.state = TaskState::Completed;
    let mut work = TaskWork::default();
    let request = work.begin("1001", 1);
    let reply = (TaskJob::Save {
        task: Box::new(terminal),
        token: "1234567890abcdef1234567890abcdef".into(),
    })
    .execute(&store, &request, 200)?;
    assert!(matches!(reply, TaskReply::SaveRejected(_)));
    assert_eq!(tasks.load(original.id.context("id")?)?, Some(original));
    Ok(())
}
#[test]
fn task_modal_boundaries_cancel_late_open_and_preserve_note_drafts() {
    let notes = include_str!("../src/gui/personal_notes.rs");
    let editor = include_str!("../src/gui/personal_task_editor.rs");
    let tasks = include_str!("../src/gui/personal_tasks.rs");
    let tick = notes
        .split("fn tick_personal_notes(")
        .nth(1)
        .unwrap_or_default()
        .split("fn suspend_note_editor_for_task(")
        .next()
        .unwrap_or_default();
    assert!(tick
        .find("self.tasks_ui.data.detail.editor.is_some()")
        .zip(tick.find("draft.due(ui_now_ms(ctx))"))
        .is_some_and(|(guard, save)| guard < save));
    let suspend = notes
        .split("fn suspend_note_editor_for_task(")
        .nth(1)
        .unwrap_or_default()
        .split("fn nav_open_notes(")
        .next()
        .unwrap_or_default();
    assert!(suspend.contains("self.notes_ui.data.suspend_editor()"));
    let mut open = zalo_rust::app_core::model::notes::Notes::default();
    open.edit("1001", zalo_rust::personal_notes::PersonalNote::new("1001").unwrap());
    let history = open.history_work.begin("1001", open.editor.nonce);
    open.suspend_editor();
    assert!(!open.editor.open && history.permit.is_cancelled());
    assert!(open.editor.draft("1001").is_some(), "the draft waits for the task editor to close");
    assert!(editor.contains("self.suspend_note_editor_for_task()"));
    assert!(editor.contains("self.tasks_ui.data.may_leave("));
    // A task that opens after the page was left stays closed.
    assert!(tasks.contains("self.page == Page::Tasks"));
    let mut late = zalo_rust::app_core::model::tasks::Tasks::default();
    for on_page in [false, true] {
        assert!(late.begin("1001", 1).is_some());
        late.started(TaskJob::Open { id: 1 }, true);
        let task = PersonalTask::new("1001", TaskKind::Work).unwrap();
        let effects = late.came("1001", Ok(TaskReply::Opened(task)), on_page, None);
        assert_eq!(effects.len(), usize::from(on_page));
    }
}

#[test]
fn escape_closes_an_open_menu_before_the_editor() {
    let task = include_str!("../src/gui/personal_task_editor.rs").replace("\r\n", "\n");
    let notes = include_str!("../src/gui/personal_notes.rs").replace("\r\n", "\n");
    // Popovers report whether they were open at the start or end of the frame, so the Escape
    // that closes one is not also taken as closing the editor.
    assert!(include_str!("../src/gui/controls.rs").contains("open: was_open ||"));
    assert!(task.contains("menu_open |= self.task_properties(ui, pal, &mut editor, files_enabled, &mut requests, !wide);"));
    assert!(task.contains("menu_open |= more.open;"));
    assert!(task.contains("if escape && menu_was_open {\n            egui::Popup::close_all(ctx);\n        } else if escape {\n            close = true;"));
    for popover in ["reminder", "labels", "colors", "more"] {
        assert!(notes.contains(&format!("menu_open |= {popover}.open;")), "{popover}");
    }
    assert!(notes.contains("let escape = pressed && !menu_was_open;"));
}
