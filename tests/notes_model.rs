//! Personal notes shared by both frontends: the board, the editor, a message or file on its way
//! into a note, reminders and desktop notes.

use std::path::Path;

use image::RgbaImage;
use zalo_rust::app_core::model::note_board::{read_board, CardAction, CardStep, Told, BUSY};
use zalo_rust::app_core::model::note_editor::{label_named, task_from, EditorAsk, EditorFocus, Viewer};
use zalo_rust::app_core::model::note_files::{file_detail, FileChooser};
use zalo_rust::app_core::model::note_stickies::{pin, read_stickies, StickyInput, MAX_STICKIES};
use zalo_rust::app_core::model::notes::{read_import_targets, store_anew, Leave, Notes};
use zalo_rust::chat::ChatMessage;
use zalo_rust::labels::Label;
use zalo_rust::note_blocks::{BlockKind, NoteBlock};
use zalo_rust::note_filter::{KeyStep, NoteFlag};
use zalo_rust::note_history::{HistoryJob, HistoryReply};
use zalo_rust::note_image::MAX_PREVIEWS;
use zalo_rust::note_jobs::{run, NoteJob, NoteJobDone};
use zalo_rust::note_message::MessageImport;
use zalo_rust::note_reminder_work::{ReminderJob, ReminderPreview};
use zalo_rust::note_reminders::{NoteReminderClaim, ReminderTarget};
use zalo_rust::personal_notes::{
    ChecklistItem, NoteAttachment, NoteView, PersonalNote, PersonalNotes, StickyPlacement,
};
use zalo_rust::store::MessageStore;
use zalo_rust::ui_core::navigation::Page;
use zalo_rust::ui_core::task_board::Snooze;

const ME: &str = "1001";
const OTHER: &str = "2002";

fn root() -> &'static Path {
    Path::new("/nonexistent-note-root")
}

fn memory() -> MessageStore {
    MessageStore::open(":memory:").unwrap()
}

fn broken() -> anyhow::Result<MessageStore> {
    Err(anyhow::anyhow!("đĩa"))
}

fn viewer() -> Viewer {
    Viewer { account: ME.into(), ready: true, locked: false }
}

fn blank() -> PersonalNote {
    PersonalNote::new(ME).unwrap()
}

/// Save a note called `title`, changed by `change`.
fn saved(store: &MessageStore, title: &str, change: impl FnOnce(&mut PersonalNote)) -> PersonalNote {
    let mut note = PersonalNote { title: title.into(), ..blank() };
    change(&mut note);
    PersonalNotes::new(&store.conn, ME).unwrap().save(&note, 100).unwrap()
}

fn reload(store: &MessageStore, id: Option<i64>) -> PersonalNote {
    PersonalNotes::new(&store.conn, ME).unwrap().load(id.unwrap()).unwrap().unwrap()
}

/// Notes that show the board stored in `store`.
fn board(store: &MessageStore) -> Notes {
    let mut notes = Notes::default();
    notes.show_account(ME);
    let view = notes.board.narrow.view;
    notes.board.came(read_board(store, ME, view));
    notes
}

fn titles(notes: &Notes) -> Vec<String> {
    notes.board.cards().iter().map(|note| note.title.clone()).collect()
}

fn write(step: CardStep) -> NoteJob {
    match step {
        CardStep::Write(job) => job,
        CardStep::Nothing => panic!("nothing to write"),
        CardStep::Say(text) | CardStep::Warn(text) => panic!("{text}"),
    }
}

fn image(path: &str) -> NoteAttachment {
    NoteAttachment::LocalCopy { relative_path: path.into(), display_name: path.to_uppercase(), is_image: true }
}

fn message(text: &str) -> MessageImport {
    let message = ChatMessage { id: "m1".into(), text: text.into(), ..Default::default() };
    MessageImport::new(ME, "t1", &message, false).unwrap()
}

/// Notes with `note` open in the editor.
fn editing(note: PersonalNote) -> Notes {
    let mut notes = Notes::default();
    notes.show_account(ME);
    notes.edit(ME, note);
    notes
}

// ---------- Board ----------

#[test]
fn the_board_narrows_by_text_label_and_filter_and_hides_subpages_otherwise() {
    let store = memory();
    let parent = saved(&store, "Sổ tay", |note| note.body = "chung".into());
    saved(&store, "Trang con", |note| {
        note.parent_id = parent.id;
        note.checklist = vec![Default::default()];
    });
    let mut notes = board(&store);
    assert_eq!(titles(&notes), ["Sổ tay"]);
    assert!(notes.board.sortable());
    notes.board.narrow.query = " CON ".into();
    assert_eq!(titles(&notes), ["Trang con"]);
    assert!(!notes.board.sortable());
    notes.board.narrow.query.clear();
    notes.board.narrow.filter.set(NoteFlag::Checklist, true);
    assert_eq!(titles(&notes), ["Trang con"], "a filter finds subpages too");
    notes.board.narrow.toggle_label(7);
    assert!(titles(&notes).is_empty());
    notes.board.narrow.toggle_label(7);
    assert!(notes.board.narrow.labels.is_empty());
}

#[test]
fn labels_that_are_gone_no_longer_narrow_the_board() {
    let mut notes = Notes::default();
    notes.board.narrow.labels = vec![1, 2];
    let catalog = [Label { id: 2, name: "Khách".into(), color: [0; 3], position: 0 }];
    notes.board.keep_labels(&catalog);
    assert_eq!(notes.board.narrow.labels, [2]);
    assert_eq!(label_named(&catalog, " KHÁCH "), Some(2));
}

#[test]
fn a_failed_read_is_told_and_not_repeated() {
    let mut notes = Notes::default();
    notes.show_account(ME);
    notes.board.came(Err(anyhow::anyhow!("đĩa")));
    assert!(notes.board.loaded && notes.board.error.contains("đĩa"));
}

#[test]
fn another_account_starts_with_its_own_board_and_draft() {
    let store = memory();
    saved(&store, "A", |_| {});
    let mut notes = board(&store);
    notes.board.narrow.query = "x".into();
    notes.board.show_view(NoteView::Trash);
    notes.editor.drafts.insert(OTHER.into(), zalo_rust::note_draft::NoteDraft::new(PersonalNote::new(OTHER).unwrap()));
    notes.show_account(OTHER);
    assert!(notes.board.notes.is_empty() && !notes.board.loaded && notes.board.narrow == Default::default());
    assert!(notes.editor.open, "its draft opens again");
    notes.show_account(ME);
    assert!(!notes.editor.open);
}

