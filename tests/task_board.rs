//! Tasks page arrangement: deadline groups, grouping and sorting, the relative deadline word,
//! board columns, keyboard stepping, reminder snooze, row/bulk patches, and the whole-task
//! actions (delete, duplicate, copy as text).

use anyhow::{Context, Result};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use zalo_rust::{
    ui_core::task_board::{
        board_column, compare_groups, compare_tasks, deadline_group, deadline_word, group_key, step, DeadlineTone, Snooze,
        TaskGroup, TaskGrouping, TaskSort,
    },
    labels::Label,
    personal_notes::{ChecklistItem, MessageSource},
    personal_tasks::{PersonalTask, PersonalTasks, TaskKind, TaskPriority, TaskRepeat, TaskState},
    store::MessageStore,
    task_work::{apply_patch, duplicate_task, task_as_text, TaskJob, TaskPatch, TaskReply, TaskWork},
};

fn ms(y: i32, m: u32, d: u32, h: u32) -> i64 {
    Utc.with_ymd_and_hms(y, m, d, h, 0, 0).single().map_or(0, |t| t.timestamp_millis())
}

fn dt(d: u32, h: u32, min: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap_or_default().and_time(NaiveTime::from_hms_opt(h, min, 0).unwrap_or_default())
}

fn work(title: &str, due: Option<i64>) -> Result<PersonalTask> {
    let mut task = PersonalTask::new("1001", TaskKind::Work)?;
    task.content.title = title.into();
    task.content.due_at_ms = due;
    Ok(task)
}

/// Friday 18/12/2026 at noon (UTC).
fn now() -> i64 {
    ms(2026, 12, 18, 12)
}

fn no_threads(_: &str) -> Option<String> {
    None
}

#[test]
fn deadline_groups_split_this_week_from_later_and_collect_finished_tasks() -> Result<()> {
    let group = |due: Option<i64>| -> Result<TaskGroup> { Ok(deadline_group(&work("a", due)?, now(), &Utc)) };
    assert_eq!(group(Some(ms(2026, 12, 18, 9)))?, TaskGroup::Overdue);
    assert_eq!(group(Some(ms(2026, 12, 18, 17)))?, TaskGroup::Today);
    assert_eq!(group(Some(ms(2026, 12, 19, 9)))?, TaskGroup::Tomorrow);
    assert_eq!(group(Some(ms(2026, 12, 25, 9)))?, TaskGroup::ThisWeek);
    assert_eq!(group(Some(ms(2026, 12, 26, 9)))?, TaskGroup::Later);
    assert_eq!(group(None)?, TaskGroup::NoDeadline);
    let mut done = work("b", Some(ms(2026, 12, 17, 9)))?;
    done.content.state = TaskState::Completed;
    assert_eq!(deadline_group(&done, now(), &Utc), TaskGroup::Done);
    done.content.state = TaskState::Cancelled;
    assert_eq!(deadline_group(&done, now(), &Utc), TaskGroup::Done);
    assert!(!TaskGroup::Overdue.takes_quick_add() && !TaskGroup::Done.takes_quick_add());
    assert!(TaskGroup::Later.takes_quick_add());
    Ok(())
}

#[test]
fn groupings_order_their_groups_and_keep_done_last() -> Result<()> {
    let labels = vec![
        Label { id: 5, name: "Khách".into(), color: [1, 2, 3], position: 0 },
        Label { id: 9, name: "Nội bộ".into(), color: [4, 5, 6], position: 1 },
    ];
    let mut urgent = work("Khẩn", None)?;
    urgent.content.priority = TaskPriority::Urgent;
    urgent.label_ids = vec![9];
    let mut low = work("Thấp", None)?;
    low.content.priority = TaskPriority::Low;
    low.label_ids = vec![9, 5];
    let mut done = work("Xong", None)?;
    done.content.state = TaskState::Completed;
    let key = |task: &PersonalTask, grouping| group_key(task, grouping, now(), &Utc, &labels, &no_threads);
    assert_eq!(compare_groups(&key(&urgent, TaskGrouping::Priority), &key(&low, TaskGrouping::Priority)), std::cmp::Ordering::Less);
    assert_eq!(key(&low, TaskGrouping::Label).name, "Khách");
    assert_eq!(key(&urgent, TaskGrouping::Label).name, "Nội bộ");
    assert_eq!(key(&work("Trống", None)?, TaskGrouping::Label).name, "Chưa gắn nhãn");
    for grouping in [TaskGrouping::Deadline, TaskGrouping::Priority, TaskGrouping::Label, TaskGrouping::Conversation] {
        assert_eq!(key(&done, grouping).group, Some(TaskGroup::Done));
        assert_eq!(compare_groups(&key(&low, grouping), &key(&done, grouping)), std::cmp::Ordering::Less);
    }
    assert_eq!(key(&done, TaskGrouping::State).name, "Hoàn thành");
    let mut sourced = work("Từ tin", None)?;
    sourced.content.source = Some(MessageSource { thread_id: "g1".into(), message_id: "m1".into(), file_id: None, display_name: "An".into() });
    let named = group_key(&sourced, TaskGrouping::Conversation, now(), &Utc, &labels, &|id: &str| (id == "g1").then(|| "Nhóm Hạ Long".to_owned()));
    assert_eq!(named.name, "Nhóm Hạ Long");
    assert_eq!(key(&urgent, TaskGrouping::Conversation).name, "Không từ hội thoại");
    Ok(())
}

