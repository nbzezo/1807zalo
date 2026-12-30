//! Editing a note as blocks: where the cursor goes next, the "/" menu and every structural
//! change. Drawing the text fields and reading the keys is left to the frontend.

use std::collections::HashSet;

use super::lucide;
use super::note_board::preview;
use super::type_scale::TextRole;
use crate::note_blocks::{self, family_end, hidden, settle_levels, BlockKind, NoteBlock, Shortcut, MAX_INDENT};
use crate::note_rich::Rich;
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
        BlockKind::Text => Some(lucide::LETTER_T),
        BlockKind::Todo => Some(lucide::SQUARE_CHECK),
        BlockKind::Bullet => Some(lucide::LIST),
        BlockKind::Numbered => Some(lucide::LIST_ORDERED),
        BlockKind::Quote => Some(lucide::QUOTE),
        BlockKind::Callout => Some(lucide::INFO),
        BlockKind::Code => Some(lucide::CODE),
        BlockKind::Divider => Some(lucide::MINUS),
        BlockKind::Message => Some(lucide::MESSAGE_SQUARE),
        BlockKind::Image => Some(lucide::IMAGE),
        BlockKind::Toggle => Some(lucide::CHEVRON_RIGHT),
        BlockKind::Heading1 | BlockKind::Heading2 | BlockKind::Heading3 => None,
    }
}

/// What a kind is for, below its name in the "/" menu.
pub fn kind_about(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Text => "Viết như bình thường",
        BlockKind::Heading1 => "Tiêu đề lớn",
        BlockKind::Heading2 => "Tiêu đề vừa",
        BlockKind::Heading3 => "Tiêu đề nhỏ",
        BlockKind::Bullet => "Danh sách đơn giản",
        BlockKind::Numbered => "Danh sách có thứ tự",
        BlockKind::Todo => "Đánh dấu khi làm xong",
        BlockKind::Toggle => "Giấu nội dung con bên trong",
        BlockKind::Quote => "Lời của người khác",
        BlockKind::Callout => "Điều cần để ý",
        BlockKind::Code => "Giữ nguyên từng ký tự",
        BlockKind::Divider => "Ngăn hai phần",
        BlockKind::Message | BlockKind::Image => "",
    }
}

/// Text role of a kind in the editor, and whether it is semi-bold.
pub fn kind_role(kind: BlockKind) -> (TextRole, bool) {
    match kind {
        BlockKind::Heading1 => (TextRole::Heading, true),
        BlockKind::Heading2 => (TextRole::Title, true),
        BlockKind::Heading3 | BlockKind::Toggle => (TextRole::Body, true),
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
        BlockKind::Toggle => "Mục gập mở",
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

/// The text of `block` with its looks. Code has none.
pub fn rich(block: &NoteBlock) -> Rich {
    match block.kind {
        BlockKind::Code => Rich::plain_text(&block.text),
        _ => Rich::of(&block.text),
    }
}

/// The text of `block` as people see it.
pub fn shown(block: &NoteBlock) -> String {
    match block.kind {
        BlockKind::Code => block.text.clone(),
        _ => note_blocks::plain(&block.text),
    }
}

/// What to store for `rich` in a block of `kind`.
pub fn stored(rich: &Rich, kind: BlockKind) -> String {
    match kind {
        BlockKind::Code => rich.text(),
        _ => rich.markdown(),
    }
}

/// One structural change. Positions in a text count the characters people see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Split {
        index: usize,
        from: usize,
        to: usize,
    },
    /// The line `from..to` of a text becomes a block of its own, of the kind its prefix stands for.
    Line {
        index: usize,
        from: usize,
        to: usize,
        found: Shortcut,
    },
    MergeUp(usize),
    /// Delete at the end of the text: what is below comes up.
    MergeDown(usize),
    Convert(usize, BlockKind),
    /// Backspace at the start of the text: plain text again, with the cursor still there.
    DropKind(usize),
    /// A kind picked in the "/" menu.
    Slash(usize, BlockKind),
    /// Past the block of the same level before or after it, with all below it.
    Move(usize, isize),
    /// In front of the block at `to`, at another level, with all below it.
    MoveTo {
        index: usize,
        to: usize,
        indent: u8,
    },
    /// One level deeper (1) or back (-1), with all below it.
    Indent(usize, i8),
    /// Show or hide what is below.
    Fold(usize),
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
    /// The same with blocks that were copied.
    PasteBlocks {
        index: usize,
        from: usize,
        to: usize,
        blocks: Vec<NoteBlock>,
    },
    /// Put `with` in place of the blocks `from..to`.
    Replace {
        from: usize,
        to: usize,
        with: Vec<NoteBlock>,
    },
    /// The blocks `from..to` one level deeper (1) or back (-1).
    IndentAll {
        from: usize,
        to: usize,
        step: i8,
    },
}