#[test]
fn a_card_change_is_written_and_undone() {
    let store = memory();
    saved(&store, "A", |_| {});
    let mut notes = board(&store);
    let card = notes.board.notes[0].clone();
    let job = write(notes.card_action(ME, CardAction::Trash, card.clone(), 200));
    assert!(matches!(notes.card_action(ME, CardAction::Pin, card.clone(), 201), CardStep::Warn(BUSY)));
    assert!(!notes.board.is_free(card.id));
    let Told::Undoable { before, after_revision, .. } = notes.job_came(run(job, &store, ME, root()), true) else {
        panic!("no undo");
    };
    assert!(notes.board.is_free(card.id) && !notes.board.loaded);
    assert_eq!(reload(&store, card.id).deleted_at_ms, Some(200));
    let job = write(notes.undo(*before, after_revision, 300));
    assert_eq!(notes.job_came(run(job, &store, ME, root()), true), Told::Done("Đã hoàn tác."));
    assert_eq!(reload(&store, card.id).deleted_at_ms, None);
}

#[test]
fn each_card_button_changes_only_its_part() {
    let store = memory();
    let note = saved(&store, "A", |note| note.set_blocks(vec![NoteBlock::new(BlockKind::Todo, "việc")]));
    let change = |action| {
        let mut notes = board(&store);
        match write(notes.card_action(ME, action, note.clone(), 200)) {
            NoteJob::CardSave { changed, .. } => *changed,
            _ => panic!("wrong job"),
        }
    };
    assert_eq!(change(CardAction::Pin), PersonalNote { pinned: true, ..note.clone() });
    assert_eq!(change(CardAction::Archive), PersonalNote { archived: true, ..note.clone() });
    assert_eq!(change(CardAction::Reparent(Some(5))), PersonalNote { parent_id: Some(5), ..note.clone() });
    assert!(change(CardAction::Check(0)).checklist[0].checked);
    assert!(matches!(board(&store).card_action(ME, CardAction::Check(9), note.clone(), 1), CardStep::Nothing));
}

#[test]
fn a_note_open_in_the_editor_is_not_changed_from_its_card() {
    let store = memory();
    let note = saved(&store, "A", |_| {});
    let mut notes = board(&store);
    notes.edit(ME, note.clone());
    assert!(matches!(notes.card_action(ME, CardAction::Pin, note.clone(), 1), CardStep::Say(_)));
    assert!(matches!(notes.undo(note, 1, 1), CardStep::Say(_)));
}

#[test]
fn deleting_for_good_waits_for_the_answer() {
    let store = memory();
    let note = saved(&store, "A", |note| note.deleted_at_ms = Some(1));
    let mut notes = board(&store);
    assert!(matches!(notes.card_action(ME, CardAction::Delete, note.clone(), 1), CardStep::Nothing));
    assert_eq!(notes.board.delete_ask, Some(note.clone()));
    let done = run(write(notes.board.delete_forever()), &store, ME, root());
    assert_eq!(notes.job_came(done, true), Told::Nothing);
    assert!(PersonalNotes::new(&store.conn, ME).unwrap().load(note.id.unwrap()).unwrap().is_none());
    assert!(matches!(notes.board.delete_forever(), CardStep::Nothing));
}

#[test]
fn an_answer_for_another_account_frees_the_note_and_says_nothing() {
    let store = memory();
    let note = saved(&store, "A", |_| {});
    let mut notes = board(&store);
    let job = write(notes.card_action(ME, CardAction::Archive, note.clone(), 1));
    assert_eq!(notes.job_came(run(job, &store, ME, root()), false), Told::Nothing);
    assert!(notes.board.is_free(note.id) && notes.board.loaded);
    let failed = NoteJobDone::Ordered(Err("đĩa".into()));
    assert_eq!(notes.job_came(failed, true), Told::Failed("Chưa lưu được thứ tự: đĩa".into()));
    assert!(!notes.board.loaded, "the stored order is read again");
}

#[test]
fn a_dropped_card_takes_the_place_of_its_target_in_the_same_group() {
    let store = memory();
    for title in ["C", "B", "A"] {
        saved(&store, title, |_| {});
    }
    saved(&store, "Ghim", |note| note.pinned = true);
    let mut notes = board(&store);
    let id =
        |notes: &Notes, title: &str| notes.board.notes.iter().find(|note| note.title == title).unwrap().id.unwrap();
    let before = titles(&notes);
    let (first, last, pinned) = (id(&notes, &before[1]), id(&notes, &before[3]), id(&notes, "Ghim"));
    assert!(notes.board.drop_on(first, pinned).is_none());
    let job = notes.board.drop_on(first, last).unwrap();
    assert_eq!(titles(&notes), ["Ghim", &before[2], &before[3], &before[1]]);
    run(job, &store, ME, root());
    assert_eq!(titles(&board(&store)), titles(&notes), "the stored order is the one shown");
}

#[test]
fn keyboard_moves_count_only_the_cards_on_the_board() {
    let store = memory();
    let first = saved(&store, "A", |_| {});
    let second = saved(&store, "B", |_| {});
    let child = saved(&store, "Con", |note| note.parent_id = first.id);
    PersonalNotes::new(&store.conn, ME)
        .unwrap()
        .set_order(&[first.id.unwrap(), child.id.unwrap(), second.id.unwrap()])
        .unwrap();
    let mut notes = board(&store);
    assert_eq!(titles(&notes), ["A", "B"]);
    let (_, place) = notes.board.move_by_key(first.id.unwrap(), KeyStep::Next, 3).unwrap();
    assert_eq!((titles(&notes), place), (vec!["B".into(), "A".into()], 2));
    assert!(notes.board.move_by_key(first.id.unwrap(), KeyStep::Next, 3).is_none());
}

// ---------- Editor ----------

#[test]
fn a_draft_is_saved_and_a_failure_keeps_it_open() {
    let store = memory();
    let mut notes = editing(blank());
    let draft = notes.editor.drafts.get_mut(ME).unwrap();
    draft.note.title = "Mới".into();
    draft.changed(0);
    notes.editor.open = false;
    assert!(!notes.save(ME, broken(), root(), 5));
    assert!(notes.editor.open);
    let draft = notes.editor.draft(ME).unwrap();
    assert!(draft.dirty && draft.error.as_deref().unwrap().contains("đĩa"));
    notes.close_editor(ME);
    assert!(!notes.editor.open && notes.editor.draft(ME).is_some(), "unsaved text stays");
    notes.board.loaded = true;
    assert!(notes.save(ME, Ok(store), root(), 6));
    assert!(!notes.board.loaded);
    notes.close_editor(ME);
    assert!(notes.editor.draft(ME).is_none());
}

