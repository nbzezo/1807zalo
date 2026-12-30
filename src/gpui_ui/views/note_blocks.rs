//! The text of a note as blocks, each a text field of its own. What the keys and menus do to the
//! blocks is in [`crate::ui_core::note_block_edit`]; [`super::note_block_row`] draws one block,
//! [`super::note_block_bar`] the bar over selected text, [`super::note_block_drag`] moves blocks with
//! the pointer and [`super::note_block_choice`] is for several blocks at once.
//!
//! A field shows the text without its Markdown marks. Those are only in [`NoteBlocks::blocks`].
//!
//! Only blocks near the visible part of the page are drawn. The others are empty room as high as
//! they will be, so a long note stays quick.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use gpui::{
    canvas, div, point, px, App, AppContext, Bounds, ClipboardEntry, ClipboardItem, Context, Entity, EventEmitter,
    FocusHandle, Font, InteractiveElement, IntoElement, MouseButton, MouseMoveEvent, ParentElement, Pixels, Point,
    Render, RenderImage, ScrollHandle, Styled, Subscription, Window,
};
use gpui_component::input::{
    Backspace, Copy, Cut, Delete, Enter, Escape, IndentInline, InputEvent, MoveDown, MoveLeft, MoveRight, MoveUp,
    OutdentInline, Paste, Redo, SelectAll, TextareaState, Undo,
};

use super::note_block_bar::LinkEdit;
use super::note_block_choice::{copied_blocks, Choice, ChoiceKey};
use super::note_block_drag::{BlockDrag, Drop};
use super::note_block_marks::{typed_marks, MarkInk};
use super::note_block_menus::Menu;
use super::note_block_row::{block_height, field_font, text_width, wrapped_lines, FIELD_SPARE, GAP, GUTTER};
use crate::gpui_ui::components::button::TextButton;
use crate::gpui_ui::shortcuts::{DuplicateBlock, ExtendBlocks, MarkText, MoveBlock};
use crate::gpui_ui::theme::{palette, pt, pt_px};
use crate::note_blocks::{hidden, numbering, paste_blocks, slash_matches, typed_shortcut, BlockKind, NoteBlock};
use crate::note_rich::{self, web_address, Pending, Style};
use crate::personal_notes::MessageSource;
use crate::ui_core::lucide;
use crate::ui_core::note_block_edit::{
    placeholder, reveal, rich, shown, stored, text_neighbor, typed_line, BlockEdit, Op,
};
use crate::ui_core::note_undo::{Caret, History};

/// How far beyond the visible part blocks are drawn, in points.
const OVERSCAN: f32 = 400.0;
/// Room kept between the text cursor and the edge of the visible part, in points.
const CARET_ROOM: f32 = 6.0;
/// Tells text with marks that was copied here from other text with extra data on the clipboard.
const COPIED: &str = "1807zalo-note:";

pub enum NoteBlocksEvent {
    /// [`NoteBlocks::blocks`] changed by the user.
    Changed,
    /// "Mở tin gốc" of a quoted message.
    OpenSource(MessageSource),
    /// The picture with this relative path was clicked.
    OpenImage(String),
    /// A link was clicked with Ctrl, or "Mở" beside it.
    OpenLink(String),
    /// The paste keys were pressed while the clipboard holds files or a picture. Nothing went into
    /// the text; what turns out to be text goes there with [`NoteBlocks::insert_text`].
    PasteFiles,
}

/// How many lines a text takes at a width in points.
#[derive(Clone, Copy)]
struct Lines {
    width: f32,
    count: usize,
}

pub(super) struct Field {
    pub state: Entity<TextareaState>,
    /// The text of the block changed other than by typing here.
    stale: bool,
    /// What its marks are styled for; `None` when they have to be styled again.
    marked_for: Option<(BlockKind, MarkInk)>,
    hint: &'static str,
    /// Text of the block before a word that an input method was still putting together got into it.
    /// That word may yet change or go away.
    taken: Option<String>,
    _events: [Subscription; 2],
}

/// What the page keeps for the block at the same place.
struct Row {
    /// Tells the block from the others wherever it moves.
    key: u64,
    field: Option<Field>,
    lines: Option<Lines>,
}

/// One of these belongs to one text: undo steps and the text cursor go with it, so another note
/// needs a new one.
pub struct NoteBlocks {
    pub(super) blocks: Vec<NoteBlock>,
    rows: Vec<Row>,
    next_key: u64,
    pub(super) edit: BlockEdit,
    pub(super) previews: HashMap<String, Arc<RenderImage>>,
    pub(super) enabled: bool,
    /// The scrolled area around the blocks.
    scroll: ScrollHandle,
    /// Width in points, once drawn.
    width: Option<f32>,
    /// Distance in pixels from the start of the scrolled content.
    top: f32,
    /// Typeface of the page around the blocks.
    font: Font,
    /// Block with the text cursor.
    focused: Option<u64>,
    /// The one that had it last. It stays drawn, as the window may give it the keys back.
    last: Option<u64>,
    pub(super) hovered: Option<u64>,
    /// The menu that is open on a block.
    pub(super) menu: Option<Menu>,
    pub(super) menu_focus: Option<FocusHandle>,
    /// What had the keys before that menu.
    pub(super) menu_from: Option<FocusHandle>,
    pub(super) slash_scroll: ScrollHandle,
    /// The address of a link is being typed.
    pub(super) link: Option<LinkEdit>,
    /// Where the block that is dragged now goes.
    pub(super) drop: Option<Drop>,
    /// The left button is down: text may still be getting selected.
    pub(super) pressed: bool,
    /// The block with the text that was pressed.
    pub(super) pressed_block: Option<u64>,
    /// Whole blocks that are chosen, and what has the keys then.
    pub(super) choice: Option<Choice>,
    pub(super) choice_focus: Option<FocusHandle>,
    /// Where the blocks are in the window.
    pub(super) area: Option<Bounds<Pixels>>,
    /// Where the arrows put the text cursor last, and how far right they try to stay.
    column: Option<(u64, usize, Pixels)>,
    history: History,
    /// Looks of the next letter typed at a place.
    pending: Option<(u64, Pending)>,
    /// Text cursor after the last change or move.
    place: Option<(u64, usize)>,
    /// Selection that was drawn last.
    selection: Option<(u64, usize, usize)>,
    /// Text cursor that was last brought into view.
    caret: Option<(u64, usize)>,
    /// Escape is ending the input of an input method and goes no further.
    ends_input: bool,
}

impl EventEmitter<NoteBlocksEvent> for NoteBlocks {}

