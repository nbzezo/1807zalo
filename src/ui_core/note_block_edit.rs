//! Editing a note as blocks: where the cursor goes next, the "/" menu and every structural
//! change. Drawing the text fields and reading the keys is left to the frontend.

use std::collections::HashSet;

use super::lucide;
use super::note_board::preview;
use super::type_scale::TextRole;
use crate::note_blocks::{self, BlockKind, NoteBlock};
use crate::personal_notes::{MessageSource, NoteColor};

/// Longest text of one block on a card.
const PREVIEW_CHARS: usize = 200;
/// Lines of a block on a card; a text block may take as many as the card shows blocks.
const PREVIEW_LINES: usize = 4;
/// What the only, empty block of a note says.
pub const EMPTY_NOTE_HINT: &str = "Viết ghi chú… gõ “/” để chèn khối";

/// Icon of a kind in the "/" and block menus.
pub fn kind_icon(kind: BlockKind) -> Option<&'static str> {
    match kind {
        BlockKind::Text => Some(lucide::PENCIL),
        BlockKind::Todo => Some(lucide::SQUARE_CHECK),
        BlockKind::Bullet => Some(lucide::LIST),
        BlockKind::Numbered => Some(lucide::LIST_CHECKS),
        BlockKind::Quote => Some(lucide::QUOTE),
        BlockKind::Callout => Some(lucide::INFO),
        BlockKind::Code => Some(lucide::FILE_TEXT),
        BlockKind::Divider => Some(lucide::MINUS),
        BlockKind::Message => Some(lucide::MESSAGE_SQUARE),
        BlockKind::Image => Some(lucide::IMAGE),
        BlockKind::Heading1 | BlockKind::Heading2 | BlockKind::Heading3 => None,
    }
}

/// Text role of a kind in the editor, and whether it is semi-bold.
pub fn kind_role(kind: BlockKind) -> (TextRole, bool) {
    match kind {
        BlockKind::Heading1 => (TextRole::Heading, true),
        BlockKind::Heading2 => (TextRole::Title, true),
        BlockKind::Heading3 => (TextRole::Body, true),
        BlockKind::Code => (TextRole::Mono, false),
        _ => (TextRole::Body, false),
    }
}

/// Placeholder of an empty, focused block.
pub fn kind_hint(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Text => "Gõ “/” để chọn loại khối",
        BlockKind::Heading1 => "Tiêu đề 1",
        BlockKind::Heading2 => "Tiêu đề 2",
        BlockKind::Heading3 => "Tiêu đề 3",
        BlockKind::Bullet | BlockKind::Numbered => "Mục danh sách",
        BlockKind::Todo => "Việc cần làm",
        BlockKind::Quote => "Trích dẫn",
        BlockKind::Callout => "Điều cần lưu ý",
        BlockKind::Code => "Mã",
        BlockKind::Divider => "",
        BlockKind::Message => "Nội dung tin nhắn",
        BlockKind::Image => "Thêm chú thích ảnh",
    }
}

/// Placeholder shown in `block` now; `only` when the note has no other block.
pub fn placeholder(block: &NoteBlock, only: bool, focused: bool) -> &'static str {
    if !block.text.is_empty() {
        ""
    } else if block.kind == BlockKind::Image || focused {
        kind_hint(block.kind)
    } else if only {
        EMPTY_NOTE_HINT
    } else {
        ""
    }
}

/// One structural change. Positions in a text count characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Split {
        index: usize,
        from: usize,
        to: usize,
    },
    MergeUp(usize),
    Convert(usize, BlockKind),
    /// Backspace at the start of the text: plain text again, with the cursor still there.
    DropKind(usize),
    /// A kind picked in the "/" menu.
    Slash(usize, BlockKind),
    Move(usize, isize),
    Duplicate(usize),
    Remove(usize),
    InsertBelow {
        index: usize,
        slash: bool,
    },
    FocusPrev(usize),
    FocusNext(usize),
    Append,
    Color(usize, NoteColor),
    /// Multi-line text pasted over the selection `from..to`.
    Paste {
        index: usize,
        from: usize,
        to: usize,
        text: String,
    },
}

