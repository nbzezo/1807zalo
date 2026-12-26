//! The text fields of the notes page and the texts of the model they show.

use gpui::{AppContext, Context, Entity, Subscription, Window};
use gpui_component::input::{InputEvent, InputState, TextareaState};

use super::workspace::Workspace;
use crate::app_core::model::note_editor::EditorFocus;
use crate::personal_notes::PersonalNote;
use crate::ui_core::note_board::search_texts;
use crate::ui_core::note_editor::REMINDER_EXAMPLES;

const IMPORT_LINES: (usize, usize) = (4, 10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    /// Search of the board.
    Board,
    /// Title of the open note.
    Title,
    /// "+ Thêm nhãn" of the open note.
    Label,
    /// When the open note reminds.
    Reminder,
    /// "Tìm trong mọi trang".
    Pages,
    /// Search among the notes a message can go into.
    Targets,
    /// Conversations that have files.
    Threads,
    /// Names of files.
    Files,
}

const FIELDS: [Field; 8] = [
    Field::Board,
    Field::Title,
    Field::Label,
    Field::Reminder,
    Field::Pages,
    Field::Targets,
    Field::Threads,
    Field::Files,
];

impl Field {
    fn hint(self) -> &'static str {
        match self {
            Self::Board => search_texts(crate::personal_notes::NoteView::All).0,
            Self::Title => "Tiêu đề",
            Self::Label => "+ Thêm nhãn",
            Self::Reminder => REMINDER_EXAMPLES,
            Self::Pages => "Tìm trong mọi trang…",
            Self::Targets => "Tìm tiêu đề hoặc nội dung",
            Self::Threads => "Tìm hội thoại",
            Self::Files => "Tìm tên tệp",
        }
    }
}

/// Where the keys go when the page is drawn next.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Aim {
    Field(Field),
    ImportText,
    Editor,
    Dialog,
}

pub(super) struct NoteFields {
    states: [Entity<InputState>; FIELDS.len()],
    /// Text that each field and the model agreed on last. The text of a field is not compared
    /// itself: what an input method is still composing would be lost.
    shown: [String; FIELDS.len()],
    pub import: Entity<TextareaState>,
    import_shown: String,
    board_hint: &'static str,
    aim: Option<Aim>,
    _subscriptions: Vec<Subscription>,
}

impl NoteFields {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let states = FIELDS.map(|field| cx.new(|cx| InputState::new(window, cx).placeholder(field.hint())));
        let import = cx.new(|cx| {
            TextareaState::new(window, cx).auto_grow(IMPORT_LINES.0, IMPORT_LINES.1).placeholder("Nội dung thêm vào")
        });
        let mut subscriptions: Vec<_> = FIELDS
            .into_iter()
            .zip(&states)
            .map(|(field, state)| {
                cx.subscribe(state, move |view, state, event, cx| match event {
                    InputEvent::Change => {
                        let text = state.read(cx).value().to_string();
                        view.note_typed(field, text, cx);
                    }
                    InputEvent::PressEnter { .. } => view.note_entered(field, cx),
                    InputEvent::Focus | InputEvent::Blur => {}
                })
            })
            .collect();
        subscriptions.push(cx.subscribe(&import, |view, state, event, cx| {
            if matches!(event, InputEvent::Change) {
                let text = state.read(cx).value().to_string();
                if let Some(pending) = view.notes.data.import.as_mut() {
                    pending.import.text.clone_from(&text);
                }
                view.notes.fields.import_shown = text;
                cx.notify();
            }
        }));
        Self {
            states,
            shown: Default::default(),
            import,
            import_shown: String::new(),
            board_hint: Field::Board.hint(),
            aim: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn state(&self, field: Field) -> &Entity<InputState> {
        &self.states[field as usize]
    }

    /// Give the keys to `field` when the page is drawn next.
    pub fn focus(&mut self, field: Field) {
        self.aim = Some(Aim::Field(field));
    }

    pub fn focus_import(&mut self) {
        self.aim = Some(Aim::ImportText);
    }

    pub fn focus_editor(&mut self) {
        self.aim = Some(Aim::Editor);
    }

    pub fn focus_dialog(&mut self) {
        self.aim = Some(Aim::Dialog);
    }
}

impl Workspace {
    /// A text field of the notes page, for tests.
    pub fn note_field(&self, name: &str) -> Option<&Entity<InputState>> {
        let field = FIELDS.into_iter().find(|field| format!("{field:?}") == name)?;
        Some(self.notes.fields.state(field))
    }

    /// What the model has for `field`.
    fn note_text(&self, field: Field) -> &str {
        let data = &self.notes.data;
        let draft = data.editor.draft(&self.account.uin);
        let chooser = data.chooser.as_ref();
        match field {
            Field::Board => &data.board.narrow.query,
            Field::Title => draft.map_or("", |draft| draft.note.title.as_str()),
            Field::Label => &data.editor.new_label,
            Field::Reminder => data.editor.reminder_text().unwrap_or_default(),
            Field::Pages => data.board.search.as_ref().map_or("", |search| search.query.as_str()),
            Field::Targets => data.import.as_ref().map_or("", |import| import.query.as_str()),
            Field::Threads => chooser.map_or("", |chooser| chooser.thread_query.as_str()),
            Field::Files => chooser.map_or("", |chooser| chooser.file_query.as_str()),
        }
    }

