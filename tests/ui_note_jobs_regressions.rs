//! P4d: personal-note card saves, undo, reorder, delete and file cleanup run on the store
//! writer thread through `note_jobs`.

use std::path::Path;

use zalo_rust::note_draft::NoteDraft;
use zalo_rust::note_jobs::{
    cleanup_retry_warning, draft_kept_after_failed_job, run, CardSaveToast, LostJob, NoteJob,
    NoteJobDone,
};
use zalo_rust::personal_notes::{NoteView, PersonalNote, PersonalNotes};
use zalo_rust::store::MessageStore;

const ACCOUNT: &str = "1001";

fn root() -> &'static Path {
    Path::new("/nonexistent-note-root")
}

fn saved(store: &MessageStore, title: &str) -> PersonalNote {
    let notes = PersonalNotes::new(&store.conn, ACCOUNT).unwrap();
    let mut note = PersonalNote::new(ACCOUNT).unwrap();
    note.title = title.into();
    notes.save(&note, 100).unwrap()
}

#[test]
fn a_card_save_returns_the_saved_note_for_the_undo_toast() {
    let store = MessageStore::open(":memory:").unwrap();
    let before = saved(&store, "A");
    let mut changed = before.clone();
    changed.archived = true;
    let job = NoteJob::CardSave {
        before: Box::new(before.clone()),
        changed: Box::new(changed),
        toast: CardSaveToast::Archived,
        now_ms: 200,
    };
    let NoteJobDone::CardSaved { before: echoed, toast, saved } = run(job, &store, ACCOUNT, root()) else {
        panic!("wrong outcome");
    };
    assert_eq!((*echoed, toast), (before.clone(), CardSaveToast::Archived));
    let saved = saved.unwrap();
    assert!(saved.archived);
    assert!(saved.revision > before.revision);
}

#[test]
fn undo_restores_only_while_the_note_is_unchanged_since() {
    let store = MessageStore::open(":memory:").unwrap();
    let notes = PersonalNotes::new(&store.conn, ACCOUNT).unwrap();
    let before = saved(&store, "A");
    let mut trashed = before.clone();
    trashed.deleted_at_ms = Some(150);
    let after = notes.save(&trashed, 150).unwrap();

    let stale = NoteJob::Undo { before: Box::new(before.clone()), after_revision: after.revision - 1, now_ms: 300 };
    let NoteJobDone::Undone { result, .. } = run(stale, &store, ACCOUNT, root()) else { panic!("wrong outcome") };
    assert!(result.unwrap_err().contains("đã thay đổi"));

    let job = NoteJob::Undo { before: Box::new(before.clone()), after_revision: after.revision, now_ms: 300 };
    let NoteJobDone::Undone { result, .. } = run(job, &store, ACCOUNT, root()) else { panic!("wrong outcome") };
    result.unwrap();
    let id = before.id.unwrap();
    assert_eq!(notes.load(id).unwrap().unwrap().deleted_at_ms, None);
}

#[test]
fn a_reorder_is_stored() {
    let store = MessageStore::open(":memory:").unwrap();
    let a = saved(&store, "A").id.unwrap();
    let b = saved(&store, "B").id.unwrap();
    let NoteJobDone::Ordered(result) = run(NoteJob::Order { ids_top_first: vec![a, b] }, &store, ACCOUNT, root()) else {
        panic!("wrong outcome");
    };
    result.unwrap();
    let listed: Vec<_> = PersonalNotes::new(&store.conn, ACCOUNT)
        .unwrap()
        .list(NoteView::All, "", &[])
        .unwrap()
        .into_iter()
        .filter_map(|note| note.id)
        .collect();
    assert_eq!(listed, vec![a, b]);
    let NoteJobDone::Ordered(result) = run(NoteJob::Order { ids_top_first: vec![b, a] }, &store, ACCOUNT, root()) else {
        panic!("wrong outcome");
    };
    result.unwrap();
    let listed: Vec<_> = PersonalNotes::new(&store.conn, ACCOUNT)
        .unwrap()
        .list(NoteView::All, "", &[])
        .unwrap()
        .into_iter()
        .filter_map(|note| note.id)
        .collect();
    assert_eq!(listed, vec![b, a]);
}