fn char_at(text: &str, byte: usize) -> usize {
    text.char_indices().take_while(|(at, _)| *at < byte).count()
}

fn byte_at(text: &str, place: usize) -> usize {
    text.char_indices().nth(place).map_or(text.len(), |(at, _)| at)
}

enum Part {
    Room(f32),
    Block(usize),
}

impl NoteBlocks {
    /// `scroll` is the handle of the scrolled area the blocks are in.
    pub fn new(blocks: Vec<NoteBlock>, scroll: ScrollHandle) -> Self {
        let mut view = Self {
            blocks: Vec::new(),
            rows: Vec::new(),
            next_key: 0,
            edit: BlockEdit::default(),
            previews: HashMap::new(),
            enabled: true,
            scroll,
            width: None,
            top: 0.0,
            font: Font::default(),
            focused: None,
            last: None,
            hovered: None,
            menu: None,
            menu_focus: None,
            menu_from: None,
            slash_scroll: ScrollHandle::new(),
            link: None,
            drop: None,
            pressed: false,
            pressed_block: None,
            choice: None,
            choice_focus: None,
            area: None,
            column: None,
            history: History::default(),
            pending: None,
            place: None,
            selection: None,
            caret: None,
            ends_input: false,
        };
        view.replace(blocks);
        view.history.clear();
        view
    }

    /// The blocks, at least one. A word that an input method is still putting together is left out.
    pub fn blocks(&self) -> &[NoteBlock] {
        &self.blocks
    }

    /// The blocks with the word an input method is still putting together: the note is about to be
    /// saved or closed. That word was not reported as a change, so compare with what is stored.
    pub fn take_blocks(&mut self, cx: &mut Context<Self>) -> Vec<NoteBlock> {
        self.take_marked(cx);
        self.blocks.clone()
    }

    /// Show what the program did to the note, and carry out what `edit` asks for: the place of the
    /// text cursor, the block to scroll to, the pictures the note has. `edit` learns which block had
    /// the text cursor last.
    pub fn sync(&mut self, blocks: Vec<NoteBlock>, edit: &mut BlockEdit, cx: &mut Context<Self>) {
        let (focus, scroll_to) = (edit.focus.take(), edit.scroll_to.take());
        let news = focus.is_some() || scroll_to.is_some() || self.edit.files != edit.files;
        let changed = self.replace(blocks);
        self.edit.focus = focus.or(self.edit.focus);
        self.edit.scroll_to = scroll_to.or(self.edit.scroll_to);
        self.show_wanted(cx);
        self.edit.files.clone_from(&edit.files);
        edit.current = self.edit.current;
        if news || changed {
            cx.notify();
        }
    }

    /// Unfold what hides the block that gets the text cursor or is scrolled to.
    fn show_wanted(&mut self, cx: &mut Context<Self>) {
        let wanted = [self.edit.focus.map(|(index, _)| index), self.edit.scroll_to];
        for index in wanted.into_iter().flatten() {
            let folded = hidden(&self.blocks).get(index) == Some(&true);
            if folded && reveal(&mut self.blocks, index) {
                self.rows.iter_mut().for_each(|row| row.lines = None);
                cx.emit(NoteBlocksEvent::Changed);
            }
        }
    }

    /// Block that had the text cursor last: pictures go in after it.
    pub fn current(&self) -> Option<usize> {
        self.edit.current
    }

