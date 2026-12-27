//! Notes and tasks made from a hidden conversation stay out of sight until its PIN is entered.

use std::collections::HashSet;
use std::path::Path;

use zalo_rust::app_core::model::note_board::read_board;
use zalo_rust::app_core::model::note_editor::task_from;
use zalo_rust::app_core::model::note_reminders::ReminderPopup;
use zalo_rust::app_core::model::notes::{read_import_targets, Notes};
use zalo_rust::app_core::model::tasks::{DeleteAsk, Effect, Leave, Tasks};
use zalo_rust::chat::ChatMessage;
use zalo_rust::note_blocks::{BlockKind, NoteBlock};
use zalo_rust::note_jobs::NoteJob;
use zalo_rust::note_message::MessageImport;
use zalo_rust::note_reminder_work::{ReminderJob, ReminderPreview, ReminderReply, ReminderWork};
use zalo_rust::note_reminders::{NoteReminderClaim, ReminderTarget};
use zalo_rust::personal_notes::{MessageSource, NoteAttachment, NoteView, PersonalNote, PersonalNotes};
use zalo_rust::personal_tasks::{PersonalTask, PersonalTasks, RelatedKind, RelatedParty, TaskKind};
use zalo_rust::store::MessageStore;
use zalo_rust::task_editor::TaskEditor;
use zalo_rust::task_work::{TaskJob, TaskReply};
use zalo_rust::ui_core::navigation::Page;

const ME: &str = "1001";

fn hidden() -> HashSet<String> {
    HashSet::from(["101".to_owned()])
}

fn message() -> ChatMessage {
    ChatMessage { id: "7".into(), sender: "An".into(), text: "Bí mật".into(), ..ChatMessage::default() }
}

fn source(thread: &str) -> MessageSource {
    MessageImport::new(ME, thread, &message(), false).unwrap().source
}

fn task(id: i64, title: &str, change: impl FnOnce(&mut PersonalTask)) -> PersonalTask {
    let mut task = PersonalTask::new(ME, TaskKind::Work).unwrap();
    (task.id, task.revision) = (Some(id), 1);
    task.content.title = title.into();
    change(&mut task);
    task
}

fn answer(tasks: &mut Tasks, job: TaskJob, reply: TaskReply) -> Vec<Effect> {
    assert!(tasks.begin(ME, 1).is_some());
    tasks.started(job, true);
    tasks.came(ME, Ok(reply), true, None)
}

fn listed(all: Vec<PersonalTask>) -> Tasks {
    let mut tasks = Tasks::default();
    assert!(!tasks.set_hidden(&hidden()));
    answer(&mut tasks, TaskJob::List, TaskReply::Listed(all));
    tasks
}

fn ids(tasks: &Tasks) -> Vec<i64> {
    tasks.tasks.iter().filter_map(|task| task.id).collect()
}

#[test]
fn a_task_is_hidden_with_its_conversation_and_what_lies_inside_it() {
    let party = |id: &str| RelatedParty { kind: RelatedKind::Person, id: id.into(), display_name: "An".into() };
    let mut tasks = listed(vec![
        task(1, "Con", |task| task.content.parent_id = Some(3)),
        task(2, "Thường", |_| {}),
        task(3, "Tin", |task| task.content.source = Some(source("101"))),
        task(4, "Tệp", |task| task.attachments = vec![NoteAttachment::Conversation { source: source("101") }]),
        task(5, "Gọi An", |task| task.related = vec![party("101")]),
        task(6, "Từ nhóm mở", |task| {
            task.content.source = Some(source("g202"));
            task.related = vec![party("101")];
        }),
    ]);
    assert_eq!(ids(&tasks), [2, 6]);
    tasks.set_hidden(&HashSet::new());
    assert_eq!(ids(&tasks), [1, 2, 3, 4, 5, 6], "in their old places");
    tasks.set_hidden(&hidden());
    assert_eq!(ids(&tasks), [2, 6]);
}

#[test]
fn hidden_tasks_count_nowhere_but_a_change_still_reaches_them() {
    let late = |task: &mut PersonalTask| task.content.due_at_ms = Some(1_000);
    let mut tasks = listed(vec![
        task(1, "Mẹ", late),
        task(2, "Con kín", |task| {
            late(task);
            task.content.parent_id = Some(1);
            task.content.source = Some(source("101"));
        }),
        task(3, "Chờ", |task| task.content.after = vec![2]),
    ]);
    assert_eq!(tasks.overdue_badge(2_000), "1");
    assert_eq!(tasks.waited_for(2), ("Công việc của hội thoại đang ẩn".to_owned(), false));
    assert_eq!(tasks.waited_for(9).0, "Công việc đã xóa");

    let ask = DeleteAsk::new(&[&tasks.tasks[0]], &tasks.tasks);
    tasks.ask_to_delete(ask);
    let body = &tasks.confirm_delete.as_ref().unwrap().body;
    assert!(body.contains("1 việc con từ hội thoại đang ẩn cũng bị xóa") && !body.contains("Con kín"), "{body}");

    let removed = TaskReply::Removed { deleted: vec![1, 2], files: Vec::new(), skipped: Vec::new() };
    answer(&mut tasks, TaskJob::List, removed);
    tasks.set_hidden(&HashSet::new());
    assert_eq!(ids(&tasks), [3], "a deleted task does not come back with the PIN");
}

