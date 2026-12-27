//! "Thêm vào ghi chú": a message on its way into a new note or one that is there already.

use gpui::{
    div, ClickEvent, Context, Div, Focusable, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::Textarea;
use gpui_component::FocusTrapElement;

use super::notes_editor::over_all;
use super::notes_fields::Field;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::model::notes::{read_import_targets, Leave, NoteImport, IMPORT_ROWS};
use crate::chat::ChatMessage;
use crate::gpui_ui::components::button::{Button, IconButton};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::menu::{menu_divider, MenuItem};
use crate::gpui_ui::components::notice::{section_header, Notice, Tone};
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{written, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, view_size};
use crate::note_message::MessageImport;
use crate::personal_notes::PersonalNote;
use crate::store::MessageStore;
use crate::ui_core::lucide;
use crate::ui_core::message_kind::is_zalo_file_or_video_message;
use crate::ui_core::navigation::Page;
use crate::ui_core::note_board::{preview, title_or_untitled};
use crate::ui_core::type_scale::TextRole;

const WIDTH: f32 = 520.0;
const LIST_HEIGHT: f32 = 260.0;
const TEXT_HEIGHT: f32 = 75.0;

impl Workspace {
    fn note_import_of(&self, message: &ChatMessage) -> anyhow::Result<MessageImport> {
        use crate::message_model::MessageKind;
        let is_file =
            is_zalo_file_or_video_message(message) || matches!(message.kind, MessageKind::Photo | MessageKind::Voice);
        let thread = self.data.selected().map_or("", |thread| thread.id.as_str());
        MessageImport::new(&self.account.uin, thread, message, is_file)
    }

    /// "Thêm vào ghi chú" of a message.
    pub(super) fn add_message_to_note(&mut self, message: &ChatMessage, cx: &mut Context<Self>) {
        if self.is_switching(cx) {
            return;
        }
        match self.note_import_of(message) {
            Ok(import) => {
                let text = import.text.clone();
                let open = move |view: &mut Self, cx: &mut Context<Self>| view.open_note_import(import, text, cx);
                self.after_saving_note(Box::new(open), cx);
            }
            Err(error) => cx.emit(WorkspaceEvent::Told(error.to_string())),
        }
    }

    /// "Trích vào ghi chú đang mở" of a message.
    pub(super) fn quote_message(&mut self, message: &ChatMessage, cx: &mut Context<Self>) {
        let clock = self.notes.clock(cx);
        let told = match self.note_import_of(message) {
            Ok(import) => self.notes.data.editor.quote(import, clock),
            Err(error) => error.to_string(),
        };
        self.save_note_soon(cx);
        cx.emit(WorkspaceEvent::Told(told));
        cx.notify();
    }

    /// Whether a message can be quoted into a note.
    pub(super) fn note_is_open(&self) -> bool {
        self.notes.data.editor.shows_note_of(&self.account.uin)
    }

    /// Ask which note the message goes into, once the notes to choose from are read.
    fn open_note_import(&mut self, import: MessageImport, initial_text: String, cx: &mut Context<Self>) {
        let account = self.account.uin.clone();
        let read = move |store: &mut MessageStore| read_import_targets(store, &account);
        self.on_store("gpui::note_targets", read, cx, move |view, targets, cx| {
            if view.switching || import.account != view.account.uin || view.notes.data.import.is_some() {
                return view.notes.data.import_recovery.retain(import, initial_text);
            }
            let (account, before) = (view.account.uin.clone(), view.page());
            view.notes.data.show_account(&account);
            view.notes.data.begin_import(import, initial_text, targets.map_err(anyhow::Error::msg), before);
            view.show_notes_page(cx);
        });
    }

    /// Ask again about a message that was edited before the account changed.
    pub(super) fn recover_note_import(&mut self, cx: &mut Context<Self>) {
        if self.switching || self.notes.data.import.is_some() || !self.loaded {
            return;
        }
        if let Some((import, initial_text)) =
            self.notes.data.recovered_import(&self.account.uin, self.page() == Page::Notes)
        {
            self.open_note_import(import, initial_text, cx);
        }
    }

    fn leave_note_import(&mut self, how: Leave, cx: &mut Context<Self>) {
        if let Some(mut pending) = self.notes.data.import.take() {
            if pending.leave(how) {
                self.notes.data.end_import(&pending);
                self.go_to_page(pending.previous_page, cx);
            } else {
                self.notes.data.import = Some(pending);
            }
        }
        cx.notify();
    }

    /// The user goes to another page: a message nobody edited is not asked about again.
    pub(super) fn drop_note_import(&mut self) {
        if let Some(pending) = self.notes.data.import.take() {
            self.notes.data.end_import(&pending);
        }
    }

    /// Escape: first back from the question about the edited text.
    pub(super) fn escape_note_import(&mut self, cx: &mut Context<Self>) {
        match self.notes.data.import.as_mut().filter(|import| import.asks_discard) {
            Some(import) => {
                import.asks_discard = false;
                cx.notify();
            }
            None => self.leave_note_import(Leave::Close, cx),
        }
    }

    /// Put the message into `note`, a new one or one of the list, and open it.
    ///
    /// The dialog keeps the text until the note open before is stored.
    fn import_into(&mut self, note: PersonalNote, cx: &mut Context<Self>) {
        let Some(nonce) = self.notes.data.import.as_ref().map(|import| import.nonce) else { return };
        let put = move |view: &mut Self, note, cx: &mut Context<Self>| {
            if view.notes.data.import.as_ref().is_some_and(|import| import.nonce == nonce) {
                view.put_import(note, cx);
            }
        };
        let put = move |view: &mut Self, cx: &mut Context<Self>| view.with_sticky_text(note, put, cx);
        self.once_note_is_stored(Box::new(put), cx);
    }

    fn put_import(&mut self, note: PersonalNote, cx: &mut Context<Self>) {
        if !self.notes.data.board.is_free(note.id) {
            return self.once_card_is_stored(note, Self::put_import, cx);
        }
        let note = self.newest_note(note);
        let Some(mut pending) = self.notes.data.import.take() else { return };
        // The open note may have been stored since the list was read.
        let open = self.open_draft().filter(|draft| note.id.is_some() && draft.note.id == note.id);
        let mut note = open.map_or(note, |draft| draft.note.clone());
        match pending.import.apply(&mut note) {
            Ok(()) => {
                self.open_in_editor(note, cx);
                let (account, clock) = (self.account.uin.clone(), self.notes.clock(cx));
                if let Some(draft) = self.notes.data.editor.drafts.get_mut(&account) {
                    draft.changed(clock);
                }
                self.save_note_soon(cx);
            }
            Err(error) => {
                pending.error = error.to_string();
                self.notes.data.import = Some(pending);
            }
        }
        cx.notify();
    }

    /// The dialog, over the page of notes.
    pub(super) fn note_import(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let pending = self.notes.data.import.as_ref().filter(|_| self.page() == Page::Notes)?;
        let pal = palette(cx);
        let (screen_w, screen_h) = view_size(window);
        let leave = |how| cx.listener(move |view: &mut Self, _: &ClickEvent, _, cx| view.leave_note_import(how, cx));
        let title = div().flex_1().role_text(TextRole::Title).strong().child("Thêm vào ghi chú");
        let cross = IconButton::new("import-close", lucide::X, "Đóng (Esc)").on_click(leave(Leave::Close));
        let header = div().flex().flex_none().items_start().h(pt(30.0)).gap(pt(8.0)).child(title).child(cross);
        let source = div().role_text(TextRole::Label).text_color(pal.text_secondary);
        let source = source.child(written(format!("Nguồn: {}", pending.import.source.display_name)));
        let about = "Sửa nội dung trước khi chọn ghi chú. Chưa lưu cho đến khi bạn chọn.";
        let about = div().role_text(TextRole::Caption).text_color(pal.text_muted).child(about);
        let text = Textarea::new(&self.notes.fields.import).appearance(false).aria_label("Nội dung thêm vào ghi chú");
        let text = Styled::h(text, pt(TEXT_HEIGHT - 2.0)).p(pt(0.0));
        let typing = self.notes.fields.import.focus_handle(cx).is_focused(window);
        let text = div()
            .flex_none()
            .w_full()
            .h(pt(TEXT_HEIGHT))
            .bg(pal.bg_input)
            .border(pt(if typing { 1.4 } else { 1.0 }))
            .border_color(if typing { pal.primary } else { pal.border })
            .rounded(pt(8.0))
            .role_text(TextRole::Body)
            .child(text);
        let error =
            (!pending.error.is_empty()).then(|| Notice::new("import-error", Tone::Danger, pending.error.clone()));
        let row = || div().flex().flex_none().items_center().justify_end().gap(pt(8.0)).h(pt(30.0));
        let mut choices = Vec::new();
        if pending.asks_discard {
            let stay = cx.listener(|view, _: &ClickEvent, _, cx| {
                if let Some(import) = view.notes.data.import.as_mut() {
                    import.asks_discard = false;
                }
                cx.notify();
            });
            let question = "Bỏ phần nội dung vừa sửa chưa được thêm vào ghi chú?";
            choices.push(div().role_text(TextRole::Body).child(question));
            choices.push(
                row()
                    .child(Button::secondary("import-stay", "Tiếp tục chỉnh sửa").on_click(stay))
                    .child(Button::danger("import-drop", "Bỏ thay đổi").on_click(leave(Leave::Discard))),
            );
        } else {
            let new = cx.listener(|view, _: &ClickEvent, _, cx| match PersonalNote::new(&view.account.uin) {
                Ok(note) => view.import_into(note, cx),
                Err(error) => {
                    if let Some(import) = view.notes.data.import.as_mut() {
                        import.error = error.to_string();
                    }
                    cx.notify();
                }
            });
            choices.push(
                row()
                    .child(Button::secondary("import-cancel", "Hủy").on_click(leave(Leave::Close)))
                    .child(Button::primary("import-new", "Tạo ghi chú mới").on_click(new)),
            );
        }
        let card = div()
            .id("note-import")
            .role(gpui::accesskit::Role::Dialog)
            .aria_label("Thêm vào ghi chú")
            .flex()
            .flex_col()
            .w(pt(WIDTH.min((screen_w - 32.0).max(120.0))))
            .max_h(pt((screen_h - 64.0).max(120.0)))
            .p(pt(15.0))
            .gap(pt(8.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .shadow(popup_shadow(&pal, window))
            .text_color(pal.text_primary)
            .occlude()
            .child(header)
            .child(source)
            .child(about)
            .child(text)
            .children(error)
            .children(choices)
            .child(menu_divider(cx).px(pt(0.0)).my(pt(2.5)).h(pt(1.0)))
            .children(self.import_targets(pending, window, cx));
        let focus = &self.notes.dialog_focus;
        let layer = div().absolute().inset_0().flex().items_center().justify_center().track_focus(focus);
        Some(over_all(layer.child(card).focus_trap("import-focus", focus)))
    }

    /// The notes the message can go into.
    fn import_targets(&self, pending: &NoteImport, window: &Window, cx: &mut Context<Self>) -> Vec<Div> {
        let matches = pending.matches();
        let found = matches.len();
        let rows = matches.into_iter().take(IMPORT_ROWS).map(|note| {
            let title = preview(&title_or_untitled(note), 100);
            let title = if note.archived { format!("{title} (Lưu trữ)") } else { title };
            let glyph = if note.archived { lucide::ARCHIVE } else { lucide::STICKY_NOTE };
            let id = note.id;
            let row = MenuItem::new(("import-into", id.unwrap_or_default() as u64), title).icon(glyph);
            row.on_click(cx.listener(move |view, _, _, cx| {
                let import = view.notes.data.import.as_ref();
                let note = import.and_then(|import| import.target(id)).cloned();
                if let Some(note) = note {
                    view.import_into(note, cx);
                }
            }))
            .into_any_element()
        });
        let rows: Vec<_> = rows.collect();
        let search = TextField::new(self.notes.fields.state(Field::Targets), "Tìm ghi chú để thêm tin nhắn").search();
        let mut parts = vec![
            section_header("Hoặc thêm vào ghi chú có sẵn", Some(found), false, cx),
            div().flex_none().child(search),
        ];
        if found > IMPORT_ROWS {
            let text = format!("Chỉ hiện {IMPORT_ROWS} kết quả đầu, hãy thu hẹp tìm kiếm.");
            parts.push(div().role_text(TextRole::Caption).text_color(palette(cx).text_muted).child(text));
        }
        let scroll = &self.notes.import_scroll;
        let list = div().id("import-notes").flex().flex_col().max_h(pt(LIST_HEIGHT)).pr(pt(BAR_ROOM));
        let list = list.overflow_y_scroll().track_scroll(scroll).children(rows);
        parts.push(div().relative().min_h_0().child(list).child(scrolling::bar(scroll, window, cx)));
        parts
    }
}