#[test]
fn every_account_is_saved_before_the_app_closes() {
    let mut notes = Notes::default();
    for account in [ME, OTHER] {
        notes.edit(account, PersonalNote::new(account).unwrap());
        notes.editor.drafts.get_mut(account).unwrap().changed(0);
    }
    let open = |account: &str| if account == ME { Ok(memory()) } else { broken() };
    assert!(!notes.editor.save_all(open, root(), 1));
    assert!(!notes.editor.draft(ME).unwrap().dirty && notes.editor.draft(OTHER).unwrap().dirty);
    assert!(notes.editor.save_all(|_| Ok(memory()), root(), 2));
}

#[test]
fn a_new_note_starts_clean_and_stops_the_media_of_the_last_one() {
    let mut notes = editing(blank());
    let editor = &mut notes.editor;
    let permit = editor.image_work.permit();
    editor.blocks.current = Some(4);
    editor.previews.insert("a.png".into());
    editor.image_loading = Some("a.png".into());
    editor.ask = Some(EditorAsk::Discard);
    let nonce = editor.nonce;
    notes.edit(ME, blank());
    let editor = &notes.editor;
    assert!(permit.is_cancelled());
    assert_eq!((editor.blocks.current, editor.image_loading.as_ref(), editor.ask), (None, None, None));
    assert!(editor.previews.is_empty() && editor.nonce != nonce);
    assert_eq!(editor.focus, Some(EditorFocus::Title));
}

#[test]
fn opening_a_card_read_before_the_last_save_keeps_the_newer_text() {
    let store = memory();
    let stale = saved(&store, "Cũ", |_| {});
    let mut notes = editing(stale.clone());
    let draft = notes.editor.drafts.get_mut(ME).unwrap();
    draft.note.title = "Đã sửa".into();
    draft.changed(0);
    assert!(notes.save(ME, Ok(store), root(), 9));
    notes.edit(ME, stale.clone());
    assert_eq!(notes.editor.draft(ME).unwrap().note.title, "Đã sửa");
    let current = notes.editor.draft(ME).unwrap().note.clone();
    notes.edit(ME, PersonalNote { body: "tin nhắn".into(), ..current });
    assert_eq!(notes.editor.draft(ME).unwrap().note.body, "tin nhắn", "a message added to it is kept");
}

#[test]
fn a_quoted_message_is_saved_with_the_open_note() {
    let mut notes = editing(blank());
    assert!(notes.editor.quote(message(" chào "), 10).starts_with("Đã trích tin nhắn"));
    let draft = notes.editor.draft(ME).unwrap();
    assert!(draft.dirty, "autosave has to see the quote");
    let last = draft.note.blocks.last().unwrap();
    assert_eq!((last.kind, last.text.as_str()), (BlockKind::Message, "chào"));
    assert_eq!(last.source.as_ref().unwrap().message_id, "m1");
    notes.editor.drafts.get_mut(ME).unwrap().note.deleted_at_ms = Some(1);
    assert!(notes.editor.quote(message("x"), 11).contains("thùng rác"));
    notes.editor.open = false;
    assert_eq!(notes.editor.quote(message("x"), 12), "Chưa có ghi chú nào đang mở.");
}

#[test]
fn moving_the_open_page_is_saved_with_its_draft() {
    let store = memory();
    let note = saved(&store, "A", |_| {});
    let parent = saved(&store, "Cha", |_| {});
    let mut notes = board(&store);
    notes.board.folded.insert(parent.id.unwrap());
    notes.edit(ME, note.clone());
    assert!(matches!(notes.move_page(ME, note.id.unwrap(), parent.id, 5, 5), CardStep::Nothing));
    let draft = notes.editor.draft(ME).unwrap();
    assert!(draft.dirty && draft.note.parent_id == parent.id);
    assert!(notes.board.folded.is_empty(), "the parent unfolds");
    notes.close_editor(ME);
    notes.editor.drafts.clear();
    assert!(matches!(
        notes.move_page(ME, note.id.unwrap(), parent.id, 5, 5),
        CardStep::Write(NoteJob::CardSave { .. })
    ));
}

#[test]
fn discarding_and_deleting_the_open_note() {
    let store = memory();
    let note = saved(&store, "A", |note| note.deleted_at_ms = Some(1));
    let mut notes = editing(note.clone());
    assert!(!notes.discard(ME, broken(), root()));
    assert!(notes.editor.draft(ME).is_some() && !notes.editor.file_error.is_empty());
    assert!(!notes.delete_open(ME, broken(), root()));
    assert!(notes.editor.draft(ME).unwrap().error.as_deref().unwrap().starts_with("Không thể xóa"));
    assert!(notes.delete_open(ME, Ok(store), root()));
    assert!(notes.editor.draft(ME).is_none() && notes.cleanup.is_empty());
    let mut fresh = editing(blank());
    assert!(fresh.discard(ME, Ok(memory()), root()));
    assert!(fresh.editor.draft(ME).is_none());
}

#[test]
fn the_cursor_goes_where_the_note_was_opened_for() {
    let mut notes = editing(blank());
    let blocks = [NoteBlock::default(), NoteBlock::new(BlockKind::Todo, "a"), NoteBlock::new(BlockKind::Todo, "b")];
    let editor = &mut notes.editor;
    editor.focus_blocks(&blocks);
    assert_eq!(editor.focus, Some(EditorFocus::Title), "the title is not a block");
    for (wish, at) in [(EditorFocus::Body, 0), (EditorFocus::Todo(1), 2), (EditorFocus::Block(1), 1)] {
        editor.focus = Some(wish);
        editor.focus_blocks(&blocks);
        assert_eq!((editor.focus, editor.blocks.focus), (None, Some((at, None))), "{wish:?}");
    }
    editor.blocks.focus = None;
    editor.focus = Some(EditorFocus::Block(9));
    editor.focus_blocks(&blocks);
    assert_eq!((editor.focus, editor.blocks.focus), (None, None));
}

#[test]
fn the_reminder_form_follows_the_note_and_explains_bad_input() {
    let mut notes = editing(blank());
    let note = blank();
    let form = notes.editor.reminder_form(&note);
    assert_eq!(form.input, "+15m");
    form.input = "linh tinh".into();
    assert!(form.apply(1_000).is_none() && !form.error.is_empty());
    assert_eq!(notes.editor.reminder_form(&note).input, "linh tinh", "it is kept while the note is open");
    let form = notes.editor.reminder_form(&note);
    form.input = "+30m".into();
    assert_eq!(form.apply(1_000).unwrap().due_at_ms, 1_000 + 30 * 60_000);
    notes.edit(ME, blank());
    assert_eq!(notes.editor.reminder_form(&note).input, "+15m");
}