#[test]
fn an_open_task_waits_for_the_pin_with_what_was_typed() {
    let secret = task(1, "Tin", |task| task.content.source = Some(source("101")));
    let mut tasks = Tasks::default();
    answer(&mut tasks, TaskJob::List, TaskReply::Listed(vec![secret.clone()]));
    tasks.open_editor(TaskEditor::new(secret.clone()));
    assert!(tasks.set_hidden(&hidden()) && tasks.detail.editor.is_none());
    assert!(tasks.recovered(ME, true).is_none() && !tasks.detail.recovery.has_pending(), "nothing was typed");

    tasks.set_hidden(&HashSet::new());
    tasks.open_editor(TaskEditor::new(secret));
    tasks.detail.editor.as_mut().unwrap().task.content.title = "Tin mới".into();
    assert!(tasks.set_hidden(&hidden()));
    assert!(tasks.recovered(ME, true).is_none(), "still hidden");
    assert!(matches!(tasks.may_leave(ME, true, None), Leave::Stay(text) if text.contains("mã PIN")));
    tasks.set_hidden(&HashSet::new());
    assert_eq!(tasks.recovered(ME, true).unwrap().task.content.title, "Tin mới");
}

#[test]
fn a_save_on_its_way_comes_back_before_the_task_is_hidden() {
    let mut tasks = Tasks::default();
    let mut editor = TaskEditor::new(task(1, "Tin", |task| task.content.source = Some(source("101"))));
    editor.task.content.title = "Tin mới".into();
    let (token, saving) = editor.prepare_save().unwrap();
    tasks.open_editor(editor);
    tasks.begin(ME, 1).unwrap();
    tasks.started(TaskJob::Save { task: Box::new(saving.clone()), token }, true);
    assert!(!tasks.set_hidden(&hidden()));
    let effects = tasks.came(ME, Ok(TaskReply::Saved(saving)), true, None);
    assert!(!effects.iter().any(|effect| matches!(effect, Effect::Created { .. })));
    tasks.set_hidden(&hidden());
    assert!(tasks.detail.editor.is_none() && tasks.tasks.is_empty() && !tasks.detail.recovery.has_pending());
}

fn put(store: &MessageStore, title: &str, at: i64, change: impl FnOnce(&mut PersonalNote)) -> i64 {
    let mut note = PersonalNote { title: title.into(), ..PersonalNote::new(ME).unwrap() };
    change(&mut note);
    PersonalNotes::new(&store.conn, ME).unwrap().save(&note, at).unwrap().id.unwrap()
}

fn shown(store: &MessageStore) -> Notes {
    let mut notes = Notes::default();
    notes.show_account(ME);
    notes.set_hidden(ME, &hidden());
    notes.board.came(read_board(store, ME, NoteView::All));
    notes
}

fn titles(notes: &Notes) -> Vec<&str> {
    notes.board.notes.iter().map(|note| note.title.as_str()).collect()
}

#[test]
fn a_note_is_hidden_by_its_source_its_files_its_quotes_and_its_parent() {
    let store = MessageStore::open(":memory:").unwrap();
    let parent = put(&store, "Tin", 500, |note| note.source = Some(source("101")));
    put(&store, "Trang con", 400, |note| note.parent_id = Some(parent));
    put(&store, "Tệp", 300, |note| note.attachments = vec![NoteAttachment::Conversation { source: source("101") }]);
    put(&store, "Trích", 200, |note| {
        let mut quote = NoteBlock::new(BlockKind::Message, "Bí mật");
        quote.source = Some(source("101"));
        note.set_blocks(vec![quote]);
    });
    put(&store, "Thường", 100, |note| note.source = Some(source("g202")));
    let mut notes = shown(&store);
    assert_eq!(titles(&notes), ["Thường"]);
    notes.set_hidden(ME, &HashSet::new());
    assert_eq!(titles(&notes), ["Tin", "Trang con", "Tệp", "Trích", "Thường"]);
}

