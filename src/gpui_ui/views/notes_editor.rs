//! The open note in its detail window: title, content, subpages, labels, files and the toolbar at
//! the bottom.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, ClickEvent, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::{Input, InputState, Paste};

use super::note_blocks::{NoteBlocks, NoteBlocksEvent};
use super::notes_card::swatches;
use super::notes_fields::Field;
use super::notes_page::{delete_words, now_ms};
use super::notes_text::note_paper;
use super::source_card::source_card;
use super::workspace::{Columns, Workspace, WorkspaceEvent};
use crate::app_core::attachments::PickMode;
use crate::app_core::desktop::open_external_url;
use crate::app_core::model::labels::LabelChange;
use crate::app_core::model::note_editor::{label_named, task_from, EditorAsk};
use crate::app_core::model::note_stickies::NOTHING_YET;
use crate::gpui_ui::components::button::{Button, IconButton, TextButton};
use crate::gpui_ui::components::check_box::check_box;
use crate::gpui_ui::components::chip::Chip;
use crate::gpui_ui::components::detail_pane::{content_width, screen, DetailPane, PaneAction};
use crate::gpui_ui::components::dialog::{Dialog, DialogChoice};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::menu::{menu_divider, MenuItem, NavItem, NavMark};
use crate::gpui_ui::components::notice::{progress_bar, section_header, Notice, Tone};
use crate::gpui_ui::components::paint::spinner;
use crate::gpui_ui::components::popup::{popover, Close};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::segmented::Segmented;
use crate::gpui_ui::fonts;
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, solid};
use crate::labels::DEFAULT_LABELS;
use crate::note_blocks::NoteBlock;
use crate::note_draft::NoteDraft;
use crate::personal_notes::{
    page_icon, with_page_icon, MessageSource, NoteColor, NoteRepeat, PersonalNote, PAGE_ICONS,
};
use crate::task_editor::TaskEditor;
use crate::ui_core::detail_pane::{PanePlace, PaneSize, PaneState, DOCK_WIDTH};
use crate::ui_core::hover_bar::Area;
use crate::ui_core::navigation::Page;
use crate::ui_core::note_board::{self, reminder_time, repeat_name, title_or_untitled};
use crate::ui_core::note_editor as words;
use crate::ui_core::note_tree::Family;
use crate::ui_core::type_scale::{self, TextRole};
use crate::ui_core::{lucide, title_bar};

const SIZE: PaneSize = PaneSize { width: 600.0, max_content: 760.0 };
/// How much of the paper color covers the window.
const TINT: f32 = 235.0 / 255.0;
/// Emoji in a row of the page icons.
const ICON_COLUMNS: f32 = 8.0;
const SMALL_SPINNER: f32 = 14.0;
/// From this width the footer has room for when the note was edited.
const EDITED_FROM: f32 = 440.0;
/// Width of what is in the menu of the reminder.
const REMINDER_WIDTH: f32 = 231.0;

/// The rows of a menu below a button.
pub(super) fn spaced(rows: impl IntoIterator<Item = AnyElement>) -> Vec<AnyElement> {
    vec![div().flex().flex_col().gap(pt(6.0)).children(rows).into_any_element()]
}

/// The window of the open note in the frame being drawn: in the row of the page, or over it.
#[derive(Default)]
pub(super) struct PaneLayer {
    place: Option<PanePlace>,
    view: Option<AnyElement>,
}

impl PaneLayer {
    pub fn new((place, view): (PanePlace, AnyElement)) -> Self {
        Self { place: Some(place), view: Some(view) }
    }

    fn in_row(&self) -> bool {
        self.place == Some(PanePlace::Column)
    }

    pub fn floats(&self) -> bool {
        matches!(self.place, Some(PanePlace::Floating(_)))
    }

    pub fn is_bar(&self) -> bool {
        self.place == Some(PanePlace::Bar)
    }

    /// Width it takes from the page.
    pub fn taken(&self) -> f32 {
        if self.in_row() {
            DOCK_WIDTH
        } else {
            0.0
        }
    }

    pub fn take_column(&mut self) -> Option<AnyElement> {
        self.view.take_if(|_| self.place == Some(PanePlace::Column))
    }

    pub fn take_layer(&mut self) -> Option<AnyElement> {
        self.view.take()
    }
}

/// Button that shows the icon of a page, or offers one.
#[derive(IntoElement)]
struct PageIcon {
    icon: Option<String>,
    open: bool,
}

impl gpui_component::Selectable for PageIcon {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl gpui::RenderOnce for PageIcon {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        match self.icon {
            Some(emoji) => {
                let hint = "Đổi biểu tượng trang";
                let button = Press::new("note-icon", hint).tooltip((!self.open).then(|| hint.into()));
                button.render(window, cx).role_text(TextRole::Heading).child(written(emoji))
            }
            None => {
                let text = "Thêm biểu tượng";
                let button = Press::new("note-icon", text).render(window, cx).gap(pt(3.0));
                let button = button.role_text(TextRole::Label).text_color(pal.primary_text);
                button.child(icon(lucide::SMILE, type_scale::size(TextRole::Label))).child(text)
            }
        }
    }
}

/// A line that says something is under way.
fn working(id: &'static str, text: &'static str, cx: &App) -> AnyElement {
    let pal = palette(cx);
    let line = div().flex().flex_none().items_center().gap(pt(8.0)).role_text(TextRole::Label);
    line.text_color(pal.text_secondary)
        .child(spinner(id, SMALL_SPINNER, pal.text_secondary))
        .child(text)
        .into_any_element()
}

/// Covers the whole window of the app, over its title bar too.
pub(super) fn over_all(content: impl IntoElement) -> Div {
    div().absolute().left_0().right_0().bottom_0().top(pt(-title_bar::HEIGHT)).child(content)
}