    /// Put pasted `text` where the text cursor is.
    pub fn insert_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.choice.is_some() {
            return self.replace_chosen(paste_blocks(text), window, cx);
        }
        let Some((index, field)) = self.acting(window, cx) else { return };
        if self.is_paste_of_blocks(index, text) {
            let (from, to) = Self::selected(&field, cx);
            self.apply(Op::Paste { index, from, to, text: text.to_owned() }, window, cx);
        } else {
            field.update(cx, |field, cx| field.replace(text.to_owned(), window, cx));
        }
    }

    /// Whether `text` pasted into the block at `index` brings blocks of its own.
    fn is_paste_of_blocks(&self, index: usize, text: &str) -> bool {
        self.blocks[index].kind != BlockKind::Code && text.trim_matches(['\r', '\n']).contains('\n')
    }

    /// Pictures of image blocks by relative path.
    pub fn set_previews(&mut self, previews: HashMap<String, Arc<RenderImage>>, cx: &mut Context<Self>) {
        self.previews = previews;
        cx.notify();
    }

    /// The same, when other pictures are there than last time.
    pub fn show_previews(&mut self, previews: &HashMap<String, Arc<RenderImage>>, cx: &mut Context<Self>) {
        let same = previews.len() == self.previews.len()
            && previews
                .iter()
                .all(|(path, image)| self.previews.get(path).is_some_and(|shown| Arc::ptr_eq(shown, image)));
        if !same {
            self.set_previews(previews.clone(), cx);
        }
    }

    /// A note in the trash is only shown.
    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.enabled != enabled {
            self.enabled = enabled;
            cx.notify();
        }
    }

    /// The scrolled area around the blocks.
    pub(super) fn scroll(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// The text field of the block at `index` once it was drawn, for tests.
    pub fn field(&self, index: usize) -> Option<&Entity<TextareaState>> {
        self.rows.get(index)?.field.as_ref().map(|field| &field.state)
    }

    /// Blocks with a text field so far, for tests.
    pub fn field_count(&self) -> usize {
        self.rows.iter().filter(|row| row.field.is_some()).count()
    }

    /// Block with the text cursor, for tests.
    pub fn focused_block(&self) -> Option<usize> {
        self.place_of(self.focused?)
    }

    /// Block with the "/" menu, for tests.
    pub fn slash_block(&self) -> Option<usize> {
        self.edit.slash
    }

    pub(super) fn key(&self, index: usize) -> u64 {
        self.rows[index].key
    }

    pub(super) fn place_of(&self, key: u64) -> Option<usize> {
        self.rows.iter().position(|row| row.key == key)
    }

    fn new_row(&mut self) -> Row {
        self.next_key += 1;
        Row { key: self.next_key, field: None, lines: None }
    }

    /// Returns whether the blocks are others now.
    fn replace(&mut self, mut blocks: Vec<NoteBlock>) -> bool {
        if blocks.is_empty() {
            blocks.push(NoteBlock::default());
        }
        let changed = blocks != self.blocks;
        if changed {
            let before = std::mem::replace(&mut self.blocks, blocks);
            self.history.changed(&before, &self.blocks, None, None);
            self.follow(&before);
        }
        changed
    }

    /// Give every block its row again after the blocks were `before`: a text that is still there
    /// keeps its row wherever it went, and the others take the rows that are left in order.
    fn follow(&mut self, before: &[NoteBlock]) {
        let after = &self.blocks;
        let head = before.iter().zip(after).take_while(|(old, new)| old == new).count();
        let rest = before.len().min(after.len()) - head;
        let ends = before.iter().rev().zip(after.iter().rev()).take(rest);
        let tail = ends.take_while(|(old, new)| old == new).count();
        let (old, new) = (&before[head..before.len() - tail], head..after.len() - tail);
        let mut spare: Vec<_> = self.rows.splice(head..before.len() - tail, []).map(Some).collect();
        let mut places: HashMap<&str, VecDeque<usize>> = HashMap::new();
        for (place, block) in old.iter().enumerate() {
            places.entry(&block.text).or_default().push_back(place);
        }
        let same = |index: usize| places.get_mut(self.blocks[index].text.as_str()).and_then(VecDeque::pop_front);
        let same: Vec<_> = new.clone().map(same).collect();
        let mut left = (0..old.len()).filter(|place| !same.contains(&Some(*place))).collect::<VecDeque<_>>();
        let mut rows = Vec::with_capacity(new.len());
        for (index, same) in new.zip(same) {
            let place = same.or_else(|| left.pop_front());
            let row = place.and_then(|place| Some((spare[place].take()?, &old[place])));
            let (mut row, was) = row.map_or_else(|| (self.new_row(), None), |(row, was)| (row, Some(was)));
            let is = &self.blocks[index];
            if !is.kind.has_text() {
                row.field = None;
            }
            if let Some(field) = row.field.as_mut().filter(|_| was.is_none_or(|was| was.text != is.text)) {
                field.marked_for = None;
                if was.is_none_or(|was| shown(was) != shown(is)) {
                    field.stale = true;
                    field.taken = None;
                }
            }
            row.lines = None;
            rows.push(row);
        }
        self.rows.splice(head..head, rows);
        let gone = |key: &u64| !self.rows.iter().any(|row| row.key == *key);
        self.focused = self.focused.filter(|key| !gone(key));
        self.last = self.last.filter(|key| !gone(key));
        self.menu = self.menu.filter(|menu| !gone(&menu.key));
        self.link = self.link.take().filter(|link| !gone(&link.key));
        if self.chosen_blocks().is_none() {
            self.choice = None;
        }
    }

    /// Take the word an input method is still putting together, which its field does not report
    /// before it is done. Returns whether there was one.
    fn take_marked(&mut self, cx: &Context<Self>) -> bool {
        let Some(index) = self.focused_block() else { return false };
        let key = self.rows[index].key;
        let Some(field) = self.rows[index].field.as_mut().filter(|field| !field.stale) else { return false };
        let state = field.state.read(cx);
        let (text, caret) = (state.value(), char_at(&state.value(), state.cursor()));
        let block = &mut self.blocks[index];
        if !state.is_composing() || *text == *shown(block) {
            return false;
        }
        let old = block.clone();
        let base = field.taken.get_or_insert_with(|| old.text.clone());
        let pending = self.pending.as_ref().filter(|(of, _)| *of == key).map(|(_, pending)| pending);
        block.text = match block.kind {
            BlockKind::Code => text.to_string(),
            _ => note_rich::typed(base, &text, caret, pending).text,
        };
        let before = self.place.filter(|(of, _)| *of == key).map(|(_, place)| (index, place));
        self.history.typed(index, old, block, before, Some((index, caret)));
        self.place = Some((key, caret));
        true
    }

    /// The same when the text loses the keys.
    pub(super) fn finish_word(&mut self, cx: &mut Context<Self>) {
        if self.take_marked(cx) {
            cx.emit(NoteBlocksEvent::Changed);
        }
    }

    /// Give the block at `index` the keys, with the text cursor after `place` letters.
    pub(super) fn put_cursor(
        &mut self,
        index: usize,
        place: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_word(cx);
        self.edit.focus = Some((index, place));
        self.settle(window, cx);
        cx.notify();
    }

    /// Carry out `op`, which came from a key or a menu.
    pub(super) fn apply(&mut self, op: Op, window: &mut Window, cx: &mut Context<Self>) {
        self.carry_out(op, false, window, cx);
    }

    /// The same with the selected text left as it is.
    pub(super) fn apply_in_place(&mut self, op: Op, window: &mut Window, cx: &mut Context<Self>) {
        self.carry_out(op, true, window, cx);
    }

    fn carry_out(&mut self, op: Op, stays: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.enabled {
            return;
        }
        let typed = self.take_marked(cx);
        let changed = self.change(op);
        let hidden = hidden(&self.blocks);
        let writes = |index: usize| self.blocks[index].kind.has_text() && !hidden[index];
        if stays && self.focused_block().is_some_and(writes) {
            self.edit.focus = None;
        }
        if changed || typed {
            cx.emit(NoteBlocksEvent::Changed);
        }
        self.settle(window, cx);
        cx.notify();
    }

    /// The text cursor as undo keeps it.
    fn caret_now(&self) -> Caret {
        let (key, place) = self.place?;
        Some((self.place_of(key)?, place))
    }

    /// Bring the fields up to date at once: the next key may come before the next frame.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(width) = self.width else { return };
        for index in 0..self.rows.len() {
            if self.rows[index].field.as_ref().is_some_and(|field| field.stale) {
                self.prepare(index, width, window, cx);
            }
        }
        if let Some(field) = self.place_cursor(width, window, cx) {
            field.update(cx, |field, cx| field.focus(window, cx));
        }
    }

    /// Returns whether the blocks are others now.
    fn change(&mut self, op: Op) -> bool {
        let (before, caret) = (self.blocks.clone(), self.caret_now());
        self.edit.apply(&mut self.blocks, op);
        if before == self.blocks {
            return false;
        }
        self.follow(&before);
        if self.edit.focus.is_none() {
            let hidden = hidden(&self.blocks);
            if let Some(index) = self.focused_block().filter(|index| hidden[*index]) {
                self.edit.focus = (0..index).rev().find(|at| !hidden[*at]).map(|at| (at, None));
            }
        }
        let place = |(index, place): (usize, Option<usize>)| {
            let end = || self.blocks.get(index).map_or(0, |block| shown(block).chars().count());
            (index, place.unwrap_or_else(end))
        };
        let after = self.edit.focus.map(place).or_else(|| self.caret_now());
        self.history.changed(&before, &self.blocks, caret, after);
        self.pending = None;
        true
    }

    /// Take the last step back, or do it again.
    fn undo(&mut self, again: bool, window: &mut Window, cx: &mut Context<Self>) {
        let composing = |field: &Entity<TextareaState>| field.read(cx).is_composing();
        let focused = self.focused_block().filter(|index| !self.field(*index).is_some_and(composing));
        if focused.is_none() && self.choice.is_none() {
            return;
        }
        cx.stop_propagation();
        if !self.enabled {
            return;
        }
        let before = self.blocks.clone();
        let steps = &mut self.history;
        let caret = if again { steps.redo(&mut self.blocks) } else { steps.undo(&mut self.blocks) };
        let Some(caret) = caret else { return };
        self.follow(&before);
        self.edit.slash = None;
        self.pending = None;
        let (index, place) = caret.map_or((focused.unwrap_or(0), None), |(index, place)| (index, Some(place)));
        let index = index.min(self.blocks.len() - 1);
        self.edit.focus = (caret.is_some() || self.focused.is_none()).then_some((index, place));
        self.show_wanted(cx);
        cx.emit(NoteBlocksEvent::Changed);
        self.settle(window, cx);
        cx.notify();
    }

    /// A click elsewhere closes the "/" menu; one in its text does not.
    pub(super) fn clicked_beside_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let field = self.edit.slash.and_then(|index| self.field(index));
        if !field.is_some_and(|field| field.read(cx).input_bounds().contains(&at)) {
            self.edit.slash = None;
            cx.notify();
        }
    }

    pub(super) fn tick(&mut self, key: u64, cx: &mut Context<Self>) {
        let Some(index) = self.place_of(key).filter(|_| self.enabled) else { return };
        self.take_marked(cx);
        let (old, caret) = (self.blocks[index].clone(), self.caret_now());
        self.blocks[index].checked = !old.checked;
        self.history.block(index, old, self.blocks[index].clone(), caret, caret);
        cx.emit(NoteBlocksEvent::Changed);
        cx.notify();
    }

    fn field_event(&mut self, key: u64, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.place_of(key) else { return };
        match event {
            InputEvent::Change => self.typed(index, window, cx),
            InputEvent::Focus => {
                self.focused = Some(key);
                self.last = Some(key);
                self.choice = None;
                self.edit.current = Some(index);
                self.edit.slash = self.edit.slash.filter(|open| *open == index);
            }
            InputEvent::Blur => {
                self.focused = self.focused.filter(|focused| *focused != key);
                self.edit.slash = self.edit.slash.filter(|open| *open != index);
                self.menu = self.menu.filter(|menu| !menu.in_bar);
            }
            InputEvent::PressEnter { .. } => {}
        }
        cx.notify();
    }

    /// The field of block `key` changed in some way. It does not report a word whose composition was
    /// given up.
    fn field_moved(&mut self, key: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.place_of(key) else { return };
        let Some(field) = self.rows[index].field.as_ref().filter(|field| !field.stale) else { return };
        let state = field.state.read(cx);
        if state.is_composing() {
            return;
        }
        if field.taken.is_some() {
            return self.typed(index, window, cx);
        }
        let (text, range) = (state.value(), state.selected_range());
        if self.focused == Some(key) && *text == *shown(&self.blocks[index]) {
            let caret = char_at(&text, state.cursor());
            self.place = Some((key, caret));
            self.pending = self.pending.take().filter(|(of, (at, _))| *of == key && *at == caret && range.is_empty());
            let selection = Some((key, range.start, range.end));
            if self.selection != selection {
                self.selection = selection;
                cx.notify();
            }
        }
    }

    /// A prefix that was there before, such as after undo, stays as it is.
    fn typed(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let row = &mut self.rows[index];
        let key = row.key;
        let Some(field) = row.field.as_mut().filter(|field| !field.stale) else { return };
        if !self.enabled {
            field.stale = true;
            return cx.notify();
        }
        let state = field.state.read(cx);
        let (text, caret) = (state.value(), char_at(&state.value(), state.cursor()));
        let (block, base) = (&mut self.blocks[index], field.taken.take());
        if base.is_none() && *text == *shown(block) {
            return;
        }
        let old = block.clone();
        let pending = self.pending.take().filter(|(of, _)| *of == key).map(|(_, pending)| pending);
        let mut now = caret;
        if block.kind == BlockKind::Code {
            block.text = text.to_string();
        } else {
            let typed = note_rich::typed(base.as_ref().unwrap_or(&old.text), &text, caret, pending.as_ref());
            block.text = typed.text;
            if let Some((_, caret)) = typed.shown {
                field.stale = true;
                row.lines = None;
                now = caret;
                self.edit.focus = Some((index, Some(caret)));
            }
            self.pending = typed.pending.map(|pending| (key, pending));
        }
        field.marked_for = None;
        let before = self.place.filter(|(of, _)| *of == key).map(|(_, place)| (index, place));
        self.place = Some((key, now));
        self.history.typed(index, old.clone(), block, before, Some((index, now)));
        let known = typed_shortcut(&old.text).is_some_and(|known| typed_shortcut(&block.text) == Some(known));
        let grew = shown(block).chars().count() > shown(&old).chars().count();
        let line = if grew { typed_line(block, index, now) } else { None };
        if grew {
            self.edit.typed_slash(block, index, now);
        }
        let read = block.clone();
        let op = line.or_else(|| self.edit.typed(block, index, known));
        if read != *block {
            field.stale = true;
            row.lines = None;
            self.pending = None;
            self.history.block(index, read, block.clone(), Some((index, now)), Some((index, 0)));
        }
        if let Some(op) = op {
            self.change(op);
        }
        self.settle(window, cx);
        cx.emit(NoteBlocksEvent::Changed);
        cx.notify();
    }

    /// The mouse button is up again: what it selected gets its bar.
    fn released(&mut self, cx: &mut Context<Self>) {
        self.pressed_block = None;
        if std::mem::take(&mut self.pressed) {
            cx.notify();
        }
    }

    /// The block that takes the keys now and its field, unless an input method needs them.
    pub(super) fn acting(&self, window: &Window, cx: &Context<Self>) -> Option<(usize, Entity<TextareaState>)> {
        let index = self.focused_block().filter(|_| self.enabled)?;
        let field = self.field(index)?;
        let state = field.read(cx);
        let ready = state.presentation().focus_handle().is_focused(window) && !state.is_composing();
        ready.then(|| (index, field.clone()))
    }

    /// Selected characters of `field`.
    pub(super) fn selected(field: &Entity<TextareaState>, cx: &App) -> (usize, usize) {
        let (range, text) = (field.read(cx).selected_range(), field.read(cx).value());
        (char_at(&text, range.start), char_at(&text, range.end))
    }

    /// Whether the "/" menu has the keys.
    pub(super) fn choosing(&self, index: usize) -> bool {
        self.edit.slash_open(index, &self.blocks[index])
    }

    /// The kinds the open "/" menu of block `index` shows.
    pub(super) fn slash_kinds(&self, index: usize) -> Option<Vec<BlockKind>> {
        self.edit.slash_query(index, &self.blocks[index]).map(|query| slash_matches(&query))
    }

    fn step_slash(&mut self, index: usize, step: isize, cx: &mut Context<Self>) {
        self.edit.slash_step(step, self.slash_kinds(index).map_or(0, |kinds| kinds.len()));
        self.slash_scroll.scroll_to_item(self.edit.slash_pick);
        cx.stop_propagation();
        cx.notify();
    }

    fn enter(&mut self, enter: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.choice_key(ChoiceKey::End, window, cx) {
            return;
        }
        let Some((index, field)) = self.acting(window, cx) else { return };
        if self.choosing(index) {
            if enter.shift {
                self.edit.slash = None;
                return;
            }
            let query = self.edit.slash_query(index, &self.blocks[index]).unwrap_or_default();
            if let Some(kind) = self.edit.slash_choice(&query) {
                cx.stop_propagation();
                if !enter.secondary {
                    self.apply(Op::Slash(index, kind), window, cx);
                }
                return;
            }
            self.edit.slash = None;
        }
        let ((from, to), block) = (Self::selected(&field, cx), &self.blocks[index]);
        if enter.secondary || (block.kind.enter_splits() && !enter.shift) {
            cx.stop_propagation();
            self.apply(Op::Split { index, from, to }, window, cx);
        }
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.choice_key(ChoiceKey::Remove, window, cx) {
            return;
        }
        let Some((index, field)) = self.acting(window, cx) else { return };
        let end = field.read(cx).value().chars().count();
        if self.choosing(index) || window.modifiers().modified() || Self::selected(&field, cx) != (end, end) {
            return;
        }
        cx.stop_propagation();
        self.apply(Op::MergeDown(index), window, cx);
    }

    fn backspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.choice_key(ChoiceKey::Remove, window, cx) {
            return;
        }
        let Some((index, field)) = self.acting(window, cx) else { return };
        if self.choosing(index) || window.modifiers().modified() || Self::selected(&field, cx) != (0, 0) {
            return;
        }
        cx.stop_propagation();
        let plain = self.blocks[index].kind == BlockKind::Text;
        self.apply(if plain { Op::MergeUp(index) } else { Op::DropKind(index) }, window, cx);
    }

    /// Where the text cursor of `field` is from the left, when it is in the first (`step` -1) or last
    /// (`step` 1) line on screen.
    fn end_line(field: &Entity<TextareaState>, step: isize, cx: &App) -> Option<Pixels> {
        let state = field.read(cx);
        let (caret, area) = (state.prepaint_caret_geometry()?.cursor_bounds().center(), state.input_bounds());
        let line = state.line_height().unwrap_or_default();
        let ends = if step < 0 { caret.y < area.top() + line } else { caret.y > area.bottom() - line };
        ends.then_some(caret.x)
    }

    /// The letter below or above `x` in the block at `index`, entered from the side of `step`.
    fn place_under(&self, index: usize, step: isize, x: Pixels, cx: &App) -> Option<usize> {
        let field = self.field(index)?.read(cx);
        let area = field.input_bounds();
        if area.size.height <= px(2.0) || self.rows[index].field.as_ref()?.stale {
            return None;
        }
        let y = if step < 0 { area.bottom() - px(1.0) } else { area.top() + px(1.0) };
        Some(char_at(&field.value(), field.index_for_mouse_position(point(x, y)).0))
    }

    fn step(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let out = if step < 0 { ChoiceKey::Start } else { ChoiceKey::End };
        if self.choice_key(out, window, cx) {
            return;
        }
        let Some((index, field)) = self.acting(window, cx) else { return };
        if self.choosing(index) {
            return self.step_slash(index, step, cx);
        }
        let (from, to) = Self::selected(&field, cx);
        let (ends, next) = (Self::end_line(&field, step, cx), text_neighbor(&self.blocks, index, step));
        if let (Some(x), Some(next), true) = (ends, next, from == to) {
            let key = self.rows[index].key;
            let x = self.column.filter(|(of, place, _)| (*of, *place) == (key, from)).map_or(x, |(.., x)| x);
            let edge = if step < 0 { None } else { Some(0) };
            cx.stop_propagation();
            self.put_cursor(next, self.place_under(next, step, x, cx).or(edge), window, cx);
            self.column = self.place.map(|(key, place)| (key, place, x));
            return;
        }
        let state = field.read(cx);
        let edge = if step < 0 { 0 } else { state.value().chars().count() };
        let at_edge = (from, to) == (edge, edge);
        if ends.is_some() && !at_edge {
            let at = if step < 0 { 0 } else { state.value().len() };
            cx.stop_propagation();
            return field.update(cx, |field, cx| field.set_selected_range(at..at, cx));
        }
        if at_edge {
            cx.stop_propagation();
            self.apply(if step < 0 { Op::FocusPrev(index) } else { Op::FocusNext(index) }, window, cx);
        }
    }

    /// Left (-1) and right (1) go on in the next block at the ends of a text.
    fn step_letter(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let out = if step < 0 { ChoiceKey::Start } else { ChoiceKey::End };
        if self.choice_key(out, window, cx) {
            return;
        }
        let Some((index, field)) = self.acting(window, cx) else { return };
        let edge = if step < 0 { 0 } else { field.read(cx).value().chars().count() };
        if Self::selected(&field, cx) == (edge, edge) && !self.choosing(index) {
            cx.stop_propagation();
            self.apply(if step < 0 { Op::FocusPrev(index) } else { Op::FocusNext(index) }, window, cx);
        }
    }

    /// Shift with the arrows chooses whole blocks once it leaves a text. Before that the key is left to
    /// the field.
    fn extend(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.choice_key(ChoiceKey::Extend(step), window, cx) {
            return;
        }
        let Some((index, field)) = self.acting(window, cx) else { return };
        let next = self.next_block(index, step).filter(|_| !self.choosing(index));
        if let (Some(_), Some(next)) = (Self::end_line(&field, step, cx), next) {
            cx.stop_propagation();
            self.choose_blocks(index, next, window, cx);
        }
    }

    /// All of the text, then all blocks.
    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.choice_key(ChoiceKey::All, window, cx) {
            return;
        }
        let Some((_, field)) = self.acting(window, cx) else { return };
        if Self::selected(&field, cx) == (0, field.read(cx).value().chars().count()) {
            cx.stop_propagation();
            self.choose_all(window, cx);
        }
    }

    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.choice_key(ChoiceKey::End, window, cx) {
            return;
        }
        let field = self.focused_block().and_then(|index| self.field(index));
        self.ends_input = field.is_some_and(|field| field.read(cx).is_composing());
        if self.link.is_some() {
            cx.stop_propagation();
            return self.close_link(window, cx);
        }
        if self.menu.take_if(|menu| menu.in_bar).is_some() {
            cx.stop_propagation();
            return cx.notify();
        }
        if self.acting(window, cx).is_some_and(|(index, _)| self.choosing(index)) {
            self.edit.slash = None;
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.enabled || self.link.is_some() {
            return;
        }
        let item = cx.read_from_clipboard();
        let is_file = |entry: &ClipboardEntry| !matches!(entry, ClipboardEntry::String(_));
        // A clipboard that cannot be read may hold a picture in a form only the page knows.
        if item.as_ref().is_none_or(|item| item.entries().iter().any(is_file)) {
            cx.stop_propagation();
            return cx.emit(NoteBlocksEvent::PasteFiles);
        }
        if self.choice_key(ChoiceKey::Paste, window, cx) {
            return;
        }
        let Some((index, field)) = self.acting(window, cx) else { return };
        let blocks = item.as_ref().and_then(copied_blocks).filter(|_| self.blocks[index].kind != BlockKind::Code);
        if let Some(blocks) = blocks {
            cx.stop_propagation();
            let ((from, to), blocks) = (Self::selected(&field, cx), self.with_own_pictures(blocks));
            return self.apply(Op::PasteBlocks { index, from, to, blocks }, window, cx);
        }
        let marked = item.as_ref().and_then(|item| item.metadata()?.strip_prefix(COPIED).map(str::to_owned));
        let marked = marked.filter(|_| self.blocks[index].kind != BlockKind::Code);
        let Some(text) = item.and_then(|item| item.text()) else { return };
        let (from, to) = Self::selected(&field, cx);
        let address = web_address(&text).filter(|_| from < to && text.trim().starts_with("http"));
        if let Some(address) = address {
            if self.style_text(index, (from, to), |rich| rich.link(from, to, Some(&address)), cx) {
                return cx.stop_propagation();
            }
        }
        if marked.is_some() || self.is_paste_of_blocks(index, &text) {
            cx.stop_propagation();
            self.insert_text(&marked.unwrap_or(text), window, cx);
        }
    }

    /// Copy the selected text with its marks. Text without any is left to the field.
    fn copy(&mut self, cut: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.choice_key(if cut { ChoiceKey::Cut } else { ChoiceKey::Copy }, window, cx) {
            return;
        }
        let Some((index, field)) = self.acting(window, cx) else { return };
        let (from, to) = Self::selected(&field, cx);
        let part = rich(&self.blocks[index]).slice(from, to);
        let (text, marked) = (part.text(), part.markdown());
        if text == marked || self.blocks[index].kind == BlockKind::Code {
            return;
        }
        cx.stop_propagation();
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(text, format!("{COPIED}{marked}")));
        if cut {
            field.update(cx, |field, cx| field.replace("", window, cx));
        }
    }

    /// Give the selected letters of the block at `index` other looks. Returns whether that worked:
    /// some texts cannot be written with these marks.
    pub(super) fn style_text(
        &mut self,
        index: usize,
        selected: (usize, usize),
        change: impl FnOnce(&mut note_rich::Rich),
        cx: &mut Context<Self>,
    ) -> bool {
        let block = &mut self.blocks[index];
        let mut text = rich(block);
        let was = text.text();
        change(&mut text);
        let new = NoteBlock { text: stored(&text, block.kind), ..block.clone() };
        if new == *block || shown(&new) != was {
            return new == *block;
        }
        let old = std::mem::replace(block, new.clone());
        self.history.block(index, old, new, Some((index, selected.1)), Some((index, selected.1)));
        if let Some(field) = &mut self.rows[index].field {
            field.marked_for = None;
        }
        self.rows[index].lines = None;
        cx.emit(NoteBlocksEvent::Changed);
        cx.notify();
        true
    }

    pub(super) fn mark(&mut self, marker: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((index, field)) = self.acting(window, cx) else { return };
        if self.blocks[index].kind == BlockKind::Code || self.choosing(index) {
            return;
        }
        let (from, to) = Self::selected(&field, cx);
        if from < to {
            self.style_text(index, (from, to), |rich| rich.toggle(from, to, marker), cx);
            return;
        }
        let key = self.rows[index].key;
        let known = self.pending.take().filter(|(of, (at, _))| *of == key && *at == from);
        let mut style = known.map(|(_, (_, style))| style).unwrap_or_else(|| {
            let before = from.checked_sub(1).and_then(|at| rich(&self.blocks[index]).style(at).cloned());
            let marks = before.unwrap_or_default().marks;
            Style { marks: crate::note_blocks::Marks { link: false, ..marks }, url: None }
        });
        style.toggle(marker);
        self.pending = Some((key, (from, style)));
        cx.notify();
    }

    fn tab(&mut self, step: i8, window: &mut Window, cx: &mut Context<Self>) {
        if self.choice_key(ChoiceKey::Indent(step), window, cx) {
            return;
        }
        cx.stop_propagation();
        match self.acting(window, cx) {
            Some((index, _)) if self.choosing(index) => {}
            Some((index, _)) if step > 0 || self.blocks[index].indent > 0 => {
                self.apply_in_place(Op::Indent(index, step), window, cx)
            }
            _ if step > 0 => window.focus_next(cx),
            _ => window.focus_prev(cx),
        }
    }

    /// Height in points of the block at `index`, drawn or not.
    pub(super) fn height(&mut self, index: usize, width: f32, window: &Window, cx: &App) -> f32 {
        let (block, row) = (&self.blocks[index], &mut self.rows[index]);
        let count = match row.lines {
            Some(lines) if lines.width == width => lines.count,
            _ => {
                let count = wrapped_lines(block, text_width(block, width), &self.font, window, cx);
                row.lines = Some(Lines { width, count });
                count
            }
        };
        block_height(block, count, width, &self.previews, window)
    }

    /// Bring the text field of the block at `index` up to date before it is drawn.
    fn prepare(&mut self, index: usize, width: f32, window: &mut Window, cx: &mut Context<Self>) {
        let block = &self.blocks[index];
        let kind = block.kind;
        if !kind.has_text() {
            return;
        }
        let ink = MarkInk::of_page(&palette(cx), kind == BlockKind::Todo && block.checked);
        let key = self.rows[index].key;
        let hint = placeholder(block, self.blocks.len() == 1, self.focused == Some(key));
        let is_new = self.rows[index].field.is_none();
        if is_new {
            let state = cx.new(|cx| TextareaState::new(window, cx).context_menu(false));
            let events = [
                cx.subscribe_in(&state, window, move |view, _, event, window, cx| {
                    view.field_event(key, event, window, cx)
                }),
                cx.observe_in(&state, window, move |view, _, window, cx| view.field_moved(key, window, cx)),
            ];
            self.rows[index].field =
                Some(Field { state, stale: true, marked_for: None, hint: "", taken: None, _events: events });
        }
        let (block, row) = (&self.blocks[index], &mut self.rows[index]);
        let Some(field) = &mut row.field else { return };
        let (stale, marked) = (std::mem::take(&mut field.stale), field.marked_for == Some((kind, ink)));
        let hinted = field.hint != hint;
        field.hint = hint;
        field.marked_for = Some((kind, ink));
        if stale || !marked || hinted {
            field.state.update(cx, |state, cx| {
                if stale {
                    state.set_value(shown(block), window, cx);
                }
                if stale || !marked {
                    state.set_decorations(typed_marks(&block.text, kind, ink, window), cx);
                }
                if hinted {
                    state.set_placeholder(hint, window, cx);
                }
            });
        }
        if is_new {
            let (font, size) = field_font(kind, &self.font, window, cx);
            let wrap = pt_px(text_width(block, width), window) + px(FIELD_SPARE);
            field.state.update(cx, |state, cx| {
                state.prewrap(font, size, wrap, cx);
                state.set_auto_grow(1, usize::MAX, cx);
            });
        }
        let count = field.state.read(cx).display_map().wrap_row_count().max(1);
        row.lines = Some(Lines { width, count });
    }

    /// Put the text cursor where the last change wants it. Returns the field to give the keys to.
    fn place_cursor(
        &mut self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TextareaState>> {
        let (index, place) = self.edit.focus.take()?;
        if !self.enabled || !self.blocks.get(index).is_some_and(|block| block.kind.has_text()) {
            return None;
        }
        self.prepare(index, width, window, cx);
        let field = self.field(index).cloned()?;
        let text = shown(&self.blocks[index]);
        let at = place.map_or(text.len(), |place| byte_at(&text, place));
        self.place = Some((self.rows[index].key, char_at(&text, at)));
        field.update(cx, |field, cx| field.set_selected_range(at..at, cx));
        self.focused = Some(self.rows[index].key);
        self.last = self.focused;
        self.choice = None;
        self.edit.current = Some(index);
        self.edit.slash = self.edit.slash.filter(|open| *open == index);
        self.caret = None;
        Some(field)
    }

    /// Scroll the block asked for to the top.
    fn scroll_to_block(&mut self, width: f32, window: &Window, cx: &App) {
        if self.scroll.bounds().size.height <= px(0.0) {
            return;
        }
        let Some(index) = self.edit.scroll_to.take().filter(|index| *index < self.blocks.len()) else { return };
        let hidden = hidden(&self.blocks);
        let above = (0..index).filter(|index| !hidden[*index]);
        let above: f32 = above.map(|index| self.height(index, width, window, cx) + GAP).sum();
        let mut offset = self.scroll.offset();
        offset.y = -(px(self.top) + pt_px(above, window));
        self.scroll.set_offset(offset);
    }

    /// Scroll as little as needed to see the block at `index`.
    pub(super) fn show_block(&mut self, index: usize, window: &Window, cx: &App) {
        let (Some(width), Some(area), view) = (self.width, self.area, self.scroll.bounds()) else { return };
        let hidden = hidden(&self.blocks);
        let above = (0..index).filter(|index| !hidden[*index]);
        let above: f32 = above.map(|index| self.height(index, width, window, cx) + GAP).sum();
        let top = area.top() + pt_px(above, window);
        let bottom = top + pt_px(self.height(index, width, window, cx), window);
        let by = if top < view.top() {
            view.top() - top
        } else {
            (view.bottom() - bottom).min(px(0.0)).max(view.top() - top)
        };
        if view.size.height > px(0.0) && by != px(0.0) {
            let offset = self.scroll.offset();
            self.scroll.set_offset(point(offset.x, offset.y + by));
        }
    }

    /// Which blocks to draw, and the room for the others.
    fn parts(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Vec<Part> {
        let unit = pt_px(1.0, window);
        let area = self.scroll.bounds();
        let (seen, view) = if area.size.height > px(0.0) {
            ((-self.scroll.offset().y - px(self.top)) / unit, area.size.height / unit)
        } else {
            (0.0, window.viewport_size().height / unit)
        };
        let (mut at, mut room, mut grown) = (0.0, 0.0, 0.0);
        let (mut parts, hidden) = (Vec::new(), hidden(&self.blocks));
        for index in (0..self.blocks.len()).filter(|index| !hidden[*index]) {
            let mut height = self.height(index, width, window, cx);
            let near = at + height > seen - OVERSCAN && at < seen + view + OVERSCAN;
            let key = self.rows[index].key;
            if near || self.last == Some(key) || self.menu.is_some_and(|menu| menu.key == key) {
                self.prepare(index, width, window, cx);
                let real = self.height(index, width, window, cx);
                if at + height <= seen {
                    grown += real - height;
                }
                height = real;
                if room > 0.0 {
                    parts.push(Part::Room(room - GAP));
                    room = 0.0;
                }
                parts.push(Part::Block(index));
            } else {
                room += height + GAP;
            }
            at += height + GAP;
        }
        if room > 0.0 {
            parts.push(Part::Room(room - GAP));
        }
        // What is on screen stays there when blocks above it turn out higher or lower.
        if grown != 0.0 {
            let offset = self.scroll.offset();
            self.scroll.set_offset(point(offset.x, offset.y - unit * grown));
        }
        parts
    }

    /// The blocks were laid out in `area`.
    fn laid_out(&mut self, area: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.area = Some(area);
        self.top = (area.origin.y - self.scroll.bounds().origin.y - self.scroll.offset().y).as_f32();
        let width = area.size.width / pt_px(1.0, window);
        if self.width != Some(width) || (self.edit.scroll_to.is_some() && self.scroll.bounds().size.height > px(0.0)) {
            self.width = Some(width);
            cx.defer_in(window, |_, _, cx| cx.notify());
        }
    }

    /// Scroll the text cursor into view after it moved.
    fn follow_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.focused else { return };
        let Some(field) = self.focused_block().and_then(|index| self.field(index)) else { return };
        let field = field.read(cx);
        let now = Some((key, field.cursor()));
        let (view, caret) = (self.scroll.bounds(), field.prepaint_caret_geometry());
        let Some(caret) = caret.filter(|_| self.caret != now && view.size.height > px(0.0)) else { return };
        self.caret = now;
        let (caret, room) = (caret.cursor_bounds(), pt_px(CARET_ROOM, window));
        let above = (view.top() + room - caret.top()).max(px(0.0));
        let below = (caret.bottom() + room - view.bottom()).max(px(0.0));
        if above > px(0.0) || below > px(0.0) {
            let offset = self.scroll.offset();
            self.scroll.set_offset(point(offset.x, offset.y + if above > px(0.0) { above } else { -below }));
            cx.defer_in(window, |_, _, cx| cx.notify());
        }
    }
}

