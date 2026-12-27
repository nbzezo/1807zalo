//! Personal notes: what the page keeps, how it reads and stores notes, and the board of cards.
//! The rules are in [`crate::app_core::model::notes`].
//!
//! Nothing here touches the database while drawing: every read and write goes through
//! [`crate::store_jobs`] and comes back to the page.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, ClickEvent, Context, Div, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, RenderImage, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, Task,
    Window,
};

use super::note_blocks::NoteBlocks;
use super::note_stickies::StickyWindows;
use super::notes_editor::{over_all, PaneLayer};
use super::notes_fields::{Field, NoteFields};
use super::notes_files::NoteChooser;
use super::notes_reminder::ReminderSeat;
use super::workspace::{Columns, Workspace, WorkspaceEvent};
use crate::account_manager::{accounts_dir, is_safe_uin, AccountStamp};
use crate::account_reset::BEING_WIPED;
use crate::app_core::attachments::PickMode;
use crate::app_core::model::note_board::{read_board, CardAction, CardStep, PageSearch, Told, BUSY};
use crate::app_core::model::note_editor::{EditorFocus, Viewer};
use crate::app_core::model::note_saving::SaveState;
use crate::app_core::model::notes::Notes;
use crate::app_core::model::withheld::HIDDEN_NOT_SAVED;
use crate::gpui_ui::components::button::{Button, IconButton};
use crate::gpui_ui::components::check_box::check_box;
use crate::gpui_ui::components::chip::Chip;
use crate::gpui_ui::components::detail_pane::PaneMemory;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::menu::{menu_divider, MenuItem};
use crate::gpui_ui::components::notice::{empty_state, section_header, Notice, Tone};
use crate::gpui_ui::components::pager::Pager;
use crate::gpui_ui::components::popup::popover;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::segmented::Segmented;
use crate::gpui_ui::components::split_button::SplitButton;
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, sheet, solid, through, view_size};
use crate::gpui_ui::toasts::ToastAction;
use crate::note_draft::AUTOSAVE_DELAY_MS;
use crate::note_filter::NoteFlag;
use crate::note_jobs::{self, LostJob, NoteJob, NoteJobDone};
use crate::personal_notes::{ChecklistItem, NoteColor, NoteView, PersonalNote, PersonalNotes};
use crate::store::{db_path_for_account, MessageStore};
use crate::ui_core::detail_pane::is_sheet;
use crate::ui_core::lucide;
use crate::ui_core::navigation::Page;
use crate::ui_core::note_board::{
    self, columns, count_text, empty_texts, search_texts, view_hint, CARD_GAP, PAGE_SIZE, VIEWS,
};
use crate::ui_core::toast::ToastKind;
use crate::ui_core::type_scale::TextRole;

/// Room around the board: at its sides, and above and below.
const PAD: (f32, f32) = (20.0, 16.0);
/// From this width the buttons of the header stand beside its title.
const WIDE: f32 = 640.0;
/// Widest "Ghi nhanh một ý…" gets, and how much its buttons stand out of that.
const CAPTURE_WIDTH: f32 = 560.0;
const CAPTURE_OUT: f32 = 4.0;
/// How far the title stands above the middle of its row.
const TITLE_RISE: f32 = 4.0;

const NOT_SAVED: &str = "Chưa lưu được ghi chú. Nội dung vẫn giữ trong ngăn soạn.";
/// Why the app does not end.
pub(in crate::gpui_ui) const MESSAGE_FIRST: &str =
    "Còn nội dung thêm vào ghi chú chưa lưu. Hãy đăng nhập lại đúng tài khoản, hoặc mở hội thoại đang ẩn bằng mã PIN, rồi vào trang Ghi chú và đóng ghi chú đang mở để lưu hoặc bỏ thay đổi trước khi thoát.";
pub(in crate::gpui_ui) const FILES_FIRST: &str = "Hãy hoàn tất hoặc hủy hộp chọn tệp trước khi thoát.";
pub(in crate::gpui_ui) const OTHERS_UNSAVED: &str =
    "Chưa thể thoát vì còn ghi chú chưa lưu. Đăng nhập đúng tài khoản và thử lưu lại.";
/// Said when another note is asked for while the open one cannot be put away.
pub(super) const FINISH_FIRST: &str = "Hãy lưu hoặc hoàn tất ghi chú đang mở trước khi ghi nhanh ghi chú mới.";

/// What happens once the open note is stored.
pub(super) type Then = Box<dyn FnOnce(&mut Workspace, &mut Context<Workspace>)>;

/// What the "Ghi chú mới" controls ask for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum NewNote {
    Text,
    Checklist,
    WithImage,
}

/// State of the page that the model does not have.
pub(super) struct NotesPage {
    pub data: Notes,
    /// The view being read from the store.
    reading: Option<NoteView>,
    /// The view the loaded notes are of.
    read: Option<NoteView>,
    pub pane: Entity<PaneMemory>,
    pub fields: NoteFields,
    /// Has the focus while no field of the editor does, so that its keys work.
    pub editor_focus: FocusHandle,
    /// The same for the dialogs over the page.
    pub dialog_focus: FocusHandle,
    /// Card on its way to another place.
    pub dragging: Option<i64>,
    /// Columns of the board when last drawn.
    columns: usize,
    board_scroll: ScrollHandle,
    pub editor_scroll: ScrollHandle,
    pub tree_scroll: ScrollHandle,
    pub search_scroll: ScrollHandle,
    pub import_scroll: ScrollHandle,
    pub chooser: Option<NoteChooser>,
    /// "Tệp trong hội thoại…" was pressed; the chooser opens when the page is drawn next.
    pub chooser_wanted: bool,
    /// Pictures of [`crate::app_core::model::note_editor::NoteEditor::previews`].
    pub previews: HashMap<String, Arc<RenderImage>>,
    /// The picture of a note that the viewer shows.
    pub viewed: Option<String>,
    /// Label typed in the editor that is being created.
    pub label_wanted: Option<String>,
    /// Block editor of the open note, and the opening of the note it belongs to.
    pub content: Option<(u64, Entity<NoteBlocks>, Subscription)>,
    /// Text pasted there while the clipboard looked like files.
    pub pasted_text: Option<String>,
    waiting: Vec<Then>,
    /// The draft goes once the save under way is over.
    discards: bool,
    autosave: Option<Task<()>>,
    pub seat: ReminderSeat,
    /// The notes on the desktop.
    pub windows: StickyWindows,
    since: Instant,
    _pane_changed: Subscription,
}