#[test]
fn a_task_made_from_a_note_takes_its_text() {
    let mut note = blank();
    note.set_blocks(vec![NoteBlock::new(BlockKind::Text, "gọi khách"), NoteBlock::new(BlockKind::Todo, "chuẩn bị")]);
    note.label_ids = vec![3];
    let task = task_from(&note).unwrap();
    assert_eq!((task.content.title.as_str(), task.label_ids.as_slice()), ("gọi khách", &[3][..]));
    assert_eq!(task.content.checklist, note.checklist);
}

// ---------- Files of the open note ----------

#[test]
fn previews_are_asked_once_and_kept_only_for_attached_images() {
    let mut note = blank();
    note.attachments = (0..MAX_PREVIEWS + 3).map(|n| image(&format!("{n}.png"))).collect();
    let mut notes = editing(note.clone());
    let editor = &mut notes.editor;
    let draft = editor.draft(ME).unwrap().clone();
    let asked = editor.previews_to_load(&draft).unwrap();
    assert_eq!(asked.len(), MAX_PREVIEWS);
    assert!(editor.previews_loading && editor.previews_to_load(&draft).is_none());
    let nonce = editor.nonce;
    let images = || vec![("0.png".to_owned(), RgbaImage::new(1, 1)), ("lạ.png".to_owned(), RgbaImage::new(1, 1))];
    assert!(editor.previews_came(&viewer(), ME, nonce + 1, images(), false).is_empty());
    assert!(editor.previews_came(&Viewer { ready: false, ..viewer() }, ME, nonce, images(), false).is_empty());
    assert!(editor.previews_came(&viewer(), OTHER, nonce, images(), false).is_empty());
    assert!(editor.previews_loading, "answers for another note change nothing");
    editor.file_error = "tệp".into();
    let kept = editor.previews_came(&viewer(), ME, nonce, images(), true);
    assert_eq!(kept.iter().map(|(path, _)| path.as_str()).collect::<Vec<_>>(), ["0.png"]);
    assert!(!editor.previews_loading && !editor.preview_error.is_empty() && editor.file_error == "tệp");
    assert!(editor.can_retry_previews(&note));
    editor.retry_previews();
    assert_eq!(editor.previews_to_load(&draft).unwrap().len(), MAX_PREVIEWS - 1);
    editor.previews_not_sent();
    assert!(!editor.previews_loading);
}

#[test]
fn an_opened_image_is_shown_only_in_the_note_it_was_asked_for() {
    let mut note = blank();
    note.attachments = vec![image("a.png"), image("b.png")];
    let mut notes = editing(note);
    let editor = &mut notes.editor;
    let nonce = editor.nonce;
    assert!(editor.image_came(&viewer(), ME, nonce, "a.png", true).is_none(), "nothing was asked for");
    editor.image_loading = Some("b.png".into());
    assert!(editor.image_came(&viewer(), ME, nonce, "a.png", true).is_none());
    let shown = editor.image_came(&viewer(), ME, nonce, "b.png", true).unwrap();
    assert_eq!((shown.title.as_str(), shown.place.as_str()), ("B.PNG", "2 / 2 · ←/→ để chuyển ảnh"));
    editor.image_current = Some("b.png".into());
    assert_eq!(editor.image_beside(ME, -1).as_deref(), Some("a.png"));
    assert_eq!(editor.image_beside(ME, 1), None);
    editor.image_loading = Some("a.png".into());
    assert!(editor.image_came(&viewer(), ME, nonce, "a.png", false).is_none());
    assert!(!editor.file_error.is_empty());
    editor.drafts.get_mut(ME).unwrap().note.deleted_at_ms = Some(1);
    editor.image_loading = Some("a.png".into());
    assert!(editor.image_came(&viewer(), ME, nonce, "a.png", true).is_none());
}

#[test]
fn a_file_opens_only_while_the_app_is_unlocked_and_it_is_attached() {
    let mut note = blank();
    note.attachments = vec![image("a.png")];
    let mut notes = editing(note);
    let editor = &mut notes.editor;
    let nonce = editor.nonce;
    editor.file_loading = Some("a.png".into());
    let locked = Viewer { locked: true, ..viewer() };
    assert!(editor.file_came(&locked, ME, nonce, "a.png", Ok("/x".into())).is_none());
    assert!(editor.file_came(&viewer(), ME, nonce, "a.png", Ok("/x".into())).is_some());
    editor.file_loading = Some("a.png".into());
    assert!(editor.file_came(&viewer(), ME, nonce, "a.png", Err("thiếu tệp".into())).is_none());
    assert_eq!(editor.file_error, "thiếu tệp");
    editor.file_loading = Some("b.png".into());
    assert!(editor.file_came(&viewer(), ME, nonce, "b.png", Ok("/x".into())).is_none(), "not attached");
}

#[test]
fn pasted_images_go_into_the_text_and_late_copies_are_given_back() {
    let mut notes = editing(blank());
    let editor = &mut notes.editor;
    let nonce = editor.nonce;
    editor.picking = Some((ME.into(), nonce));
    editor.images_into_text = Some(nonce);
    let items = || vec![(image("a.png"), Some(RgbaImage::new(1, 1)))];
    let picked = editor.files_picked(&viewer(), ME, nonce, items(), &["lỗi".into()], 7);
    assert!(picked.abandoned.is_none() && picked.previews.len() == 1 && editor.picking.is_none());
    let draft = editor.draft(ME).unwrap();
    assert!(draft.dirty && draft.note.attachments == [image("a.png")]);
    let kinds: Vec<_> = draft.note.blocks.iter().map(|block| block.kind).collect();
    assert_eq!(kinds, [BlockKind::Image, BlockKind::Text]);
    assert_eq!((editor.blocks.focus, editor.file_error.as_str()), (Some((1, Some(0))), "lỗi"));
    let picked = editor.files_picked(&viewer(), ME, nonce, vec![(image("b.png"), None)], &[], 8);
    assert!(picked.abandoned.is_none());
    assert_eq!(editor.draft(ME).unwrap().note.blocks.len(), 2, "picked files stay out of the text");
    let late = editor.files_picked(&viewer(), ME, nonce + 1, items(), &[], 9);
    assert!(late.previews.is_empty() && !late.abandoned.unwrap().dirty);
    assert_eq!(editor.draft(ME).unwrap().note.attachments.len(), 2);
}