#[test]
fn sorts_by_deadline_priority_newest_and_title() -> Result<()> {
    let mut a = work("Bánh", Some(ms(2026, 12, 20, 9)))?;
    a.content.priority = TaskPriority::Low;
    a.created_at_ms = 1;
    let mut b = work("an", Some(ms(2026, 12, 19, 9)))?;
    b.content.priority = TaskPriority::High;
    b.created_at_ms = 2;
    let c = work("Cà", None)?;
    use std::cmp::Ordering::*;
    assert_eq!(compare_tasks(&b, &a, TaskSort::Deadline), Less);
    assert_eq!(compare_tasks(&a, &c, TaskSort::Deadline), Less);
    assert_eq!(compare_tasks(&b, &a, TaskSort::Priority), Less);
    assert_eq!(compare_tasks(&b, &a, TaskSort::Newest), Less);
    assert_eq!(compare_tasks(&b, &a, TaskSort::Title), Less);
    assert_eq!(compare_tasks(&a, &c, TaskSort::Title), Less);
    Ok(())
}

#[test]
fn relative_deadline_words_and_tones() {
    let now = dt(18, 12, 0);
    assert_eq!(deadline_word(dt(16, 9, 0), now), ("Quá hạn 2 ngày".into(), DeadlineTone::Late));
    assert_eq!(deadline_word(dt(18, 9, 0), now), ("Quá hạn · 09:00".into(), DeadlineTone::Late));
    assert_eq!(deadline_word(dt(18, 12, 20), now), ("12:20 · còn 20 phút".into(), DeadlineTone::Soon));
    assert_eq!(deadline_word(dt(18, 17, 0), now), ("17:00 · còn 5 giờ".into(), DeadlineTone::Soon));
    assert_eq!(deadline_word(dt(19, 9, 0), now), ("Ngày mai, 09:00".into(), DeadlineTone::Soon));
    assert_eq!(deadline_word(dt(21, 9, 0), now), ("T2, 21/12, 09:00 · còn 3 ngày".into(), DeadlineTone::Normal));
    assert_eq!(deadline_word(dt(31, 9, 0), now), ("T5, 31/12, 09:00".into(), DeadlineTone::Normal));
}

#[test]
fn board_columns_keyboard_steps_and_snooze_times() {
    assert_eq!(board_column(TaskState::Cancelled), TaskState::Completed);
    assert_eq!(board_column(TaskState::Waiting), TaskState::Waiting);
    let rows = [1, 2, 3];
    assert_eq!(step(&rows, None, 1), Some(1));
    assert_eq!(step(&rows, None, -1), Some(3));
    assert_eq!(step(&rows, Some(&2), 1), Some(3));
    assert_eq!(step(&rows, Some(&3), 1), Some(3));
    assert_eq!(step(&rows, Some(&1), -1), Some(1));
    assert_eq!(step(&rows, Some(&7), 1), Some(1));
    assert_eq!(step::<i32>(&[], None, 1), None);
    let now = dt(18, 23, 40);
    assert_eq!(Snooze::Minutes10.until(now), dt(18, 23, 50));
    assert_eq!(Snooze::Minutes30.until(now), dt(19, 0, 10));
    assert_eq!(Snooze::Hour1.until(now), dt(19, 0, 40));
    assert_eq!(Snooze::TomorrowMorning.until(now), dt(19, 9, 0));
}