/// What the editor keeps besides the blocks.
#[derive(Default)]
pub struct BlockEdit {
    /// Block to focus next and where the cursor goes (`None`: the end).
    pub focus: Option<(usize, Option<usize>)>,
    /// Block whose "/" menu is open, the letter of its text the "/" is, and the highlighted entry.
    pub slash: Option<usize>,
    pub slash_at: usize,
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

/// Nearest block with text on screen before (`step` -1) or after (`step` 1) `index`.
pub fn text_neighbor(blocks: &[NoteBlock], index: usize, step: isize) -> Option<usize> {
    let hidden = hidden(blocks);
    let fits = |at: &usize| blocks[*at].kind.has_text() && !hidden[*at];
    if step < 0 {
        (0..index).rev().find(fits)
    } else {
        (index + 1..blocks.len()).find(fits)
    }
}

/// The places a block dragged to between `above` and `below` can take: its least and its deepest
/// level.
pub fn drop_levels(above: Option<&NoteBlock>, below: Option<&NoteBlock>) -> (u8, u8) {
    let most = above.map_or(0, |above| (above.indent + 1).min(MAX_INDENT));
    (below.map_or(0, |below| below.indent).min(most), most)
}

/// Show the block at `index`: unfold what it is in. Returns whether something was folded.
pub fn reveal(blocks: &mut [NoteBlock], index: usize) -> bool {
    let Some(mut level) = blocks.get(index).map(|block| block.indent) else { return false };
    let mut opened = false;
    for block in blocks[..index].iter_mut().rev() {
        if block.indent < level {
            level = block.indent;
            opened |= std::mem::take(&mut block.folded);
        }
    }
    opened
}

/// Whether an empty text is no reason to turn the block into something else: it still shows a
/// picture or the message it quotes.
fn holds_more_than_text(block: &NoteBlock) -> bool {
    matches!(block.kind, BlockKind::Image | BlockKind::Message)
}

/// Whether a new block made at `from..to` takes the place of the last line of `block`, an empty one
/// with the cursor. Code may end with an empty line.
pub fn leaves_empty_line(block: &NoteBlock, from: usize, to: usize) -> bool {
    let text = shown(block);
    !block.kind.enter_splits()
        && block.kind != BlockKind::Code
        && from == to
        && from == text.chars().count()
        && text.ends_with('\n')
}

/// Whether one line of a `kind` block with several can become a block of its own.
fn parts_with_lines(kind: BlockKind) -> bool {
    is_heading(kind) || matches!(kind, BlockKind::Text | BlockKind::Quote | BlockKind::Callout)
}

fn is_heading(kind: BlockKind) -> bool {
    matches!(kind, BlockKind::Heading1 | BlockKind::Heading2 | BlockKind::Heading3)
}

/// The letters `from..to` of `text` that are the line with `caret`.
fn line_at(text: &[char], caret: usize) -> (usize, usize) {
    let from = text[..caret].iter().rposition(|letter| *letter == '\n').map_or(0, |at| at + 1);
    let to = text[caret..].iter().position(|letter| *letter == '\n').map_or(text.len(), |at| caret + at);
    (from, to)
}

/// The line of `block` whose Markdown prefix was finished at `caret`. Only for a text of several
/// lines: a single one is up to [`BlockEdit::typed`].
pub fn typed_line(block: &NoteBlock, index: usize, caret: usize) -> Option<Op> {
    let text: Vec<char> = shown(block).chars().collect();
    let takes = block.kind == BlockKind::Text || is_heading(block.kind);
    if !takes || !text.contains(&'\n') || caret > text.len() {
        return None;
    }
    let (from, to) = line_at(&text, caret);
    let line: String = text[from..to].iter().collect();
    let found = note_blocks::typed_shortcut(&line)?;
    (line[..found.len].chars().count() == caret - from).then_some(Op::Line { index, from, to, found })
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
        self.slash_query(index, block).is_some()
    }