#[test]
fn cards_are_put_in_order_around_the_hidden_ones() {
    let store = MessageStore::open(":memory:").unwrap();
    let last = put(&store, "C", 100, |_| {});
    let secret = put(&store, "Kín", 200, |note| note.source = Some(source("101")));
    let middle = put(&store, "B", 300, |_| {});
    let first = put(&store, "A", 400, |_| {});
    let mut notes = shown(&store);
    let Some(NoteJob::Order { ids_top_first }) = notes.board.drop_on(last, first) else { panic!("not moved") };
    assert_eq!(ids_top_first, [last, first, middle, secret]);
    assert_eq!(titles(&notes), ["C", "A", "B"]);
    PersonalNotes::new(&store.conn, ME).unwrap().set_order(&ids_top_first).unwrap();
    notes.board.came(read_board(&store, ME, NoteView::All));
    notes.set_hidden(ME, &HashSet::new());
    assert_eq!(titles(&notes), ["C", "A", "B", "Kín"]);
}

#[test]
fn an_open_note_and_a_message_on_its_way_are_told_to_go() {
    let store = MessageStore::open(":memory:").unwrap();
    let id = put(&store, "Tin", 100, |note| note.source = Some(source("101")));
    let mut notes = shown(&store);
    let note = PersonalNotes::new(&store.conn, ME).unwrap().load(id).unwrap().unwrap();
    assert!(notes.board.is_hidden(&note));
    notes.edit(ME, note);
    assert!(notes.set_hidden(ME, &hidden()));
    assert!(!notes.set_hidden(ME, &HashSet::new()));
    notes.close_editor(ME);

    let mut import = MessageImport::new(ME, "101", &message(), false).unwrap();
    import.text = "Sửa rồi".into();
    notes.begin_import(import, "Bí mật".into(), read_import_targets(&store, ME), Page::Messages);
    notes.set_hidden(ME, &hidden());
    assert!(notes.import.is_none() && !notes.editor.open);
    assert!(notes.recovered_import(ME, true).is_none(), "still hidden");
    notes.set_hidden(ME, &HashSet::new());
    assert_eq!(notes.recovered_import(ME, true).unwrap().0.text, "Sửa rồi");

    let other = MessageImport::new(ME, "g202", &message(), false).unwrap();
    notes.set_hidden(ME, &hidden());
    notes.begin_import(other, "Bí mật".into(), read_import_targets(&store, ME), Page::Messages);
    notes.set_hidden(ME, &hidden());
    assert!(notes.import.as_ref().unwrap().matches().is_empty(), "a hidden note is no place for it");
}

#[test]
fn a_reminder_does_not_name_what_is_hidden() {
    let claim = NoteReminderClaim {
        target: ReminderTarget::Note,
        account_id: ME.into(),
        item_id: 1,
        delivery_id: 1,
        claimed_at_ms: 0,
    };
    let (title, conversations) = ("Bí mật".to_owned(), vec!["101".to_owned()]);
    let preview = ReminderPreview { claim, title, body: String::new(), due_at_ms: None, conversations };
    let popup = ReminderPopup { request: ReminderWork::default().request(ME, 1), preview, shown_at: 0.0 };
    assert!(popup.is_from(&hidden()) && !popup.is_from(&HashSet::new()));
    assert_eq!(popup.title(popup.is_from(&hidden())), "Bạn có ghi chú đến hạn");
}

#[test]
fn every_unsaved_task_waits_for_its_own_pin() {
    let mut tasks = Tasks::default();
    let both = HashSet::from(["101".to_owned(), "102".to_owned()]);
    for thread in ["101", "102"] {
        let mut new = PersonalTask::new(ME, TaskKind::Work).unwrap();
        (new.content.title, new.content.source) = (thread.into(), Some(source(thread)));
        tasks.set_hidden(&HashSet::new());
        tasks.open_editor(TaskEditor::new_import(new));
        assert!(tasks.set_hidden(&both));
    }
    assert!(tasks.recovered(ME, true).is_none());
    tasks.set_hidden(&hidden());
    assert_eq!(tasks.recovered(ME, true).unwrap().task.content.title, "102");
    assert!(tasks.recovered(ME, true).is_none(), "the other still waits");
    tasks.set_hidden(&HashSet::new());
    assert_eq!(tasks.recovered(ME, true).unwrap().task.content.title, "101");
}

#[test]
fn a_task_put_aside_comes_back_on_its_page_only() {
    let mut tasks = Tasks::default();
    let mut new = task(1, "Tin", |task| task.content.source = Some(source("101")));
    tasks.open_editor(TaskEditor::new(new.clone()));
    new.content.title = "Tin mới".into();
    tasks.detail.editor.as_mut().unwrap().task = new;
    tasks.set_hidden(&hidden());
    assert!(tasks.recovered(ME, true).is_none());
    tasks.set_hidden(&HashSet::new());
    assert!(tasks.recovered(ME, false).is_none(), "the user stays in the conversation");
    assert!(tasks.recovered(ME, true).is_some());
}

