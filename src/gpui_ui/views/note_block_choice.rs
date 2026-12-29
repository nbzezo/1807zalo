//! Whole blocks chosen at once: by dragging from one text to another, with Shift and the arrows, or
//! with a second Ctrl+A. The keys go to a place of their own meanwhile, so no text changes.

use gpui::{
    div, App, ClipboardItem, Context, Div, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseMoveEvent, Pixels, Point, Styled, Window,
};

use super::note_block_row::GAP;
use super::note_blocks::NoteBlocks;
use crate::gpui_ui::theme::{palette, pt, pt_px};
use crate::note_blocks::{family_end, hidden, paste_blocks, to_markdown, BlockKind, NoteBlock};
use crate::ui_core::note_block_edit::{shown, text_neighbor, Op};

/// Tells blocks that were copied here from other text with extra data on the clipboard.
const COPIED: &str = "1807zalo-blocks:";
/// How much of the text below shows through the color of chosen blocks.
const TINT: f32 = 0.2;

/// The block the choice began at and the one it goes to now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Choice {
    from: u64,
    to: u64,
}

/// A key pressed while blocks are chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ChoiceKey {
    /// Back to the text at the start or end.
    Start,
    End,
    Extend(isize),
    All,
    Remove,
    Copy,
    Cut,
    Paste,
    Indent(i8),
}

/// The blocks that were copied from a note, if `item` holds some.
pub(super) fn copied_blocks(item: &ClipboardItem) -> Option<Vec<NoteBlock>> {
    let blocks: Vec<_> = serde_json::from_str(item.metadata()?.strip_prefix(COPIED)?).ok()?;
    (!blocks.is_empty()).then_some(blocks)
}

impl NoteBlocks {
    /// First and last chosen block, with what a folded one hides.
    pub fn chosen_blocks(&self) -> Option<(usize, usize)> {
        let choice = self.choice?;
        let (from, to) = (self.place_of(choice.from)?, self.place_of(choice.to)?);
        let last = from.max(to);
        let last = if self.blocks[last].folded { family_end(&self.blocks, last) - 1 } else { last };
        Some((from.min(to), last))
    }

    /// Choose the blocks from the one at `from` to the one at `to`.
    pub(super) fn choose_blocks(&mut self, from: usize, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        let choice = Choice { from: self.key(from), to: self.key(to) };
        if self.choice == Some(choice) || !self.enabled {
            return;
        }
        self.finish_word(cx);
        self.choice = Some(choice);
        self.edit.slash = None;
        self.choice_focus.get_or_insert_with(|| cx.focus_handle()).clone().focus(window, cx);
        cx.notify();
    }

    pub(super) fn drop_choice(&mut self, cx: &mut Context<Self>) {
        if self.choice.take().is_some() {
            cx.notify();
        }
    }

    /// Text cursor into the block at `index`, or the nearest one with text.
    fn leave_choice(&mut self, index: usize, place: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let near = || text_neighbor(&self.blocks, index, -1).or_else(|| text_neighbor(&self.blocks, index, 1));
        let index = if self.blocks[index].kind.has_text() { Some(index) } else { near() };
        self.drop_choice(cx);
        if let Some(index) = index {
            self.put_cursor(index, place, window, cx);
        }
    }

    /// Carry out a key when blocks are chosen. Returns whether some are.
    pub(super) fn choice_key(&mut self, key: ChoiceKey, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (Some((first, last)), Some(choice)) = (self.chosen_blocks(), self.choice) else { return false };
        cx.stop_propagation();
        match key {
            ChoiceKey::Start => self.leave_choice(first, Some(0), window, cx),
            ChoiceKey::End => {
                let hidden = hidden(&self.blocks);
                let last = (first..=last).rev().find(|at| !hidden[*at]).unwrap_or(first);
                self.leave_choice(last, None, window, cx);
            }
            ChoiceKey::Extend(step) => {
                let ends = self.place_of(choice.from).zip(self.place_of(choice.to));
                if let Some((from, to)) = ends.and_then(|(from, to)| Some((from, self.next_block(to, step)?))) {
                    self.choose_blocks(from, to, window, cx);
                    self.show_block(to, window, cx);
                }
            }
            ChoiceKey::All => self.choose_all(window, cx),
            ChoiceKey::Remove => self.replace_chosen(Vec::new(), window, cx),
            ChoiceKey::Copy | ChoiceKey::Cut => {
                self.copy_blocks(first, last, cx);
                if key == ChoiceKey::Cut {
                    self.replace_chosen(Vec::new(), window, cx);
                }
            }
            ChoiceKey::Paste => {
                let item = cx.read_from_clipboard();
                let blocks = item.as_ref().and_then(copied_blocks).map(|blocks| self.with_own_pictures(blocks));
                let text = || item.as_ref().and_then(ClipboardItem::text).map(|text| paste_blocks(&text));
                if let Some(blocks) = blocks.or_else(text).filter(|blocks| !blocks.is_empty()) {
                    self.replace_chosen(blocks, window, cx);
                }
            }
            ChoiceKey::Indent(step) => {
                self.apply(Op::IndentAll { from: first, to: last + 1, step }, window, cx);
            }
        }
        true
    }