    /// What follows the "/" of the open menu, up to the end of its line.
    pub fn slash_query(&self, index: usize, block: &NoteBlock) -> Option<String> {
        self.slash.filter(|open| *open == index)?;
        let text: Vec<char> = shown(block).chars().collect();
        let first = self.slash_at == 0 || text.get(self.slash_at - 1) == Some(&'\n');
        if !first || text.get(self.slash_at) != Some(&'/') {
            return None;
        }
        Some(text[self.slash_at + 1..line_at(&text, self.slash_at).1].iter().collect())
    }

    /// Open the menu when the line of `block` with `caret`, one of several, is now a "/".
    pub fn typed_slash(&mut self, block: &NoteBlock, index: usize, caret: usize) {
        let text: Vec<char> = shown(block).chars().collect();
        if parts_with_lines(block.kind) && text.contains(&'\n') && caret <= text.len() {
            let (from, to) = line_at(&text, caret);
            if text[from..to] == ['/'] && caret == to {
                self.open_slash(index, from);
            }
        }
    }

    fn open_slash(&mut self, index: usize, at: usize) {
        (self.slash, self.slash_at, self.slash_pick) = (Some(index), at, 0);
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
            self.open_slash(index, 0);
        } else if self.slash == Some(index) {
            if !self.slash_open(index, block) {
                self.slash = None;
            }
        } else if !busy {
            return self.shortcut(block, index);
        }
        None
    }

    fn shortcut(&mut self, block: &mut NoteBlock, index: usize) -> Option<Op> {
        // Code keeps its "# " and "- ". In a text of several lines only one of them changes.
        let whole = block.kind != BlockKind::Text || !block.text.contains('\n');
        let found = note_blocks::typed_shortcut(&block.text).filter(|_| block.kind != BlockKind::Code && whole)?;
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
        if kind == BlockKind::Code {
            block.text = shown(block);
        }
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
        if kind != BlockKind::Toggle {
            block.folded = false;
        }
        if kind == BlockKind::Divider {
            block.text.clear();
            if blocks.get(index + 1).is_none_or(|next| !next.kind.has_text()) {
                let below = NoteBlock { indent: blocks[index].indent, ..NoteBlock::default() };
                blocks.insert(index + 1, below);
            }
            self.focus = Some((index + 1, Some(0)));
        } else {
            self.focus_end(index);
        }
    }

    fn split(&mut self, blocks: &mut Vec<NoteBlock>, index: usize, from: usize, to: usize) {
        let block = &blocks[index];
        let (kind, text) = (block.kind, rich(block));
        if text.is_empty() && kind != BlockKind::Text && !holds_more_than_text(block) {
            if kind.continues() && block.indent > 0 {
                self.indent(blocks, index, -1);
            } else {
                self.convert(blocks, index, BlockKind::Text);
            }
            return;
        }
        let next_kind = if kind.continues() { kind } else { BlockKind::Text };
        if to == 0 && !text.is_empty() {
            // The block itself moves down with all it has.
            let above = NoteBlock { indent: block.indent, ..NoteBlock::new(next_kind, "") };
            blocks.insert(index, above);
            self.focus = Some((index + 1, Some(0)));
            return;
        }
        let left = if leaves_empty_line(block, from, to) { from.saturating_sub(1) } else { from };
        let (left, right) = (text.slice(0, left), text.slice(to, text.len()));
        let mut next = NoteBlock::new(next_kind, stored(&right, next_kind));
        next.indent = block.indent;
        let mut at = index + 1;
        if kind == BlockKind::Toggle {
            if block.folded {
                at = family_end(blocks, index);
            } else {
                next.kind = BlockKind::Text;
                next.indent = (block.indent + 1).min(MAX_INDENT);
            }
        } else if right.is_empty() && family_end(blocks, index) > at {
            next.indent = blocks[at].indent;
        }
        blocks[index].text = stored(&left, kind);
        blocks.insert(at, next);
        self.focus = Some((at, Some(0)));
    }

    /// Make the line `from..to` of block `index` a block as `found` says, without its prefix.
    fn line(&mut self, blocks: &mut Vec<NoteBlock>, index: usize, (from, to): (usize, usize), found: Shortcut) {
        let block = &blocks[index];
        let text = rich(block);
        let line = text.slice(from, to);
        let letters = line.text();
        let prefix = letters[..found.len].chars().count();
        let part = |text: Rich| NoteBlock { text: stored(&text, block.kind), ..block.clone() };
        let above = (from > 0).then(|| part(text.slice(0, from - 1)));
        let below = (to < text.len()).then(|| part(text.slice(to + 1, text.len())));
        let own = part(line.slice(prefix, line.len()));
        let at = index + usize::from(above.is_some());
        blocks.splice(index..=index, above.into_iter().chain([own]).chain(below));
        self.convert(blocks, at, found.kind);
        if found.kind != BlockKind::Divider {
            blocks[at].checked = found.checked;
            self.focus = Some((at, Some(0)));
        }
    }

    fn merge_down(&mut self, blocks: &mut Vec<NoteBlock>, index: usize) {
        let hidden = hidden(blocks);
        let Some(below) = (index + 1..blocks.len()).find(|at| !hidden[*at]) else { return };
        if is_blank_text(&blocks[index]) {
            blocks.remove(index);
            self.focus = Some((index, Some(0)));
        } else if !blocks[below].kind.has_text() {
            blocks.remove(below);
        } else if !holds_more_than_text(&blocks[below]) {
            let more = rich(&blocks.remove(below));
            let mut text = rich(&blocks[index]);
            let at = text.len();
            text.push(more);
            blocks[index].text = stored(&text, blocks[index].kind);
            self.focus = Some((index, Some(at)));
        }
    }

    fn replace(&mut self, blocks: &mut Vec<NoteBlock>, from: usize, to: usize, mut with: Vec<NoteBlock>) {
        with.truncate(note_blocks::MAX_BLOCKS.saturating_sub(blocks.len() - (to - from)));
        let count = with.len();
        blocks.splice(from..to, with);
        settle_levels(blocks);
        if blocks.is_empty() {
            blocks.push(NoteBlock::default());
        }
        let hidden = hidden(blocks);
        let last = (from + count).saturating_sub(1).min(blocks.len() - 1);
        let mut near = (0..=last).rev().chain(last + 1..blocks.len());
        match near.find(|at| blocks[*at].kind.has_text() && !hidden[*at]) {
            Some(at) => self.focus_end(at),
            None => {
                blocks.push(NoteBlock::default());
                self.focus_end(blocks.len() - 1);
            }
        }
    }

    fn merge_up(&mut self, blocks: &mut Vec<NoteBlock>, index: usize) {
        if blocks[index].indent > 0 {
            return self.indent(blocks, index, -1);
        }
        let hidden = hidden(blocks);
        let Some(above) = (0..index).rev().find(|at| !hidden[*at]) else { return };
        if !blocks[above].kind.has_text() {
            blocks.remove(above);
            self.focus = Some((index - 1, Some(0)));
            return;
        }
        let more = rich(&blocks.remove(index));
        let previous = &mut blocks[above];
        let mut text = rich(previous);
        let at = text.len();
        text.push(more);
        previous.text = stored(&text, previous.kind);
        self.focus = Some((above, Some(at)));
    }

    fn paste(
        &mut self,
        blocks: &mut Vec<NoteBlock>,
        index: usize,
        selection: (usize, usize),
        mut pasted: Vec<NoteBlock>,
    ) {
        pasted.truncate(note_blocks::MAX_BLOCKS.saturating_sub(blocks.len()).max(1));
        if pasted.is_empty() {
            return;
        }
        let level = blocks[index].indent;
        for block in &mut pasted {
            block.indent = (block.indent + level).min(MAX_INDENT);
        }
        let around = rich(&blocks[index]);
        let from = selection.0.min(selection.1).min(around.len());
        let to = selection.0.max(selection.1).min(around.len());
        let (mut left, right) = (around.slice(0, from), around.slice(to, around.len()));
        let mut end = index + pasted.len() - 1;
        let joins = |block: &NoteBlock| block.kind.has_text() && !holds_more_than_text(block);
        let replaced = left.is_empty() && right.is_empty() && !holds_more_than_text(&blocks[index]);
        if replaced {
            blocks[index] = pasted.remove(0);
        } else {
            if joins(&pasted[0]) {
                left.push(rich(&pasted.remove(0)));
            } else {
                end += 1;
            }
            blocks[index].text = stored(&left, blocks[index].kind);
        }
        blocks.splice(index + 1..index + 1, pasted);
        let is_new = replaced || end > index;
        if is_new && !joins(&blocks[end]) && (!right.is_empty() || !blocks[end].kind.has_text()) {
            end += 1;
            blocks.insert(end, NoteBlock { indent: level, ..NoteBlock::default() });
        }
        let last = &mut blocks[end];
        let mut text = rich(last);
        let at = text.len();
        text.push(right);
        last.text = stored(&text, last.kind);
        self.slash = None;
        self.focus = Some((end, Some(at)));
        self.scroll_to = Some(end);
    }

    /// Move the block at `index` and all below it one level deeper or back. The cursor stays.
    fn indent(&mut self, blocks: &mut [NoteBlock], index: usize, step: i8) {
        let deeper = |block: &NoteBlock| block.indent.checked_add_signed(step).filter(|level| *level <= MAX_INDENT);
        let family = index..family_end(blocks, index);
        let above = index.checked_sub(1).map(|above| blocks[above].indent + 1);
        let fits = above.is_some_and(|most| deeper(&blocks[index]).is_some_and(|level| level <= most));
        if fits && blocks[family.clone()].iter().all(|block| deeper(block).is_some()) {
            for block in &mut blocks[family] {
                block.indent = block.indent.saturating_add_signed(step);
            }
            reveal(blocks, index);
        }
    }

    /// Move the block at `index` and all below it past its neighbor of the same level.
    fn step(&mut self, blocks: &mut [NoteBlock], index: usize, step: isize) {
        let (level, end) = (blocks[index].indent, family_end(blocks, index));
        let to = if step < 0 {
            let above = (0..index).rev().find(|at| blocks[*at].indent <= level);
            let Some(above) = above.filter(|at| blocks[*at].indent == level) else { return };
            blocks[above..end].rotate_left(index - above);
            above
        } else {
            if blocks.get(end).is_none_or(|below| below.indent != level) {
                return;
            }
            let below = family_end(blocks, end);
            blocks[index..below].rotate_left(end - index);
            index + below - end
        };
        self.focus_end(to);
    }

    fn move_to(&mut self, blocks: &mut Vec<NoteBlock>, index: usize, to: usize, indent: u8) {
        let end = family_end(blocks, index);
        if to > index && to < end {
            return;
        }
        let from = blocks[index].indent;
        let mut family: Vec<_> = blocks.drain(index..end).collect();
        for block in &mut family {
            block.indent = (block.indent - from + indent).min(MAX_INDENT);
        }
        let to = if to >= end { to - family.len() } else { to };
        blocks.splice(to..to, family);
        settle_levels(blocks);
        reveal(blocks, to);
        self.focus_end(to);
    }

    /// Apply `op` to `blocks`, which has the block `op` names. Keeps at least one block.
    pub fn apply(&mut self, blocks: &mut Vec<NoteBlock>, op: Op) {
        match op {
            Op::Split { index, from, to } => self.split(blocks, index, from, to),
            Op::Line { index, from, to, found } => self.line(blocks, index, (from, to), found),
            Op::MergeUp(index) => self.merge_up(blocks, index),
            Op::MergeDown(index) => self.merge_down(blocks, index),
            Op::Convert(index, kind) => self.convert(blocks, index, kind),
            Op::DropKind(index) => {
                self.convert(blocks, index, BlockKind::Text);
                self.focus = Some((index, Some(0)));
            }
            Op::Color(index, color) => blocks[index].color = color,
            Op::Paste { index, from, to, text } => {
                self.paste(blocks, index, (from, to), note_blocks::paste_blocks(&text));
            }
            Op::PasteBlocks { index, from, to, blocks: pasted } => self.paste(blocks, index, (from, to), pasted),
            Op::Replace { from, to, with } => self.replace(blocks, from, to, with),
            Op::IndentAll { from, to, step } => {
                let end = family_end(blocks, to - 1);
                for block in &mut blocks[from..end] {
                    block.indent = block.indent.saturating_add_signed(step).min(MAX_INDENT);
                }
            }
            Op::Slash(index, kind) => {
                let query = self.slash_query(index, &blocks[index]);
                let query = query.filter(|_| shown(&blocks[index]).contains('\n'));
                self.slash = None;
                if let Some(query) = query {
                    // Only the line with the "/" becomes the new block.
                    let line = (self.slash_at, self.slash_at + 1 + query.chars().count());
                    self.line(blocks, index, line, Shortcut { kind, len: 1 + query.len(), checked: false });
                } else {
                    blocks[index].text.clear();
                    self.convert(blocks, index, kind);
                }
            }
            Op::Move(index, step) => {
                self.step(blocks, index, step);
            }
            Op::MoveTo { index, to, indent } => self.move_to(blocks, index, to, indent),
            Op::Indent(index, step) => self.indent(blocks, index, step),
            Op::Fold(index) => blocks[index].folded = blocks[index].kind == BlockKind::Toggle && !blocks[index].folded,
            Op::Duplicate(index) => {
                let end = family_end(blocks, index);
                let copy = blocks[index..end].to_vec();
                blocks.splice(end..end, copy);
                self.focus_end(end);
            }
            Op::Remove(index) => {
                blocks.drain(index..family_end(blocks, index));
                settle_levels(blocks);
                if blocks.is_empty() {
                    blocks.push(NoteBlock::default());
                }
                let hidden = hidden(blocks);
                let near = (0..index).rev().find(|at| !hidden[*at]).unwrap_or(0);
                self.focus_end(near);
            }
            Op::InsertBelow { index, slash } => {
                let folded = blocks[index].folded;
                let at = if folded { family_end(blocks, index) } else { index + 1 };
                let mut new = NoteBlock::new(BlockKind::Text, if slash { "/" } else { "" });
                let child = blocks.get(at).filter(|below| !folded && below.indent > blocks[index].indent);
                new.indent = child.map_or(blocks[index].indent, |child| child.indent);
                blocks.insert(at, new);
                self.focus_end(at);
                if slash {
                    self.open_slash(at, 0);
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
        settle_levels(blocks);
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
    pub indent: u8,
    pub folded: bool,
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
        let rows = blocks.iter().enumerate().zip(note_blocks::numbering(blocks)).zip(hidden(blocks));
        for (((index, block), number), hidden) in rows {
            if hidden && block.kind == BlockKind::Todo {
                card.hidden_todos += 1;
            }
            if hidden || (block.is_empty() && block.kind != BlockKind::Todo) {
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
                indent: block.indent,
                folded: block.folded,
                role,
                strong,
                max_lines: if block.kind == BlockKind::Text { max_blocks } else { PREVIEW_LINES },
            });
        }
        card
    }
}
