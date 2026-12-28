//! Personal tasks shared by both frontends: the one job at a time and its answers, the detail
//! pane, quick adds, rows, saved views and files.

use std::collections::HashSet;

use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone};
use image::RgbaImage;
use zalo_rust::app_core::model::task_detail::{after_choices, task_from_message, TaskDetail};
use zalo_rust::app_core::model::task_quick::{Capture, QuickLine, QuickRead, QuickSlot, TaskPlace};
use zalo_rust::app_core::model::task_rows::{board, completion_job, timeline};
use zalo_rust::app_core::model::task_view::{bar_patch, BarPart, PageView, RowKey, TimelineDrag};
use zalo_rust::app_core::model::tasks::{
    DeleteAsk, Effect, FollowAsk, FollowChoice, Leave, PaneInput, PaneStep, Tasks, BUSY,
};
use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::labels::Label;
use zalo_rust::note_blocks::{BlockKind, NoteBlock};
use zalo_rust::note_image::MAX_PREVIEWS;
use zalo_rust::personal_notes::NoteAttachment;
use zalo_rust::personal_tasks::{
    PersonalTask, PersonalTasks, RelatedKind, RelatedParty, TaskKind, TaskPriority, TaskRepeat, TaskState,
};
use zalo_rust::store::MessageStore;
use zalo_rust::task_calendar::CalendarView;
use zalo_rust::task_editor::TaskEditor;
use zalo_rust::task_lists::{TaskList, TaskSection, TaskView};
use zalo_rust::task_work::{ListOp, TaskJob, TaskPatch, TaskReply};
use zalo_rust::ui_core::task_board::{QuickView, TaskColumn, TaskColumns, TaskGroup, TaskGrouping, TimelineSpan};
use zalo_rust::ui_core::task_props::{pane_status, pane_title, save_label, Prop, PropPart};
use zalo_rust::ui_core::task_words::{due_presets, quick_due, row_notes, when_text, Cell, CellTone, RowFamily};

const ME: &str = "1001";
const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

/// Noon of a Saturday.
fn noon() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 26).unwrap().and_hms_opt(12, 0, 0).unwrap()
}

fn now() -> i64 {
    Local.from_local_datetime(&noon()).unwrap().timestamp_millis()
}

fn named(id: i64, title: &str) -> PersonalTask {
    let mut task = PersonalTask::new(ME, TaskKind::Work).unwrap();
    task.id = Some(id);
    task.revision = 1;
    task.content.title = title.into();
    task
}

fn with(id: i64, title: &str, change: impl FnOnce(&mut PersonalTask)) -> PersonalTask {
    let mut task = named(id, title);
    change(&mut task);
    task
}

fn showing(tasks: Vec<PersonalTask>) -> Tasks {
    let mut shown = Tasks::default();
    shown.tasks = tasks;
    shown.loaded = true;
    shown.catalog_loaded = true;
    shown
}

/// Send `job` and hand `reply` back.
fn answer(tasks: &mut Tasks, job: TaskJob, reply: Result<TaskReply, String>) -> Vec<Effect> {
    assert!(tasks.begin(ME, 1).is_some());
    tasks.started(job, true);
    tasks.came(ME, reply, true, None)
}