    pub(super) fn choose_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hidden = hidden(&self.blocks);
        let last = (0..self.blocks.len()).rev().find(|at| !hidden[*at]).unwrap_or(0);
        self.choose_blocks(0, last, window, cx);
    }

    pub(super) fn replace_chosen(&mut self, with: Vec<NoteBlock>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((first, last)) = self.chosen_blocks() else { return };
        self.drop_choice(cx);
        self.apply(Op::Replace { from: first, to: last + 1, with }, window, cx);
    }

    /// The block on screen before (-1) or after (1) the one at `index`.
    pub(super) fn next_block(&self, index: usize, step: isize) -> Option<usize> {
        let hidden = hidden(&self.blocks);
        if step < 0 {
            (0..index).rev().find(|at| !hidden[*at])
        } else {
            (index + 1..self.blocks.len()).find(|at| !hidden[*at])
        }
    }

    /// Other programs get the text with list marks, notes the blocks themselves.
    fn copy_blocks(&self, first: usize, last: usize, cx: &mut Context<Self>) {
        let mut blocks = self.blocks[first..=last].to_vec();
        let level = blocks.iter().map(|block| block.indent).min().unwrap_or(0);
        blocks.iter_mut().for_each(|block| block.indent -= level);
        let plain: Vec<_> = blocks.iter().map(|block| NoteBlock { text: shown(block), ..block.clone() }).collect();
        let text = to_markdown(&plain);
        cx.write_to_clipboard(match serde_json::to_string(&blocks) {
            Ok(blocks) => ClipboardItem::new_string_with_metadata(text, format!("{COPIED}{blocks}")),
            Err(_) => ClipboardItem::new_string(text),
        });
    }

    /// `blocks` without pictures of another note, whose files are not here.
    pub(super) fn with_own_pictures(&self, mut blocks: Vec<NoteBlock>) -> Vec<NoteBlock> {
        for block in blocks.iter_mut().filter(|block| block.kind == BlockKind::Image) {
            if !block.image.as_ref().is_some_and(|path| self.edit.files.contains(path)) {
                (block.kind, block.image) = (BlockKind::Text, None);
            }
        }
        blocks
    }

    /// The left button is down on the text of one block and the pointer moved.
    pub(super) fn drag_choice(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let from = self.pressed_block.filter(|_| event.pressed_button == Some(MouseButton::Left));
        let Some(from) = from.and_then(|key| self.place_of(key)).filter(|_| !cx.has_active_drag()) else { return };
        let Some(to) = self.block_at(event.position, window, cx) else { return };
        if from != to {
            self.choose_blocks(from, to, window, cx);
        } else if self.choice.is_some() {
            self.drop_choice(cx);
            if let Some(field) = self.field(from).cloned() {
                field.update(cx, |field, cx| field.focus(window, cx));
            }
        }
    }

    /// The block on screen at the height of `at`, or the nearest one.
    fn block_at(&mut self, at: Point<Pixels>, window: &Window, cx: &App) -> Option<usize> {
        let (area, unit) = (self.area?, pt_px(1.0, window));
        let (y, width) = ((at.y - area.top()) / unit, area.size.width / unit);
        let hidden = hidden(&self.blocks);
        let (mut end, mut last) = (0.0, None);
        for index in (0..self.blocks.len()).filter(|index| !hidden[*index]) {
            end += self.height(index, width, window, cx) + GAP;
            last = Some(index);
            if y < end {
                break;
            }
        }
        last
    }

    /// Color over a chosen block.
    pub(super) fn choice_tint(&self, index: usize, left: f32, cx: &App) -> Option<Div> {
        let (first, last) = self.chosen_blocks()?;
        let tint = div().absolute().top_0().bottom_0().right_0().left(pt(left - 4.0)).rounded(pt(4.0));
        (first..=last).contains(&index).then(|| tint.bg(palette(cx).primary.opacity(TINT)))
    }

    /// What has the keys while blocks are chosen. It says it is a text field, so that the keys of one
    /// reach the page.
    pub(super) fn choice_keys(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        self.choice?;
        let focus: &FocusHandle = self.choice_focus.as_ref()?;
        let typed = cx.listener(|view, event: &KeyDownEvent, window, cx| {
            let keys = &event.keystroke;
            let held = keys.modifiers.control || keys.modifiers.alt || keys.modifiers.platform;
            let letter = keys.key_char.as_ref().filter(|text| !held && !text.chars().any(char::is_control));
            if let Some(letter) = letter.filter(|_| view.chosen_blocks().is_some()) {
                cx.stop_propagation();
                view.replace_chosen(vec![NoteBlock::new(BlockKind::Text, letter.as_str())], window, cx);
            }
        });
        Some(div().absolute().key_context("Input").track_focus(focus).on_key_down(typed))
    }
}
