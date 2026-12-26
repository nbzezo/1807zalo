//! Timeline, saved views, "Sau việc" dependencies and the messages "Gửi vào hội thoại" fills in.

use anyhow::{Context, Result};
use chrono::{NaiveDate, TimeZone, Utc};
use zalo_rust::{
    ui_core::task_board::{day_offset, summary_text, task_message, timeline_span, TimelineScale},
    personal_tasks::{PersonalTask, PersonalTasks, TaskKind, TaskRepeat, TaskState},
    store::MessageStore,
    task_lists::{TaskLists, MAX_DEPENDENCIES},
    task_work::{apply_patch, TaskPatch},
};

fn ms(y: i32, m: u32, d: u32, h: u32) -> i64 {
    Utc.with_ymd_and_hms(y, m, d, h, 0, 0).single().map_or(0, |t| t.timestamp_millis())
}

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap_or_default()
}

fn work(title: &str) -> Result<PersonalTask> {
    let mut task = PersonalTask::new("1001", TaskKind::Work)?;
    task.content.title = title.into();
    Ok(task)
}

#[test]
fn timeline_spans_and_milestones() -> Result<()> {
    let mut task = work("Báo cáo")?;
    assert_eq!(timeline_span(&task, &Utc), None);
    task.content.due_at_ms = Some(ms(2026, 12, 24, 17));
    let milestone = timeline_span(&task, &Utc).context("span")?;
    assert!(milestone.milestone);
    assert_eq!((milestone.start, milestone.end), (day(24), day(24)));
    task.content.start_at_ms = Some(ms(2026, 12, 21, 8));
    let bar = timeline_span(&task, &Utc).context("span")?;
    assert!(!bar.milestone);
    assert_eq!((bar.start, bar.end), (day(21), day(24)));
    assert_eq!(day_offset(day(20), day(24)), 4);
    assert!(TimelineScale::Day.day_width() > TimelineScale::Week.day_width());
    Ok(())
}

#[test]
fn timeline_drags_shift_and_resize_tasks() -> Result<()> {
    let mut task = work("Soạn hợp đồng")?;
    task.content.start_at_ms = Some(ms(2026, 12, 21, 8));
    task.content.due_at_ms = Some(ms(2026, 12, 23, 17));
    apply_patch(&mut task, &TaskPatch::Shift(2), &Utc)?;
    assert_eq!(task.content.start_at_ms, Some(ms(2026, 12, 23, 8)));
    assert_eq!(task.content.due_at_ms, Some(ms(2026, 12, 25, 17)), "the time of day is kept");
    apply_patch(&mut task, &TaskPatch::Start(day(24)), &Utc)?;
    assert_eq!(task.content.start_at_ms, Some(ms(2026, 12, 24, 8)));
    assert!(apply_patch(&mut task.clone(), &TaskPatch::Start(day(28)), &Utc).is_err(), "start after the deadline");
    let mut repeating = task.clone();
    repeating.content.repeat = TaskRepeat::Weekly;
    assert!(apply_patch(&mut repeating, &TaskPatch::Shift(1), &Utc).is_err());
    let mut meeting = PersonalTask::new("1001", TaskKind::Appointment)?;
    meeting.content.title = "Họp".into();
    meeting.content.start_at_ms = Some(ms(2026, 12, 22, 9));
    meeting.content.due_at_ms = Some(ms(2026, 12, 22, 10));
    apply_patch(&mut meeting, &TaskPatch::Shift(-1), &Utc)?;
    assert_eq!(meeting.content.start_at_ms, Some(ms(2026, 12, 21, 9)));
    Ok(())
}

#[test]
fn dependencies_refuse_self_loops_and_drop_deleted_tasks() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let a = tasks.save(&work("Ký hợp đồng")?, 1)?;
    let mut b = work("Thanh toán đợt 1")?;
    b.content.after = vec![a.id.context("id")?, a.id.context("id")?];
    let b = tasks.save(&b, 2)?;
    assert_eq!(b.content.after, vec![a.id.context("id")?], "duplicates are dropped");
    let mut self_loop = b.clone();
    self_loop.content.after.push(b.id.context("id")?);
    assert!(tasks.save(&self_loop, 3).is_err());
    let mut mutual = a.clone();
    mutual.content.after = vec![b.id.context("id")?];
    assert!(tasks.save(&mutual, 3).is_err(), "two tasks cannot wait for each other");
    let mut gone = b.clone();
    gone.content.after.push(9999);
    let gone = tasks.save(&gone, 4)?;
    assert_eq!(gone.content.after, vec![a.id.context("id")?], "a deleted task stops being waited for");
    let mut many = work("Nhiều điều kiện")?;
    many.content.after = (0..=MAX_DEPENDENCIES as i64).map(|n| 10_000 + n).collect();
    assert!(tasks.save(&many, 5).is_err());
    Ok(())
}

#[test]
fn saved_views_replace_by_name_rename_and_delete() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let lists = TaskLists::new(&db.conn, "1001")?;
    let first = lists.save_view("Việc gấp", "{\"quick\":3}")?;
    lists.save_view("Khách hàng", "{}")?;
    let again = lists.save_view("Việc gấp", "{\"quick\":1}")?;
    assert_eq!(first.id, again.id, "saving under the same name updates it");
    let views = lists.views()?;
    assert_eq!(views.iter().map(|view| view.name.as_str()).collect::<Vec<_>>(), ["Việc gấp", "Khách hàng"]);
    assert_eq!(views[0].payload, "{\"quick\":1}");
    lists.rename_view(first.id, "Gấp")?;
    lists.delete_view(views[1].id)?;
    assert_eq!(lists.views()?.iter().map(|view| view.name.as_str()).collect::<Vec<_>>(), ["Gấp"]);
    assert!(lists.save_view("  ", "{}").is_err());
    assert!(TaskLists::new(&db.conn, "2002")?.views()?.is_empty());
    Ok(())
}