impl NotesPage {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let pane = cx.new(|_| PaneMemory::default());
        let pane_changed = cx.observe(&pane, |view, pane, cx| {
            let fills = pane.read(cx).state.fills_page();
            view.notes.data.editor.full_page &= fills;
            cx.notify();
        });
        Self {
            data: Notes::default(),
            reading: None,
            read: None,
            pane,
            fields: NoteFields::new(window, cx),
            editor_focus: cx.focus_handle(),
            dialog_focus: cx.focus_handle(),
            dragging: None,
            columns: 1,
            board_scroll: ScrollHandle::new(),
            editor_scroll: ScrollHandle::new(),
            tree_scroll: ScrollHandle::new(),
            search_scroll: ScrollHandle::new(),
            import_scroll: ScrollHandle::new(),
            chooser: None,
            chooser_wanted: false,
            previews: HashMap::new(),
            viewed: None,
            label_wanted: None,
            content: None,
            pasted_text: None,
            waiting: Vec::new(),
            discards: false,
            autosave: None,
            seat: ReminderSeat::default(),
            windows: StickyWindows::default(),
            since: cx.background_executor().now(),
            _pane_changed: pane_changed,
        }
    }

    /// Seconds since the page was made, for what fades or repeats.
    pub fn time(&self, cx: &App) -> f64 {
        cx.background_executor().now().duration_since(self.since).as_secs_f64()
    }

    /// The same in milliseconds, for the drafts.
    pub fn clock(&self, cx: &App) -> u64 {
        (self.time(cx) * 1000.0) as u64
    }
}

/// Store the drafts of every account but `besides`. An answer comes for each when it is done.
pub(in crate::gpui_ui) fn store_drafts(notes: &mut Notes, besides: Option<&str>) -> Vec<Receiver<()>> {
    let accounts = notes.unsaved_accounts().into_iter().filter(|account| Some(account.as_str()) != besides);
    let store = |account: String| {
        let (job, now) = (notes.save_job(&account), now_ms());
        let (reply, answer) = channel();
        let run = move |store: &mut MessageStore| {
            if let Some(job) = job {
                job.run(store, accounts_dir(), now);
            }
            Ok(())
        };
        let db = db_path_for_account(&account);
        crate::store_jobs::shared().submit_with_reply(db, "gpui::save_note", run, move |_| _ = reply.send(()));
        answer
    };
    accounts.map(store).collect()
}