#[test]
fn delete_forever_checks_the_revision_and_returns_the_draft() {
    let store = MessageStore::open(":memory:").unwrap();
    let notes = PersonalNotes::new(&store.conn, ACCOUNT).unwrap();
    let mut note = saved(&store, "A");
    note.deleted_at_ms = Some(150);
    let note = notes.save(&note, 150).unwrap();
    let id = note.id.unwrap();

    let mut stale = note.clone();
    stale.revision -= 1;
    let NoteJobDone::DeletedForever { result, .. } = run(NoteJob::DeleteForever { note: Box::new(stale) }, &store, ACCOUNT, root()) else {
        panic!("wrong outcome");
    };
    assert!(result.is_err());
    assert!(notes.load(id).unwrap().is_some());

    let NoteJobDone::DeletedForever { draft, result } = run(NoteJob::DeleteForever { note: Box::new(note) }, &store, ACCOUNT, root()) else {
        panic!("wrong outcome");
    };
    result.unwrap();
    assert!(draft.cleanup_warning.is_none());
    assert!(notes.load(id).unwrap().is_none());
}

#[test]
fn a_cleanup_job_gives_the_draft_back_and_a_lost_job_keeps_it_for_retry() {
    let store = MessageStore::open(":memory:").unwrap();
    let draft = NoteDraft::new(PersonalNote::new(ACCOUNT).unwrap());
    let NoteJobDone::Cleaned { draft } = run(NoteJob::Cleanup { draft: Box::new(draft), closed_chooser: true }, &store, ACCOUNT, root()) else {
        panic!("wrong outcome");
    };
    assert!(draft.cleanup_warning.is_none(), "nothing to clean");

    let kept = draft_kept_after_failed_job(NoteDraft::new(PersonalNote::new(ACCOUNT).unwrap()));
    assert_eq!(kept.cleanup_warning.as_deref(), Some(cleanup_retry_warning()));
}

fn abandoned_pick() -> NoteDraft {
    let mut draft = NoteDraft::new(PersonalNote::new(ACCOUNT).unwrap());
    draft.add_attachment(
        zalo_rust::personal_notes::NoteAttachment::LocalCopy {
            relative_path: "a.png".into(),
            display_name: "a.png".into(),
            is_image: true,
        },
        0,
    );
    draft.note.attachments.clear();
    draft.dirty = false;
    draft
}

#[test]
fn a_failed_cleanup_of_a_closed_file_pick_says_nothing_was_saved() {
    let store = MessageStore::open(":memory:").unwrap();
    let job = NoteJob::Cleanup { draft: Box::new(abandoned_pick()), closed_chooser: true };
    let NoteJobDone::Cleaned { draft } = run(job, &store, ACCOUNT, root()) else { panic!("wrong outcome") };
    assert_eq!(draft.cleanup_warning.as_deref(), Some(cleanup_retry_warning()));

    let job = NoteJob::Cleanup { draft: Box::new(abandoned_pick()), closed_chooser: false };
    let NoteJobDone::Cleaned { draft } = run(job, &store, ACCOUNT, root()) else { panic!("wrong outcome") };
    let warning = draft.cleanup_warning.unwrap_or_default();
    assert!(warning.starts_with("Đã lưu nội dung"), "a retry keeps the draft's own warning: {warning}");
}