#[test]
fn patches_keep_the_time_of_day_and_refuse_what_needs_the_detail_window() -> Result<()> {
    let mut task = work("Gửi báo giá", Some(ms(2026, 12, 18, 15)))?;
    let monday = NaiveDate::from_ymd_opt(2026, 12, 21).context("date")?;
    apply_patch(&mut task, &TaskPatch::Due(Some(monday)), &Utc)?;
    assert_eq!(task.content.due_at_ms, Some(ms(2026, 12, 21, 15)));
    apply_patch(&mut task, &TaskPatch::Due(None), &Utc)?;
    assert_eq!(task.content.due_at_ms, None);
    apply_patch(&mut task, &TaskPatch::Due(Some(monday)), &Utc)?;
    assert_eq!(task.content.due_at_ms, Some(ms(2026, 12, 21, 17)));
    apply_patch(&mut task, &TaskPatch::AddLabel(4), &Utc)?;
    apply_patch(&mut task, &TaskPatch::AddLabel(4), &Utc)?;
    assert_eq!(task.label_ids, vec![4]);
    apply_patch(&mut task, &TaskPatch::State(TaskState::Cancelled), &Utc)?;
    assert!(apply_patch(&mut task, &TaskPatch::Complete(true), &Utc).is_err());

    let mut meeting = PersonalTask::new("1001", TaskKind::Appointment)?;
    meeting.content.title = "Họp".into();
    meeting.content.start_at_ms = Some(ms(2026, 12, 18, 9));
    meeting.content.due_at_ms = Some(ms(2026, 12, 18, 10));
    apply_patch(&mut meeting, &TaskPatch::Due(Some(monday)), &Utc)?;
    assert_eq!((meeting.content.start_at_ms, meeting.content.due_at_ms), (Some(ms(2026, 12, 21, 9)), Some(ms(2026, 12, 21, 10))));
    assert!(apply_patch(&mut meeting, &TaskPatch::Due(None), &Utc).is_err());

    let mut daily = work("Tập thể dục", Some(ms(2026, 12, 18, 6)))?;
    daily.content.repeat = TaskRepeat::Daily;
    assert!(apply_patch(&mut daily, &TaskPatch::Complete(true), &Utc).is_err());
    assert!(apply_patch(&mut daily, &TaskPatch::State(TaskState::Completed), &Utc).is_err());
    assert!(apply_patch(&mut daily, &TaskPatch::Due(Some(monday)), &Utc).is_err());
    apply_patch(&mut daily, &TaskPatch::State(TaskState::Doing), &Utc)?;
    apply_patch(&mut daily, &TaskPatch::Priority(TaskPriority::High), &Utc)?;
    assert_eq!((daily.content.state, daily.content.priority), (TaskState::Doing, TaskPriority::High));
    Ok(())
}

#[test]
fn bulk_patch_saves_what_it_can_and_names_what_it_skipped() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let one = tasks.save(&work("Một", None)?, 1)?;
    let two = tasks.save(&work("Hai", None)?, 1)?;
    let mut repeating = work("Lặp", Some(ms(2026, 12, 18, 6)))?;
    repeating.content.repeat = TaskRepeat::Daily;
    let three = tasks.save(&repeating, 1)?;
    let target = |task: &PersonalTask| -> Result<(i64, i64)> { Ok((task.id.context("id")?, task.revision)) };
    let stale = (two.id.context("id")?, two.revision + 5);
    let mut work_queue = TaskWork::default();
    let request = work_queue.begin("1001", 0);
    let job = TaskJob::Patch { targets: vec![target(&one)?, stale, target(&three)?], patch: TaskPatch::Complete(true) };
    let Ok(TaskReply::Patched { saved, skipped }) = job.execute(&db, &request, 2) else {
        anyhow::bail!("patch did not reply with Patched");
    };
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].content.state, TaskState::Completed);
    assert_eq!(skipped.len(), 2);
    assert!(skipped.iter().any(|reason| reason.contains("Hai") && reason.contains("đã thay đổi")));
    assert!(skipped.iter().any(|reason| reason.contains("Lặp")));
    let reloaded = tasks.load(one.id.context("id")?)?.context("task")?;
    assert_eq!(reloaded.content.state, TaskState::Completed);
    assert_eq!(tasks.load(two.id.context("id")?)?.context("task")?.content.state, TaskState::Todo);
    Ok(())
}