/// What the editor keeps besides the blocks.
#[derive(Default)]
pub struct BlockEdit {
    /// Block to focus next and where the cursor goes (`None`: the end).
    pub focus: Option<(usize, Option<usize>)>,
    /// Block whose "/" menu is open, and the highlighted entry.
    pub slash: Option<usize>,
    pub slash_pick: usize,
    /// Block to scroll into view next.
    pub scroll_to: Option<usize>,
    /// "Mở tin gốc" was clicked on a message block.
    pub open_source: Option<MessageSource>,
    /// Block that last had the cursor: pasted or dropped images go in after it.
    pub current: Option<usize>,
    /// Image attachments the note still has; a block whose image is gone says so.
    pub files: HashSet<String>,
    /// An image block was clicked.
    pub open_image: Option<String>,
}

/// Nearest block with text before (`step` -1) or after (`step` 1) `index`.
fn text_neighbor(blocks: &[NoteBlock], index: usize, step: isize) -> Option<usize> {
    if step < 0 {
        (0..index).rev().find(|at| blocks[*at].kind.has_text())
    } else {
        (index + 1..blocks.len()).find(|at| blocks[*at].kind.has_text())
    }
}

/// Whether an empty text is no reason to turn the block into something else: it still shows a
/// picture or the message it quotes.
fn holds_more_than_text(block: &NoteBlock) -> bool {
    matches!(block.kind, BlockKind::Image | BlockKind::Message)
}

impl BlockEdit {
    /// Focus block `index` with the cursor at its end.
    pub fn focus_end(&mut self, index: usize) {
        self.focus = Some((index, None));
    }

    /// Focus block `index` with the cursor at its end and scroll to it.
    pub fn show(&mut self, index: usize) {
        self.focus_end(index);
        self.scroll_to = Some(index);
    }

    /// Whether the "/" menu is open on `block`, the one at `index`.
    pub fn slash_open(&self, index: usize, block: &NoteBlock) -> bool {
        self.slash == Some(index) && block.text.starts_with('/')
    }

    /// Move the highlight of the "/" menu among `count` entries.
    pub fn slash_step(&mut self, step: isize, count: usize) {
        self.slash_pick = self.slash_pick.saturating_add_signed(step).min(count.saturating_sub(1));
    }

    /// The highlighted entry of the "/" menu for `query`.
    pub fn slash_choice(&self, query: &str) -> Option<BlockKind> {
        let matches = note_blocks::slash_matches(query);
        matches.get(self.slash_pick.min(matches.len().saturating_sub(1))).copied()
    }

    /// The text of `block` changed: open or close the "/" menu, or let a Markdown prefix change
    /// its kind. `busy`: another change of this block is already on its way.
    pub fn typed(&mut self, block: &mut NoteBlock, index: usize, busy: bool) -> Option<Op> {
        if block.text == "/" {
            self.slash = Some(index);
            self.slash_pick = 0;
        } else if self.slash == Some(index) {
            if !block.text.starts_with('/') {
                self.slash = None;
            }
        } else if !busy {
            return self.shortcut(block, index);
        }
        None
    }

    fn shortcut(&mut self, block: &mut NoteBlock, index: usize) -> Option<Op> {
        // Code keeps its "# " and "- ".
        let found = note_blocks::shortcut(&block.text).filter(|_| block.kind != BlockKind::Code)?;
        if found.kind == block.kind && found.kind != BlockKind::Text {
            return None;
        }
        if found.kind == BlockKind::Divider {
            return Some(Op::Slash(index, BlockKind::Divider));
        }
        block.kind = found.kind;
        block.checked = found.checked;
        block.text = block.text[found.len..].to_owned();
        self.focus = Some((index, Some(0)));
        None
    }