impl Workspace {
    /// Whether the open note is on screen, on its page or over another one.
    pub(super) fn shows_note(&self) -> bool {
        self.notes.data.editor.shows_note_of(&self.account.uin)
    }

    /// Whether the open note has the keys that change the page elsewhere: always on its page, and
    /// over another one while the cursor is in it.
    pub fn note_has_keys(&self, window: &Window, cx: &App) -> bool {
        let inside = || self.notes.editor_focus.contains_focused(window, cx);
        self.shows_note() && (self.page() == Page::Notes || inside())
    }

    pub(super) fn open_draft(&self) -> Option<&NoteDraft> {
        self.notes.data.editor.draft(&self.account.uin)
    }

    /// The open note is not shown any more.
    pub(super) fn hide_note(&mut self, cx: &mut Context<Self>) {
        self.forget_note_pictures(cx);
        let account = self.account.uin.clone();
        self.notes.data.close_editor(&account);
        cx.notify();
    }

    /// Leave only the title of the open note on screen.
    pub(super) fn shrink_note(&mut self, cx: &mut Context<Self>) {
        self.notes.pane.update(cx, |pane, _| pane.state.minimized = true);
        cx.notify();
    }

    pub(super) fn close_note(&mut self, cx: &mut Context<Self>) {
        self.after_saving_note(Box::new(Self::hide_note), cx);
    }

    /// Go to the message that `source` points at. The note stays open over the conversation.
    pub(super) fn open_note_source(&mut self, source: MessageSource, cx: &mut Context<Self>) {
        let open = move |view: &mut Self, cx: &mut Context<Self>| {
            if view.page() == Page::Notes {
                view.go_to_page(Page::Messages, cx);
            }
            view.open_reminder(&source.thread_id, &source.message_id, cx);
        };
        self.after_saving_note(Box::new(open), cx);
    }

    /// Open one of the pages around the open one.
    fn open_family(&mut self, note: PersonalNote, cx: &mut Context<Self>) {
        if self.note_is_free(note.id, cx) {
            self.edit_note(note, None, cx);
        }
    }

    fn new_subpage(&mut self, cx: &mut Context<Self>) {
        let live = self.open_draft().filter(|draft| draft.note.deleted_at_ms.is_none());
        let Some((parent, note)) = live.and_then(|draft| Some((draft.note.id?, &draft.note))) else {
            return;
        };
        let (color, inherited) = (note.color, note.sources().cloned().collect());
        if let Ok(mut child) = PersonalNote::new(&self.account.uin) {
            child.parent_id = Some(parent);
            (child.color, child.inherited) = (color, inherited);
            self.edit_note(child, None, cx);
        }
    }

    /// "+ Thêm nhãn": attach the label of that name, after creating it if there is none.
    pub(super) fn create_note_label(&mut self, cx: &mut Context<Self>) {
        let name = std::mem::take(&mut self.notes.data.editor.new_label).trim().to_owned();
        if name.is_empty() {
            return;
        }
        self.notes.fields.focus(Field::Label);
        if label_named(self.label_catalog(), &name).is_none() {
            let color = DEFAULT_LABELS[self.label_catalog().len() % DEFAULT_LABELS.len()].1;
            self.change_labels(LabelChange::Create { name: name.clone(), color }, cx);
        }
        self.notes.label_wanted = Some(name);
        self.attach_wanted_label(cx);
        cx.notify();
    }

    /// Give the open note the label typed for it once that is in the catalog.
    pub(super) fn attach_wanted_label(&mut self, cx: &mut Context<Self>) {
        let wanted = self.notes.label_wanted.as_deref();
        let Some(id) = wanted.and_then(|name| label_named(self.label_catalog(), name)) else { return };
        self.notes.label_wanted = None;
        self.change_note(
            |note, _| {
                if !note.label_ids.contains(&id) {
                    note.label_ids.push(id);
                }
            },
            cx,
        );
    }

    /// "Áp dụng" of the reminder. Returns whether the time could be read.
    pub(super) fn apply_note_reminder(&mut self, cx: &mut Context<Self>) -> bool {
        let apply = |note: &mut PersonalNote, editor: &mut crate::app_core::model::note_editor::NoteEditor| {
            let reminder = editor.reminder_form(note).apply(now_ms());
            let applied = reminder.is_some();
            note.reminder = reminder.or_else(|| note.reminder.take());
            applied
        };
        self.change_note(apply, cx).unwrap_or(false)
    }

    /// "Toàn trang", or back to a window that floats.
    pub(super) fn toggle_full_page(&mut self, cx: &mut Context<Self>) {
        let full = !self.notes.data.editor.full_page;
        self.notes.pane.update(cx, |pane, cx| {
            if full {
                pane.state.expand();
            } else {
                pane.state.float();
            }
            cx.notify();
        });
        self.notes.data.editor.full_page = full;
        cx.notify();
    }

    /// Escape closes what lies over the page of notes, then the open note.
    pub fn escape_notes(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let choosing = self.chooses_note_file();
        let (data, on_page) = (&mut self.notes.data, self.page == Page::Notes);
        if on_page || choosing {
            if data.board.delete_ask.take().is_some() || data.board.search.take().is_some() {
                cx.notify();
                return true;
            }
            if choosing {
                self.close_note_chooser(cx);
                return true;
            }
            if on_page && data.import.is_some() {
                self.escape_note_import(cx);
                return true;
            }
        }
        if !self.shows_note() || self.notes.pane.read(cx).state.minimized {
            return false;
        }
        if self.notes.data.editor.ask.is_none() && !self.note_has_keys(window, cx) {
            return false;
        }
        if self.notes.data.editor.ask.take().is_some() {
            cx.notify();
        } else {
            self.close_note(cx);
        }
        true
    }