#[test]
fn a_removed_attachment_takes_its_preview_along() {
    let mut notes = editing(blank());
    let mut note = blank();
    note.attachments = vec![image("a.png")];
    notes.editor.previews.insert("a.png".into());
    notes.editor.list_images(&note);
    assert!(notes.editor.blocks.files.contains("a.png"));
    notes.editor.remove_attachment(&mut note, 5);
    notes.editor.remove_attachment(&mut note, 0);
    assert!(note.attachments.is_empty() && notes.editor.previews.is_empty());
}

// ---------- A message or a stored file on its way into a note ----------

#[test]
fn an_edited_message_is_never_dropped_silently() {
    let mut notes = Notes::default();
    notes.show_account(ME);
    notes.begin_import(message("chào"), "chào".into(), Ok(Vec::new()), Page::Messages);
    assert!(notes.editor.open);
    assert!(!notes.import_holds(), "nothing was edited");
    let pending = notes.import.as_mut().unwrap();
    pending.import.text = "chào bạn".into();
    assert!(!pending.leave(Leave::Close) && pending.asks_discard);
    assert!(pending.leave(Leave::Discard));
    assert!(notes.import_holds());
    notes.leave_account();
    assert!(notes.import.is_none() && notes.import_recovery.has_pending());
    let (import, initial) = notes.import_recovery.take(ME).unwrap();
    assert_eq!((import.text.as_str(), initial.as_str()), ("chào bạn", "chào"));
}

#[test]
fn a_message_can_go_into_archived_notes_but_not_into_the_trash() {
    let store = memory();
    saved(&store, "Bảng", |_| {});
    saved(&store, "Kho", |note| note.archived = true);
    saved(&store, "Rác", |note| note.deleted_at_ms = Some(1));
    let mut notes = Notes::default();
    notes.begin_import(message("x"), "x".into(), read_import_targets(&store, ME), Page::Tasks);
    let pending = notes.import.as_mut().unwrap();
    assert_eq!(pending.matches().iter().map(|note| note.title.as_str()).collect::<Vec<_>>(), ["Bảng", "Kho"]);
    pending.query = "kho".into();
    assert_eq!(pending.matches().len(), 1);
    assert_eq!(pending.previous_page, Page::Tasks);
    let pending = notes.import.take().unwrap();
    notes.end_import(&pending);
    assert!(!notes.editor.open, "the editor was closed before");
    notes.begin_import(message("x"), "x".into(), Err(anyhow::anyhow!("đĩa")), Page::Notes);
    assert!(!notes.import.unwrap().error.is_empty());
}

#[test]
fn a_message_added_to_a_note_keeps_its_pictures() {
    let mut note = blank();
    note.set_blocks(vec![
        NoteBlock { image: Some("a.png".into()), ..NoteBlock::new(BlockKind::Image, "") },
        NoteBlock::new(BlockKind::Text, "chữ"),
    ]);
    let blocks = note.blocks.clone();
    message("tin").apply(&mut note).unwrap();
    assert_eq!(note.content_blocks()[..2], blocks);
}

fn catalog(chooser: &mut FileChooser) {
    let threads = vec![("t1".to_owned(), "Khách hàng".to_owned()), ("t2".to_owned(), "Gia đình".to_owned())];
    assert!(chooser.came(Ok(HistoryReply::Catalog(threads))).is_none());
}

#[test]
fn the_file_chooser_searches_again_at_every_letter() {
    let mut chooser = FileChooser::new(false, ME, 3);
    chooser.started(HistoryJob::Catalog { loaded: Vec::new(), locked: Default::default() }, true);
    assert!(chooser.loading && chooser.retry().is_none());
    catalog(&mut chooser);
    chooser.thread_query = "khach".into();
    assert_eq!(chooser.matching_threads().len(), 1);
    assert!(chooser.search_files().is_none(), "no conversation yet");
    let job = chooser.choose_thread("t1").unwrap();
    assert!(matches!(job, HistoryJob::Files { cursor: None, .. }));
    chooser.started(job, true);
    chooser.file_query = "báo".into();
    let job = chooser.file_query_changed().expect("a search on its way does not hide the newer one");
    assert!(!chooser.loading);
    chooser.started(job, false);
    assert!(chooser.retry().is_some() && !chooser.error.is_empty());
    chooser.started(HistoryJob::Catalog { loaded: Vec::new(), locked: Default::default() }, true);
    chooser.interrupt("dừng");
    assert_eq!((chooser.loading, chooser.error.as_str()), (false, "dừng"));
    chooser.error.clear();
    chooser.interrupt("dừng");
    assert!(chooser.error.is_empty(), "nothing was running");
    assert!(chooser.attach(0).is_none() && chooser.older_files().is_none());
}

#[test]
fn only_the_last_history_request_is_accepted() {
    let mut notes = editing(blank());
    let nonce = notes.editor.nonce;
    let first = notes.history_work.begin(ME, nonce);
    assert!(!notes.accepts_history(&first, ME), "no chooser is open");
    notes.chooser = Some(FileChooser::new(false, ME, nonce));
    assert!(notes.accepts_history(&first, ME) && !notes.accepts_history(&first, OTHER));
    let second = notes.history_work.begin(ME, nonce);
    assert!(!notes.accepts_history(&first, ME) && notes.accepts_history(&second, ME));
    notes.suspend_editor();
    assert!(notes.chooser.is_none() && second.permit.is_cancelled());
}