    /// Make block `index` a `kind` block, adding a text block after a new divider.
    fn convert(&mut self, blocks: &mut Vec<NoteBlock>, index: usize, kind: BlockKind) {
        let block = &mut blocks[index];
        block.kind = kind;
        if kind != BlockKind::Todo {
            block.checked = false;
        }
        if kind != BlockKind::Message {
            block.source = None;
        }
        if kind != BlockKind::Image {
            block.image = None;
        }
        if kind == BlockKind::Divider {
            block.text.clear();
            if blocks.get(index + 1).is_none_or(|next| !next.kind.has_text()) {
                blocks.insert(index + 1, NoteBlock::default());
            }
            self.focus = Some((index + 1, Some(0)));
        } else {
            self.focus_end(index);
        }
    }

    fn split(&mut self, blocks: &mut Vec<NoteBlock>, index: usize, from: usize, to: usize) {
        let block = &blocks[index];
        let kind = block.kind;
        if block.text.is_empty() && kind != BlockKind::Text && !holds_more_than_text(block) {
            self.convert(blocks, index, BlockKind::Text);
            return;
        }
        let chars: Vec<char> = block.text.chars().collect();
        let left: String = chars[..from.min(chars.len())].iter().collect();
        let right: String = chars[to.min(chars.len())..].iter().collect();
        blocks[index].text = left;
        let next_kind = if kind.continues() { kind } else { BlockKind::Text };
        blocks.insert(index + 1, NoteBlock::new(next_kind, right));
        self.focus = Some((index + 1, Some(0)));
    }

    fn merge_up(&mut self, blocks: &mut Vec<NoteBlock>, index: usize) {
        if index == 0 {
            return;
        }
        if !blocks[index - 1].kind.has_text() {
            blocks.remove(index - 1);
            self.focus = Some((index - 1, Some(0)));
            return;
        }
        let text = blocks.remove(index).text;
        let previous = &mut blocks[index - 1];
        let at = previous.text.chars().count();
        previous.text.push_str(&text);
        self.focus = Some((index - 1, Some(at)));
    }

    fn paste(&mut self, blocks: &mut Vec<NoteBlock>, index: usize, selection: (usize, usize), text: &str) {
        let mut pasted = note_blocks::paste_blocks(text);
        pasted.truncate(note_blocks::MAX_BLOCKS.saturating_sub(blocks.len()).max(1));
        let Some(first) = pasted.first().cloned() else {
            return;
        };
        let chars: Vec<char> = blocks[index].text.chars().collect();
        let from = selection.0.min(selection.1).min(chars.len());
        let to = selection.0.max(selection.1).min(chars.len());
        let left: String = chars[..from].iter().collect();
        let right: String = chars[to..].iter().collect();
        if left.is_empty() && right.is_empty() && !holds_more_than_text(&blocks[index]) {
            blocks[index] = first;
        } else {
            blocks[index].text = format!("{left}{}", first.text);
        }
        let end = index + pasted.len() - 1;
        for (offset, block) in pasted.into_iter().skip(1).enumerate() {
            blocks.insert(index + 1 + offset, block);
        }
        let last = &mut blocks[end];
        let at = last.text.chars().count();
        last.text.push_str(&right);
        self.slash = None;
        self.focus = Some((end, Some(at)));
        self.scroll_to = Some(end);
    }