pub(super) fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl Workspace {
    /// The notes of the account, for tests.
    pub fn notes(&self) -> &Notes {
        &self.notes.data
    }

    pub(super) fn note_viewer(&self) -> Viewer {
        Viewer { account: self.account.uin.clone(), ready: !self.switching, locked: false }
    }

    /// Read the notes of the view when they changed or another one was asked for.
    fn follow_board(&mut self, cx: &mut Context<Self>) {
        let uin = self.account.uin.clone();
        self.notes.data.show_account(&uin);
        let board = &mut self.notes.data.board;
        if board.loaded || self.notes.reading.is_some() || self.switching || self.wiping || !is_safe_uin(&uin) {
            return;
        }
        if let Some(labels) = &self.labels {
            board.keep_labels(&labels.catalog);
        }
        board.loaded = true;
        let view = board.narrow.view;
        self.notes.reading = Some(view);
        let read = move |store: &mut MessageStore| read_board(store, &uin, view);
        self.on_store("gpui::read_notes", read, cx, move |page, read, cx| {
            page.notes.reading = None;
            let board = &mut page.notes.data.board;
            let is_stale = !board.loaded;
            // A note was written meanwhile: these are older than the cards on screen.
            if board.narrow.view == view && (!is_stale || page.notes.read != Some(view)) {
                board.came(read.map_err(anyhow::Error::msg));
                page.notes.read = Some(view);
            }
            page.notes.data.board.loaded &= !is_stale;
            cx.notify();
        });
    }

    /// Store a change of the board or remove file copies.
    pub(super) fn queue_note_job(&mut self, job: NoteJob, cx: &mut Context<Self>) {
        let (origin, account, lost) = (self.stamp(), self.account.uin.clone(), LostJob::of(&job));
        let run = move |store: &mut MessageStore| Ok(note_jobs::run(job, store, &account, &accounts_dir()));
        self.on_store("gpui::note_job", run, cx, move |page, result, cx| {
            page.note_job_done(&origin, result.unwrap_or_else(|error| lost.into_done(error)), cx);
        });
    }

    fn note_job_done(&mut self, origin: &AccountStamp, done: NoteJobDone, cx: &mut Context<Self>) {
        let current = self.is_shown(origin);
        let account = self.account.uin.clone();
        let mut of_open_note = false;
        if let NoteJobDone::DeletedForever { draft, result } = &done {
            of_open_note = self.notes.data.open_deleted(&account, draft.note.id, result);
        }
        match self.notes.data.job_came(done, current) {
            Told::Nothing => {}
            Told::Failed(_) if of_open_note => {}
            Told::Done(text) => cx.emit(WorkspaceEvent::Told(text.to_owned())),
            Told::Failed(text) => cx.emit(WorkspaceEvent::Failed(text)),
            Told::Undoable { text, before, after_revision } => cx.emit(WorkspaceEvent::Offered {
                text: text.to_owned(),
                kind: ToastKind::Info,
                action: ToastAction::UndoNote { before, after_revision },
            }),
        }
        cx.notify();
    }

    /// Queue the write behind a card button, or say why there is none.
    pub(super) fn apply_card_step(&mut self, step: CardStep, cx: &mut Context<Self>) {
        match step {
            CardStep::Nothing => {}
            CardStep::Say(text) => cx.emit(WorkspaceEvent::Told(text.to_owned())),
            CardStep::Warn(text) => cx.emit(WorkspaceEvent::Warned(text.to_owned())),
            CardStep::Write(job) => {
                self.notes.data.reminders.invalidate();
                self.queue_note_job(job, cx);
            }
        }
        cx.notify();
    }

    /// "Hoàn tác" of a card action.
    pub fn undo_note(&mut self, before: PersonalNote, after_revision: i64, cx: &mut Context<Self>) {
        if before.account_id != self.account.uin || self.switching {
            return cx.emit(WorkspaceEvent::Warned("Không thể hoàn tác sau khi đổi tài khoản.".to_owned()));
        }
        let step = self.notes.data.undo(before, after_revision, now_ms());
        self.apply_card_step(step, cx);
    }

    /// Whether no write to the note is on its way, which the user is told.
    pub(super) fn note_is_free(&self, id: Option<i64>, cx: &mut Context<Self>) -> bool {
        let free = self.notes.data.board.is_free(id);
        if !free {
            cx.emit(WorkspaceEvent::Warned(BUSY.to_owned()));
        }
        free
    }

    /// Change the open note. What changed is stored a moment later.
    pub(super) fn change_note<R>(
        &mut self,
        change: impl FnOnce(&mut PersonalNote, &mut crate::app_core::model::note_editor::NoteEditor) -> R,
        cx: &mut Context<Self>,
    ) -> Option<R> {
        let clock = self.notes.clock(cx);
        let account = self.account.uin.clone();
        let editor = &mut self.notes.data.editor;
        let mut draft = editor.drafts.remove(&account)?;
        let before = draft.note.clone();
        let result = change(&mut draft.note, editor);
        if before.deleted_at_ms.is_some() && draft.note.deleted_at_ms.is_some() {
            draft.note.clone_from(&before);
        }
        if draft.note != before {
            draft.changed(clock);
        }
        editor.drafts.insert(account, draft);
        self.save_note_soon(cx);
        cx.notify();
        Some(result)
    }

    /// Store the draft when nothing was typed for a moment.
    pub(super) fn save_note_soon(&mut self, cx: &mut Context<Self>) {
        if !self.notes.data.editor.draft(&self.account.uin).is_some_and(|draft| draft.dirty && draft.error.is_none()) {
            return;
        }
        self.notes.autosave = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(Duration::from_millis(AUTOSAVE_DELAY_MS + 1)).await;
            let _ = view.update(cx, |view, cx| {
                let clock = view.notes.clock(cx);
                if view.notes.data.editor.draft(&view.account.uin).is_some_and(|draft| draft.due(clock)) {
                    view.store_note(cx);
                }
            });
        }));
    }

    /// Store the draft now, unless that is already happening.
    fn store_note(&mut self, cx: &mut Context<Self>) {
        if self.wiping {
            if self.forget_waiting() {
                cx.emit(WorkspaceEvent::Told(BEING_WIPED.to_owned()));
            }
            return self.save_note_soon(cx);
        }
        let Some(job) = self.notes.data.save_job(&self.account.uin) else { return };
        if self.notes.data.editor.draft(&self.account.uin).is_some_and(|draft| draft.dirty) {
            self.notes.data.reminders.invalidate();
        }
        let now = now_ms();
        let save = move |store: &mut MessageStore| {
            job.run(store, accounts_dir(), now);
            Ok(())
        };
        self.on_store("gpui::save_note", save, cx, |view, _, cx| view.note_stored(cx));
        cx.notify();
    }

    /// The open note could not be stored: what waited for it does not happen. Whether anything did.
    fn forget_waiting(&mut self) -> bool {
        let waited = !std::mem::take(&mut self.notes.waiting).is_empty();
        if let Some(import) = self.notes.data.import.as_mut().filter(|_| waited) {
            import.error = "Hãy lưu lại bản nháp đang mở trước khi thêm tin nhắn.".into();
        }
        waited
    }

    fn note_stored(&mut self, cx: &mut Context<Self>) {
        self.notes.data.settle_saves();
        let state = self.notes.data.save_state(&self.account.uin);
        if state != SaveState::Running && std::mem::take(&mut self.notes.discards) {
            return self.drop_note(cx);
        }
        match state {
            SaveState::Running => {}
            SaveState::Unsaved if self.notes.waiting.is_empty() => self.save_note_soon(cx),
            SaveState::Unsaved => self.store_note(cx),
            SaveState::Saved => {
                // Each may open and change another note, which the next has to wait for.
                while !self.notes.waiting.is_empty() {
                    if self.notes.data.save_state(&self.account.uin) != SaveState::Saved {
                        return self.store_note(cx);
                    }
                    let then = self.notes.waiting.remove(0);
                    then(self, cx);
                }
            }
            SaveState::Failed => {
                self.forget_waiting();
                if self.notes.data.draft_is_hidden(&self.account.uin) {
                    self.withhold_hidden_items(cx);
                    return cx.emit(WorkspaceEvent::Failed(HIDDEN_NOT_SAVED.to_owned()));
                }
                if !self.shows_note() && self.tasks.data.detail.editor.is_none() {
                    self.show_notes_page(cx);
                }
                cx.emit(WorkspaceEvent::Offered {
                    text: NOT_SAVED.to_owned(),
                    kind: ToastKind::Error,
                    action: ToastAction::SaveNote,
                });
            }
        }
        cx.notify();
    }

    /// Do `then` once the open note is stored. An edited message on its way into a note, or a save
    /// that fails, keeps the user where they are.
    pub fn after_saving_note(&mut self, then: Then, cx: &mut Context<Self>) {
        if self.notes.data.import_holds() {
            return self.show_notes_page(cx);
        }
        self.once_note_is_stored(then, cx);
    }

    /// The same for what takes the message on its way into a note itself.
    pub(super) fn once_note_is_stored(&mut self, then: Then, cx: &mut Context<Self>) {
        self.take_marked_text(cx);
        self.notes.waiting.push(then);
        if self.notes.data.save_state(&self.account.uin) == SaveState::Saved {
            self.note_stored(cx);
        } else {
            self.store_note(cx);
        }
    }

    /// Whether the open note, or a message on its way into one, has to be stored before the user
    /// goes elsewhere.
    pub fn note_waits(&self) -> bool {
        self.notes.data.save_state(&self.account.uin) != SaveState::Saved
            || self.notes.data.import.as_ref().is_some_and(|import| import.is_edited())
    }

    /// The same before the app ends, with files that are being copied and what other accounts left.
    pub fn notes_hold_app(&self) -> bool {
        self.note_waits()
            || !self.notes.data.unsaved_accounts().is_empty()
            || self.notes.data.holds_unseen()
            || self.notes.data.editor.picking.is_some()
            || self.stickies_wait()
    }

    /// The same as [`Self::after_saving_note`] before the app ends, when files that are being
    /// copied also have to be waited for.
    pub fn before_quitting(&mut self, then: Then, cx: &mut Context<Self>) {
        self.take_marked_text(cx);
        let then: Then = Box::new(move |view, cx| view.quit_after_stickies(then, cx));
        let stay = |text: &str, cx: &mut Context<Self>| cx.emit(WorkspaceEvent::Told(text.to_owned()));
        if self.notes.data.holds_unseen() {
            return stay(MESSAGE_FIRST, cx);
        }
        if self.notes.data.editor.picking.is_some() {
            return stay(FILES_FIRST, cx);
        }
        let left = store_drafts(&mut self.notes.data, Some(&self.account.uin));
        if left.is_empty() {
            return self.after_saving_note(then, cx);
        }
        let left = cx.background_spawn(async move { left.into_iter().for_each(|answer| _ = answer.recv()) });
        cx.spawn(async move |view, cx| {
            left.await;
            let _ = view.update(cx, |view, cx| {
                view.notes.data.settle_saves();
                let own = view.account.uin.clone();
                if view.notes.data.unsaved_accounts().iter().any(|account| *account != own) {
                    return cx.emit(WorkspaceEvent::Failed(OTHERS_UNSAVED.to_owned()));
                }
                view.after_saving_note(then, cx);
            });
        })
        .detach();
    }

    /// Store the draft and say so ("Thử lại", Ctrl+S).
    pub fn save_note_now(&mut self, tell: bool, cx: &mut Context<Self>) {
        let told = move |_: &mut Self, cx: &mut Context<Self>| {
            if tell {
                cx.emit(WorkspaceEvent::Told("Đã lưu ghi chú.".to_owned()));
            }
        };
        self.after_saving_note(Box::new(told), cx);
    }

    /// "Thử dọn tệp lại" in the editor: storing the note again also removes what it left behind.
    pub(super) fn clean_note_files(&mut self, cx: &mut Context<Self>) {
        self.store_note(cx);
    }

    /// "Bỏ thay đổi" was confirmed.
    pub(super) fn discard_note(&mut self, cx: &mut Context<Self>) {
        self.notes.data.editor.ask = None;
        if self.notes.data.save_state(&self.account.uin) == SaveState::Running {
            self.notes.discards = true;
        } else {
            self.drop_note(cx);
        }
    }

    fn drop_note(&mut self, cx: &mut Context<Self>) {
        let account = self.account.uin.clone();
        if let Some(job) = self.notes.data.discard_job(&account) {
            self.queue_note_job(job, cx);
        }
        self.notes.waiting.clear();
        self.hide_note(cx);
    }

    /// Give the notes to the next screen, with what is not stored yet.
    pub fn take_notes(&mut self, cx: &mut Context<Self>) -> Notes {
        self.take_marked_text(cx);
        self.leave_stickies(cx);
        self.forget_note_pictures(cx);
        if !self.wiping && self.notes.data.save_state(&self.account.uin) == SaveState::Unsaved {
            if let Some(job) = self.notes.data.save_job(&self.account.uin) {
                let (db, now) = (db_path_for_account(&self.account.uin), now_ms());
                crate::store_jobs::shared().submit(db, "gpui::save_note", move |store| {
                    job.run(store, accounts_dir(), now);
                    Ok(())
                });
            }
        }
        self.notes.waiting.clear();
        self.notes.data.leave_screen();
        self.follow_reminder(cx);
        std::mem::take(&mut self.notes.data)
    }

    /// Go on with the notes of the screen before this one.
    pub fn keep_notes(&mut self, notes: Notes, cx: &mut Context<Self>) {
        self.notes.data = notes;
        self.notes.data.settle_saves();
        let (account, clock) = (self.account.uin.clone(), self.notes.clock(cx));
        match self.notes.data.save_state(&account) {
            // The screen that asked for the save is gone. This runs after it, on the same store.
            SaveState::Running => self.on_store("gpui::await_note", |_| Ok(()), cx, |view, _, cx| view.note_stored(cx)),
            SaveState::Unsaved => {
                if let Some(draft) = self.notes.data.editor.drafts.get_mut(&account) {
                    draft.changed(clock);
                }
                self.save_note_soon(cx);
            }
            SaveState::Saved | SaveState::Failed => {}
        }
    }

    /// Do `then` with `note` as it is after what its card asked for was written: saving an older copy
    /// would fail.
    pub(super) fn once_card_is_stored(
        &mut self,
        note: PersonalNote,
        then: impl FnOnce(&mut Self, PersonalNote, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let (uin, id) = (self.account.uin.clone(), note.id);
        let read = move |store: &mut MessageStore| {
            let notes = PersonalNotes::new(&store.conn, &uin)?;
            id.map_or(Ok(None), |id| notes.load(id))
        };
        self.on_store("gpui::await_note", read, cx, |view, stored, cx| {
            then(view, stored.ok().flatten().unwrap_or(note), cx);
        });
    }

    /// Open `note` in the editor in place of the one open now, then do `then`.
    pub(super) fn edit_note(&mut self, note: PersonalNote, then: Option<Then>, cx: &mut Context<Self>) {
        let edit = |view: &mut Self, note: PersonalNote, cx: &mut Context<Self>| {
            let open = move |view: &mut Self, cx: &mut Context<Self>| {
                if view.sticky_goes_on(note.id) {
                    return view.edit_note(note, then, cx);
                }
                if !view.notes.data.board.is_free(note.id) {
                    return view.once_card_is_stored(note, move |view, note, cx| view.edit_note(note, then, cx), cx);
                }
                let note = view.newest_note(note);
                view.open_in_editor(note, cx);
                if let Some(then) = then {
                    then(view, cx);
                }
            };
            view.after_saving_note(Box::new(open), cx);
        };
        self.with_sticky_text(note, edit, cx);
    }

    /// Show `note` in the editor. The one open before is stored.
    pub(super) fn open_in_editor(&mut self, note: PersonalNote, cx: &mut Context<Self>) {
        let account = self.account.uin.clone();
        self.forget_note_pictures(cx);
        self.notes.data.show_account(&account);
        self.notes.data.edit(&account, note);
        if let Some(note) = self.open_draft().map(|draft| draft.note.clone()) {
            self.notes.data.editor.reminder_form(&note);
        }
        self.notes.label_wanted = None;
        self.notes.editor_scroll.set_offset(Default::default());
        self.task_in_front = false;
        self.notes.pane.update(cx, |pane, cx| {
            pane.state.minimized = false;
            cx.notify();
        });
        cx.notify();
    }

    /// An empty note on a paper that few of the notes on the board have.
    pub(super) fn fresh_note(&self, cx: &App) -> Option<PersonalNote> {
        let mut note = PersonalNote::new(&self.account.uin).ok()?;
        let used = self.notes.data.board.notes.iter().map(|note| note.color);
        note.color = NoteColor::for_new_note(used, now_ms().unsigned_abs() ^ self.notes.clock(cx));
        Some(note)
    }

    /// Start a note in the editor.
    pub(super) fn new_note(&mut self, kind: NewNote, cx: &mut Context<Self>) {
        let Some(mut note) = self.fresh_note(cx) else { return };
        if kind == NewNote::Checklist {
            note.checklist.push(ChecklistItem::default());
        }
        let start = move |view: &mut Self, cx: &mut Context<Self>| match kind {
            NewNote::Text => view.notes.data.editor.focus = Some(EditorFocus::Body),
            NewNote::Checklist => view.notes.data.editor.focus = Some(EditorFocus::Todo(0)),
            NewNote::WithImage => {
                view.pick_note_files(PickMode::Images, "Không thể mở hộp chọn ảnh. Hãy thử lại.", cx);
            }
        };
        self.edit_note(note, Some(Box::new(start)), cx);
    }

    /// Ctrl+Shift+N on any screen: a new note over it, without leaving it.
    pub fn quick_note(&mut self, cx: &mut Context<Self>) {
        if self.notes.data.import.is_some() || self.chooses_note_file() || self.switching {
            return;
        }
        let Some(note) = self.fresh_note(cx) else { return };
        let start =
            |view: &mut Self, _: &mut Context<Self>| view.notes.data.editor.focus = Some(EditorFocus::Body);
        self.edit_note(note, Some(Box::new(start)), cx);
        if self.notes.data.save_state(&self.account.uin) == SaveState::Failed {
            cx.emit(WorkspaceEvent::Told(FINISH_FIRST.to_owned()));
        }
    }

    /// Ctrl+N. Returns whether the page on screen answers it.
    pub fn new_on_page(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if self.page() != Page::Notes {
            return false;
        }
        let covered = self.notes.data.editor.open && is_sheet(view_size(window).0);
        if !covered && self.notes.data.import.is_none() && !self.chooses_note_file() {
            self.new_note(NewNote::Text, cx);
        }
        true
    }

    /// Ctrl+P, the same.
    pub fn find_on_page(&mut self, cx: &mut Context<Self>) -> bool {
        if self.page() != Page::Notes {
            return false;
        }
        if self.notes.data.import.is_none() {
            self.notes.data.board.search = Some(PageSearch::default());
            self.notes.fields.focus(Field::Pages);
            cx.notify();
        }
        true
    }

    /// Ctrl+S, the same for the open note, which may lie over any page.
    pub fn save_on_page(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let open = self.note_has_keys(window, cx);
        if open {
            self.save_note_now(false, cx);
        }
        open
    }

    /// Whether the page has its buttons where the notices of the app come up elsewhere.
    pub fn toasts_from_below(&self) -> bool {
        matches!(self.page(), Page::Notes | Page::Tasks)
    }

    /// Read the board again the next time it is drawn.
    pub(super) fn reload_notes(&mut self, cx: &mut Context<Self>) {
        self.notes.data.board.loaded = false;
        cx.notify();
    }

    /// A card, its toolbar or its keys ask for something.
    pub fn card_asked(&mut self, id: Option<i64>, action: CardAction, cx: &mut Context<Self>) {
        let Some(note) = self.notes.data.board.notes.iter().find(|note| note.id == id).cloned() else { return };
        match action {
            CardAction::Open => {
                if self.note_is_free(note.id, cx) {
                    self.edit_note(note, None, cx);
                }
            }
            CardAction::Move(step) => {
                let board = &mut self.notes.data.board;
                if !board.sortable() {
                    return;
                }
                let Some((job, place)) = note.id.and_then(|id| board.move_by_key(id, step, self.notes.columns)) else {
                    return;
                };
                self.queue_note_job(job, cx);
                cx.emit(WorkspaceEvent::Told(format!("Đã chuyển ghi chú tới vị trí {place}.")));
            }
            action => {
                let account = self.account.uin.clone();
                let step = self.notes.data.card_action(&account, action, note, now_ms());
                if action == CardAction::Delete {
                    self.notes.fields.focus_dialog();
                }
                self.apply_card_step(step, cx);
            }
        }
        cx.notify();
    }

    /// The pointer took the card of `id` along.
    pub(super) fn drag_note(&mut self, id: i64, cx: &mut Context<Self>) {
        self.notes.dragging = Some(id);
        cx.notify();
    }

    /// Card `dragged` was let go over card `target`.
    pub(super) fn place_note(&mut self, dragged: i64, target: i64, cx: &mut Context<Self>) {
        self.notes.dragging = None;
        if dragged != target {
            if let Some(job) = self.notes.data.board.drop_on(dragged, target) {
                self.queue_note_job(job, cx);
            }
        }
        cx.notify();
    }

    /// The text of the search, a label or a filter changed: start at the first card.
    pub(super) fn narrow_board(
        &mut self,
        change: impl FnOnce(&mut crate::app_core::model::note_board::Narrowing),
        cx: &mut Context<Self>,
    ) {
        let board = &mut self.notes.data.board;
        let before = board.narrow.clone();
        change(&mut board.narrow);
        if board.narrow != before {
            board.page = 0;
            self.notes.board_scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    fn show_note_view(&mut self, view: NoteView, cx: &mut Context<Self>) {
        self.narrow_board(|narrow| narrow.view = view, cx);
        self.reload_notes(cx);
    }

    /// The page beside the navigation: the tree of a full page, the board, and the pinned editor.
    pub(super) fn render_notes(
        &mut self,
        columns: Columns,
        pane: &mut PaneLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.follow_board(cx);
        let tree = self.notes.data.editor.full_page.then(|| self.note_tree(window, cx));
        let taken = columns.nav_width + pane.taken() + if tree.is_some() { super::notes_tree::WIDTH } else { 0.0 };
        let width = view_size(window).0 - taken - columns.gap - 2.0 * PAD.0;
        let board = self.note_board(width, window, cx);
        let pal = palette(cx);
        let asleep = self.notes.data.import.is_some() || self.switching;
        let board = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(through(&pal, pal.bg_app))
            .on_drop(cx.listener(|view, files: &gpui::ExternalPaths, _, cx| {
                view.add_note_files(files.paths().to_vec(), cx);
            }))
            .child(board.when(asleep, |board| board.opacity(0.5)))
            .when(asleep, |el| el.child(div().absolute().inset_0().occlude()));
        let contents = div().flex().flex_1().min_w_0().h_full().child(board).children(pane.take_column());
        let row = div().flex().flex_1().min_w_0().h_full().children(tree);
        row.child(sheet(contents, columns.gap, &pal, window)).into_any_element()
    }

    fn note_board(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let view = self.notes.data.board.narrow.view;
        let is_read = self.notes.read == Some(view);
        let header = self.board_header(width, cx);
        let narrowing = self.board_narrowing(view, cx);
        let labels = self.board_labels(cx);
        let notices = self.board_notices(cx);
        let capture = (view == NoteView::All).then(|| self.quick_capture(width, cx));
        let hint =
            view_hint(view).map(|hint| div().role_text(TextRole::Label).text_color(pal.text_secondary).child(hint));
        let count = if is_read { self.notes.data.board.cards().len() } else { 0 };
        let shown = self.notes.data.board.page_range(count);
        let pager = (count > PAGE_SIZE).then(|| {
            let step = cx.listener(|view: &mut Self, by: &isize, _, cx| {
                let page = &mut view.notes.data.board.page;
                *page = page.saturating_add_signed(*by);
                view.notes.board_scroll.set_offset(Default::default());
                cx.notify();
            });
            Pager::new("notes-pager", shown.clone(), count, move |by, window, cx| step(&by, window, cx))
        });
        let cards = self.board_cards(shown, is_read, width, window, cx);
        div()
            .flex()
            .flex_col()
            .size_full()
            .px(pt(PAD.0))
            .py(pt(PAD.1))
            .gap(pt(8.0))
            .children(header)
            .child(narrowing)
            .children(labels)
            .children(notices)
            .children(capture)
            .children(hint)
            .children(pager)
            .child(cards)
    }

    /// "Ghi chú 12 ghi chú", the new-note button and the choice between grid and list.
    fn board_header(&self, width: f32, cx: &mut Context<Self>) -> Vec<Div> {
        let pal = palette(cx);
        let board = &self.notes.data.board;
        let view = cx.entity();
        let start = cx.listener(|view, _, _, cx| view.new_note(NewNote::Text, cx));
        let hint = "Ghi nhanh một ghi chú (Ctrl+N, hoặc Ctrl+Shift+N ở mọi màn hình)";
        let new = SplitButton::new("note-new", "Ghi chú mới", hint, start, move |close, _, cx| {
            let act = |act: fn(&mut Self, &mut Context<Self>)| {
                let (view, close) = (view.clone(), close.clone());
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    close(window, cx);
                    view.update(cx, act);
                }
            };
            let row = |id: &'static str, glyph, text: &'static str| MenuItem::new(id, text).icon(glyph);
            let text = row("note-new-text", lucide::STICKY_NOTE, "Ghi chú").shortcut("Ctrl+N");
            let list = row("note-new-list", lucide::LIST_CHECKS, "Checklist");
            let image = row("note-new-image", lucide::IMAGE, "Ghi chú có ảnh");
            let again = row("notes-reload", lucide::REFRESH, "Tải lại danh sách");
            super::notes_editor::spaced(vec![
                text.on_click(act(|view, cx| view.new_note(NewNote::Text, cx))).into_any_element(),
                list.on_click(act(|view, cx| view.new_note(NewNote::Checklist, cx))).into_any_element(),
                image.on_click(act(|view, cx| view.new_note(NewNote::WithImage, cx))).into_any_element(),
                menu_divider(cx).into_any_element(),
                again.on_click(act(Self::reload_notes)).into_any_element(),
            ])
        });
        let layout = cx.listener(|view: &mut Self, list: &bool, _, cx| {
            view.notes.data.board.list = *list;
            cx.notify();
        });
        let layout = Segmented::new("notes-layout", board.list, [(false, "Lưới"), (true, "Danh sách")], {
            move |list, window, cx| layout(&list, window, cx)
        });
        let count = count_text(board.narrow.view, board.notes.len());
        let title = div().flex().flex_none().items_center().gap(pt(8.0));
        let title = title
            .child(div().role_text(TextRole::Heading).strong().text_color(pal.text_primary).child("Ghi chú"))
            .child(div().role_text(TextRole::Label).text_color(pal.text_muted).child(count));
        if width >= WIDE {
            let tools = div().flex().flex_none().items_center().gap(pt(8.0)).child(layout).child(new);
            let title = title.relative().top(pt(-TITLE_RISE));
            return vec![div().flex().flex_none().items_center().justify_between().child(title).child(tools)];
        }
        vec![title, div().flex().flex_none().flex_wrap().items_center().gap(pt(8.0)).child(new).child(layout)]
    }

    /// The view, the search and the filters.
    fn board_narrowing(&self, shown: NoteView, cx: &mut Context<Self>) -> Div {
        let pick = cx.listener(|view: &mut Self, to: &NoteView, _, cx| view.show_note_view(*to, cx));
        let views = Segmented::new("notes-view", shown, VIEWS, move |to, window, cx| pick(&to, window, cx));
        let (_, name) = search_texts(shown);
        let search = TextField::new(self.notes.fields.state(Field::Board), name).search();
        let labels = IconButton::new("notes-labels", lucide::TAG, "Quản lý phân loại")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(WorkspaceEvent::ManageLabels { create: false })));
        let search = div().flex_1().min_w(pt(160.0)).max_w(pt(360.0)).child(search);
        let filter = self.board_filter(cx);
        let row = div().flex().flex_none().flex_wrap().items_center().gap(pt(8.0));
        row.child(views).child(search).child(filter).child(labels)
    }

    fn board_filter(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.notes.data.board.narrow.filter.active_count();
        let label = if count > 0 { format!("Lọc · {count}") } else { "Lọc".to_owned() };
        let trigger = Chip::new("notes-filter", label, count > 0).trailing(lucide::CHEVRON_DOWN);
        let view = cx.entity();
        popover("notes-filter-menu", trigger, 200.0, move |_, window, cx| {
            let filter = view.read(cx).notes.data.board.narrow.filter.clone();
            let caption = div().role_text(TextRole::Caption).text_color(palette(cx).text_muted);
            let mut rows = vec![caption.child("Chỉ hiện ghi chú").into_any_element()];
            for flag in NoteFlag::ALL {
                let (on, view) = (filter.is_on(flag), view.clone());
                let toggle = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    view.update(cx, |view, cx| view.narrow_board(|narrow| narrow.filter.set(flag, !on), cx));
                };
                let id = SharedString::from(format!("notes-flag-{flag:?}"));
                let row = check_box(id, flag.label(), on, None, Rc::new(toggle), window, cx);
                rows.push(row.role_text(TextRole::Label).into_any_element());
            }
            if filter.active_count() > 0 {
                let view = view.clone();
                let clear = crate::gpui_ui::components::button::TextButton::new("notes-unfilter", None, "Bỏ lọc")
                    .on_click(move |_, _, cx| {
                        view.update(cx, |view, cx| view.narrow_board(|narrow| narrow.filter.clear(), cx));
                    });
                rows.push(menu_divider(cx).into_any_element());
                rows.push(div().flex().child(clear).into_any_element());
            }
            super::notes_editor::spaced(rows)
        })
    }

    fn board_labels(&self, cx: &mut Context<Self>) -> Option<Div> {
        let catalog = self.label_catalog();
        if catalog.is_empty() {
            return None;
        }
        let picked = &self.notes.data.board.narrow.labels;
        let all = cx.listener(|view, _, _, cx| view.narrow_board(|narrow| narrow.labels.clear(), cx));
        let all = Chip::new("notes-label-all", "Mọi nhãn", picked.is_empty()).on_click(all);
        let chips = catalog.iter().map(|label| {
            let id = label.id;
            let toggle = cx.listener(move |view, _, _, cx| view.narrow_board(|narrow| narrow.toggle_label(id), cx));
            Chip::new(("notes-label", id as u64), label.name.clone(), picked.contains(&id))
                .dot(solid(label.color))
                .hint(format!("Lọc theo nhãn {}", label.name))
                .on_click(toggle)
        });
        let chips: Vec<_> = chips.collect();
        Some(div().flex().flex_none().flex_wrap().gap(pt(6.0)).child(all).children(chips))
    }

    fn board_notices(&self, cx: &mut Context<Self>) -> Vec<Notice> {
        let data = &self.notes.data;
        let mut notices = Vec::new();
        if !data.board.error.is_empty() {
            notices.push(Notice::new("notes-error", Tone::Danger, data.board.error.clone()));
        }
        if !data.cleanup.is_empty() {
            let again = cx.listener(|view, _, _, cx| {
                for draft in std::mem::take(&mut view.notes.data.cleanup) {
                    view.queue_note_job(NoteJob::Cleanup { draft: Box::new(draft), closed_chooser: false }, cx);
                }
            });
            let text = "Còn bản sao tệp chưa dọn được. Nội dung đã lưu vẫn được giữ.";
            let again = Button::secondary("notes-clean", "Thử dọn tệp lại").on_click(again);
            notices.push(Notice::new("notes-leftovers", Tone::Warning, text).action(again));
        }
        if !data.editor.open && data.editor.draft(&self.account.uin).is_some_and(|draft| draft.dirty) {
            let resume = cx.listener(|view, _, _, cx| {
                view.notes.data.editor.open = true;
                view.notes.data.editor.focus = Some(EditorFocus::Title);
                cx.notify();
            });
            let resume = Button::secondary("notes-resume", "Tiếp tục bản nháp chưa lưu").on_click(resume);
            let text = "Bạn có một bản nháp chưa lưu.";
            notices.push(Notice::new("notes-draft", Tone::Info, text).action(resume));
        }
        notices
    }

    /// "Ghi nhanh một ý…" above the cards.
    fn quick_capture(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let start = |kind| cx.listener(move |view: &mut Self, _: &ClickEvent, _, cx| view.new_note(kind, cx));
        let list = IconButton::new("capture-list", lucide::LIST_CHECKS, "Ghi chú dạng checklist");
        let image = IconButton::new("capture-image", lucide::IMAGE, "Ghi chú có ảnh");
        let line = QuickLine { on_click: Rc::new(start(NewNote::Text)) };
        let bar = div()
            .flex()
            .items_center()
            .gap(pt(8.0))
            .w(pt(width.min(CAPTURE_WIDTH) + CAPTURE_OUT))
            .px(pt(13.0))
            .py(pt(3.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .child(line)
            .child(list.on_click(start(NewNote::Checklist)))
            .child(image.on_click(start(NewNote::WithImage)));
        div().flex().flex_none().justify_center().child(bar)
    }

    fn board_cards(
        &mut self,
        shown: std::ops::Range<usize>,
        is_read: bool,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let board = &self.notes.data.board;
        let (view, sortable) = (board.narrow.view, board.sortable());
        let overflows = self.notes.board_scroll.max_offset().y > gpui::px(0.0);
        let bar_room = if overflows { BAR_ROOM } else { 0.0 };
        let (area, count) = columns(width - bar_room, board.list);
        self.notes.columns = count;
        let cards: Vec<PersonalNote> = if is_read {
            self.notes.data.board.cards().get(shown).unwrap_or_default().iter().map(|note| (*note).clone()).collect()
        } else {
            Vec::new()
        };
        let pinned_any = view == NoteView::All && cards.iter().any(|note| note.pinned);
        let mut rows: Vec<AnyElement> = Vec::new();
        if cards.is_empty() && is_read {
            let (title, hint) = empty_texts(view);
            rows.push(empty_state(lucide::STICKY_NOTE, title, hint, cx).into_any_element());
        }
        for (pinned, heading) in [(true, "Đã ghim"), (false, "Ghi chú khác")] {
            let group: Vec<_> = cards.iter().filter(|note| !pinned_any || note.pinned == pinned).collect();
            if group.is_empty() || (pinned && !pinned_any) {
                continue;
            }
            if pinned_any {
                rows.push(section_header(heading, Some(group.len()), false, cx).into_any_element());
            }
            let mut stacks = Vec::new();
            for column in 0..count {
                let stack = div().flex().flex_col().flex_1().min_w_0().gap(pt(CARD_GAP));
                let notes = group.iter().skip(column).step_by(count);
                let notes: Vec<_> = notes.map(|note| self.note_card(note, sortable, window, cx)).collect();
                stacks.push(stack.children(notes));
            }
            let stacks =
                div().flex().items_start().w_full().max_w(pt(area)).gap(pt(CARD_GAP)).mb(pt(8.0)).children(stacks);
            rows.push(stacks.into_any_element());
        }
        let list = div()
            .id("notes-cards")
            .flex()
            .flex_col()
            .size_full()
            .gap(pt(8.0))
            .pr(pt(bar_room))
            .overflow_y_scroll()
            .track_scroll(&self.notes.board_scroll)
            .children(rows);
        let bar = overflows.then(|| scrolling::bar(&self.notes.board_scroll, window, cx));
        div().relative().flex_1().min_h_0().child(list).children(bar)
    }

    /// Notes and tasks of hidden conversations leave the screen until the PIN is entered. An open
    /// note is stored first; what cannot be stored stays in memory.
    pub(super) fn withhold_hidden_items(&mut self, cx: &mut Context<Self>) {
        let hidden = self.locked_threads(cx);
        let changed = *self.notes.data.hidden_threads() != hidden;
        if changed {
            self.take_marked_text(cx);
            self.take_marked_tasks(cx);
        }
        if self.tasks.data.set_hidden(&hidden) {
            self.drop_task_pictures();
            self.close_task_menus(cx);
            self.tasks.chooser = None;
        }
        if self.notes.data.set_hidden(&self.account.uin, &hidden) {
            self.notes.chooser = None;
            self.stop_note_media();
            if self.open_draft().is_some_and(|draft| draft.error.is_none()) {
                self.once_note_is_stored(Box::new(Self::hide_note), cx);
            }
            self.notes.data.editor.open = false;
        }
        if changed {
            self.follow_stickies(cx);
            cx.notify();
        }
    }

    /// The app is being locked: store what was typed, and stop what is on its way.
    pub(super) fn lock_notes(&mut self, cx: &mut Context<Self>) {
        self.take_marked_text(cx);
        self.interrupt_history("Đã dừng đọc lịch sử khi khóa ứng dụng. Hãy mở khóa rồi thử lại.", cx);
        self.stop_note_media();
        self.notes.seat.locked = true;
        self.notes.data.reminders.suspend(true);
        self.follow_reminder(cx);
        self.follow_stickies(cx);
        if self.notes.data.save_state(&self.account.uin) == SaveState::Unsaved {
            self.store_note(cx);
        }
    }

    /// Whether the app is locked, and shows neither reminders nor notes on the desktop.
    pub fn set_notes_locked(&mut self, locked: bool, cx: &mut Context<Self>) {
        self.notes.seat.locked = locked;
        self.follow_stickies(cx);
    }

    /// The window of the open note, with everything the fields need for this frame.
    pub(super) fn draw_note(&mut self, columns: Columns, window: &mut Window, cx: &mut Context<Self>) -> PaneLayer {
        self.recover_note_import(cx);
        self.follow_note_chooser(window, cx);
        self.follow_note_fields(window, cx);
        self.follow_reminder(cx);
        self.note_pane(columns, window, cx)
    }

    /// What of the notes lies over the page on screen.
    pub(super) fn note_layers(
        &mut self,
        mut note: PaneLayer,
        task: PaneLayer,
        columns: Columns,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut layers = self.floating_panes(note.take_layer(), task, window, cx);
        layers.extend(self.note_headings(columns, window, cx).map(IntoElement::into_any_element));
        let over = [
            self.page_search(window, cx),
            self.note_import(window, cx),
            self.notes.chooser.as_ref().map(|chooser| over_all(chooser.view.clone())),
            self.note_question(cx),
        ];
        layers.extend(over.into_iter().flatten().map(IntoElement::into_any_element));
        layers
    }

    /// Show the page of the notes over whatever is on screen.
    pub(super) fn show_notes_page(&mut self, cx: &mut Context<Self>) {
        self.leave_tasks(cx);
        self.go_to_page(Page::Notes, cx);
        self.reload_notes(cx);
    }
}

/// The part of the quick-capture bar that starts a note.
#[derive(IntoElement)]
struct QuickLine {
    on_click: crate::gpui_ui::components::press::ClickHandler,
}

impl gpui::RenderOnce for QuickLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let line = Press::new("capture-text", "Ghi nhanh một ghi chú mới").on_click(Some(self.on_click));
        let line = line.render(window, cx).flex_1().min_w(pt(80.0)).h(pt(32.0)).cursor_text();
        line.role_text(TextRole::Body).text_color(palette(cx).text_muted).child("Ghi nhanh một ý…")
    }
}

/// The question in the trash before a note is deleted for good.
pub(super) fn delete_words(note: &PersonalNote) -> (&'static str, String, &'static str, &'static str) {
    ("Xóa vĩnh viễn ghi chú này?", note_board::delete_question(note), "Xóa vĩnh viễn", "Hủy")
}