#[test]
fn a_page_inside_a_hidden_one_is_hidden_wherever_it_is_read() {
    let store = MessageStore::open(":memory:").unwrap();
    let parent = put(&store, "Tin", 100, |note| (note.source, note.archived) = (Some(source("101")), true));
    let child = put(&store, "Con", 200, |note| note.parent_id = Some(parent));
    let last = put(&store, "Cháu", 300, |note| note.parent_id = Some(child));
    let notes = shown(&store);
    assert!(titles(&notes).is_empty(), "the page around them is in the archive");
    let read = PersonalNotes::new(&store.conn, ME).unwrap().load(last).unwrap().unwrap();
    assert!(notes.board.is_hidden(&read));
    let task = task_from(&read).unwrap();
    assert_eq!(task.content.source.unwrap().thread_id, "101", "a task made from it stays hidden too");
}

#[test]
fn a_hidden_note_that_cannot_be_stored_makes_room_for_others() {
    let store = MessageStore::open(":memory:").unwrap();
    let id = put(&store, "Tin", 100, |note| note.source = Some(source("101")));
    let mut notes = Notes::default();
    notes.show_account(ME);
    notes.edit(ME, PersonalNotes::new(&store.conn, ME).unwrap().load(id).unwrap().unwrap());
    let draft = notes.editor.drafts.get_mut(ME).unwrap();
    draft.note.title = "Tin mới".into();
    draft.changed(0);
    assert!(!notes.save(ME, Err(anyhow::anyhow!("hỏng")), Path::new("."), 200));
    assert!(notes.set_hidden(ME, &hidden()));
    notes.close_editor(ME);
    assert!(notes.editor.draft(ME).is_none() && notes.holds_unseen(), "other notes open; the app does not end");
    assert!(!notes.set_hidden(ME, &hidden()));
    notes.set_hidden(ME, &HashSet::new());
    assert_eq!(notes.editor.draft(ME).unwrap().note.title, "Tin mới");
    assert!(!notes.holds_unseen() && !notes.editor.open);
}

#[test]
fn a_reminder_of_a_subtask_belongs_to_the_conversation_of_its_task() {
    let store = MessageStore::open(":memory:").unwrap();
    let tasks = PersonalTasks::new(&store.conn, ME).unwrap();
    let mut parent = PersonalTask::new(ME, TaskKind::Work).unwrap();
    (parent.content.title, parent.content.source) = ("Mẹ".into(), Some(source("101")));
    let parent = tasks.save(&parent, 1).unwrap();
    let now = chrono::Utc::now().timestamp_millis();
    let mut child = PersonalTask::new(ME, TaskKind::Work).unwrap();
    child.content.title = "Con".into();
    (child.content.parent_id, child.content.due_at_ms) = (parent.id, Some(now - 1_000));
    child.content.remind_before_ms = Some(0);
    tasks.save(&child, 2).unwrap();
    let work = ReminderWork::default();
    let request = work.request(ME, 1);
    let Ok(ReminderReply::Pending(pending)) = ReminderJob::Poll.execute(&store, &request, now) else { panic!() };
    assert_eq!(pending[0].conversations, ["101"]);
}

#[test]
fn a_task_put_aside_does_not_come_in_the_way_of_one_that_opens() {
    let mut tasks = Tasks::default();
    let mut new = PersonalTask::new(ME, TaskKind::Work).unwrap();
    (new.content.title, new.content.source) = ("Tin".into(), Some(source("101")));
    tasks.open_editor(TaskEditor::new_import(new));
    tasks.set_hidden(&hidden());
    tasks.set_hidden(&HashSet::new());
    tasks.begin(ME, 1).unwrap();
    tasks.started(TaskJob::Open { id: 2 }, true);
    assert!(tasks.recovered(ME, true).is_none(), "another task is on its way");
    tasks.came(ME, Ok(TaskReply::Opened(task(2, "Khác", |_| {}))), true, None);
    let back = tasks.recovered(ME, true).unwrap();
    tasks.open_editor(back);
    tasks.open_editor(TaskEditor::new(task(2, "Khác", |_| {})));
    assert_eq!(tasks.recovered(ME, true).unwrap().task.content.title, "Tin", "an unsaved task is never replaced");
}

#[test]
fn a_new_page_made_in_the_tree_is_hidden_with_the_page_around_it() {
    let store = MessageStore::open(":memory:").unwrap();
    let parent = put(&store, "Tin", 100, |note| note.source = Some(source("101")));
    let mut notes = shown(&store);
    notes.set_hidden(ME, &HashSet::new());
    notes.edit(ME, PersonalNote { parent_id: Some(parent), ..PersonalNote::new(ME).unwrap() });
    notes.board.came(read_board(&store, ME, NoteView::Trash));
    assert!(notes.set_hidden(ME, &hidden()), "the page around it is not in the view on screen");
}