    /// Apply `op` to `blocks`, which has the block `op` names. Keeps at least one block.
    pub fn apply(&mut self, blocks: &mut Vec<NoteBlock>, op: Op) {
        match op {
            Op::Split { index, from, to } => self.split(blocks, index, from, to),
            Op::MergeUp(index) => self.merge_up(blocks, index),
            Op::Convert(index, kind) => self.convert(blocks, index, kind),
            Op::DropKind(index) => {
                self.convert(blocks, index, BlockKind::Text);
                self.focus = Some((index, Some(0)));
            }
            Op::Color(index, color) => blocks[index].color = color,
            Op::Paste { index, from, to, text } => self.paste(blocks, index, (from, to), &text),
            Op::Slash(index, kind) => {
                blocks[index].text.clear();
                self.slash = None;
                self.convert(blocks, index, kind);
            }
            Op::Move(index, step) => {
                if let Some(target) = index.checked_add_signed(step).filter(|target| *target < blocks.len()) {
                    blocks.swap(index, target);
                    self.focus_end(target);
                }
            }
            Op::Duplicate(index) => {
                let copy = blocks[index].clone();
                blocks.insert(index + 1, copy);
                self.focus_end(index + 1);
            }
            Op::Remove(index) => {
                blocks.remove(index);
                if blocks.is_empty() {
                    blocks.push(NoteBlock::default());
                }
                self.focus_end(index.saturating_sub(1).min(blocks.len() - 1));
            }
            Op::InsertBelow { index, slash } => {
                blocks.insert(index + 1, NoteBlock::new(BlockKind::Text, if slash { "/" } else { "" }));
                self.focus_end(index + 1);
                if slash {
                    self.slash = Some(index + 1);
                    self.slash_pick = 0;
                }
            }
            Op::FocusPrev(index) => {
                if let Some(at) = text_neighbor(blocks, index, -1) {
                    self.focus_end(at);
                }
            }
            Op::FocusNext(index) => {
                if let Some(at) = text_neighbor(blocks, index, 1) {
                    self.focus = Some((at, Some(0)));
                }
            }
            Op::Append => {
                if !blocks.last().is_some_and(is_blank_text) {
                    blocks.push(NoteBlock::default());
                }
                self.focus_end(blocks.len() - 1);
            }
        }
    }
}

fn is_blank_text(block: &NoteBlock) -> bool {
    block.kind == BlockKind::Text && block.text.is_empty()
}

/// Put `block` at the end of `blocks`, in place of an empty last text block. Returns its index.
pub fn push_block(blocks: &mut Vec<NoteBlock>, block: NoteBlock) -> usize {
    if blocks.last().is_some_and(is_blank_text) {
        blocks.pop();
    }
    blocks.push(block);
    blocks.len() - 1
}

/// One block on a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewRow {
    /// Index of the block, which a click on its to-do box ticks.
    pub block: usize,
    pub kind: BlockKind,
    pub text: String,
    pub checked: bool,
    /// Its number in a numbered list.
    pub number: usize,
    pub role: TextRole,
    pub strong: bool,
    pub max_lines: usize,
}

/// The first blocks of a note on its card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CardPreview {
    pub rows: Vec<PreviewRow>,
    /// To-do blocks that did not fit.
    pub hidden_todos: usize,
}

impl CardPreview {
    pub fn of(blocks: &[NoteBlock], max_blocks: usize) -> Self {
        let mut card = Self::default();
        for ((index, block), number) in blocks.iter().enumerate().zip(note_blocks::numbering(blocks)) {
            if block.is_empty() && block.kind != BlockKind::Todo {
                continue;
            }
            if card.rows.len() >= max_blocks {
                card.hidden_todos += usize::from(block.kind == BlockKind::Todo);
                continue;
            }
            let (role, strong) = match block.kind {
                BlockKind::Heading1 | BlockKind::Heading2 => (TextRole::Title, true),
                BlockKind::Todo => (TextRole::Label, false),
                kind => kind_role(kind),
            };
            card.rows.push(PreviewRow {
                block: index,
                kind: block.kind,
                text: preview(&block.text, PREVIEW_CHARS),
                checked: block.kind == BlockKind::Todo && block.checked,
                number: number.unwrap_or(1),
                role,
                strong,
                max_lines: if block.kind == BlockKind::Text { max_blocks } else { PREVIEW_LINES },
            });
        }
        card
    }
}