#[test]
fn a_job_that_never_ran_reports_a_failure_and_keeps_the_cleanup_draft() {
    let note = PersonalNote::new(ACCOUNT).unwrap();
    let job = NoteJob::Cleanup { draft: Box::new(NoteDraft::new(note.clone())), closed_chooser: false };
    let NoteJobDone::Cleaned { draft } = LostJob::of(&job).into_done("db".into()) else { panic!("wrong outcome") };
    assert_eq!(draft.cleanup_warning.as_deref(), Some(cleanup_retry_warning()));
    let job = NoteJob::CardSave {
        before: Box::new(note.clone()),
        changed: Box::new(note.clone()),
        toast: CardSaveToast::Trashed,
        now_ms: 1,
    };
    let NoteJobDone::CardSaved { toast, saved, .. } = LostJob::of(&job).into_done("db".into()) else {
        panic!("wrong outcome");
    };
    assert_eq!((toast, saved), (CardSaveToast::Trashed, Err("db".to_string())));
    let NoteJobDone::Ordered(result) = LostJob::of(&NoteJob::Order { ids_top_first: vec![] }).into_done("db".into()) else {
        panic!("wrong outcome");
    };
    assert!(result.is_err());
}

#[test]
fn note_writes_of_the_board_do_not_open_sqlite_on_the_ui_thread() {
    let ui = include_str!("../src/gui/personal_notes.rs").replace("\r\n", "\n");
    // Which write is behind which button: `tests/notes_model.rs`. The frontend only queues it.
    for signature in [
        "fn note_card_action(",
        "pub(super) fn undo_note_change(",
        "fn move_note_by_key(",
        "fn render_board_delete(",
        "fn apply_card_step(",
    ] {
        let body = ui.split(signature).nth(1).unwrap_or_default();
        let body = &body[..body.find("\n    }\n").unwrap_or(0)];
        assert!(body.contains("self.apply_card_step(step)") || body.contains("self.queue_note_job("), "{signature}");
        assert!(!body.contains("MessageStore::open"), "{signature}");
    }
    assert!(!include_str!("../src/app_core/model/note_board.rs").contains("MessageStore::open"));
    let retry = ui.split("Some(\"Thử dọn tệp lại\"))\n").nth(1).unwrap_or_default();
    let retry = &retry[..retry.find("if !self.notes_ui.data.editor.open").unwrap_or(0)];
    assert!(retry.contains("NoteJob::Cleanup"), "{retry}");
    assert!(!retry.contains("MessageStore::open"), "{retry}");
    let abandoned = ui.split("if let Some(draft) = picked.abandoned {").nth(1).unwrap_or_default();
    let abandoned = &abandoned[..abandoned.find("pub(super) fn note_live_files").unwrap_or(0)];
    assert!(abandoned.contains("NoteJob::Cleanup"), "{abandoned}");
    assert!(!abandoned.contains("MessageStore::open"), "{abandoned}");
}

#[test]
fn a_note_with_a_write_on_its_way_waits_but_reorders_do_not() {
    use zalo_rust::app_core::model::note_board::{CardAction, CardStep};
    use zalo_rust::app_core::model::notes::Notes;
    let store = MessageStore::open(":memory:").unwrap();
    let (first, second) = (saved(&store, "A"), saved(&store, "B"));
    let mut notes = Notes::default();
    notes.show_account(ACCOUNT);
    notes.board.came(zalo_rust::app_core::model::note_board::read_board(&store, ACCOUNT, NoteView::All));
    assert!(matches!(notes.card_action(ACCOUNT, CardAction::Pin, first.clone(), 1), CardStep::Write(_)));
    assert!(matches!(notes.card_action(ACCOUNT, CardAction::Pin, first.clone(), 1), CardStep::Warn(_)));
    assert!(matches!(notes.undo(first.clone(), 1, 1), CardStep::Warn(_)));
    assert!(matches!(notes.card_action(ACCOUNT, CardAction::Pin, second.clone(), 1), CardStep::Write(_)));
    assert!(notes.board.drop_on(first.id.unwrap(), second.id.unwrap()).is_some());
    let ui = include_str!("../src/gui/personal_notes.rs").replace("\r\n", "\n");
    assert!(ui.contains("if let Some(note) = selected.filter(|note| self.note_free(note.id)) {"));
}