    /// The window of the open note, drawn before the page that may have to make room for it.
    pub(super) fn note_pane(&mut self, columns: Columns, window: &mut Window, cx: &mut Context<Self>) -> PaneLayer {
        self.attach_wanted_label(cx);
        let covered = self.notes.data.import.is_some() || self.chooses_note_file() || self.switching;
        self.notes.data.editor.full_page &= self.page() == Page::Notes;
        if !self.shows_note() || covered {
            return PaneLayer::default();
        }
        let Some(draft) = self.open_draft().cloned() else { return PaneLayer::default() };
        if !self.notes.seat.locked {
            self.load_note_previews();
        }
        let on_page = self.page() == Page::Notes;
        let full_page = self.notes.data.editor.full_page;
        let screen = screen(window);
        let tree = if full_page { super::notes_tree::WIDTH } else { 0.0 };
        let taken = if self.task_docks(screen, cx) { DOCK_WIDTH } else { 0.0 };
        let (right, bottom) = (screen.0 - columns.gap - taken, columns.height - columns.gap);
        let page = Area { left: columns.nav_width + tree, top: 0.0, right, bottom };
        let mut state = self.notes.pane.read(cx).state;
        state.pinned &= taken == 0.0 && (on_page || self.in_chat());
        if !on_page {
            state = state.beside(page, self.list_beside(columns), SIZE, 0.0);
        }
        let place = state.place(screen, page, SIZE);
        let title = title_or_untitled(&draft.note);
        let tint = note_paper(&palette(cx), draft.note.color).map(|(paper, _)| paper.opacity(TINT));
        let toggle: ClickHandler = Self::on_click(cx, |view, _, cx| view.toggle_full_page(cx));
        let action = if full_page {
            Some((lucide::MINIMIZE_2, "Mở thành cửa sổ nổi"))
        } else {
            on_page.then_some((lucide::FILE_TEXT, "Toàn trang · cây trang và mục lục"))
        };
        let action = action.map(|(glyph, name)| PaneAction { glyph, name, run: toggle });
        let body = if place == PanePlace::Bar {
            div()
        } else {
            self.note_body(&draft, content_width(place, SIZE), window, cx)
        };
        let close = cx.listener(|view, _, _, cx| view.close_note(cx));
        let pane = DetailPane::new(
            "note-pane",
            &self.notes.pane,
            (lucide::STICKY_NOTE, title),
            (place, page, SIZE),
            body,
            close,
        )
        .tint(tint)
        .action(action)
        .floor(&self.floor)
        .bar_off(taken + columns.gap, self.bar_rise() + columns.gap)
        .on_press(Self::brings_forward(false, cx));
        PaneLayer::new((place, pane.into_any_element()))
    }