impl Render for NoteBlocks {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let measure = canvas(
            move |area, window, cx| {
                view.update(cx, |view, cx| view.laid_out(area, window, cx));
                view
            },
            |_, view, window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() && event.pressed_button == Some(MouseButton::Left) {
                        view.update(cx, |view, cx| view.drag_choice(event, window, cx));
                    }
                });
            },
        );
        let page = div().relative().flex().flex_col().w_full().gap(pt(GAP));
        let page = page.child(measure.absolute().inset_0());
        self.font = window.text_style().font();
        let Some(width) = self.width else { return page.into_any_element() };
        self.scroll_to_block(width, window, cx);
        if let Some(field) = self.place_cursor(width, window, cx) {
            window.defer(cx, move |window, cx| field.update(cx, |field, cx| field.focus(window, cx)));
        }
        if !cx.has_active_drag() {
            self.drop = None;
        }
        let numbers = numbering(&self.blocks);
        let mut drawn = Vec::new();
        for part in self.parts(width, window, cx) {
            drawn.push(match part {
                Part::Room(height) => div().flex_none().h(pt(height)).into_any_element(),
                Part::Block(index) => self.row(index, numbers[index], width, window, cx).into_any_element(),
            });
        }
        let add = TextButton::new("note-block-add", Some(lucide::PLUS), "Thêm khối")
            .enabled(self.enabled)
            .tooltip(if cfg!(target_os = "macos") {
                "Tạo khối mới ở cuối (Cmd+Enter: khối mới dưới dòng đang gõ · Enter: xuống dòng trong khối)"
            } else {
                "Tạo khối mới ở cuối (Ctrl+Enter: khối mới dưới dòng đang gõ · Enter: xuống dòng trong khối)"
            })
            .on_click(cx.listener(|view, _, window, cx| view.apply(Op::Append, window, cx)));
        let view = cx.entity();
        let caret =
            canvas(move |_, window, cx| view.update(cx, |view, cx| view.follow_caret(window, cx)), |_, (), _, _| {});
        page.id(("note-blocks", cx.entity_id()))
            .key_context("NoteBlocks")
            .capture_action(cx.listener(|view, enter, window, cx| view.enter(enter, window, cx)))
            .capture_action(cx.listener(|view, _: &Backspace, window, cx| view.backspace(window, cx)))
            .capture_action(cx.listener(|view, _: &Delete, window, cx| view.delete(window, cx)))
            .capture_action(cx.listener(|view, _: &MoveLeft, window, cx| view.step_letter(-1, window, cx)))
            .capture_action(cx.listener(|view, _: &MoveRight, window, cx| view.step_letter(1, window, cx)))
            .capture_action(cx.listener(|view, by: &ExtendBlocks, window, cx| view.extend(by.0, window, cx)))
            .capture_action(cx.listener(|view, _: &SelectAll, window, cx| view.select_all(window, cx)))
            .capture_action(cx.listener(|view, _: &MoveUp, window, cx| view.step(-1, window, cx)))
            .capture_action(cx.listener(|view, _: &MoveDown, window, cx| view.step(1, window, cx)))
            .capture_action(cx.listener(|view, _: &Escape, window, cx| view.escape(window, cx)))
            .capture_action(cx.listener(|view, _: &Paste, window, cx| view.paste(window, cx)))
            .capture_action(cx.listener(|view, _: &Copy, window, cx| view.copy(false, window, cx)))
            .capture_action(cx.listener(|view, _: &Cut, window, cx| view.copy(true, window, cx)))
            .capture_action(cx.listener(|view, _: &Undo, window, cx| view.undo(false, window, cx)))
            .capture_action(cx.listener(|view, _: &Redo, window, cx| view.undo(true, window, cx)))
            .capture_action(cx.listener(|view, _: &IndentInline, window, cx| view.tab(1, window, cx)))
            .capture_action(cx.listener(|view, _: &OutdentInline, window, cx| view.tab(-1, window, cx)))
            .on_action(cx.listener(|view, _: &DuplicateBlock, window, cx| {
                if let Some((index, _)) = view.acting(window, cx) {
                    view.apply(Op::Duplicate(index), window, cx);
                }
            }))
            .capture_any_mouse_down(cx.listener(|view, _, _, cx| {
                view.pressed = true;
                view.drop_choice(cx);
                if view.menu.take_if(|menu| menu.in_bar).is_some() {
                    cx.notify();
                }
            }))
            .capture_any_mouse_up(cx.listener(|view, _, _, cx| view.released(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|view, _, _, cx| view.released(cx)))
            .on_drag_move::<BlockDrag>(cx.listener(|view, event, window, cx| view.drag_over(event, window, cx)))
            .on_drop::<BlockDrag>(cx.listener(|view, _, window, cx| view.drop_block(window, cx)))
            .on_action(cx.listener(|view, mark: &MarkText, window, cx| view.mark(mark.0, window, cx)))
            .on_action(cx.listener(|view, by: &MoveBlock, window, cx| {
                if let Some((index, _)) = view.acting(window, cx).filter(|(index, _)| !view.choosing(*index)) {
                    view.apply(Op::Move(index, by.0), window, cx);
                }
            }))
            // An Enter the field did not take would become a line break.
            .on_action(|_: &Enter, _, _| {})
            .on_action(cx.listener(|view, _: &Escape, _, cx| {
                if !std::mem::take(&mut view.ends_input) {
                    cx.propagate();
                }
            }))
            .children(drawn)
            .children(self.drop_line(cx))
            .children(self.choice_keys(cx))
            .child(div().flex().items_center().h(pt(21.0)).pl(pt(GUTTER)).child(add))
            .child(caret.absolute())
            .into_any_element()
    }
}