#[test]
fn summary_and_single_task_messages() -> Result<()> {
    let mut a = work("Gửi báo giá")?;
    a.content.due_at_ms = Some(ms(2026, 12, 24, 17));
    let mut b = work("Gọi khách")?;
    b.content.state = TaskState::Doing;
    b.content.description = "Hỏi **lịch** họp tuần sau".into();
    let text = summary_text("Dự án Minh An", &[&a, &b], &Utc, 1);
    assert_eq!(text, "Tóm tắt công việc: Dự án Minh An\n1. Gửi báo giá · Hạn 24/12 17:00 · Cần làm\n… và 1 công việc khác");
    assert!(summary_text("Trống", &[], &Utc, 5).ends_with("Không có công việc nào."));
    assert_eq!(task_message(&b, &Utc), "Gọi khách\nTrạng thái: Đang làm\nHỏi lịch họp tuần sau");
    Ok(())
}

#[test]
fn dragging_a_row_moves_it_between_sections() -> Result<()> {
    let mut task = work("Thanh toán")?;
    assert!(apply_patch(&mut task, &TaskPatch::Section(Some(3)), &Utc).is_err(), "a task outside every list has no sections");
    task.content.list_id = Some(1);
    apply_patch(&mut task, &TaskPatch::Section(Some(3)), &Utc)?;
    assert_eq!(task.content.section_id, Some(3));
    apply_patch(&mut task, &TaskPatch::Section(None), &Utc)?;
    assert_eq!(task.content.section_id, None);
    Ok(())
}

#[test]
fn the_detail_panel_keeps_editing_across_its_own_saves() -> Result<()> {
    use zalo_rust::task_editor::TaskEditor;
    let mut stored = work("Gọi khách")?;
    stored.id = Some(7);
    stored.revision = 1;
    let mut editor = TaskEditor::new(stored.clone());
    editor.task.content.title = "Gọi khách hàng".into();
    assert!(editor.dirty());
    let (_, sent) = editor.prepare_save()?;
    assert!(editor.saving());
    let mut saved = sent.clone();
    saved.revision = 2;
    editor.accept_saved(saved.clone());
    assert!(!editor.dirty() && !editor.saving(), "nothing left to save");
    assert_eq!(editor.task, saved);

    editor.task.content.title = "Gọi khách hàng lúc 9h".into();
    let (_, sent) = editor.prepare_save()?;
    editor.task.content.title = "Gọi khách hàng lúc 10h".into();
    let mut saved = sent.clone();
    saved.revision = 3;
    editor.accept_saved(saved);
    assert!(editor.dirty(), "the edit typed during the save is still to save");
    assert_eq!((editor.task.revision, editor.task.content.title.as_str()), (3, "Gọi khách hàng lúc 10h"));
    let (_, next) = editor.prepare_save()?;
    assert_eq!(next.revision, 3, "the next save starts from the stored revision");
    Ok(())
}

#[test]
fn text_typed_during_a_save_keeps_the_dates_that_were_saved() -> Result<()> {
    use zalo_rust::task_editor::TaskEditor;
    let mut stored = work("Gọi khách")?;
    stored.id = Some(7);
    stored.revision = 1;
    let mut editor = TaskEditor::new(stored);
    editor.start = "10/01/2031 08:00".into();
    editor.due = "10/01/2031 09:00".into();
    let (_, mut saved) = editor.prepare_save()?;
    let dates = (saved.content.start_at_ms, saved.content.due_at_ms);
    assert!(dates.0.is_some() && dates.1.is_some());
    editor.task.content.title = "Gọi khách hàng".into();
    saved.revision = 2;
    editor.accept_saved(saved);
    let (_, mut next) = editor.prepare_save()?;
    assert_eq!((next.content.start_at_ms, next.content.due_at_ms), dates);

    editor.due = "10/01/2031 10:00".into();
    next.revision = 3;
    editor.accept_saved(next);
    let (_, last) = editor.prepare_save()?;
    assert_eq!(last.content.start_at_ms, dates.0);
    assert_eq!(last.content.due_at_ms, dates.1.map(|due| due + 3_600_000), "a date typed during the save wins");
    Ok(())
}

#[test]
fn the_detail_panel_knows_when_a_save_completes_the_task() -> Result<()> {
    use zalo_rust::task_editor::TaskEditor;
    let mut stored = work("Báo cáo")?;
    stored.id = Some(9);
    let mut editor = TaskEditor::new(stored);
    assert!(!editor.completes());
    editor.task.content.state = TaskState::Completed;
    assert!(editor.completes());
    editor.prepare_save()?;
    assert!(!editor.edited_since_sent());
    editor.task.content.title = "Báo cáo quý".into();
    assert!(editor.edited_since_sent());
    editor.cancel_save();
    assert!(!editor.saving() && editor.dirty(), "cancelling the question keeps the edits");
    Ok(())
}