#[test]
fn removing_tasks_deletes_what_it_can_and_keeps_changed_ones() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let one = tasks.save(&work("Một", None)?, 1)?;
    let two = tasks.save(&work("Hai", None)?, 1)?;
    let three = tasks.save(&work("Ba", None)?, 1)?;
    let target = |task: &PersonalTask| -> Result<(i64, i64)> { Ok((task.id.context("id")?, task.revision)) };
    let stale = (two.id.context("id")?, two.revision + 5);
    let mut work_queue = TaskWork::default();
    let request = work_queue.begin("1001", 0);
    let job = TaskJob::Remove { targets: vec![target(&one)?, stale, target(&three)?, (9_999, 1)] };
    let Ok(TaskReply::Removed { deleted, files, skipped }) = job.execute(&db, &request, 2) else {
        anyhow::bail!("remove did not reply with Removed");
    };
    assert_eq!(deleted, vec![one.id.context("id")?, three.id.context("id")?]);
    assert!(files.is_empty());
    assert_eq!(skipped.len(), 2);
    assert!(skipped.iter().any(|reason| reason.contains("Hai") && reason.contains("đã thay đổi")));
    assert!(tasks.load(one.id.context("id")?)?.is_none());
    assert!(tasks.load(three.id.context("id")?)?.is_none());
    assert!(tasks.load(two.id.context("id")?)?.is_some());
    Ok(())
}

#[test]
fn duplicate_starts_over_and_copy_text_lists_the_checklist() -> Result<()> {
    let db = MessageStore::open(":memory:")?;
    let tasks = PersonalTasks::new(&db.conn, "1001")?;
    let mut original = work("  Gọi khách  ", Some(ms(2026, 12, 20, 3)))?;
    original.content.description = "Hỏi về hợp đồng".into();
    original.content.state = TaskState::Completed;
    original.content.priority = TaskPriority::High;
    original.content.checklist = vec![
        ChecklistItem { text: "Chuẩn bị giá".into(), checked: true },
        ChecklistItem { text: "  ".into(), checked: false },
        ChecklistItem { text: "Gửi báo giá".into(), checked: false },
    ];
    let saved = tasks.save(&original, 1)?;
    let copy = duplicate_task(&saved);
    assert_eq!(copy.id, None);
    assert_eq!(copy.revision, 0);
    assert_eq!(copy.content.title, "Gọi khách (bản sao)");
    assert_eq!(copy.content.state, TaskState::Todo);
    assert_eq!(copy.content.priority, TaskPriority::High);
    assert_eq!(copy.content.due_at_ms, saved.content.due_at_ms);
    assert!(copy.content.checklist.iter().all(|item| !item.checked));
    assert!(copy.attachments.is_empty());
    assert_eq!(copy.label_ids, saved.label_ids);
    let mut untitled = work("", None)?;
    untitled.content.title.clear();
    assert_eq!(duplicate_task(&untitled).content.title, "Bản sao");
    assert_eq!(task_as_text(&saved), "Gọi khách\n\nHỏi về hợp đồng\n\n[x] Chuẩn bị giá\n[ ] Gửi báo giá");
    assert_eq!(task_as_text(&work("Chỉ tiêu đề", None)?), "Chỉ tiêu đề");
    Ok(())
}

#[test]
fn my_tasks_entries_split_rows_like_lark() {
    use zalo_rust::ui_core::task_board::{quick_counts, QuickView};
    let rows = [
        (TaskGroup::Overdue, false),
        (TaskGroup::Today, true),
        (TaskGroup::Tomorrow, false),
        (TaskGroup::ThisWeek, false),
        (TaskGroup::Later, false),
        (TaskGroup::NoDeadline, true),
        (TaskGroup::Done, true),
    ];
    // Tất cả, Hôm nay, 7 ngày tới, Quá hạn, Từ tin nhắn, Chưa có hạn, Đã hoàn thành.
    assert_eq!(quick_counts(&rows), [7, 1, 3, 1, 2, 1, 1]);
    assert!(!QuickView::FromMessage.matches(TaskGroup::Done, true), "finished tasks leave Từ tin nhắn");
    assert!(QuickView::Done.matches(TaskGroup::Done, false));
    assert_eq!(QuickView::Week.quick_group(), Some(TaskGroup::Today));
    assert_eq!(QuickView::Overdue.quick_group(), None);
    assert_eq!(QuickView::Week.name(), "7 ngày tới");
}