fn toasts(effects: &[Effect]) -> Vec<&str> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Toast(text) | Effect::Created { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn settle(tasks: &mut Tasks, input: PaneInput, at: f64) -> PaneStep {
    let editor = tasks.detail.editor.take().unwrap();
    tasks.settle_pane(ME, editor, input, at)
}

fn retitle(tasks: &mut Tasks, title: &str) {
    tasks.detail.editor.as_mut().unwrap().task.content.title = title.into();
}

fn copy(path: &str) -> NoteAttachment {
    NoteAttachment::LocalCopy { relative_path: path.into(), display_name: path.to_uppercase(), is_image: true }
}

fn list(id: i64, name: &str) -> TaskList {
    TaskList { id, name: name.into(), color: [0; 3], sort_key: id, archived: false }
}

fn titles(tasks: &Tasks) -> Vec<String> {
    let page = tasks.list_rows(&[], &[], now()).unwrap();
    page.rows.iter().map(|row| row.shown.task(&tasks.tasks).content.title.clone()).collect()
}

// ---------- One job at a time ----------

#[test]
fn reads_follow_each_other_and_wait_for_an_error_to_be_seen() {
    let mut tasks = Tasks::default();
    assert!(matches!(tasks.wanted_read(), Some(TaskJob::List)));
    assert!(tasks.begin(ME, 1).is_some());
    tasks.started(TaskJob::List, true);
    assert!(tasks.begin(ME, 1).is_none() && tasks.wanted_read().is_none());
    tasks.came(ME, Ok(TaskReply::Listed(vec![named(1, "A")])), true, None);
    assert!(matches!(tasks.wanted_read(), Some(TaskJob::Lists)));
    tasks.catalog_loaded = true;
    assert!(tasks.wanted_read().is_none());
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    assert!(matches!(tasks.wanted_read(), Some(TaskJob::Events { id: 1 })));
    answer(&mut tasks, TaskJob::Events { id: 1 }, Err("đĩa".into()));
    assert_eq!(tasks.error, "đĩa");
    assert!(tasks.wanted_read().is_none() && tasks.retry.is_some());
    tasks.reload();
    assert!(tasks.error.is_empty() && tasks.retry.is_none() && !tasks.loaded);
}

#[test]
fn a_job_that_cannot_be_sent_is_offered_again() {
    let mut tasks = Tasks::default();
    tasks.begin(ME, 1);
    tasks.started(TaskJob::List, false);
    assert!(!tasks.loading && tasks.retry.is_some() && !tasks.error.is_empty());
}

#[test]
fn locking_the_app_stops_the_job_and_drops_its_answer() {
    let mut tasks = Tasks::default();
    let request = tasks.begin(ME, 1).unwrap();
    tasks.started(TaskJob::List, true);
    tasks.stop();
    assert!(request.permit.is_cancelled() && !tasks.loading && !tasks.error.is_empty());
}

#[test]
fn another_account_never_sees_the_questions_of_the_last_one() {
    let mut tasks = showing(vec![named(1, "A")]);
    tasks.enter_account(ME, 1);
    assert!(!tasks.is_foreign(ME, 1) && tasks.is_foreign(ME, 2) && tasks.is_foreign("2002", 1));
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    retitle(&mut tasks, "B");
    tasks.confirm_delete = DeleteAsk::new(&[&tasks.tasks[0]], &[]);
    tasks.view.open_list(3);
    tasks.view.picked.insert(1);
    tasks.quick.capture = Some(Capture::new(None));
    tasks.view.page_view = PageView::Board;
    let request = tasks.begin(ME, 1).unwrap();
    tasks.started(TaskJob::List, true);
    tasks.leave_account();
    assert!(request.permit.is_cancelled() && !tasks.loading);
    assert!(tasks.confirm_delete.is_none() && tasks.quick.capture.is_none() && tasks.tasks.is_empty());
    assert!(tasks.view.scope.is_none() && tasks.view.picked.is_empty());
    assert_eq!(tasks.view.page_view, PageView::Board, "how the page looks stays");
    assert!(tasks.detail.recovery.take("2002").is_none());
    assert_eq!(tasks.detail.recovery.take(ME).unwrap().task.content.title, "B");
}

// ---------- Detail pane ----------

#[test]
fn the_pane_saves_itself_after_a_pause_and_stays_open() {
    let mut tasks = showing(vec![named(1, "A")]);
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    assert!(settle(&mut tasks, PaneInput::default(), 0.0).job.is_none(), "nothing changed");
    retitle(&mut tasks, "B");
    let step = settle(&mut tasks, PaneInput::default(), 1.0);
    assert!(step.job.is_none() && step.wait == Some(1.0));
    assert!(settle(&mut tasks, PaneInput { menu_open: true, ..PaneInput::default() }, 3.0).job.is_none());
    let Some(job @ TaskJob::Save { .. }) = settle(&mut tasks, PaneInput::default(), 3.0).job else { panic!("no save") };
    let stored = with(1, "B", |task| task.revision = 2);
    let effects = answer(&mut tasks, job, Ok(TaskReply::Saved(stored)));
    assert!(effects.is_empty());
    let editor = tasks.detail.editor.as_ref().unwrap();
    assert!(!editor.dirty() && editor.task.revision == 2 && tasks.tasks[0].revision == 2);
}

#[test]
fn saving_by_hand_closes_the_pane() {
    let mut tasks = showing(Vec::new());
    let new = PersonalTask { id: None, revision: 0, ..named(0, "Mới") };
    tasks.open_editor(TaskEditor::new_import(new));
    assert_eq!(settle(&mut tasks, PaneInput::default(), 9.0).wait, None, "a new task is never saved on its own");
    let job = settle(&mut tasks, PaneInput { save: true, ..PaneInput::default() }, 9.0).job.unwrap();
    let effects = answer(&mut tasks, job, Ok(TaskReply::Saved(named(5, "Mới"))));
    assert!(matches!(effects.as_slice(), [Effect::ClosePane]));
    assert!(tasks.detail.editor.is_none() && tasks.return_focus && tasks.tasks.len() == 1);
}

#[test]
fn closing_saves_a_stored_task_and_asks_about_a_new_one() {
    let close = || PaneInput { close: true, ..PaneInput::default() };
    let mut tasks = showing(Vec::new());
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    assert!(settle(&mut tasks, close(), 0.0).closed);
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    retitle(&mut tasks, "B");
    let step = settle(&mut tasks, close(), 0.0);
    assert!(step.job.is_some() && !step.closed);
    tasks.open_editor(TaskEditor::new_import(PersonalTask { id: None, ..named(0, "Mới") }));
    let step = settle(&mut tasks, close(), 0.0);
    assert!(!step.closed && tasks.detail.confirm_discard);
    let step = settle(&mut tasks, PaneInput { discard: true, ..PaneInput::default() }, 0.0);
    assert!(step.closed);
}

#[test]
fn closing_while_an_own_save_runs_waits_for_it() {
    let mut tasks = showing(vec![named(1, "A")]);
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    retitle(&mut tasks, "B");
    settle(&mut tasks, PaneInput::default(), 0.0);
    let job = settle(&mut tasks, PaneInput::default(), 2.0).job.unwrap();
    tasks.begin(ME, 1);
    tasks.started(job, true);
    let step = settle(&mut tasks, PaneInput { close: true, ..PaneInput::default() }, 2.1);
    assert!(!step.closed && !tasks.detail.confirm_discard);
    let effects = tasks.came(ME, Ok(TaskReply::Saved(named(1, "B"))), true, None);
    assert!(matches!(effects.as_slice(), [Effect::ClosePane]));
}

#[test]
fn a_save_asked_for_during_another_job_follows_it() {
    let save = || PaneInput { save: true, ..PaneInput::default() };
    let reading = || {
        let mut tasks = showing(vec![named(1, "A")]);
        tasks.open_editor(TaskEditor::new(named(1, "A")));
        retitle(&mut tasks, "B");
        tasks.begin(ME, 1);
        tasks.started(TaskJob::List, true);
        assert!(settle(&mut tasks, save(), 0.0).job.is_none(), "one job at a time");
        tasks
    };
    let listed = || Ok(TaskReply::Listed(vec![named(1, "A")]));

    let mut tasks = reading();
    assert!(settle(&mut tasks, PaneInput::default(), 0.1).job.is_none());
    tasks.came(ME, listed(), true, None);
    let job = settle(&mut tasks, PaneInput::default(), 0.2).job.expect("the save");
    let effects = answer(&mut tasks, job, Ok(TaskReply::Saved(named(1, "B"))));
    assert!(matches!(effects.as_slice(), [Effect::ClosePane]), "like any save by hand");

    let mut tasks = reading();
    tasks.came(ME, Err("đĩa".into()), true, None);
    assert!(settle(&mut tasks, PaneInput::default(), 0.2).job.is_none(), "the user sees the error first");

    let mut tasks = reading();
    settle(&mut tasks, PaneInput { close: true, ..PaneInput::default() }, 0.1);
    assert!(tasks.detail.confirm_discard);
    tasks.came(ME, listed(), true, None);
    assert!(settle(&mut tasks, PaneInput::default(), 0.2).job.is_none(), "the question is still open");

    let mut tasks = reading();
    tasks.open_editor(TaskEditor::new(named(2, "C")));
    retitle(&mut tasks, "D");
    tasks.came(ME, listed(), true, None);
    assert!(settle(&mut tasks, PaneInput::default(), 0.2).job.is_none(), "another task was opened");
}

#[test]
fn saving_by_hand_during_an_own_save_closes_the_pane_once() {
    let save = || PaneInput { save: true, ..PaneInput::default() };
    let own_save = || {
        let mut tasks = showing(vec![named(1, "A")]);
        tasks.open_editor(TaskEditor::new(named(1, "A")));
        retitle(&mut tasks, "B");
        settle(&mut tasks, PaneInput::default(), 0.0);
        let job = settle(&mut tasks, PaneInput::default(), 2.0).job.unwrap();
        tasks.begin(ME, 1);
        tasks.started(job, true);
        tasks
    };
    let mut tasks = own_save();
    assert!(settle(&mut tasks, save(), 2.1).job.is_none());
    let effects = tasks.came(ME, Ok(TaskReply::Saved(named(1, "B"))), true, None);
    assert!(matches!(effects.as_slice(), [Effect::ClosePane]));

    let mut tasks = own_save();
    retitle(&mut tasks, "C");
    assert!(settle(&mut tasks, save(), 2.1).job.is_none());
    let effects = tasks.came(ME, Ok(TaskReply::Saved(named(1, "B"))), true, None);
    assert!(effects.is_empty() && tasks.detail.editor.is_some());
    let job = settle(&mut tasks, PaneInput::default(), 2.2).job.expect("what was typed since");
    let TaskJob::Save { task, .. } = &job else { panic!("not a save") };
    assert_eq!(task.content.title, "C");
}

#[test]
fn a_rejected_save_is_told_in_the_pane_and_forgets_what_was_to_follow() {
    let child = with(2, "Con", |task| task.content.parent_id = Some(1));
    let mut tasks = showing(vec![named(1, "A"), child]);
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    tasks.detail.editor.as_mut().unwrap().task.content.state = TaskState::Completed;
    assert!(settle(&mut tasks, PaneInput { save: true, ..PaneInput::default() }, 0.0).job.is_none());
    assert!(matches!(tasks.follow_ask, Some(FollowAsk::Editor { .. })));
    let job = tasks.answer_follow_up(FollowChoice::All).unwrap();
    let rejected = answer(&mut tasks, job, Ok(TaskReply::SaveRejected("sai".into())));
    assert!(rejected.is_empty() && tasks.error.is_empty());
    assert_eq!(tasks.detail.editor.as_ref().unwrap().error, "sai");
    let job = settle(&mut tasks, PaneInput { save: true, ..PaneInput::default() }, 0.0).job;
    assert!(job.is_none(), "it asks again");
    let job = tasks.answer_follow_up(FollowChoice::Only).unwrap();
    let effects = answer(&mut tasks, job, Ok(TaskReply::Saved(named(1, "A"))));
    assert!(!effects.iter().any(|effect| matches!(effect, Effect::Send(_))), "the subtasks stay open");
}

#[test]
fn completing_from_the_pane_can_take_the_subtasks_along() {
    let child = with(2, "Con", |task| task.content.parent_id = Some(1));
    let mut tasks = showing(vec![named(1, "A"), child]);
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    tasks.detail.editor.as_mut().unwrap().task.content.state = TaskState::Completed;
    settle(&mut tasks, PaneInput { save: true, ..PaneInput::default() }, 0.0);
    assert!(tasks.answer_follow_up(FollowChoice::Neither).is_none());
    assert!(!tasks.detail.editor.as_ref().unwrap().saving(), "the save is taken back");
    settle(&mut tasks, PaneInput { save: true, ..PaneInput::default() }, 0.0);
    let job = tasks.answer_follow_up(FollowChoice::All).unwrap();
    let effects = answer(&mut tasks, job, Ok(TaskReply::Saved(named(1, "A"))));
    let Some(Effect::Send(TaskJob::Patch { targets, patch })) = effects.last() else { panic!("no follow-up") };
    assert_eq!((targets.as_slice(), patch), (&[(2, 1)][..], &TaskPatch::Complete(true)));
}

#[test]
fn leaving_the_page_closes_a_clean_pane_and_asks_about_a_changed_one() {
    let mut tasks = showing(vec![named(1, "A")]);
    assert_eq!(tasks.may_leave(ME, true, None), Leave::Free);
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    assert_eq!(tasks.may_leave(ME, false, Some("bận")), Leave::Stay("bận"));
    assert_eq!(tasks.may_leave(ME, false, None), Leave::PaneClosed);
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    retitle(&mut tasks, "B");
    assert_eq!(tasks.may_leave(ME, false, None), Leave::Asks);
    assert!(tasks.detail.confirm_discard && tasks.leave_for_other(ME).is_err());
    tasks.leave_account();
    assert_eq!(tasks.may_leave(ME, false, None), Leave::Free);
    assert!(matches!(tasks.may_leave(ME, true, None), Leave::Stay(_)), "the draft would be lost");
}

#[test]
fn leaving_cancels_a_task_that_is_still_opening() {
    let mut tasks = showing(vec![named(1, "A")]);
    let request = tasks.begin(ME, 1).unwrap();
    tasks.started(TaskJob::Open { id: 1 }, true);
    assert!(tasks.is_opening());
    assert_eq!(tasks.may_leave(ME, false, None), Leave::Free);
    assert!(request.permit.is_cancelled() && !tasks.loading);
    let mut away = showing(Vec::new());
    away.begin(ME, 1);
    away.started(TaskJob::Open { id: 1 }, true);
    assert!(away.came(ME, Ok(TaskReply::Opened(named(1, "A"))), false, None).is_empty(), "the page was left");
}

#[test]
fn the_description_keeps_its_blocks_while_they_mean_the_same() {
    let mut detail = TaskDetail::default();
    detail.install(TaskEditor::new(named(1, "A")));
    *detail.description("") = vec![NoteBlock::new(BlockKind::Bullet, "một")];
    assert_eq!(detail.description("khác")[0].text, "khác", "a text changed elsewhere is read again");
}

#[test]
fn a_task_waits_only_for_open_tasks_that_do_not_wait_for_it() {
    let tasks = vec![
        named(1, "Gọi khách"),
        with(2, "Gửi báo giá", |task| task.content.after = vec![1]),
        with(3, "Gọi lại", |task| task.content.state = TaskState::Completed),
        named(4, "Gọi kho"),
        named(5, "Gọi xe"),
    ];
    let names: Vec<_> = after_choices(Some(1), &[5], " GỌI ", &tasks).iter().map(|task| task.id.unwrap()).collect();
    assert_eq!(names, [4]);
    assert_eq!(after_choices(Some(1), &[], "", &tasks).len(), 2);
}

#[test]
fn a_message_becomes_a_task_with_its_sender_group_and_quote() {
    let message =
        ChatMessage { id: "m".into(), text: "Gửi báo giá".into(), sender: "An".into(), ..Default::default() };
    let group = Thread { id: "g".into(), name: "Nhóm".into(), is_group: true, ..Default::default() };
    let task = task_from_message(ME, "g", &message, TaskKind::Appointment, &[group]).unwrap();
    assert_eq!((task.content.title.as_str(), task.content.kind), ("Gửi báo giá", TaskKind::Appointment));
    assert_eq!(task.content.source.unwrap().message_id, "m");
    assert_eq!(task.related.last().unwrap().display_name, "Nhóm");
    assert!(task.attachments.is_empty() && task.content.source_quote.is_some());
    let recalled = ChatMessage { text: "[Tin nhắn đã thu hồi]".into(), ..message };
    assert!(task_from_message(ME, "g", &recalled, TaskKind::Work, &[]).is_err());
}

// ---------- Quick adds ----------

fn quick(tasks: &mut Tasks, line: &QuickLine) -> TaskJob {
    let job = tasks.quick_job(line, ME, &[]).unwrap();
    tasks.begin(ME, 1);
    tasks.started(job.clone(), true);
    tasks.quick_started(line).unwrap();
    job
}

fn line(text: &str) -> QuickLine {
    QuickLine { text: text.into(), read_when: true, ..QuickLine::default() }
}

#[test]
fn a_typed_line_stays_until_its_task_is_stored() {
    let mut tasks = showing(Vec::new());
    tasks.quick.open(QuickSlot::Group(Some(TaskGroup::Today)));
    tasks.quick.text = "Gọi khách".into();
    let typed = tasks.quick.line(QuickSlot::Group(Some(TaskGroup::Today)), Some(3), true, noon().date());
    assert_eq!((typed.date, typed.place.list), (Some(noon().date()), Some(3)));
    quick(&mut tasks, &typed);
    assert_eq!(tasks.quick_job(&typed, ME, &[]).unwrap_err(), BUSY);
    assert_eq!(tasks.quick.text, "Gọi khách");
    let effects = tasks.came(ME, Ok(TaskReply::Saved(named(7, "Gọi khách"))), true, None);
    assert!(matches!(&effects[0], Effect::Created { id: 7, revision: 1, .. }));
    assert!(matches!(&effects[1], Effect::Open(_)));
    assert!(tasks.quick.text.is_empty() && tasks.quick.slot.is_none());
    assert!(tasks.quick_job(&line("  "), ME, &[]).unwrap_err().contains("Nhập tiêu đề"));
}

#[test]
fn trying_a_quick_add_again_leaves_the_open_draft_alone() {
    let mut tasks = showing(Vec::new());
    tasks.quick.text = "Gọi khách".into();
    quick(&mut tasks, &line("Gọi khách"));
    tasks.came(ME, Err("đĩa".into()), true, None);
    assert!(!tasks.error.is_empty() && tasks.quick.text == "Gọi khách");
    tasks.open_editor(TaskEditor::new_import(PersonalTask { id: None, ..named(0, "Đang viết") }));
    let again = tasks.retry.clone().unwrap();
    let effects = answer(&mut tasks, again, Ok(TaskReply::Saved(named(7, "Gọi khách"))));
    assert_eq!(toasts(&effects), ["Đã tạo “Gọi khách”."]);
    assert_eq!(tasks.detail.editor.as_ref().unwrap().task.content.title, "Đang viết");
    assert!(tasks.quick.text.is_empty());
}

#[test]
fn the_capture_box_closes_stays_open_or_shows_the_error() {
    let thread = RelatedParty { kind: RelatedKind::Group, id: "g".into(), display_name: "Nhóm".into() };
    let mut capture = Capture::new(Some(thread.clone()));
    assert!(capture.link);
    assert_eq!(capture.line().related, [thread]);
    capture.link = false;
    assert!(capture.line().related.is_empty());
    let mut tasks = showing(Vec::new());
    for keep in [true, false] {
        tasks.quick.capture = Some(Capture { text: "Gọi".into(), ..Capture::new(None) });
        quick(&mut tasks, &line("Gọi"));
        tasks.quick.capture_pending = Some(keep);
        tasks.came(ME, Err("đĩa".into()), true, None);
        assert_eq!(tasks.quick.capture.as_ref().unwrap().error, "đĩa");
        assert!(tasks.quick.capture_pending.is_none());
        quick(&mut tasks, &line("Gọi"));
        tasks.quick.capture_pending = Some(keep);
        tasks.came(ME, Ok(TaskReply::Saved(named(7, "Gọi"))), true, None);
        assert_eq!(tasks.quick.capture.as_ref().map(|capture| capture.text.as_str()), keep.then_some(""));
    }
}

#[test]
fn a_subtask_is_added_below_the_open_task() {
    let mut tasks = showing(vec![named(1, "A")]);
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    tasks.quick.subtask_text = "Con".into();
    let place = TaskPlace { parent: Some(1), ..TaskPlace::default() };
    let TaskJob::Save { task, .. } = quick(&mut tasks, &QuickLine { place, ..line("Con") }) else { panic!("no save") };
    assert_eq!(task.content.parent_id, Some(1));
    let stored = with(2, "Con", |task| task.content.parent_id = Some(1));
    let effects = tasks.came(ME, Ok(TaskReply::Saved(stored)), true, None);
    assert_eq!(toasts(&effects), ["Đã thêm việc con “Con”."]);
    assert!(tasks.quick.subtask_text.is_empty() && tasks.quick.subtask_refocus && tasks.detail.editor.is_some());
}

#[test]
fn a_line_takes_the_day_of_its_group_unless_it_names_one() {
    let read = |text: &str, date| QuickRead::of(text, date, noon(), &[], true);
    let today = noon().date();
    let at = |due: Option<NaiveDateTime>| due.unwrap().format("%d %H:%M").to_string();
    assert_eq!(at(read("Gọi", Some(today)).due), "26 17:00");
    assert_eq!(at(quick_due(&read("Gọi", None).parsed, Some(today), today.and_hms_opt(18, 0, 0).unwrap())), "26 23:59");
    assert_eq!(at(read("Gọi", today.succ_opt()).due), "27 09:00");
    assert_eq!(at(read("Gọi mai 15h", Some(today)).due), "27 15:00");
    assert_eq!(read("Gọi", None).due, None);
    let kept = QuickRead::of("Gọi mai", None, noon(), &[], false);
    assert!(kept.names_when && kept.due.is_none() && kept.parsed.title == "Gọi mai");
}

// ---------- Changes that carry other tasks along ----------

#[test]
fn completing_a_parent_asks_about_open_subtasks() {
    let tasks = || {
        let child = |id, state| {
            with(id, "Con", |task| {
                task.content.parent_id = Some(1);
                task.content.state = state;
            })
        };
        showing(vec![named(1, "Cha"), child(2, TaskState::Todo), child(3, TaskState::Completed)])
    };
    let job = || TaskJob::Complete { id: 1, revision: 1, completed: true };
    let mut asked = tasks();
    assert!(asked.ask_follow_ups(job()).is_none());
    assert_eq!(asked.follow_ask.as_ref().unwrap().texts().title, "Hoàn thành luôn 1 việc con?");
    assert!(matches!(asked.answer_follow_up(FollowChoice::Only), Some(TaskJob::Complete { id: 1, .. })));
    asked.ask_follow_ups(TaskJob::Patch { targets: vec![(1, 1)], patch: TaskPatch::State(TaskState::Completed) });
    let Some(TaskJob::Patch { targets, .. }) = asked.answer_follow_up(FollowChoice::All) else { panic!("no patch") };
    assert_eq!(targets, [(1, 1), (2, 1)]);
    assert!(asked.ask_follow_ups(TaskJob::Complete { id: 2, revision: 1, completed: true }).is_some());
    let both = TaskJob::Patch { targets: vec![(1, 1), (2, 1)], patch: TaskPatch::Complete(true) };
    assert!(asked.ask_follow_ups(both).is_some(), "several tasks were chosen on purpose");
}

#[test]
fn moving_a_task_asks_about_the_ones_that_wait_for_it() {
    let waiting = |id, due| {
        with(id, "Chờ", |task| {
            task.content.after = vec![1];
            task.content.due_at_ms = due;
        })
    };
    let mut tasks = showing(vec![named(1, "A"), waiting(2, Some(now())), waiting(3, None)]);
    let shift = || TaskJob::Patch { targets: vec![(1, 1)], patch: TaskPatch::Shift(-2) };
    assert!(tasks.ask_follow_ups(shift()).is_none());
    assert!(tasks.follow_ask.as_ref().unwrap().texts().body.contains("-2 ngày"));
    let Some(TaskJob::Patch { targets, .. }) = tasks.answer_follow_up(FollowChoice::All) else { panic!("no patch") };
    assert_eq!(targets, [(1, 1), (2, 1)], "a task without a day has nothing to move");
    tasks.ask_follow_ups(shift());
    let Some(TaskJob::Patch { targets, .. }) = tasks.answer_follow_up(FollowChoice::Only) else { panic!("no patch") };
    assert_eq!(targets, [(1, 1)]);
    assert!(tasks.answer_follow_up(FollowChoice::Only).is_none());
}

#[test]
fn the_open_task_is_changed_only_in_its_pane() {
    let mut tasks = showing(vec![named(1, "A"), named(2, "B")]);
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    let (job, told) = tasks.spare_open_task(TaskJob::Complete { id: 1, revision: 1, completed: true });
    assert!(job.is_none() && told.is_some());
    let patch = TaskPatch::Priority(TaskPriority::High);
    let bulk = TaskJob::Patch { targets: vec![(1, 1), (2, 1)], patch: patch.clone() };
    let (Some(TaskJob::Patch { targets, .. }), Some(_)) = tasks.spare_open_task(bulk) else { panic!("no patch") };
    assert_eq!(targets, [(2, 1)]);
    let (job, _) = tasks.spare_open_task(TaskJob::Patch { targets: vec![(1, 1)], patch });
    assert!(job.is_none());
    assert!(matches!(tasks.spare_open_task(TaskJob::List), (Some(TaskJob::List), None)));
}

#[test]
fn deleting_names_what_goes_along() {
    let parent = with(1, "Cha", |task| task.attachments = vec![copy("a.png")]);
    let child = with(2, "Con", |task| task.content.parent_id = Some(1));
    let all = [parent, child];
    let ask = DeleteAsk::new(&[&all[0]], &all).unwrap();
    assert_eq!(
        ask.body,
        "“Cha” và 1 tệp đính kèm sẽ bị xóa khỏi máy. Không thể khôi phục. Các việc con (1) cũng bị xóa."
    );
    assert_eq!((ask.title(), ask.targets.as_slice()), ("Xóa công việc này?", &[(1, 1)][..]));
    assert!(DeleteAsk::new(&[], &all).is_none());
    let mut tasks = showing(all.to_vec());
    tasks.open_editor(TaskEditor::new(tasks.tasks[0].clone()));
    tasks.view.picked.extend([1, 2]);
    let reply =
        TaskReply::Removed { deleted: vec![1], files: vec![copy("a.png")], skipped: vec!["B giữ lại".into()] };
    let effects = answer(&mut tasks, TaskJob::Remove { targets: vec![(1, 1), (2, 1)] }, Ok(reply));
    assert_eq!(toasts(&effects), ["Đã xóa 1 công việc, giữ lại 1. B giữ lại"]);
    assert!(matches!(effects[0], Effect::ClosePane) && tasks.detail.editor.is_none());
    assert_eq!(tasks.view.picked.iter().copied().collect::<Vec<_>>(), [2]);
    assert_eq!(tasks.files.to_clean(ME).unwrap().len(), 1);
}

#[test]
fn a_bulk_change_reports_what_it_skipped() {
    let mut tasks = showing(vec![named(1, "A"), named(2, "B")]);
    tasks.view.picked.extend([1, 2]);
    let job = || TaskJob::Patch { targets: vec![(1, 1), (2, 1)], patch: TaskPatch::Complete(true) };
    let changed = with(1, "A2", |task| task.revision = 2);
    let reply = TaskReply::Patched { saved: vec![changed], skipped: vec!["B lặp lại.".into()] };
    let effects = answer(&mut tasks, job(), Ok(reply));
    assert_eq!(toasts(&effects), ["Đã cập nhật 1 công việc, bỏ qua 1. B lặp lại."]);
    assert_eq!(tasks.tasks[0].content.title, "A2");
    assert!(tasks.view.picked.is_empty());
    let single = TaskJob::Patch { targets: vec![(1, 2)], patch: TaskPatch::Complete(true) };
    let quiet = answer(&mut tasks, single, Ok(TaskReply::Patched { saved: Vec::new(), skipped: Vec::new() }));
    assert!(quiet.is_empty());
}

// ---------- Rows, lists and views ----------

#[test]
fn the_list_groups_by_deadline_and_keeps_finished_tasks_closed() {
    let due =
        |id, title: &str, days: i64| with(id, title, |task| task.content.due_at_ms = Some(now() + days * DAY + HOUR));
    let done = with(9, "Xong", |task| task.content.state = TaskState::Completed);
    let child = with(5, "Con", |task| task.content.parent_id = Some(1));
    let mut tasks = showing(vec![done, due(3, "Mai", 1), due(1, "Nay", 0), due(2, "Trễ", -2), child]);
    assert_eq!(titles(&tasks), ["Trễ", "Nay", "Mai"]);
    let page = tasks.list_rows(&[], &[], now()).unwrap();
    assert_eq!((page.done_count, page.done_open, page.children[&1].len()), (1, false, 1));
    let ids = |tasks: &Tasks| {
        let keys = page.keys(&tasks.tasks, 0..page.rows.len(), &tasks.view);
        keys.iter().map(|key: &RowKey| key.id).collect::<Vec<_>>()
    };
    assert_eq!(ids(&tasks), [2, 1, 5, 3]);
    tasks.view.toggle_folded(1);
    assert_eq!(ids(&tasks), [2, 1, 3]);
    tasks.view.open_quick(QuickView::Done);
    assert_eq!(titles(&tasks), ["Xong"]);
    tasks.count_quick(now());
    assert_eq!(tasks.view.counts[3], 1);
    assert_eq!(tasks.overdue_badge(now()), "1");
}

#[test]
fn an_open_list_is_grouped_by_its_sections() {
    let place = |id, title: &str, section| {
        with(id, title, |task| {
            task.content.list_id = Some(7);
            task.content.section_id = section;
        })
    };
    let mut tasks =
        showing(vec![place(1, "Lẻ", None), place(2, "Hai", Some(20)), place(3, "Một", Some(10)), named(4, "Khác")]);
    tasks.lists = vec![list(7, "Dự án")];
    let section = |id, name: &str| TaskSection { id, list_id: 7, name: name.into(), sort_key: id };
    tasks.sections = vec![section(10, "Đầu"), section(20, "Cuối")];
    tasks.open_task_list(7);
    assert_eq!(titles(&tasks), ["Lẻ", "Một", "Hai"]);
    let page = tasks.list_rows(&[], &[], now()).unwrap();
    assert_eq!(page.sections.unwrap().len(), 2);
    assert_eq!((tasks.heading().as_str(), tasks.view_summary(now()).as_str()), ("Dự án", "3 công việc · 2 mục"));
    assert_eq!((tasks.list_count(7), tasks.list_count(8)), (3, 0));
    let gone = TaskReply::Catalog {
        lists: Vec::new(),
        sections: Vec::new(),
        created: None,
        moved_tasks: true,
        views: Vec::new(),
    };
    let effects = answer(&mut tasks, TaskJob::ListOp(ListOp::DeleteList { id: 7, move_to: None }), Ok(gone));
    assert_eq!(toasts(&effects), ["Đã xóa danh sách. Công việc của nó được giữ lại."]);
    assert!(tasks.view.scope.is_none() && !tasks.loaded);
    assert_eq!(tasks.view.effective_grouping(), TaskGrouping::Deadline);
}

#[test]
fn a_new_list_opens_and_its_question_tells_where_tasks_go() {
    let mut tasks = showing(vec![with(1, "A", |task| task.content.list_id = Some(7))]);
    tasks.view.list_name = Some((None, "Dự án".into()));
    let made = TaskReply::Catalog {
        lists: vec![list(7, "Dự án")],
        sections: Vec::new(),
        created: Some(7),
        moved_tasks: false,
        views: Vec::new(),
    };
    answer(&mut tasks, TaskJob::ListOp(ListOp::CreateList { name: "Dự án".into(), color: [0; 3] }), Ok(made));
    assert!(tasks.view.scope == Some(7) && tasks.view.list_name.is_none());
    let (title, body) = tasks.delete_list_question(7).unwrap();
    assert_eq!(title, "Xóa danh sách “Dự án”?");
    assert!(body.starts_with("1 công việc sẽ chuyển"));
    assert!(tasks.delete_list_question(8).is_none());
}

#[test]
fn a_summary_leaves_finished_tasks_out_also_in_a_list_opened_from_done() {
    let place = |id, title: &str, state| {
        with(id, title, |task| {
            task.content.list_id = Some(7);
            task.content.state = state;
        })
    };
    let mut tasks = showing(vec![place(1, "Mở", TaskState::Todo), place(2, "Xong", TaskState::Completed)]);
    tasks.lists = vec![list(7, "Dự án")];
    tasks.view.open_quick(QuickView::Done);
    let summary = tasks.summary_message(now());
    assert!(summary.contains("Xong") && !summary.contains("Mở"));
    tasks.open_task_list(7);
    let summary = tasks.summary_message(now());
    assert!(summary.contains("Dự án") && summary.contains("Mở") && !summary.contains("Xong"));
}

#[test]
fn a_repeating_task_is_shown_where_its_current_occurrence_belongs() {
    let daily = with(1, "Hằng ngày", |task| {
        task.content.repeat = TaskRepeat::Daily;
        let start = Local::now().date_naive().pred_opt().unwrap().and_hms_opt(23, 59, 0).unwrap();
        task.content.due_at_ms = Some(Local.from_local_datetime(&start).unwrap().timestamp_millis());
    });
    let mut tasks = showing(vec![daily]);
    let real_now = chrono::Utc::now().timestamp_millis();
    tasks.count_quick(real_now);
    let place =
        QuickView::ALL.iter().zip(tasks.view.counts).find(|((view, _), count)| *view != QuickView::All && *count > 0);
    let ((quick, _), _) = place.expect("it is counted in one entry");
    tasks.view.open_quick(*quick);
    assert_eq!(timeline(&tasks.tasks, &[], &tasks.view, real_now).len(), 1, "the timeline agrees with the count");
    assert!(tasks.summary_message(real_now).contains("Hằng ngày"));
}

#[test]
fn board_columns_and_timeline_rows() {
    let state = |id, state| with(id, "A", |task| task.content.state = state);
    let mut tasks =
        showing(vec![state(1, TaskState::Doing), state(2, TaskState::Cancelled), state(3, TaskState::Todo)]);
    tasks.tasks[2].content.due_at_ms = Some(now());
    let columns = board(&tasks.tasks, &tasks.view, now());
    assert_eq!(columns.iter().map(|(_, _, cards)| cards.len()).sum::<usize>(), 3);
    let rows = timeline(&tasks.tasks, &[], &tasks.view, now());
    assert_eq!(rows.iter().map(|(index, span)| (*index, span.is_some())).collect::<Vec<_>>(), [(2, true), (0, false)]);
    let day = noon().date();
    let span = Some(TimelineSpan { start: day, end: day, milestone: false });
    let drag = TimelineDrag { id: 1, part: BarPart::Whole, dx: 70.0 };
    assert_eq!(bar_patch(drag.part, span, drag.days(28.0)), Some(TaskPatch::Shift(3)));
    assert_eq!(bar_patch(BarPart::End, span, 1), Some(TaskPatch::Due(day.succ_opt())));
    assert_eq!(bar_patch(BarPart::Start, None, 1), None);
    assert_eq!(bar_patch(BarPart::Whole, span, 0), None);
}

#[test]
fn ticking_a_repeating_task_needs_its_occurrence() {
    let mut task = named(1, "A");
    assert!(matches!(completion_job(&task, None, true), Some(TaskJob::Complete { completed: true, .. })));
    task.content.repeat = TaskRepeat::Weekly;
    assert!(completion_job(&task, None, true).is_none());
    assert!(matches!(completion_job(&task, Some(5), false), Some(TaskJob::Period { at_ms: 5, state: None, .. })));
    task.content.state = TaskState::Cancelled;
    assert!(completion_job(&task, Some(5), true).is_none());
}

#[test]
fn a_saved_view_comes_back_without_lists_and_labels_that_are_gone() {
    let mut tasks = showing(Vec::new());
    tasks.lists = vec![list(7, "Dự án")];
    tasks.open_task_list(7);
    tasks.view.page_view = PageView::Timeline;
    tasks.view.filter.query = "báo giá".into();
    tasks.view.filter.labels = vec![1, 2];
    tasks.view.columns.set(TaskColumn::Location, true);
    let view = TaskView { id: 4, name: "Của tôi".into(), payload: tasks.view.payload() };
    let mut other = showing(Vec::new());
    let label = Label { id: 2, name: "Khách".into(), color: [0; 3], position: 0 };
    other.apply_view(&view, Some(&[label])).unwrap();
    assert_eq!((other.view.scope, other.view.grouping), (None, TaskGrouping::Deadline));
    assert_eq!((other.view.page_view, other.view.active_view), (PageView::Timeline, Some(4)));
    assert_eq!((other.view.filter.query.as_str(), other.view.filter.labels.as_slice()), ("báo giá", &[2][..]));
    assert!(other.view.columns.get(TaskColumn::Location));
    tasks.apply_view(&view, None).unwrap();
    assert_eq!((tasks.view.scope, tasks.view.grouping), (Some(7), TaskGrouping::Section));
    let broken = TaskView { payload: "{".into(), ..view };
    assert!(tasks.apply_view(&broken, None).is_err());
    let former = r#"{"quick":1,"list":null,"grouping":0,"sort":0,"page":1,"columns":[true,true,true,true,true],"states":[],"priorities":[],"labels":[],"thread":null,"query":""}"#;
    tasks.apply_view(&TaskView { id: 5, name: String::new(), payload: former.into() }, None).unwrap();
    assert_eq!(tasks.view.page_view, PageView::Board, "views saved before new columns still open");
}

#[test]
fn the_calendar_steps_by_what_it_shows_and_widths_belong_to_an_account() {
    let mut view = Tasks::default().view;
    view.selected = NaiveDate::from_ymd_opt(2026, 1, 31).unwrap();
    view.shift_date(true);
    assert_eq!(view.selected, NaiveDate::from_ymd_opt(2026, 2, 28).unwrap());
    view.calendar = CalendarView::Week;
    view.shift_date(false);
    assert_eq!(view.selected, NaiveDate::from_ymd_opt(2026, 2, 21).unwrap());
    view.shift_timeline(false, noon().date());
    assert_eq!(view.timeline_first, noon().date().checked_sub_days(chrono::Days::new(7)));
    let wide = vec![200; TaskColumn::COUNT];
    view.use_widths(ME, Some(&wide));
    assert_eq!(view.columns.widths[0], 200);
    view.use_widths("2002", None);
    assert_eq!(view.columns.widths, TaskColumns::default().widths);
}

// ---------- Files ----------

#[test]
fn late_files_are_cleaned_up_unless_a_note_or_draft_uses_them() {
    let mut tasks = showing(Vec::new());
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    let nonce = tasks.detail.nonce;
    tasks.files.pick_started(ME, nonce, true);
    assert!(tasks.is_picking(ME) && matches!(tasks.may_leave(ME, false, None), Leave::Stay(_)));
    let items = |path: &str| vec![(copy(path), Some(RgbaImage::new(1, 1)))];
    let previews = tasks.files.picked(ME, nonce, tasks.detail.editor.as_mut(), items("a.png"), Vec::new());
    assert_eq!(previews.len(), 1);
    assert!(!tasks.is_picking(ME) && tasks.detail.editor.as_ref().unwrap().dirty());
    tasks.files.picked(ME, nonce, tasks.detail.editor.as_mut(), items("b.png"), Vec::new());
    assert_eq!(tasks.files.to_clean(ME).unwrap(), &[copy("b.png")], "nobody asked for it any more");
    assert!(!tasks.cleans_up(ME) && tasks.cleanup_job(ME, Vec::new()).is_none(), "the pane is open");
    tasks.leave_account();
    assert!(tasks.cleans_up(ME));
    let Some(TaskJob::Cleanup { candidates, protected }) = tasks.cleanup_job(ME, vec![copy("n.png")]) else {
        panic!("no cleanup")
    };
    assert_eq!(
        (candidates.as_slice(), protected.as_slice()),
        (&[copy("b.png")][..], &[copy("n.png"), copy("a.png")][..])
    );
    let job = TaskJob::Cleanup { candidates: candidates.clone(), protected };
    answer(&mut tasks, job.clone(), Err("đĩa".into()));
    assert!(tasks.error.is_empty() && tasks.files.cleanup_notice(ME).unwrap().contains("Thử dọn"));
    answer(&mut tasks, job, Ok(TaskReply::Cleaned(candidates, Vec::new())));
    assert!(tasks.files.cleanup_notice(ME).is_none());
}

#[test]
fn images_and_files_open_only_while_attached() {
    let task = with(1, "A", |task| task.attachments = vec![copy("a.png")]);
    let mut files = Tasks::default().files;
    assert_eq!(files.previews_to_load(&task).unwrap(), ["a.png"]);
    assert!(files.previews_to_load(&task).is_none());
    let images = vec![("a.png".to_owned(), RgbaImage::new(1, 1)), ("x.png".to_owned(), RgbaImage::new(1, 1))];
    assert_eq!(files.previews_came(&task, images.clone(), false).len(), 1);
    assert!(files.previews_came(&task, images, true).is_empty(), "it was answered already");
    files.image_loading = Some("a.png".into());
    assert_eq!(files.image_came(&task, "a.png", true).as_deref(), Some("A.PNG"));
    files.image_loading = Some("a.png".into());
    assert!(files.image_came(&task, "a.png", false).is_none() && !files.error.is_empty());
    files.file_loading = Some("x.png".into());
    assert!(files.file_came(&task, "x.png", Ok("/x".into())).is_none());
    let mut task = task;
    files.remove(&mut task, 4);
    files.remove(&mut task, 0);
    assert!(task.attachments.is_empty() && files.previews.is_empty());
}

#[test]
fn a_task_loads_a_bounded_number_of_previews_once() {
    let many = |task: &mut PersonalTask| {
        task.attachments = (0..MAX_PREVIEWS + 5).map(|index| copy(&format!("{index}.png"))).collect();
    };
    let task = with(1, "A", many);
    let mut files = Tasks::default().files;
    let paths = files.previews_to_load(&task).unwrap();
    assert_eq!(paths.len(), MAX_PREVIEWS);
    let images = task.attachments.iter().map(|file| match file {
        NoteAttachment::LocalCopy { relative_path, .. } => (relative_path.clone(), RgbaImage::new(1, 1)),
        _ => unreachable!(),
    });
    assert_eq!(files.previews_came(&task, images.collect(), false).len(), MAX_PREVIEWS);
    files.retry_previews();
    assert!(files.previews_to_load(&task).is_none(), "the limit is reached");
}

#[test]
fn a_task_being_saved_takes_no_files_and_sends_no_second_save() {
    let mut tasks = showing(vec![named(1, "A")]);
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    retitle(&mut tasks, "B");
    let nonce = tasks.detail.nonce;
    tasks.files.pick_started(ME, nonce, true);
    let save = || PaneInput { save: true, ..PaneInput::default() };
    assert!(settle(&mut tasks, save(), 0.0).job.is_none(), "files are on their way");
    tasks.files.picked(ME, nonce, tasks.detail.editor.as_mut(), Vec::new(), Vec::new());
    let job = settle(&mut tasks, save(), 0.0).job.unwrap();
    tasks.begin(ME, 1);
    tasks.started(job, true);
    assert!(settle(&mut tasks, save(), 0.0).job.is_none(), "a save is on its way");
    tasks.files.pick_started(ME, nonce, true);
    tasks.files.picked(ME, nonce, tasks.detail.editor.as_mut(), vec![(copy("a.png"), None)], Vec::new());
    assert!(tasks.detail.editor.as_ref().unwrap().task.attachments.is_empty());
    assert_eq!(tasks.files.to_clean(ME).unwrap(), &[copy("a.png")]);
}

// ---------- Wording ----------

#[test]
fn a_row_tells_when_and_what_it_waits_for() {
    let due = |ms| with(1, "A", |task| task.content.due_at_ms = Some(ms));
    let text = |task: &PersonalTask, group, closed| when_text(task, group, closed, noon()).map(|(text, _)| text);
    assert_eq!(text(&due(now() + 5 * HOUR), TaskGroup::Today, true).as_deref(), Some("17:00"));
    let meeting = with(2, "Họp", |task| {
        task.content.kind = TaskKind::Appointment;
        task.content.start_at_ms = Some(now() + HOUR);
        task.content.due_at_ms = Some(now() + 2 * HOUR);
    });
    assert_eq!(text(&meeting, TaskGroup::Today, false).as_deref(), Some("13:00 – 14:00"));
    let waits = with(3, "B", |task| {
        task.content.after = vec![1, 9];
        task.content.repeat = TaskRepeat::Weekly;
        task.content.state = TaskState::Doing;
    });
    let all = [named(1, "A")];
    let family = RowFamily { subtasks: Some((1, 3)), parent_title: None };
    assert_eq!(
        row_notes(&waits, &waits, family, &all, false, false),
        ["1/3 việc con", "Chờ “A”", "Hằng tuần", "Đang làm"]
    );
    assert_eq!(row_notes(&waits, &waits, RowFamily::default(), &all, false, true), ["Chờ “A”", "Hằng tuần"]);
    let cell = |column| Cell::of(column, &waits, &[], TaskGroup::NoDeadline, false, noon());
    assert_eq!((cell(TaskColumn::Due).text.as_str(), cell(TaskColumn::Due).tone), ("—", CellTone::Muted));
    assert_eq!(cell(TaskColumn::State).tone, CellTone::Accent);
    assert_eq!(due_presets(noon().date())[2].1, NaiveDate::from_ymd_opt(2026, 12, 28));
}

#[test]
fn the_pane_shows_set_properties_and_offers_the_rest() {
    let mut editor = TaskEditor::new(named(1, "A"));
    assert_eq!(Prop::tiles(&editor), [Prop::State, Prop::Priority]);
    assert!(Prop::missing(&editor).contains(&Prop::Due));
    editor.due = "26/12/2026 17:00".into();
    assert!(Prop::tiles(&editor).contains(&Prop::Due) && !Prop::missing(&editor).contains(&Prop::Due));
    editor.task.label_ids = vec![9];
    assert_eq!(Prop::Labels.parts(&editor, &[], noon()), [PropPart::Text("Nhãn đã xóa".into())]);
    assert_eq!(pane_status(&editor, false), "Sẽ tự lưu khi bạn ngừng gõ");
    assert_eq!((pane_status(&editor, true), save_label(&editor)), ("Đang lưu…", "Lưu"));
    let mut meeting = PersonalTask { id: None, ..named(0, " ") };
    meeting.content.kind = TaskKind::Appointment;
    let editor = TaskEditor::new(meeting);
    assert_eq!((pane_title(&editor).as_str(), save_label(&editor)), ("Lịch hẹn mới", "Tạo lịch hẹn"));
    assert!(Prop::tiles(&editor).contains(&Prop::Time));
}

#[test]
fn a_stored_task_round_trips_through_the_pane() {
    let store = MessageStore::open(":memory:").unwrap();
    let stored = PersonalTasks::new(&store.conn, ME).unwrap();
    let mut tasks = showing(Vec::new());
    let job = quick(&mut tasks, &line("Gọi khách"));
    let TaskJob::Save { task, token } = job else { panic!("no save") };
    let saved = stored.save_once(&task, 100, &token).unwrap();
    tasks.came(ME, Ok(TaskReply::Saved(saved.clone())), true, None);
    tasks.open_editor(TaskEditor::new(saved));
    retitle(&mut tasks, "Gọi lại");
    let step = settle(&mut tasks, PaneInput { save: true, ..PaneInput::default() }, 0.0);
    let Some(TaskJob::Save { task, token }) = step.job else { panic!("no save") };
    assert_eq!(stored.save_once(&task, 200, &token).unwrap().content.title, "Gọi lại");
}

#[test]
fn an_unsent_comment_stays_with_its_task() {
    let mut tasks = Tasks::default();
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    tasks.detail.comment_text = "Cho A".into();
    tasks.quick.subtask_text = "Con của A".into();
    tasks.open_editor(TaskEditor::new(named(1, "A")));
    assert_eq!(tasks.detail.comment_text, "Cho A", "the same task again");
    tasks.open_editor(TaskEditor::new(named(2, "B")));
    assert!(tasks.detail.comment_text.is_empty() && tasks.quick.subtask_text.is_empty());
}

#[test]
fn a_line_in_the_capture_box_waits_for_the_lock_and_the_pin() {
    let thread = RelatedParty { kind: RelatedKind::Person, id: "p".into(), display_name: "An".into() };
    let hidden = HashSet::from(["p".to_owned()]);
    let line = |tasks: &Tasks| tasks.quick.capture.as_ref().map(|capture| capture.text.clone());
    let mut tasks = showing(Vec::new());
    tasks.open_capture(Some(thread.clone()));
    tasks.quick.put_capture_aside();
    tasks.open_capture(None);
    assert_eq!(tasks.quick.capture, Some(Capture::new(None)), "an empty box is not kept");

    tasks.quick.capture = Some(Capture { text: "Gọi An".into(), link: false, ..Capture::new(Some(thread)) });
    tasks.quick.put_capture_aside();
    assert_eq!(line(&tasks), None);
    tasks.open_capture(None);
    let back = tasks.quick.capture.clone().unwrap();
    assert!(back.text == "Gọi An" && back.refocus && !back.link);

    tasks.set_hidden(&hidden);
    assert_eq!(line(&tasks), None, "it is about a conversation that was hidden again");
    tasks.open_capture(None);
    assert_eq!(line(&tasks).as_deref(), Some(""), "nothing of it is shown");
    tasks.quick.capture = None;
    tasks.set_hidden(&HashSet::new());
    tasks.open_capture(None);
    assert_eq!(line(&tasks).as_deref(), Some("Gọi An"));

    quick(&mut tasks, &self::line("Gọi An"));
    tasks.quick.capture_pending = Some(false);
    tasks.quick.put_capture_aside();
    tasks.came(ME, Ok(TaskReply::Saved(named(7, "Gọi An"))), true, None);
    tasks.open_capture(None);
    assert_eq!(line(&tasks).as_deref(), Some(""), "it was stored meanwhile");

    tasks.quick.capture = Some(Capture { text: "Gọi An".into(), ..Capture::new(None) });
    quick(&mut tasks, &self::line("Gọi An"));
    tasks.quick.capture_pending = Some(true);
    tasks.quick.put_capture_aside();
    tasks.stop();
    tasks.open_capture(None);
    assert_eq!(line(&tasks).as_deref(), Some("Gọi An"));
    assert!(!tasks.quick.capture.as_ref().unwrap().error.is_empty(), "the user learns that it may be stored");
}