    /// Take the word an input method is still putting together in the title or the imported text.
    pub(super) fn take_marked_fields(&mut self, cx: &mut Context<Self>) {
        let title = self.notes.fields.state(Field::Title).read(cx);
        let title = title.is_composing().then(|| title.value().to_string());
        if let Some(title) = title.filter(|_| self.shows_note()) {
            self.note_typed(Field::Title, title, cx);
        }
        let text = self.notes.fields.import.read(cx);
        let text = text.is_composing().then(|| text.value().to_string());
        if let Some((import, text)) = self.notes.data.import.as_mut().zip(text) {
            import.import.text.clone_from(&text);
            self.notes.fields.import_shown = text;
        }
    }

    fn note_typed(&mut self, field: Field, text: String, cx: &mut Context<Self>) {
        self.notes.fields.shown[field as usize].clone_from(&text);
        if self.note_text(field) == text {
            return;
        }
        match field {
            Field::Board => self.narrow_board(|narrow| narrow.query = text, cx),
            Field::Title => {
                self.change_note(|note: &mut PersonalNote, _| note.title = text, cx);
            }
            Field::Label => self.notes.data.editor.new_label = text,
            Field::Reminder => {
                self.change_note(
                    |note, editor| {
                        let form = editor.reminder_form(note);
                        form.input = text;
                        form.error.clear();
                    },
                    cx,
                );
            }
            Field::Pages => {
                if let Some(search) = self.notes.data.board.search.as_mut() {
                    search.query = text;
                    search.pick = 0;
                }
            }
            Field::Targets => {
                if let Some(import) = self.notes.data.import.as_mut() {
                    import.query = text;
                }
            }
            Field::Threads => {
                if let Some(chooser) = self.notes.data.chooser.as_mut() {
                    chooser.thread_query = text;
                    chooser.page = 0;
                }
            }
            Field::Files => self.file_name_typed(text, cx),
        }
        cx.notify();
    }

    fn note_entered(&mut self, field: Field, cx: &mut Context<Self>) {
        match field {
            Field::Label => self.create_note_label(cx),
            Field::Reminder => {
                self.apply_note_reminder(cx);
            }
            Field::Pages => self.open_found_page(None, cx),
            Field::Files => {
                let job = self.notes.data.chooser.as_ref().and_then(|chooser| chooser.search_files());
                self.read_note_history(job, cx);
            }
            Field::Board | Field::Title | Field::Targets | Field::Threads => {}
        }
    }

    /// Put into the fields what the model has, and the keys where they are wanted.
    pub(super) fn follow_note_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for field in FIELDS {
            let text = self.note_text(field);
            if self.notes.fields.shown[field as usize] != text {
                let text = text.to_owned();
                self.notes.fields.shown[field as usize].clone_from(&text);
                self.notes.fields.state(field).clone().update(cx, |state, cx| state.set_value(text, window, cx));
            }
        }
        let imported = self.notes.data.import.as_ref().map_or("", |pending| pending.import.text.as_str());
        if self.notes.fields.import_shown != imported {
            let (text, end) = (imported.to_owned(), imported.len());
            self.notes.fields.import_shown.clone_from(&text);
            self.notes.fields.import.update(cx, |state, cx| {
                state.set_value(text, window, cx);
                state.set_selected_range(end..end, cx);
            });
        }
        let hint = search_texts(self.notes.data.board.narrow.view).0;
        if std::mem::replace(&mut self.notes.fields.board_hint, hint) != hint {
            let search = self.notes.fields.state(Field::Board).clone();
            search.update(cx, |state, cx| state.set_placeholder(hint, window, cx));
        }
        self.aim_note_keys(window, cx);
    }

    fn aim_note_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.notes.data.editor.open && self.notes.data.editor.focus == Some(EditorFocus::Title) {
            self.notes.data.editor.focus = None;
            if self.open_draft().is_some_and(|draft| draft.note.deleted_at_ms.is_none()) {
                self.notes.fields.focus(Field::Title);
            } else {
                self.notes.fields.focus_editor();
            }
        }
        if let Some(import) = self.notes.data.import.as_mut().filter(|import| import.focus) {
            import.focus = false;
            self.notes.fields.focus_import();
        }
        if let Some(chooser) = self.notes.data.chooser.as_mut().filter(|chooser| chooser.focus) {
            chooser.focus = false;
            let field = if chooser.thread.is_none() { Field::Threads } else { Field::Files };
            self.notes.fields.focus(field);
        }
        let Some(aim) = self.notes.fields.aim.take() else { return };
        let fields = &self.notes.fields;
        let (editor, dialog) = (self.notes.editor_focus.clone(), self.notes.dialog_focus.clone());
        let (field, import) = match aim {
            Aim::Field(field) => (Some(fields.state(field).clone()), None),
            Aim::ImportText => (None, Some(fields.import.clone())),
            Aim::Editor | Aim::Dialog => (None, None),
        };
        window.defer(cx, move |window, cx| match aim {
            Aim::Editor => editor.focus(window, cx),
            Aim::Dialog => dialog.focus(window, cx),
            Aim::Field(_) | Aim::ImportText => {
                if let Some(field) = field {
                    field.update(cx, |field, cx| field.focus(window, cx));
                }
                if let Some(import) = import {
                    import.update(cx, |import, cx| import.focus(window, cx));
                }
            }
        });
    }
}