#[test]
fn table_columns_drop_from_the_right_on_narrow_pages() {
    use zalo_rust::ui_core::task_board::{TaskColumn, TaskColumns};
    let columns = TaskColumns::default();
    assert_eq!(columns.shown().iter().map(|(_, name, _)| *name).collect::<Vec<_>>(), ["Liên quan", "Hạn", "Ưu tiên", "Trạng thái"]);
    let full = columns.width();
    assert_eq!(columns.fit(full + 300.0, 240.0), columns);
    let narrow = columns.fit(full + 100.0, 240.0);
    assert!(!narrow.related, "Liên quan goes first");
    assert!(narrow.due && narrow.priority);
    assert!(!columns.fit(100.0, 240.0).any());
    let mut with_labels = columns;
    with_labels.set(TaskColumn::Labels, true);
    assert!(with_labels.get(TaskColumn::Labels));
    assert_eq!(with_labels.width(), full + TaskColumns::LABELS_WIDTH + TaskColumns::GAP);
}

#[test]
fn extra_columns_and_dragged_widths() {
    use zalo_rust::ui_core::task_board::{remind_text, TaskColumn, TaskColumns};
    let mut columns = TaskColumns::default();
    columns.set(TaskColumn::Start, true);
    columns.set(TaskColumn::Location, true);
    let names: Vec<&str> = columns.shown().iter().map(|(_, name, _)| *name).collect();
    assert_eq!(names, ["Liên quan", "Địa điểm", "Bắt đầu", "Hạn", "Ưu tiên", "Trạng thái"]);
    let narrow = columns.fit(columns.width() + 120.0, 240.0);
    assert!(!narrow.location, "the extra columns go before the standard ones");
    columns.set_width(TaskColumn::Due, 10.0);
    assert_eq!(columns.column_width(TaskColumn::Due), TaskColumns::MIN_WIDTH);
    columns.set_width(TaskColumn::Due, 9_000.0);
    assert_eq!(columns.column_width(TaskColumn::Due), TaskColumns::MAX_WIDTH);
    assert_eq!(remind_text(None), "—");
    assert_eq!(remind_text(Some(0)), "Đúng giờ");
    assert_eq!(remind_text(Some(15 * 60_000)), "Trước 15 phút");
    assert_eq!(remind_text(Some(2 * 3_600_000)), "Trước 2 giờ");
    assert_eq!(remind_text(Some(86_400_000)), "Trước 1 ngày");
}

#[test]
fn saved_column_widths_come_back_within_limits() {
    use zalo_rust::ui_core::task_board::{TaskColumn, TaskColumns};
    let mut columns = TaskColumns::default();
    columns.set_width(TaskColumn::Due, 200.0);
    let saved = columns.widths.to_vec();
    let mut next = TaskColumns::default();
    next.restore_widths(&saved);
    assert_eq!(next.column_width(TaskColumn::Due), 200.0);
    let mut odd = TaskColumns::default();
    odd.restore_widths(&[300, 300]);
    assert_eq!(odd, TaskColumns::default(), "a list from another version is ignored");
    let mut wild = TaskColumns::default();
    wild.restore_widths(&[u16::MAX; TaskColumn::COUNT]);
    assert_eq!(wild.column_width(TaskColumn::State), TaskColumns::MAX_WIDTH);
}

#[test]
fn the_timeline_names_each_day_or_only_the_first_of_a_week_or_month() {
    use zalo_rust::ui_core::task_board::TimelineScale;
    let day = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap_or_default();
    assert_eq!(TimelineScale::Day.label(day(27)).as_deref(), Some("27\nCN"));
    assert_eq!(TimelineScale::Week.label(day(28)).as_deref(), Some("28/12"), "a Monday");
    assert_eq!(TimelineScale::Week.label(day(29)), None);
    assert_eq!(TimelineScale::Month.label(day(1)).as_deref(), Some("Th12"));
    assert_eq!(TimelineScale::Month.label(day(2)), None);
}