    fn note_body(&mut self, draft: &NoteDraft, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let note = &draft.note;
        let live = note.deleted_at_ms.is_none();
        let status = div().role_text(TextRole::Caption);
        let status = status.text_color(if draft.error.is_some() { pal.danger_text } else { pal.text_muted });
        let again = draft.error.is_some().then(|| {
            TextButton::new("note-retry", None, "Thử lưu lại")
                .on_click(cx.listener(|view, _, _, cx| view.save_note_now(false, cx)))
        });
        let status = div()
            .flex()
            .flex_none()
            .items_center()
            .h(pt(24.0))
            .gap(pt(8.0))
            .child(status.child(words::save_status(draft)));
        let overflows = self.notes.editor_scroll.max_offset().y > gpui::px(0.0);
        let bar_room = if overflows { BAR_ROOM } else { 0.0 };
        let sheet = self.note_sheet(draft, width - bar_room, window, cx);
        let sheet = div().relative().flex().flex_col().gap(pt(8.0)).w_full().children(sheet);
        let sheet = sheet.when(!live, |sheet| {
            sheet.opacity(0.5).child(div().id("note-asleep").absolute().inset_0().block_mouse_except_scroll())
        });
        let scroll = div()
            .id("note-scroll")
            .size_full()
            .pr(pt(bar_room))
            .overflow_y_scroll()
            .track_scroll(&self.notes.editor_scroll)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(pt(8.0))
                    .children(self.note_parents(note, cx))
                    .child(sheet)
                    .children(self.lost_labels(note, cx)),
            );
        let bar = overflows.then(|| scrolling::bar(&self.notes.editor_scroll, window, cx));
        let scroll = div().relative().flex_1().min_h_0().mt(pt(-3.0)).child(scroll).children(bar);
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(pt(8.0))
            .track_focus(&self.notes.editor_focus)
            .on_drop(cx.listener(|view, files: &gpui::ExternalPaths, _, cx| {
                view.add_note_files(files.paths().to_vec(), cx);
            }))
            .child(status.children(again))
            .children(self.note_notices(draft, cx))
            .child(scroll)
            .child(div().flex_none().h(pt(1.0)).mb(pt(3.0)).w_full().bg(pal.border))
            .child(self.note_footer(draft, live, width, cx))
    }

    /// What is under way or went wrong with the open note.
    fn note_notices(&self, draft: &NoteDraft, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let editor = &self.notes.data.editor;
        let mut lines = Vec::new();
        if draft.note.deleted_at_ms.is_some() {
            let text = "Ghi chú đang ở thùng rác. Khôi phục để sửa tiếp.";
            lines.push(Notice::new("note-trashed", Tone::Info, text).into_any_element());
        }
        let ours = |(owner, nonce): &(String, u64)| *owner == self.account.uin && *nonce == editor.nonce;
        if editor.picking.as_ref().is_some_and(ours) {
            lines.push(working("note-picking", "Đang chọn hoặc sao chép tệp…", cx));
        }
        if editor.previews_loading {
            lines.push(working("note-previews", "Đang tải ảnh xem trước…", cx));
        }
        if editor.image_loading.is_some() {
            lines.push(working("note-image", "Đang mở ảnh…", cx));
        }
        for (id, error) in [("note-file-error", &editor.file_error), ("note-preview-error", &editor.preview_error)] {
            if !error.is_empty() {
                lines.push(Notice::new(id, Tone::Danger, error.clone()).into_any_element());
            }
        }
        if let Some(warning) = &draft.cleanup_warning {
            let again = cx.listener(|view, _, _, cx| view.clean_note_files(cx));
            let again = Button::secondary("note-clean", "Thử dọn tệp lại").on_click(again);
            lines.push(Notice::new("note-leftovers", Tone::Warning, warning.clone()).action(again).into_any_element());
        }
        if let Some(error) = &draft.error {
            lines.push(Notice::new("note-error", Tone::Danger, error.clone()).into_any_element());
        }
        lines
    }

    /// "Trang mẹ › Trang con ›" above the title.
    fn note_parents(&self, note: &PersonalNote, cx: &mut Context<Self>) -> Option<Div> {
        let family = Family::of(&self.notes.data.board.notes, note.id, note.parent_id);
        if family.ancestors.is_empty() {
            return None;
        }
        let pal = palette(cx);
        let mut line = div().flex().flex_wrap().items_center().gap_x(pt(4.0)).gap_y(pt(8.0));
        for (at, parent) in family.ancestors.into_iter().rev().enumerate() {
            let name = note_board::preview(&title_or_untitled(&parent), 32);
            let open = cx.listener(move |view, _, _, cx| view.open_family(parent.clone(), cx));
            let button = TextButton::new(("note-parent", at), None, name).tooltip("Mở trang cha").on_click(open);
            let arrow = div().role_text(TextRole::Label).text_color(pal.text_muted).child("›");
            line = line.child(button).child(arrow);
        }
        Some(line)
    }

    /// The parts of the note from its icon to the message it came from.
    fn note_sheet(
        &mut self,
        draft: &NoteDraft,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let pal = palette(cx);
        let note = &draft.note;
        let icon_row = if page_icon(&note.title).is_some() { 23.0 } else { 19.0 };
        let mut parts = vec![
            div().flex().items_center().h(pt(icon_row)).child(self.note_icon(note, cx)).into_any_element(),
            self.note_title(note, cx).into_any_element(),
        ];
        if !note.checklist.is_empty() {
            let (done, total) = (note.checklist.iter().filter(|item| item.checked).count(), note.checklist.len());
            let text = div().flex_none().role_text(TextRole::Caption).text_color(pal.text_muted);
            let text = text.child(format!("Việc cần làm {done}/{total}"));
            let line = div().flex().items_center().h(pt(19.0)).gap(pt(8.0)).child(text);
            parts.push(line.child(div().flex_1().child(progress_bar(done, total, cx))).into_any_element());
        }
        parts.push(self.note_content(note, window, cx).into_any_element());
        if note.id.is_some() {
            let family = Family::of(&self.notes.data.board.notes, note.id, note.parent_id);
            let count = Some(family.children.len()).filter(|count| *count > 0);
            parts.push(section_header("Trang con", count, false, cx).into_any_element());
            for (at, child) in family.children.into_iter().enumerate() {
                let name = title_or_untitled(&child);
                let open = cx.listener(move |view, _, _, cx| view.open_family(child.clone(), cx));
                let row = NavItem::new(("note-child", at), NavMark::Icon(lucide::FILE_TEXT), name, false);
                parts.push(row.hint("Mở trang con").on_click(open).into_any_element());
            }
            let add = cx.listener(|view, _, _, cx| view.new_subpage(cx));
            let add = TextButton::new("note-add-child", Some(lucide::PLUS), "Thêm trang con").on_click(add);
            parts.push(div().flex().items_center().h(pt(20.0)).child(add).into_any_element());
        }
        parts.extend(self.note_chips(note, cx).map(IntoElement::into_any_element));
        parts.extend(self.note_files(note, width, cx));
        if let Some(source) = &note.source {
            parts.push(section_header("Tin gốc", None, false, cx).into_any_element());
            let asked = source.clone();
            let open = cx.listener(move |view, _: &ClickEvent, _, cx| view.open_note_source(asked.clone(), cx));
            parts.push(source_card(&self.data.threads, source, None, open, cx).into_any_element());
        }
        parts
    }

    /// The content of the note in the block editor, made anew for every note that is opened.
    fn note_content(&mut self, note: &PersonalNote, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let blocks = note.content_blocks();
        let nonce = self.notes.data.editor.nonce;
        let content = match &self.notes.content {
            Some((made, content, _)) if *made == nonce => content.clone(),
            _ => {
                let scroll = self.notes.editor_scroll.clone();
                let content = cx.new(|_| NoteBlocks::new(blocks.clone(), scroll));
                let told = cx.subscribe(&content, |view, content, event, cx| match event {
                    NoteBlocksEvent::Changed => {
                        let blocks = content.read(cx).blocks().to_vec();
                        view.note_blocks_typed(blocks, cx);
                    }
                    NoteBlocksEvent::OpenSource(source) => view.open_note_source(source.clone(), cx),
                    NoteBlocksEvent::OpenImage(relative) => view.open_note_image(relative.clone(), cx),
                    NoteBlocksEvent::OpenLink(url) => view.open_note_link(url, cx),
                    NoteBlocksEvent::PasteFiles => {
                        view.paste_into_note(cx);
                    }
                });
                self.notes.content = Some((nonce, content.clone(), told));
                content
            }
        };
        self.notes.data.editor.focus_blocks(&blocks);
        self.notes.data.editor.list_images(note);
        let pasted = self.notes.pasted_text.take();
        let (edit, previews) = (&mut self.notes.data.editor.blocks, &self.notes.previews);
        content.update(cx, |content, cx| {
            content.sync(blocks, edit, cx);
            content.set_enabled(note.deleted_at_ms.is_none(), cx);
            content.show_previews(previews, cx);
            if let Some(text) = pasted {
                content.insert_text(&text, window, cx);
            }
        });
        div().w_full().child(content)
    }

    /// Open a link of the text of a note or task in the browser.
    pub(super) fn open_note_link(&mut self, url: &str, cx: &mut Context<Self>) {
        if open_external_url(url).is_err() {
            cx.emit(WorkspaceEvent::Failed("Không mở được liên kết.".to_owned()));
        }
    }

    fn note_blocks_typed(&mut self, blocks: Vec<NoteBlock>, cx: &mut Context<Self>) {
        self.change_note(
            |note, _| {
                let untouched = blocks.len() == 1 && blocks[0] == NoteBlock::default();
                if !(untouched && note.content_blocks().is_empty()) {
                    note.set_blocks(blocks);
                }
            },
            cx,
        );
    }

    /// Take the word an input method is still putting together in the open note.
    pub fn take_marked_text(&mut self, cx: &mut Context<Self>) {
        self.take_sticky_words(cx);
        self.take_marked_fields(cx);
        let nonce = self.notes.data.editor.nonce;
        let Some((made, content, _)) = &self.notes.content else { return };
        if *made != nonce || !self.shows_note() {
            return;
        }
        let content = content.clone();
        let before = content.read(cx).blocks().to_vec();
        let blocks = content.update(cx, |content, cx| content.take_blocks(cx));
        if blocks != before {
            self.note_blocks_typed(blocks, cx);
        }
    }

    /// The field of its title, for tests.
    pub fn title_field(&self) -> &Entity<InputState> {
        self.notes.fields.state(Field::Title)
    }

    /// What the user chose for the window of the open note, for tests.
    pub fn note_pane_state(&self, cx: &App) -> PaneState {
        self.notes.pane.read(cx).state
    }

    /// The block editor of the open note, for tests.
    pub fn note_blocks(&self) -> Option<&Entity<NoteBlocks>> {
        self.notes.content.as_ref().map(|(_, content, _)| content)
    }

    fn note_icon(&self, note: &PersonalNote, cx: &Context<Self>) -> impl IntoElement {
        let icon = page_icon(&note.title).map(str::to_owned);
        let (view, has_icon) = (cx.entity(), icon.is_some());
        popover("note-icon-menu", PageIcon { icon, open: false }, ICON_COLUMNS * 30.0, move |close, window, cx| {
            let pick = |icon: Option<&'static str>| -> ClickHandler {
                let (view, close) = (view.clone(), close.clone());
                Rc::new(move |_, window, cx| {
                    close(window, cx);
                    view.update(cx, |view, cx| {
                        view.change_note(|note, _| note.title = with_page_icon(&note.title, icon), cx);
                    });
                })
            };
            let hover = palette(cx).bg_hover;
            let icons: Vec<_> = PAGE_ICONS
                .iter()
                .enumerate()
                .map(|(at, icon)| {
                    Press::new(("note-icon-pick", at), *icon)
                        .on_click(Some(pick(Some(icon))))
                        .render(window, cx)
                        .justify_center()
                        .size(pt(28.0))
                        .role_text(TextRole::Title)
                        .hover(|style| style.bg(hover))
                        .child(written(*icon))
                })
                .collect();
            let grid = div().flex().flex_wrap().w(pt(ICON_COLUMNS * 30.0)).gap(pt(2.0)).children(icons);
            let mut rows = vec![grid.into_any_element()];
            if has_icon {
                let off = pick(None);
                let off = TextButton::new("note-icon-off", Some(lucide::X), "Gỡ biểu tượng")
                    .on_click(move |event, window, cx| off(event, window, cx));
                rows.push(div().flex().child(off).into_any_element());
            }
            spaced(rows)
        })
    }

    fn note_title(&self, note: &PersonalNote, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let line = type_scale::size(TextRole::Title) * fonts::line_ratio();
        let field = Input::new(self.notes.fields.state(Field::Title)).appearance(false).aria_label("Tiêu đề ghi chú");
        let field = field.disabled(note.deleted_at_ms.is_some());
        let field = Styled::h(field, pt(line + 4.0)).p(pt(0.0)).role_text(TextRole::Title);
        let field = if note.title.is_empty() { field } else { field.strong() };
        let (glyph, hint) =
            if note.pinned { (lucide::PIN_OFF, "Bỏ ghim") } else { (lucide::PIN, "Ghim lên đầu") };
        let pin =
            IconButton::new("note-pin", glyph, hint).active(note.pinned).on_click(cx.listener(|view, _, _, cx| {
                view.change_note(|note, _| note.pinned = !note.pinned, cx);
            }));
        let field = div().flex_1().min_w_0().pl(pt(4.0)).text_color(pal.text_primary).child(field);
        let field = field.capture_action(cx.listener(|view, _: &Paste, _, cx| {
            if Self::clipboard_has_files(cx) && view.paste_into_note(cx) {
                cx.stop_propagation();
            }
        }));
        div().flex().items_center().w_full().h(pt(30.0)).gap(pt(8.0)).child(field).child(pin)
    }

    /// The reminder and the labels, each with a cross that takes it off.
    fn note_chips(&self, note: &PersonalNote, cx: &mut Context<Self>) -> Option<Div> {
        let attached: Vec<_> = self.label_catalog().iter().filter(|label| note.label_ids.contains(&label.id)).collect();
        if attached.is_empty() && note.reminder.is_none() {
            return None;
        }
        let reminder = note.reminder.as_ref().map(|reminder| {
            let text = format!("{} · {}", reminder_time(reminder.due_at_ms), repeat_name(reminder.repeat));
            let off = cx.listener(|view, _, _, cx| {
                view.change_note(|note, _| note.reminder = None, cx);
            });
            Chip::new("note-reminder-off", text, true).trailing(lucide::X).hint("Hủy lịch nhắc").on_click(off)
        });
        let labels = attached.into_iter().map(|label| {
            let id = label.id;
            let off = cx.listener(move |view, _, _, cx| {
                view.change_note(|note, _| note.label_ids.retain(|label| *label != id), cx);
            });
            Chip::new(("note-label-off", id as u64), label.name.clone(), true)
                .dot(solid(label.color))
                .trailing(lucide::X)
                .hint(format!("Gỡ nhãn {}", label.name))
                .on_click(off)
        });
        let labels: Vec<_> = labels.collect();
        Some(div().flex().flex_wrap().gap(pt(6.0)).children(reminder).children(labels))
    }

    /// Labels of the note that were deleted meanwhile.
    fn lost_labels(&self, note: &PersonalNote, cx: &mut Context<Self>) -> Option<Notice> {
        let catalog = &self.labels.as_ref()?.catalog;
        let lost = note.label_ids.iter().any(|id| !catalog.iter().any(|label| label.id == *id));
        lost.then(|| {
            let drop = cx.listener(|view, _, _, cx| {
                let known: Vec<i64> = view.label_catalog().iter().map(|label| label.id).collect();
                view.change_note(|note, _| note.label_ids.retain(|id| known.contains(id)), cx);
            });
            let drop = Button::secondary("note-lost-labels", "Gỡ nhãn không còn tồn tại").on_click(drop);
            Notice::new("note-lost", Tone::Warning, "Có nhãn đã bị xóa. Nội dung bản nháp vẫn được giữ.").action(drop)
        })
    }

    fn note_footer(&self, draft: &NoteDraft, live: bool, width: f32, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let note = &draft.note;
        let can_pick = live && self.notes.data.editor.picking.is_none();
        let (edited, about) = words::footer_texts(note, chrono::Local::now());
        let button = |id: &'static str, glyph, hint: &'static str| IconButton::new(id, glyph, hint).enabled(live);
        let todo =
            button("note-todo", lucide::SQUARE_CHECK, "Thêm việc cần làm").on_click(cx.listener(|view, _, _, cx| {
                view.change_note(|note, editor| editor.add_todo(note), cx);
            }));
        let pick = |mode: PickMode| {
            cx.listener(move |view: &mut Self, _: &ClickEvent, _, cx| {
                view.pick_note_files(mode, "Không thể mở hộp chọn tệp. Hãy thử lại.", cx);
            })
        };
        let image =
            button("note-image-add", lucide::IMAGE, "Thêm ảnh").enabled(can_pick).on_click(pick(PickMode::Images));
        let file = button("note-file-add", lucide::PAPERCLIP, "Đính kèm tệp")
            .enabled(can_pick)
            .on_click(pick(PickMode::Files));
        let archive = button("note-archive", lucide::ARCHIVE, if note.archived { "Bỏ lưu trữ" } else { "Lưu trữ" });
        let archive = archive.active(note.archived).on_click(cx.listener(|view, _, _, cx| {
            view.change_note(|note, _| note.archived = !note.archived, cx);
        }));
        let close = Button::secondary("note-close", "Đóng").tooltip("Đóng (Esc) · ghi chú tự lưu");
        let close = close.on_click(cx.listener(|view, _, _, cx| view.close_note(cx)));
        let edited = Edited { text: edited.into(), about: about.into() };
        div()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(pt(30.0))
            .mb(pt(4.0))
            .gap(pt(2.0))
            .text_color(pal.text_primary)
            .child(self.reminder_menu(note, live, cx))
            .child(self.labels_menu(note, live, cx))
            .child(todo)
            .child(self.color_menu(note, live, cx))
            .child(image)
            .child(file)
            .child(archive)
            .child(self.more_menu(draft, live, can_pick, cx))
            .child(div().flex_1())
            .children((width >= EDITED_FROM).then_some(edited))
            .child(close)
    }

    fn color_menu(&self, note: &PersonalNote, live: bool, cx: &Context<Self>) -> impl IntoElement {
        let (view, color) = (cx.entity(), note.color);
        let trigger = IconButton::new("note-color", lucide::PALETTE, "Màu nền").active(color != NoteColor::Default);
        popover("note-color-menu", trigger.enabled(live), 220.0, move |_, window, cx| {
            let pick = |color: NoteColor| -> ClickHandler {
                let view = view.clone();
                Rc::new(move |_, _, cx| {
                    view.update(cx, |view, cx| {
                        view.change_note(|note, _| note.color = color, cx);
                    });
                })
            };
            vec![swatches("note-paper", color, pick, window, cx).into_any_element()]
        })
    }

    fn labels_menu(&self, note: &PersonalNote, live: bool, cx: &Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let trigger = IconButton::new("note-labels", lucide::TAG, "Nhãn").active(!note.label_ids.is_empty());
        popover("note-labels-menu", trigger.enabled(live), 220.0, move |_, window, cx| {
            let page = view.read(cx);
            let on = page.open_draft().map(|draft| draft.note.label_ids.clone()).unwrap_or_default();
            let (catalog, field) = (page.label_catalog().to_vec(), page.notes.fields.state(Field::Label).clone());
            let mut rows = Vec::new();
            for label in catalog {
                let (view, id, on) = (view.clone(), label.id, on.contains(&label.id));
                let toggle = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    view.update(cx, |view, cx| {
                        view.change_note(
                            |note, _| {
                                note.label_ids.retain(|other| *other != id);
                                if !on {
                                    note.label_ids.push(id);
                                }
                            },
                            cx,
                        );
                    });
                };
                let row = check_box(
                    ("note-label", id as u64),
                    label.name,
                    on,
                    Some(solid(label.color)),
                    Rc::new(toggle),
                    window,
                    cx,
                );
                rows.push(row.into_any_element());
            }
            let name = "Tên nhãn mới, nhấn Enter để tạo và gắn";
            rows.push(TextField::new(&field, name).height(27.0).tight().into_any_element());
            spaced(rows)
        })
    }

    fn reminder_menu(&self, note: &PersonalNote, live: bool, cx: &Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let trigger = IconButton::new("note-remind", lucide::BELL, "Nhắc lịch").active(note.reminder.is_some());
        popover("note-remind-menu", trigger.enabled(live), REMINDER_WIDTH, move |close, _, cx| {
            view.update(cx, |view, cx| view.reminder_form(close, cx))
        })
    }

    /// When the open note reminds, and how often.
    fn reminder_form(&mut self, close: &Close, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pal = palette(cx);
        let Some(note) = self.open_draft().map(|draft| draft.note.clone()) else { return Vec::new() };
        let form = self.notes.data.editor.reminder_form(&note).clone();
        let label = |text: &'static str| div().role_text(TextRole::Label).text_color(pal.text_muted).child(text);
        let caption = |text: SharedString| {
            div().w(pt(REMINDER_WIDTH)).role_text(TextRole::Caption).text_color(pal.text_muted).child(text)
        };
        let wrong = |text: String| {
            div().w(pt(REMINDER_WIDTH)).role_text(TextRole::Label).text_color(pal.danger_text).child(text)
        };
        let picks = words::reminder_picks(chrono::Local::now().naive_local()).into_iter().enumerate();
        let picks: Vec<_> = picks
            .map(|(at, (text, value))| {
                let on = form.input.trim() == value;
                let pick = cx.listener(move |view, _, _, cx| view.pick_reminder_time(value.clone(), cx));
                Chip::new(("note-remind-pick", at), text, on).on_click(pick)
            })
            .collect();
        let field =
            TextField::new(self.notes.fields.state(Field::Reminder), "Thời gian nhắc ghi chú").height(27.0).tight();
        let repeats = [NoteRepeat::Once, NoteRepeat::Daily, NoteRepeat::Weekly].map(|kind| (kind, repeat_name(kind)));
        let repeat = cx.listener(|view, kind: &NoteRepeat, _, cx| {
            let kind = *kind;
            view.change_note(|note, editor| editor.reminder_form(note).repeat = kind, cx);
        });
        let repeat = Segmented::new("note-remind-repeat", form.repeat, repeats, move |kind, window, cx| {
            repeat(&kind, window, cx);
        });
        let shut = |act: fn(&mut Self, &mut Context<Self>) -> bool| {
            let (view, close) = (cx.entity(), close.clone());
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                if view.update(cx, act) {
                    close(window, cx);
                }
            }
        };
        let off = TextButton::new("note-remind-off", None, "Hủy lịch").enabled(note.reminder.is_some());
        let off = off.on_click(shut(|view, cx| {
            view.change_note(
                |note, editor| {
                    note.reminder = None;
                    editor.reminder_form(note).error.clear();
                },
                cx,
            );
            true
        }));
        let cancel = Button::secondary("note-remind-cancel", "Hủy").on_click(shut(|view, cx| {
            view.change_note(|note, editor| editor.reminder_form(note).error.clear(), cx);
            true
        }));
        let apply = Button::primary("note-remind-apply", "Áp dụng").on_click(shut(Self::apply_note_reminder));
        let error = self.notes.data.reminders.error.clone();
        let buttons =
            div().flex().items_center().gap(pt(8.0)).child(off).child(div().flex_1()).child(cancel).child(apply);
        let mut rows = vec![
            label("Nhắc lúc").into_any_element(),
            div().flex().flex_wrap().w(pt(REMINDER_WIDTH)).gap(pt(6.0)).children(picks).into_any_element(),
            field.into_any_element(),
            caption(format!("Gõ được {} · Giờ địa phương", words::REMINDER_EXAMPLES).into()).into_any_element(),
            label("Lặp lại").into_any_element(),
            div().flex().child(repeat).into_any_element(),
            caption(words::REMINDER_SCOPE.into()).into_any_element(),
        ];
        rows.extend(
            [error, form.error].into_iter().filter(|text| !text.is_empty()).map(|text| wrong(text).into_any_element()),
        );
        rows.push(buttons.into_any_element());
        spaced(rows)
    }

    fn pick_reminder_time(&mut self, value: String, cx: &mut Context<Self>) {
        self.change_note(
            |note, editor| {
                let form = editor.reminder_form(note);
                form.input = value;
                form.error.clear();
            },
            cx,
        );
    }

    /// ⋮ at the end of the toolbar.
    fn more_menu(&self, draft: &NoteDraft, live: bool, can_pick: bool, cx: &Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let has_source = draft.note.source.is_some();
        let can_discard = draft.dirty || draft.error.is_some();
        let trigger = IconButton::new("note-more", lucide::ELLIPSIS_VERTICAL, "Thao tác ghi chú").active(false);
        popover("note-more-menu", trigger, 220.0, move |close, _, cx| {
            let act = |act: fn(&mut Self, &mut Context<Self>)| {
                let (view, close) = (view.clone(), close.clone());
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    close(window, cx);
                    view.update(cx, act);
                }
            };
            let row = |id: &'static str, glyph, text: &'static str| MenuItem::new(id, text).icon(glyph);
            if !live {
                let restore = row("note-restore", lucide::UNDO_2, "Khôi phục").on_click(act(|view, cx| {
                    view.change_note(|note, _| note.deleted_at_ms = None, cx);
                }));
                let delete = row("note-delete", lucide::TRASH_2, "Xóa vĩnh viễn…").danger();
                let delete = delete.on_click(act(|view, cx| view.ask_about_note(EditorAsk::DeleteForever, cx)));
                return spaced([restore.into_any_element(), delete.into_any_element()]);
            }
            let task =
                row("note-to-task", lucide::SQUARE_CHECK, "Tạo công việc từ ghi chú").on_click(act(Self::note_to_task));
            let desktop =
                row("note-to-desktop", lucide::PIN, "Dán lên màn hình").on_click(act(Self::put_note_on_desktop));
            let choose = row("note-from-chat", lucide::FOLDER_OPEN, "Tệp trong hội thoại…").enabled(can_pick);
            let choose = choose.on_click(act(|view, cx| view.choose_conversation_file(cx)));
            let unlink = has_source.then(|| {
                row("note-unlink", lucide::UNLINK, "Gỡ nguồn tin nhắn").on_click(act(|view, cx| {
                    view.change_note(|note, _| note.source = None, cx);
                }))
            });
            let discard = row("note-discard", lucide::UNDO_2, "Bỏ thay đổi…").enabled(can_discard);
            let discard = discard.on_click(act(|view, cx| view.ask_about_note(EditorAsk::Discard, cx)));
            let trash =
                row("note-trash", lucide::TRASH_2, "Chuyển vào thùng rác").danger().on_click(act(|view, cx| {
                    view.change_note(|note, _| note.deleted_at_ms = Some(now_ms()), cx);
                }));
            let mut rows = vec![task.into_any_element(), desktop.into_any_element(), choose.into_any_element()];
            rows.extend(unlink.map(IntoElement::into_any_element));
            rows.push(discard.into_any_element());
            rows.push(menu_divider(cx).into_any_element());
            rows.push(trash.into_any_element());
            spaced(rows)
        })
    }

    /// The window of a new note needs it to be stored first.
    fn put_note_on_desktop(&mut self, cx: &mut Context<Self>) {
        let pin = |view: &mut Self, cx: &mut Context<Self>| match view.open_draft().and_then(|draft| draft.note.id) {
            Some(id) => view.pin_note_to_desktop(id, cx),
            None => cx.emit(WorkspaceEvent::Told(NOTHING_YET.to_owned())),
        };
        self.once_note_is_stored(Box::new(pin), cx);
    }

    /// "Tạo công việc từ ghi chú": once the note is stored, open a new task with what it says.
    pub fn note_to_task(&mut self, cx: &mut Context<Self>) {
        let make = |view: &mut Self, cx: &mut Context<Self>| {
            if !view.may_leave_task(false, cx) {
                return;
            }
            let (account, away) = (view.account.uin.clone(), view.page() != Page::Notes);
            let Some(task) = view.notes.data.editor.draft(&account).map(|draft| task_from(&draft.note)) else { return };
            let told = match task {
                Ok(task) => {
                    view.notes.data.drop_draft(&account);
                    view.hide_note(cx);
                    let editor = TaskEditor::new_import(task);
                    if away {
                        view.show_task_editor(editor, cx);
                    } else {
                        view.install_task_editor(editor, cx);
                    }
                    "Đã mở công việc mới từ ghi chú. Bấm Tạo công việc để lưu; tệp đính kèm không được chép sang."
                        .to_owned()
                }
                Err(error) => error.to_string(),
            };
            cx.emit(WorkspaceEvent::Told(told));
        };
        self.after_saving_note(Box::new(make), cx);
    }

    fn ask_about_note(&mut self, ask: EditorAsk, cx: &mut Context<Self>) {
        self.notes.data.editor.ask = Some(ask);
        self.notes.fields.focus_dialog();
        cx.notify();
    }

    fn answer_about_note(&mut self, ask: EditorAsk, choice: DialogChoice, cx: &mut Context<Self>) {
        self.notes.data.editor.ask = None;
        self.notes.fields.focus_editor();
        match (choice, ask) {
            (DialogChoice::Confirm, EditorAsk::Discard) => self.discard_note(cx),
            (DialogChoice::Confirm, EditorAsk::DeleteForever) => {
                let delete = |view: &mut Self, cx: &mut Context<Self>| {
                    let account = view.account.uin.clone();
                    let step = view.notes.data.delete_open_job(&account);
                    view.apply_card_step(step, cx);
                };
                self.after_saving_note(Box::new(delete), cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Questions about the open note or a card in the trash.
    pub(super) fn note_question(&self, cx: &mut Context<Self>) -> Option<Div> {
        let focus = &self.notes.dialog_focus;
        if let Some(note) = &self.notes.data.board.delete_ask {
            let (title, body, confirm, cancel) = delete_words(note);
            let answer = cx.listener(|view, choice: &DialogChoice, _, cx| {
                if *choice == DialogChoice::Confirm {
                    let step = view.notes.data.board.delete_forever();
                    view.apply_card_step(step, cx);
                }
                view.notes.data.board.delete_ask = None;
                cx.notify();
            });
            let dialog =
                Dialog::new(focus, title, body, confirm, cancel, move |choice, window, cx| answer(&choice, window, cx));
            return Some(over_all(dialog.danger()));
        }
        let ask = self.notes.data.editor.ask.filter(|_| self.shows_note())?;
        let note = &self.open_draft()?.note;
        let (title, body, confirm, cancel) = match ask {
            EditorAsk::Discard => {
                ("Bỏ mọi thay đổi chưa lưu?", words::discard_question(note), "Bỏ thay đổi", "Tiếp tục sửa")
            }
            EditorAsk::DeleteForever => delete_words(note),
        };
        let answer = cx.listener(move |view, choice: &DialogChoice, _, cx| view.answer_about_note(ask, *choice, cx));
        let dialog =
            Dialog::new(focus, title, body, confirm, cancel, move |choice, window, cx| answer(&choice, window, cx));
        Some(over_all(dialog.danger()))
    }
}

/// "Sửa lần cuối 14:20 · 35 từ", with more in its tooltip.
#[derive(IntoElement)]
struct Edited {
    text: SharedString,
    about: SharedString,
}

impl gpui::RenderOnce for Edited {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = div().id("note-edited").min_w_0().text_right().role_text(TextRole::Caption);
        let text = text.text_color(palette(cx).text_muted).child(self.text);
        let text = crate::gpui_ui::components::tooltip::attach(text, "note-edited-hint".into(), self.about, window, cx);
        div().flex().min_w_0().child(text)
    }
}
