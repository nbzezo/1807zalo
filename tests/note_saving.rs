//! Storing the open note in the background: typing goes on meanwhile and nothing of it is lost.

use std::path::PathBuf;

use zalo_rust::app_core::model::note_board::CardStep;
use zalo_rust::app_core::model::note_saving::{SaveJob, SaveState};
use zalo_rust::app_core::model::notes::Notes;
use zalo_rust::note_jobs::NoteJob;
use zalo_rust::personal_notes::{NoteView, PersonalNote, PersonalNotes};
use zalo_rust::store::MessageStore;

const OWNER: &str = "1000000000001";

fn store() -> MessageStore {
    MessageStore::open(":memory:").unwrap()
}

/// A note in the editor with `title` typed into it.
fn typed(title: &str) -> Notes {
    let mut notes = Notes::default();
    notes.show_account(OWNER);
    notes.edit(OWNER, PersonalNote::new(OWNER).unwrap());
    type_title(&mut notes, title);
    notes
}

fn type_title(notes: &mut Notes, title: &str) {
    let draft = notes.editor.drafts.get_mut(OWNER).unwrap();
    draft.note.title = title.into();
    draft.changed(1);
}

fn run(job: SaveJob, store: &MessageStore) {
    job.run(store, PathBuf::from("."), 1_000);
}

fn stored(store: &MessageStore) -> Vec<PersonalNote> {
    PersonalNotes::new(&store.conn, OWNER).unwrap().list(NoteView::All, "", &[]).unwrap()
}

#[test]
fn a_draft_is_saved_once_its_copy_is_back() {
    let (mut notes, store) = (typed("Đi chợ"), store());
    assert_eq!(notes.save_state(OWNER), SaveState::Unsaved);
    let job = notes.save_job(OWNER).unwrap();
    assert_eq!(notes.save_state(OWNER), SaveState::Running);
    assert!(notes.save_job(OWNER).is_none(), "only one save of a draft runs at a time");
    notes.settle_saves();
    assert_eq!(notes.save_state(OWNER), SaveState::Running, "nothing came back yet");
    run(job, &store);
    notes.board.loaded = true;
    notes.settle_saves();
    assert_eq!(notes.save_state(OWNER), SaveState::Saved);
    assert!(!notes.board.loaded, "the board reads the note again");
    assert!(notes.editor.draft(OWNER).unwrap().note.id.is_some());
}

#[test]
fn what_was_typed_during_a_save_stays_and_goes_into_the_same_note() {
    let (mut notes, store) = (typed("Đi"), store());
    let job = notes.save_job(OWNER).unwrap();
    type_title(&mut notes, "Đi chợ");
    run(job, &store);
    notes.settle_saves();
    assert_eq!(notes.editor.draft(OWNER).unwrap().note.title, "Đi chợ");
    assert_eq!(notes.save_state(OWNER), SaveState::Unsaved);
    let job = notes.save_job(OWNER).unwrap();
    run(job, &store);
    notes.settle_saves();
    assert_eq!(notes.save_state(OWNER), SaveState::Saved);
    let titles: Vec<_> = stored(&store).into_iter().map(|note| note.title).collect();
    assert_eq!(titles, ["Đi chợ"]);
}

#[test]
fn a_job_that_never_ran_leaves_the_draft_with_its_error() {
    let mut notes = typed("Đi chợ");
    drop(notes.save_job(OWNER).unwrap());
    notes.editor.open = false;
    notes.settle_saves();
    assert_eq!(notes.save_state(OWNER), SaveState::Failed);
    assert!(notes.editor.open, "the editor opens on what is not saved");
    let draft = notes.editor.draft(OWNER).unwrap();
    assert!(draft.dirty && draft.error.is_some());
    assert!(notes.save_job(OWNER).is_some(), "it can be tried again");
}

#[test]
fn a_save_is_not_lost_or_repeated_when_its_screen_closes() {
    let (mut notes, store) = (typed("Đi chợ"), store());
    let job = notes.save_job(OWNER).unwrap();
    notes.leave_screen();
    run(job, &store);
    notes.show_account(OWNER);
    notes.settle_saves();
    assert_eq!(notes.save_state(OWNER), SaveState::Saved);
    let again = notes.save_job(OWNER).unwrap();
    run(again, &store);
    assert_eq!(stored(&store).len(), 1);
}

#[test]
fn a_dropped_draft_leaves_no_note_and_gives_its_files_back() {
    let mut notes = typed("Đi chợ");
    let job = notes.discard_job(OWNER).unwrap();
    assert!(matches!(job, NoteJob::Cleanup { draft, .. } if !draft.dirty && draft.note.attachments.is_empty()));
    assert!(notes.editor.draft(OWNER).is_none());
    assert_eq!(notes.save_state(OWNER), SaveState::Saved);
}

#[test]
fn the_open_note_goes_only_when_it_was_really_deleted() {
    let (mut notes, store) = (typed("Đi chợ"), store());
    let job = notes.save_job(OWNER).unwrap();
    run(job, &store);
    notes.settle_saves();
    let id = notes.editor.draft(OWNER).unwrap().note.id;
    assert!(matches!(notes.delete_open_job(OWNER), CardStep::Write(NoteJob::DeleteForever { .. })));
    assert!(notes.open_deleted(OWNER, id, &Err("đang bận".into())));
    assert!(notes.editor.draft(OWNER).unwrap().error.as_deref().unwrap().contains("đang bận"));
    assert_eq!(notes.save_state(OWNER), SaveState::Saved, "there is nothing to store about that");
    assert!(notes.open_deleted(OWNER, id, &Ok(())));
    assert!(notes.editor.draft(OWNER).is_none() && !notes.editor.open);
    assert!(!notes.open_deleted(OWNER, id, &Ok(())));
}