#[test]
fn a_file_from_the_history_is_attached_once_and_saved() {
    let store = memory();
    let insert = "INSERT INTO messages(msg_id,thread_id,sender_id,sender_name,text,msg_type,ts,is_outgoing,raw_json)
        VALUES('file','thread','s','An','x','share.file',9,0,?1)";
    store.conn.execute(insert, [r#"{"link_title":"Báo cáo.pdf"}"#]).unwrap();
    let mut notes = editing(blank());
    let nonce = notes.editor.nonce;
    let mut chooser = FileChooser::new(false, ME, nonce);
    let answer = |notes: &mut Notes, job: HistoryJob| {
        let request = notes.history_work.begin(ME, nonce);
        job.execute(&store, &request).map_err(|error| error.to_string())
    };
    let job = chooser.choose_thread("thread").unwrap();
    assert!(chooser.came(answer(&mut notes, job)).is_none());
    assert!(file_detail(&chooser.history.as_ref().unwrap().files[0]).starts_with("An · "));
    for now in [5, 6] {
        let job = chooser.attach(0).unwrap();
        let selection = chooser.came(answer(&mut notes, job)).unwrap();
        notes.editor.drafts.get_mut(ME).unwrap().dirty = false;
        notes.attach_history(ME, nonce, selection, &[], now).unwrap();
        assert_eq!(notes.editor.draft(ME).unwrap().dirty, now == 5, "the second time changes nothing");
    }
    assert_eq!(notes.editor.draft(ME).unwrap().note.attachments.len(), 1);
    let job = chooser.attach(0).unwrap();
    let selection = chooser.came(answer(&mut notes, job)).unwrap();
    assert!(notes.attach_history(ME, nonce + 1, selection, &[], 7).is_err());
}

// ---------- Reminders ----------

fn due(id: i64, target: ReminderTarget) -> ReminderPreview {
    let claim =
        NoteReminderClaim { target, account_id: ME.into(), item_id: id, delivery_id: 10 + id, claimed_at_ms: 5 };
    ReminderPreview { claim, title: " ".into(), body: String::new(), due_at_ms: None, conversations: Vec::new() }
}

#[test]
fn a_due_note_pops_up_once_and_is_acknowledged_after_that() {
    let store = memory();
    let note = saved(&store, "A", |_| {});
    let mut notes = board(&store);
    let request = notes.reminders.poll(ME, 1).unwrap();
    notes.reminders.work.polling = true;
    assert!(notes.reminders.poll(ME, 1).is_none(), "one read at a time");
    notes.reminders.answered(&ReminderJob::Poll, 0.0);
    let preview = due(note.id.unwrap(), ReminderTarget::Note);
    assert!(notes.reminders_came(&request, vec![preview.clone()], true, 1.0).is_empty());
    assert!(!notes.board.loaded, "the card shows that it is waiting");
    let popup = notes.reminders.popup.take().unwrap();
    assert_eq!((popup.title(false), popup.title(true)), ("Ghi chú không có tiêu đề", "Bạn có ghi chú đến hạn"));
    assert!(!notes.reminders.is_over(&popup, 7.0) && notes.reminders.is_over(&popup, 7.5));
    notes.reminders.work.displayed(&popup.preview.claim);
    let receipts = notes.reminders_came(&request, vec![preview], true, 2.0);
    assert_eq!(receipts, std::slice::from_ref(&popup.preview.claim));
    assert!(notes.reminders.popup.is_none());
    notes.board.loaded = true;
    notes.reminder_acknowledged(&popup.preview.claim);
    assert!(!notes.board.loaded && notes.board.reminders.is_empty());
}

#[test]
fn a_reminder_being_opened_stays_until_its_answer() {
    let mut notes = Notes::default();
    let request = notes.reminders.poll(ME, 1).unwrap();
    notes.reminders_came(&request, vec![due(4, ReminderTarget::Task)], true, 1.0);
    let popup = notes.reminders.popup.take().unwrap();
    assert!(matches!(popup.open_job(), ReminderJob::OpenTask(4)));
    notes.reminders.work.displayed(&popup.preview.claim);
    assert!(notes.reminders.work.begin_activation(&popup.request, &popup.preview.claim));
    assert!(!notes.reminders.is_over(&popup, 100.0));
    notes.reminders.invalidate();
    notes.reminders.restore_popup(ME, 1, 3.0);
    assert_eq!(notes.reminders.popup.as_ref().unwrap().preview.title, "Mở công việc đã nhắc");
    let request = notes.reminders.work.request(ME, 1);
    assert!(notes.reminders.waits_for(&request, ReminderTarget::Task, Some(4)));
    assert!(!notes.reminders.waits_for(&request, ReminderTarget::Note, Some(4)));
    notes.reminder_opened();
    assert!(notes.reminders.popup.is_none());
    assert!(!notes.reminders.waits_for(&request, ReminderTarget::Task, Some(4)));
}

#[test]
fn a_reminder_put_off_comes_back_for_its_account_only() {
    let mut notes = Notes::default();
    let request = notes.reminders.poll(ME, 1).unwrap();
    notes.reminders_came(&request, vec![due(4, ReminderTarget::Note)], true, 1.0);
    let popup = notes.reminders.popup.take().unwrap();
    let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 26).unwrap().and_hms_opt(23, 45, 0).unwrap();
    assert_eq!(
        notes.reminders.snooze(&popup, Snooze::Minutes30, now),
        "Sẽ nhắc lại lúc 00:15 ngày mai khi ứng dụng còn chạy."
    );
    assert!(popup.request.permit.is_cancelled());
    notes.reminders.suspend(true);
    assert!(!notes.reminders.wake_snoozed(ME, 1, i64::MAX, 2.0));
    notes.reminders.suspend(false);
    assert!(notes.reminders.wake_snoozed(ME, 1, 0, 2.0) && notes.reminders.popup.is_none());
    assert!(notes.reminders.wake_snoozed(ME, 1, i64::MAX, 2.0) && notes.reminders.popup.is_some());
    notes.reminders.snooze(&popup, Snooze::Minutes10, now);
    notes.reminders.wake_snoozed(OTHER, 2, i64::MAX, 3.0);
    assert!(notes.reminders.popup.is_none());
}

// ---------- Desktop notes ----------

/// `store` with one note on the desktop, and the notes that show it.
fn pinned(store: &MessageStore, body: &str) -> (Notes, PersonalNote) {
    let note = saved(store, "Dán", |note| note.body = body.into());
    let mut notes = Notes::default();
    assert!(notes.stickies.wants_read(ME));
    let place = notes.stickies.place_for(note.id.unwrap(), Some((1000.0, 0.0))).unwrap();
    assert_eq!((place.x, place.y), (1000.0 - StickyPlacement::DEFAULT_WIDTH - 24.0, 72.0));
    let db = PersonalNotes::new(&store.conn, ME).unwrap();
    pin(&db, place).unwrap();
    notes.stickies.came(read_stickies(&db), 0.0);
    assert!(notes.stickies.is_pinned(note.id.unwrap()) && !notes.stickies.wants_read(ME));
    (notes, note)
}

const EDITED: StickyInput =
    StickyInput { close: false, open_in_app: false, toggle_on_top: false, edited: true, place: None };
const CLOSED: StickyInput = StickyInput { edited: false, close: true, ..EDITED };

#[test]
fn a_sticky_is_saved_shortly_after_the_last_letter() {
    let store = memory();
    let (mut notes, note) = pinned(&store, "cũ");
    let db = PersonalNotes::new(&store.conn, ME).unwrap();
    notes.stickies.list[0].body = "mới".into();
    notes.stickies.input(0, EDITED, 1.0);
    assert!(!notes.stickies.is_due(1.5, None, false));
    assert!(!notes.stickies.is_due(2.0, note.id, false), "the app edits it");
    assert!(notes.stickies.is_due(2.0, None, false));
    assert!(notes.stickies.settle(&db, 2.0, 500, None, false).notes_changed);
    assert_eq!(reload(&store, note.id).body, "mới");
    assert!(!notes.stickies.list[0].is_unsaved());
}

#[test]
fn a_sticky_shows_changes_made_in_the_app_and_goes_with_its_note() {
    let store = memory();
    let (mut notes, note) = pinned(&store, "cũ");
    let db = PersonalNotes::new(&store.conn, ME).unwrap();
    let edited = db.save(&PersonalNote { body: "từ ứng dụng".into(), ..note }, 300).unwrap();
    notes.stickies.settle(&db, 1.0, 300, None, false);
    assert_eq!(notes.stickies.list[0].body, "cũ");
    notes.stickies.settle(&db, 2.0, 300, None, false);
    assert_eq!(notes.stickies.list[0].body, "từ ứng dụng");
    db.save(&PersonalNote { deleted_at_ms: Some(400), ..edited }, 400).unwrap();
    notes.stickies.settle(&db, 4.0, 400, None, false);
    assert!(notes.stickies.list.is_empty() && db.stickies().unwrap().is_empty());
}

#[test]
fn text_typed_in_a_sticky_wins_over_a_change_elsewhere_also_while_closing() {
    let store = memory();
    let (mut notes, note) = pinned(&store, "cũ");
    let db = PersonalNotes::new(&store.conn, ME).unwrap();
    db.save(&PersonalNote { title: "Tên mới".into(), ..note.clone() }, 300).unwrap();
    notes.stickies.list[0].body = "gõ ở đây".into();
    notes.stickies.input(0, EDITED, 1.0);
    notes.stickies.input(0, CLOSED, 1.1);
    notes.stickies.settle(&db, 1.1, 400, None, false);
    let now = reload(&store, note.id);
    assert_eq!((now.title.as_str(), now.body.as_str()), ("Tên mới", "gõ ở đây"));
    assert!(notes.stickies.list.is_empty());
}

#[test]
fn a_tick_in_a_sticky_does_not_bring_back_older_text() {
    let store = memory();
    let (mut notes, note) = pinned(&store, "cũ");
    let db = PersonalNotes::new(&store.conn, ME).unwrap();
    let mut with_todo = note.clone();
    with_todo.set_blocks(vec![NoteBlock::new(BlockKind::Text, "cũ"), NoteBlock::new(BlockKind::Todo, "việc")]);
    let with_todo = db.save(&with_todo, 200).unwrap();
    notes.stickies.settle(&db, 2.0, 200, None, false);
    db.save(&PersonalNote { body: "mới hơn".into(), ..with_todo }, 300).unwrap();
    notes.stickies.list[0].checklist[0].checked = true;
    notes.stickies.input(0, EDITED, 2.5);
    notes.stickies.settle(&db, 3.5, 400, None, false);
    let now = reload(&store, note.id);
    assert_eq!((now.body.as_str(), now.checklist[0].checked), ("mới hơn", true));
}

#[test]
fn a_sticky_that_cannot_be_saved_stays_with_its_text() {
    let store = memory();
    let (mut notes, note) = pinned(&store, "cũ");
    let db = PersonalNotes::new(&store.conn, ME).unwrap();
    notes.stickies.list[0].body = "chưa lưu".into();
    notes.stickies.input(0, EDITED, 1.0);
    notes.stickies.input(0, CLOSED, 1.1);
    notes.stickies.postpone(anyhow::anyhow!("đĩa"), 1.1);
    assert!(notes.stickies.list[0].error.contains("đĩa") && !notes.stickies.is_due(1.2, None, false));
    store
        .conn
        .execute_batch("CREATE TRIGGER no_save BEFORE UPDATE ON personal_notes BEGIN SELECT RAISE(ABORT,'đầy'); END;")
        .unwrap();
    notes.stickies.input(0, CLOSED, 2.0);
    notes.stickies.settle(&db, 2.0, 400, None, false);
    assert_eq!(notes.stickies.list.len(), 1);
    assert!(notes.stickies.list[0].is_unsaved());
    store.conn.execute_batch("DROP TRIGGER no_save;").unwrap();
    notes.stickies.settle(&db, 3.0, 500, None, false);
    assert_eq!(reload(&store, note.id).body, "chưa lưu", "it is tried again");
}

#[test]
fn a_note_opened_in_the_app_starts_from_the_text_of_its_sticky() {
    let store = memory();
    let (mut notes, note) = pinned(&store, "cũ");
    let db = PersonalNotes::new(&store.conn, ME).unwrap();
    assert!(!notes.stickies.is_unsaved(note.id));
    notes.stickies.list[0].body = "vừa gõ".into();
    notes.stickies.input(0, EDITED, 1.0);
    assert!(notes.stickies.is_unsaved(note.id));
    assert_eq!(notes.stickies.save_now(&db, note.id, 1.1, 300).unwrap().body, "vừa gõ");
    notes.stickies.input(0, StickyInput { edited: false, open_in_app: true, ..EDITED }, 1.2);
    assert_eq!(notes.stickies.settle(&db, 1.2, 300, None, false).open.unwrap().body, "vừa gõ");
}

#[test]
fn the_last_letters_of_a_sticky_are_saved_when_the_app_closes() {
    let store = memory();
    let (mut notes, note) = pinned(&store, "cũ");
    let db = PersonalNotes::new(&store.conn, ME).unwrap();
    assert_eq!(notes.stickies.unsaved_account(), None);
    notes.stickies.list[0].body = "vừa gõ".into();
    notes.stickies.input(0, EDITED, 1.0);
    assert_eq!(notes.stickies.unsaved_account(), Some(ME));
    assert!(notes.stickies.save_all(&db, 1.1, 300, None));
    assert_eq!(reload(&store, note.id).body, "vừa gõ");
}

#[test]
fn the_place_of_a_sticky_is_written_once_it_rests() {
    let store = memory();
    let (mut notes, _) = pinned(&store, "a");
    let db = PersonalNotes::new(&store.conn, ME).unwrap();
    let moved = StickyInput { edited: false, place: Some([10.0, 20.0, 300.0, 310.0]), ..EDITED };
    notes.stickies.input(0, moved, 1.0);
    assert!(!notes.stickies.is_due(1.9, None, true), "it is still dragged");
    notes.stickies.settle(&db, 1.9, 1, None, false);
    let place = db.stickies().unwrap()[0];
    assert_eq!((place.x, place.y, place.width, place.on_top), (10.0, 20.0, 300.0, true));
    notes.stickies.input(0, StickyInput { edited: false, toggle_on_top: true, ..EDITED }, 1.95);
    notes.stickies.settle(&db, 1.95, 1, None, false);
    assert!(!db.stickies().unwrap()[0].on_top, "the pin is written at once");
}

#[test]
fn only_so_many_notes_fit_on_the_desktop() {
    let mut notes = Notes::default();
    for id in 0..MAX_STICKIES as i64 {
        let place = notes.stickies.place_for(id, None).unwrap();
        notes.stickies.pinned(place, PersonalNote { id: Some(id), ..blank() }, 0.0);
    }
    assert!(notes.stickies.place_for(99, None).unwrap_err().contains("tối đa 8"));
    assert!(notes.stickies.wants_read(OTHER) && notes.stickies.list.is_empty());
}

#[test]
fn what_is_typed_while_a_sticky_is_being_stored_stays() {
    let store = memory();
    let (mut notes, note) = pinned(&store, "a");
    let db = PersonalNotes::new(&store.conn, ME).unwrap();
    notes.stickies.list[0].body = "ab".into();
    notes.stickies.input(0, EDITED, 1.0);
    let mut copy = notes.stickies.lend();
    notes.stickies.list[0].body = "abc".into();
    notes.stickies.input(0, EDITED, 1.9);
    copy.settle(&db, 2.0, 500, None, false);
    notes.stickies.adopt(copy);
    assert_eq!(reload(&store, note.id).body, "ab");
    assert!(notes.stickies.list[0].body == "abc" && notes.stickies.list[0].is_unsaved());
    let mut copy = notes.stickies.lend();
    copy.settle(&db, 3.0, 600, None, false);
    notes.stickies.adopt(copy);
    let written = reload(&store, note.id);
    assert_eq!(written.body, "abc");
    assert!(notes.stickies.list[0].error.is_empty() && !notes.stickies.typed_since(note.id));
    assert_eq!(notes.stickies.newest(note.clone()), written, "the caller had read it before");

    notes.stickies.input(0, EDITED, 4.0);
    assert!(notes.stickies.waits(None) && !notes.stickies.waits(note.id), "one open in the app is stored there");
}

#[test]
fn a_tick_meanwhile_goes_onto_the_text_the_app_wrote() {
    let store = memory();
    let (mut notes, note) = pinned(&store, "cũ");
    let db = PersonalNotes::new(&store.conn, ME).unwrap();
    let mut changed = reload(&store, note.id);
    changed.body = "từ ứng dụng".into();
    changed.checklist = vec![ChecklistItem { text: "mua sữa".into(), checked: false }];
    db.save(&changed, 200).unwrap();
    notes.stickies.settle(&db, 2.0, 200, None, false);
    changed = reload(&store, note.id);
    changed.body = "mới nhất".into();
    db.save(&changed, 300).unwrap();
    let mut copy = notes.stickies.lend();
    notes.stickies.list[0].checklist[0].checked = true;
    notes.stickies.input(0, EDITED, 4.0);
    copy.settle(&db, 4.0, 400, None, false);
    notes.stickies.adopt(copy);
    let sticky = &notes.stickies.list[0];
    assert!(sticky.body == "mới nhất" && sticky.checklist[0].checked);
}

#[test]
fn a_sticky_typed_in_while_it_closes_is_stored_before_it_goes() {
    let store = memory();
    let (mut notes, note) = pinned(&store, "a");
    let db = PersonalNotes::new(&store.conn, ME).unwrap();
    notes.stickies.input(0, CLOSED, 1.0);
    let mut copy = notes.stickies.lend();
    notes.stickies.list[0].body = "ab".into();
    notes.stickies.input(0, EDITED, 1.1);
    copy.settle(&db, 1.0, 200, None, false);
    notes.stickies.adopt(copy);
    assert!(notes.stickies.is_due(1.2, None, false));
    let mut copy = notes.stickies.lend();
    copy.settle(&db, 1.2, 300, None, false);
    notes.stickies.adopt(copy);
    assert!(notes.stickies.list.is_empty() && db.stickies().unwrap().is_empty());
    assert_eq!(reload(&store, note.id).body, "ab");
}

#[test]
fn a_note_pinned_or_moved_meanwhile_stays_where_it_is() {
    let store = memory();
    let (mut notes, _) = pinned(&store, "a");
    let db = PersonalNotes::new(&store.conn, ME).unwrap();
    let mut copy = notes.stickies.lend();
    let place = notes.stickies.place_for(99, None).unwrap();
    notes.stickies.pinned(place, PersonalNote { id: Some(99), ..blank() }, 1.0);
    let moved = StickyInput { edited: false, place: Some([10.0, 20.0, 300.0, 310.0]), ..EDITED };
    notes.stickies.input(0, moved, 1.0);
    copy.settle(&db, 1.0, 200, None, false);
    notes.stickies.adopt(copy);
    assert_eq!(notes.stickies.list.len(), 2);
    assert_eq!(notes.stickies.list[0].placement.x, 10.0);
    assert!(notes.stickies.is_due(1.9, None, false), "its place is still to be written");
}

#[test]
fn only_what_was_not_stored_yet_outlives_the_stored_notes() {
    let store = memory();
    saved(&store, "A", |_| {});
    let card = board(&store).board.notes[0].clone();
    let mut notes = editing(card.clone());
    assert!(notes.were_wiped(ME).is_empty());
    assert!(notes.editor.draft(ME).is_none(), "nothing was typed: the note is gone");

    let mut notes = editing(card);
    let draft = notes.editor.drafts.get_mut(ME).unwrap();
    draft.note.title = "Sửa".into();
    (draft.note.parent_id, draft.note.label_ids) = (Some(7), vec![3]);
    draft.changed(0);
    assert!(notes.were_wiped(ME).is_empty());
    let empty = memory();
    assert!(notes.save(ME, Ok(empty), root(), 5), "it is a new note");
    let note = &notes.editor.draft(ME).unwrap().note;
    assert_eq!((note.title.as_str(), note.revision, note.parent_id), ("Sửa", 1, None));
    assert!(note.label_ids.is_empty());
}

#[test]
fn what_was_typed_on_the_desktop_outlives_the_stored_notes() {
    let store = memory();
    let (mut notes, _) = pinned(&store, "a");
    notes.stickies.list[0].body = "ab".into();
    notes.stickies.input(0, EDITED, 1.0);
    let typed = notes.were_wiped(ME);
    assert!(notes.stickies.list.is_empty() && notes.stickies.wants_read(ME), "no window keeps an old id");
    let empty = memory();
    let db = PersonalNotes::new(&empty.conn, ME).unwrap();
    store_anew(&db, &typed, 5).unwrap();
    let kept = db.load(1).unwrap().unwrap();
    assert_eq!((kept.body.as_str(), kept.revision), ("ab", 1));

    let (mut notes, _) = pinned(&store, "a");
    assert!(notes.were_wiped(ME).is_empty(), "nothing was typed");
}
