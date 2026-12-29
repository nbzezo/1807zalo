//! Note content as an ordered list of blocks, Notion style. The block list is stored next to
//! the note's plain `body` and `checklist`, which stay derived from it so search, stickies,
//! reminders and older builds keep reading the note.
//!
//! Inline marks live in the block text as Markdown markers (`**bold**`, `*italic*`,
//! `~~strike~~`, `` `code` ``, `[link](https://…)`); [`inline_spans`] splits them for display and
//! [`crate::note_rich`] edits the text without them.
//!
//! A block may stand below another one: it is a child of the nearest block before it with a
//! smaller [`NoteBlock::indent`].

use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::personal_notes::ChecklistItem;

/// Most blocks one note may hold.
pub const MAX_BLOCKS: usize = 2000;
/// Deepest a block may stand below others.
pub const MAX_INDENT: u8 = 6;
/// Spaces of one level in Markdown.
const INDENT: &str = "  ";

/// What one block is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BlockKind {
    #[default]
    Text,
    Heading1,
    Heading2,
    Heading3,
    Bullet,
    Numbered,
    Todo,
    Quote,
    Callout,
    Code,
    Divider,
    /// A Zalo message quoted into the note, linked to the original (see [`NoteBlock::source`]).
    Message,
    /// An image of the note's attachments shown in place ([`NoteBlock::image`]); the text is
    /// its caption.
    Image,
    /// A line that folds the blocks below it away ([`NoteBlock::folded`]). Stored as a bullet with
    /// one more field, so that older builds still read the note.
    Toggle,
}

impl BlockKind {
    /// Every kind, in the order of the "/" menu.
    pub const ALL: [BlockKind; 12] = [
        BlockKind::Text,
        BlockKind::Heading1,
        BlockKind::Heading2,
        BlockKind::Heading3,
        BlockKind::Todo,
        BlockKind::Bullet,
        BlockKind::Numbered,
        BlockKind::Toggle,
        BlockKind::Quote,
        BlockKind::Callout,
        BlockKind::Code,
        BlockKind::Divider,
    ];

    /// Vietnamese name, shown in the "/" and block menus.
    pub fn name(self) -> &'static str {
        match self {
            BlockKind::Text => "Văn bản",
            BlockKind::Heading1 => "Tiêu đề 1",
            BlockKind::Heading2 => "Tiêu đề 2",
            BlockKind::Heading3 => "Tiêu đề 3",
            BlockKind::Bullet => "Danh sách chấm",
            BlockKind::Numbered => "Danh sách số",
            BlockKind::Todo => "Việc cần làm",
            BlockKind::Quote => "Trích dẫn",
            BlockKind::Callout => "Khung lưu ý",
            BlockKind::Code => "Mã",
            BlockKind::Divider => "Đường kẻ",
            BlockKind::Message => "Tin nhắn Zalo",
            BlockKind::Image => "Ảnh",
            BlockKind::Toggle => "Mục gập mở",
        }
    }

    /// The Markdown shortcut that makes this kind, as a hint.
    pub fn hint(self) -> &'static str {
        match self {
            BlockKind::Text => "",
            BlockKind::Heading1 => "#",
            BlockKind::Heading2 => "##",
            BlockKind::Heading3 => "###",
            BlockKind::Bullet => "-",
            BlockKind::Numbered => "1.",
            BlockKind::Todo => "[]",
            BlockKind::Quote => ">",
            BlockKind::Callout => "!>",
            BlockKind::Code => "```",
            BlockKind::Divider => "---",
            BlockKind::Toggle => ">>",
            BlockKind::Message | BlockKind::Image => "",
        }
    }

    /// Unaccented words the "/" filter also matches.
    fn keywords(self) -> &'static str {
        match self {
            BlockKind::Text => "van ban text paragraph doan",
            BlockKind::Heading1 => "tieu de 1 h1 heading",
            BlockKind::Heading2 => "tieu de 2 h2 heading",
            BlockKind::Heading3 => "tieu de 3 h3 heading",
            BlockKind::Bullet => "danh sach cham bullet list",
            BlockKind::Numbered => "danh sach so numbered list",
            BlockKind::Todo => "viec can lam todo checkbox checklist",
            BlockKind::Quote => "trich dan quote",
            BlockKind::Callout => "khung luu y callout note",
            BlockKind::Code => "ma code",
            BlockKind::Divider => "duong ke divider line",
            BlockKind::Message => "tin nhan zalo message",
            BlockKind::Image => "anh image hinh",
            BlockKind::Toggle => "muc gap mo toggle an hien",
        }
    }

    /// Whether the block has text to edit.
    pub fn has_text(self) -> bool {
        self != BlockKind::Divider
    }

    /// Whether plain Enter starts a new block: the next paragraph or list item, or the text under
    /// a heading or picture. In every other kind Enter is a line break inside the block, as
    /// Shift+Enter is everywhere.
    pub fn enter_splits(self) -> bool {
        !matches!(self, BlockKind::Quote | BlockKind::Callout | BlockKind::Code | BlockKind::Message | BlockKind::Divider)
    }

    /// Whether Enter at the end of this block continues with the same kind.
    pub fn continues(self) -> bool {
        matches!(self, BlockKind::Bullet | BlockKind::Numbered | BlockKind::Todo | BlockKind::Toggle)
    }
}

/// One block of a note.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "StoredBlock", into = "StoredBlock")]
pub struct NoteBlock {
    pub kind: BlockKind,
    pub text: String,
    pub checked: bool,
    /// The conversation message a [`BlockKind::Message`] block quotes.
    pub source: Option<crate::personal_notes::MessageSource>,
    /// Attachment path (relative, as in `NoteAttachment::LocalCopy`) an image block shows.
    pub image: Option<String>,
    /// Background of the block, from the note paper colors.
    pub color: crate::personal_notes::NoteColor,
    /// How deep it stands below others.
    pub indent: u8,
    /// The blocks below this [`BlockKind::Toggle`] are out of sight.
    pub folded: bool,
}

/// A block as it is written to the database.
#[derive(Serialize, Deserialize)]
struct StoredBlock {
    kind: BlockKind,
    #[serde(default)]
    text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    checked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<crate::personal_notes::MessageSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image: Option<String>,
    #[serde(default, skip_serializing_if = "default_color")]
    color: crate::personal_notes::NoteColor,
    #[serde(default, skip_serializing_if = "not_indented")]
    indent: u8,
    /// Only on a [`BlockKind::Toggle`]: whether it is folded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fold: Option<bool>,
}

impl From<StoredBlock> for NoteBlock {
    fn from(block: StoredBlock) -> Self {
        let StoredBlock { kind, text, checked, source, image, color, indent, fold } = block;
        let kind = if fold.is_some() { BlockKind::Toggle } else { kind };
        Self { kind, text, checked, source, image, color, indent: indent.min(MAX_INDENT), folded: fold == Some(true) }
    }
}

impl From<NoteBlock> for StoredBlock {
    fn from(block: NoteBlock) -> Self {
        let NoteBlock { kind, text, checked, source, image, color, indent, folded } = block;
        let fold = (kind == BlockKind::Toggle).then_some(folded);
        Self { kind: if fold.is_some() { BlockKind::Bullet } else { kind }, text, checked, source, image, color, indent, fold }
    }
}

fn not_indented(indent: &u8) -> bool {
    *indent == 0
}

/// Whether a block color is the default (not stored).
fn default_color(color: &crate::personal_notes::NoteColor) -> bool {
    *color == crate::personal_notes::NoteColor::Default
}

impl NoteBlock {
    pub fn new(kind: BlockKind, text: impl Into<String>) -> Self {
        Self { kind, text: text.into(), ..Self::default() }
    }

    /// Whether its text is what the note says, not code or what a picture shows.
    pub fn has_words(&self) -> bool {
        !matches!(self.kind, BlockKind::Divider | BlockKind::Image | BlockKind::Code)
    }

    /// Whether the block shows nothing.
    pub fn is_empty(&self) -> bool {
        !matches!(self.kind, BlockKind::Divider | BlockKind::Image) && self.text.trim().is_empty()
    }
}

/// The lines of the plain body `block` stands for; none for a to-do. `number` is its place in a
/// numbered list.
fn body_lines(block: &NoteBlock, number: Option<usize>) -> Vec<String> {
    let text = block.text.as_str();
    let prefixed = |prefix: &str| text.split('\n').map(|line| format!("{prefix}{line}")).collect();
    match block.kind {
        BlockKind::Todo => Vec::new(),
        BlockKind::Text => prefixed(""),
        BlockKind::Heading1 => vec![format!("# {text}")],
        BlockKind::Heading2 => vec![format!("## {text}")],
        BlockKind::Heading3 => vec![format!("### {text}")],
        BlockKind::Bullet | BlockKind::Toggle => vec![format!("- {text}")],
        BlockKind::Numbered => vec![format!("{}. {text}", number.unwrap_or(1))],
        BlockKind::Quote => prefixed("> "),
        BlockKind::Callout => prefixed("!> "),
        BlockKind::Code => vec!["```".to_owned(), text.to_owned(), "```".to_owned()],
        BlockKind::Divider => vec!["---".to_owned()],
        BlockKind::Image => vec![if text.trim().is_empty() { "[Ảnh]".to_owned() } else { format!("[Ảnh] {text}") }],
        BlockKind::Message => {
            let mut lines: Vec<String> = prefixed("> ");
            if let Some(name) = block.source.as_ref().map(|source| source.display_name.trim()).filter(|name| !name.is_empty()) {
                lines.push(format!("> — {name}"));
            }
            lines
        }
    }
}

/// The plain body the blocks stand for: every block but to-dos, one Markdown line each. It must
/// stay what older builds derive from the same stored blocks, or they would rebuild the note from
/// it. So it has no levels and shows a toggle as a bullet.
pub fn to_body(blocks: &[NoteBlock]) -> String {
    let lines: Vec<String> = blocks.iter().zip(flat_numbering(blocks)).flat_map(|(block, number)| body_lines(block, number)).collect();
    lines.join("\n")
}

/// Every block as Markdown, to-dos and levels included (`[ ] ` / `[x] `, two spaces a level): a
/// task description, which has nothing else to hold them. [`from_markdown`] reads it back.
///
/// Nothing is written deeper than the plain text above it: read again, that would only be text with
/// spaces in front.
pub fn to_markdown(blocks: &[NoteBlock]) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut above = None;
    for (block, number) in blocks.iter().zip(numbering(blocks)) {
        let own = match block.kind {
            BlockKind::Todo => vec![format!("{} {}", if block.checked { "[x]" } else { "[ ]" }, block.text)],
            BlockKind::Toggle => vec![format!(">> {}", block.text)],
            _ => body_lines(block, number),
        };
        let level = match (block.kind, above) {
            (BlockKind::Code | BlockKind::Divider, _) => 0,
            (BlockKind::Text, Some(above)) => block.indent.min(above),
            _ => block.indent,
        };
        above = (block.kind == BlockKind::Text).then_some(level);
        lines.extend(own.into_iter().map(|line| format!("{}{line}", INDENT.repeat(level.into()))));
    }
    lines.join("\n")
}

/// The to-do blocks as the note's checklist.
pub fn checklist(blocks: &[NoteBlock]) -> Vec<ChecklistItem> {
    blocks
        .iter()
        .filter(|block| block.kind == BlockKind::Todo)
        .map(|block| ChecklistItem { text: block.text.clone(), checked: block.checked })
        .collect()
}

/// Blocks read from a plain body and checklist: Markdown line prefixes become their kinds,
/// each run of other lines one text block, and checklist items to-dos after them.
pub fn from_legacy(body: &str, items: &[ChecklistItem]) -> Vec<NoteBlock> {
    let mut blocks = parse(body, false);
    blocks.extend(items.iter().map(|item| NoteBlock { checked: item.checked, ..NoteBlock::new(BlockKind::Todo, item.text.clone()) }));
    blocks
}

/// Blocks of a text written by [`to_markdown`] or by people, with the levels of its lists.
pub fn from_markdown(text: &str) -> Vec<NoteBlock> {
    let mut blocks = parse(text, true);
    settle_levels(&mut blocks);
    blocks
}

/// The level a line starts at and the rest of it, when that is a list item or the like.
fn level_of(line: &str) -> Option<(u8, &str)> {
    let rest = line.trim_start_matches([' ', '\t']);
    let room = &line[..line.len() - rest.len()];
    let tabs = room.matches('\t').count();
    let level = tabs + (room.len() - tabs) / INDENT.len();
    let listed = shortcut(rest).is_some_and(|found| !matches!(found.kind, BlockKind::Code | BlockKind::Divider));
    (level > 0 && listed).then(|| (u8::try_from(level).unwrap_or(MAX_INDENT).min(MAX_INDENT), rest))
}

fn parse(body: &str, nested: bool) -> Vec<NoteBlock> {
    let mut blocks = Vec::new();
    if !body.is_empty() {
        let mut lines = body.split('\n');
        while let Some(line) = lines.next() {
            if line.trim_end() == "```" {
                let mut code = Vec::new();
                let mut closed = false;
                for inner in lines.by_ref() {
                    if inner.trim_end() == "```" {
                        closed = true;
                        break;
                    }
                    code.push(inner);
                }
                if closed {
                    blocks.push(NoteBlock::new(BlockKind::Code, code.join("\n")));
                } else {
                    push_text_line(&mut blocks, line);
                    for inner in code {
                        push_text_line(&mut blocks, inner);
                    }
                }
                continue;
            }
            let (indent, line) = level_of(line).filter(|_| nested).unwrap_or((0, line));
            match shortcut(line) {
                Some(found) if found.kind != BlockKind::Code && (nested || found.kind != BlockKind::Toggle) => {
                    let mut block = NoteBlock::new(found.kind, &line[found.len..]);
                    block.checked = found.checked;
                    block.indent = indent;
                    blocks.push(block);
                }
                _ if nested => push_nested_line(&mut blocks, line),
                _ => push_text_line(&mut blocks, line),
            }
        }
    }
    blocks
}

/// The same as [`push_text_line`] where a line may belong to the list item before it.
fn push_nested_line(blocks: &mut Vec<NoteBlock>, line: &str) {
    let spaces = line.len() - line.trim_start_matches(' ').len();
    let level = u8::try_from(spaces / INDENT.len()).unwrap_or(MAX_INDENT);
    let own = |level: u8| &line[INDENT.len() * usize::from(level)..];
    match blocks.last() {
        Some(last) if last.kind == BlockKind::Text && last.indent <= level => {
            let line = own(last.indent);
            push_text_line(blocks, line);
        }
        Some(last) if last.kind == BlockKind::Text || level > 0 => {
            let level = level.min(last.indent + 1).min(MAX_INDENT);
            blocks.push(NoteBlock { indent: level, ..NoteBlock::new(BlockKind::Text, own(level)) });
        }
        _ => push_text_line(blocks, line),
    }
}

/// Add a plain line to the text block at the end of `blocks`, or start one.
fn push_text_line(blocks: &mut Vec<NoteBlock>, line: &str) {
    match blocks.last_mut() {
        Some(last) if last.kind == BlockKind::Text => {
            last.text.push('\n');
            last.text.push_str(line);
        }
        _ => blocks.push(NoteBlock::new(BlockKind::Text, line)),
    }
}

/// Image blocks for `paths`, put after block `after` (in place of it when it is an empty text
/// block, at the end when `None`). Returns the index of the last image block.
pub fn insert_images(blocks: &mut Vec<NoteBlock>, after: Option<usize>, paths: Vec<String>) -> Option<usize> {
    let room = MAX_BLOCKS.saturating_sub(blocks.len());
    let images: Vec<NoteBlock> = paths.into_iter().take(room).map(|path| NoteBlock { image: Some(path), ..NoteBlock::new(BlockKind::Image, "") }).collect();
    if images.is_empty() {
        return None;
    }
    let count = images.len();
    let after = after.filter(|at| *at < blocks.len());
    let mut at = after.map_or(blocks.len(), |at| if blocks[at].folded { family_end(blocks, at) } else { at + 1 });
    let mut level = after.map_or(0, |at| blocks[at].indent);
    if at > 0 && blocks.get(at - 1).is_some_and(|block| block.kind == BlockKind::Text && block.text.is_empty()) {
        at -= 1;
        level = blocks.remove(at).indent;
    } else if let (Some(after), Some(below)) = (after, blocks.get(at)) {
        level = if at == after + 1 { level.max(below.indent) } else { level };
    }
    for (offset, mut block) in images.into_iter().enumerate() {
        block.indent = level;
        blocks.insert(at + offset, block);
    }
    Some(at + count - 1)
}

/// Blocks for text pasted into the editor: plain lines stay together in one text block,
/// Markdown prefixes (`# `, `- `, `[ ] `, ``` fences...) are recognized the same way as typed
/// shortcuts, and blank lines around those are dropped.
pub fn paste_blocks(text: &str) -> Vec<NoteBlock> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut blocks = from_markdown(text.trim_matches('\n'));
    blocks.retain(|block| block.kind != BlockKind::Text || !block.text.trim().is_empty());
    for block in blocks.iter_mut().filter(|block| block.kind == BlockKind::Text) {
        block.text = block.text.trim_matches('\n').to_owned();
    }
    blocks
}

/// Blocks that agree with `body` and `checklist`. Kept as they are when they still produce
/// both; when only the checklist changed item for item (ticked on a card or a sticky), its
/// items are copied into the to-do blocks in order. When the body changed too, the blocks before
/// and after the change stay; what is left is rebuilt with [`from_legacy`].
pub fn reconcile(blocks: &[NoteBlock], body: &str, items: &[ChecklistItem]) -> Vec<NoteBlock> {
    let derived = checklist(blocks);
    if blocks.is_empty() || derived.len() != items.len() {
        return from_legacy(body, items);
    }
    let mut blocks = blocks.to_vec();
    if derived != items {
        for (block, item) in blocks.iter_mut().filter(|block| block.kind == BlockKind::Todo).zip(items) {
            block.checked = item.checked;
            block.text.clone_from(&item.text);
        }
    }
    if to_body(&blocks) == body {
        return blocks;
    }
    around_change(&blocks, body).unwrap_or_else(|| from_legacy(body, items))
}

/// `blocks` with the ones whose lines changed in `body` rebuilt; `None` when no other block but
/// to-dos is left of them.
fn around_change(blocks: &[NoteBlock], body: &str) -> Option<Vec<NoteBlock>> {
    let lines: Vec<&str> = body.split('\n').collect();
    let texts: Vec<Vec<String>> = blocks
        .iter()
        .zip(flat_numbering(blocks))
        .map(|(block, number)| body_lines(block, number).iter().flat_map(|line| line.split('\n')).map(str::to_owned).collect())
        .collect();
    let (mut head, mut start) = (0, 0);
    while head < blocks.len() && lines[start..].len() >= texts[head].len() && lines[start..][..texts[head].len()] == texts[head][..] {
        start += texts[head].len();
        head += 1;
    }
    let (mut tail, mut end) = (blocks.len(), lines.len());
    while tail > head && end - start >= texts[tail - 1].len() && lines[end - texts[tail - 1].len()..end] == texts[tail - 1][..] {
        end -= texts[tail - 1].len();
        tail -= 1;
    }
    let is_todo = |block: &&NoteBlock| block.kind == BlockKind::Todo;
    if blocks[..head].iter().chain(&blocks[tail..]).all(|block| is_todo(&block)) {
        return None;
    }
    let mut merged = blocks[..head].to_vec();
    if start < end {
        merged.extend(from_legacy(&lines[start..end].join("\n"), &[]));
    }
    merged.extend(blocks[head..tail].iter().filter(is_todo).cloned());
    merged.extend_from_slice(&blocks[tail..]);
    (to_body(&merged) == body).then_some(merged)
}

/// The number of each numbered block in the plain body, where any other block starts a new list.
fn flat_numbering(blocks: &[NoteBlock]) -> Vec<Option<usize>> {
    let mut count = 0;
    blocks
        .iter()
        .map(|block| {
            count = if block.kind == BlockKind::Numbered { count + 1 } else { 0 };
            (count > 0).then_some(count)
        })
        .collect()
}

/// The number shown before each numbered block: counting restarts after any other block of its
/// level, while the blocks below an item do not end its list.
pub fn numbering(blocks: &[NoteBlock]) -> Vec<Option<usize>> {
    let mut counts = [0; MAX_INDENT as usize + 1];
    blocks
        .iter()
        .map(|block| {
            let level = usize::from(block.indent.min(MAX_INDENT));
            counts[level + 1..].fill(0);
            counts[level] = if block.kind == BlockKind::Numbered { counts[level] + 1 } else { 0 };
            (counts[level] > 0).then_some(counts[level])
        })
        .collect()
}

/// The end of the block at `index` with all below it.
pub fn family_end(blocks: &[NoteBlock], index: usize) -> usize {
    let below = blocks[index + 1..].iter().take_while(|block| block.indent > blocks[index].indent);
    index + 1 + below.count()
}

/// Whether each block is out of sight below a folded one.
pub fn hidden(blocks: &[NoteBlock]) -> Vec<bool> {
    let mut end = 0;
    (0..blocks.len())
        .map(|index| {
            let hidden = index < end;
            if !hidden && blocks[index].folded {
                end = family_end(blocks, index);
            }
            hidden
        })
        .collect()
}

/// Let no block stand more than one level below the one before it.
pub fn settle_levels(blocks: &mut [NoteBlock]) {
    let mut most = 0;
    for block in blocks {
        block.indent = block.indent.min(most);
        most = (block.indent + 1).min(MAX_INDENT);
    }
}

/// A Markdown shortcut typed at the start of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub kind: BlockKind,
    /// Bytes of the prefix to drop.
    pub len: usize,
    /// `[x] ` makes a ticked to-do.
    pub checked: bool,
}

/// The shortcut `text` starts with: `# `, `## `, `### `, `- `, `* `, `+ `, `1. `, `[] `,
/// `[ ] `, `[x] `, `> `, `>> `, `!> `, a whole ```` ``` ```` or `---`.
pub fn shortcut(text: &str) -> Option<Shortcut> {
    const PREFIXES: [(&str, BlockKind, bool); 14] = [
        ("### ", BlockKind::Heading3, false),
        ("## ", BlockKind::Heading2, false),
        ("# ", BlockKind::Heading1, false),
        ("- ", BlockKind::Bullet, false),
        ("* ", BlockKind::Bullet, false),
        ("+ ", BlockKind::Bullet, false),
        ("[] ", BlockKind::Todo, false),
        ("[ ] ", BlockKind::Todo, false),
        ("[x] ", BlockKind::Todo, true),
        ("[X] ", BlockKind::Todo, true),
        ("!> ", BlockKind::Callout, false),
        (">> ", BlockKind::Toggle, false),
        ("> ", BlockKind::Quote, false),
        ("```", BlockKind::Code, false),
    ];
    if text == "---" {
        return Some(Shortcut { kind: BlockKind::Divider, len: 3, checked: false });
    }
    if let Some((prefix, kind, checked)) = PREFIXES.iter().find(|(prefix, ..)| text.starts_with(prefix)) {
        if *kind == BlockKind::Code && text != "```" {
            return None;
        }
        return Some(Shortcut { kind: *kind, len: prefix.len(), checked: *checked });
    }
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=3).contains(&digits) && text[digits..].starts_with(". ") {
        return Some(Shortcut { kind: BlockKind::Numbered, len: digits + 2, checked: false });
    }
    None
}

/// [`shortcut`] with what people also type for a list: `1) ` and `• `. Stored text that starts like
/// this stays as it is.
pub fn typed_shortcut(text: &str) -> Option<Shortcut> {
    const DOT: &str = "• ";
    shortcut(text).or_else(|| {
        if text.starts_with(DOT) {
            return Some(Shortcut { kind: BlockKind::Bullet, len: DOT.len(), checked: false });
        }
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        let numbered = (1..=3).contains(&digits) && text[digits..].starts_with(") ");
        numbered.then_some(Shortcut { kind: BlockKind::Numbered, len: digits + 2, checked: false })
    })
}

/// Kinds whose name or keywords contain `query` (what follows "/"), in menu order.
pub fn slash_matches(query: &str) -> Vec<BlockKind> {
    let query = query.trim().to_lowercase();
    BlockKind::ALL
        .into_iter()
        .filter(|kind| query.is_empty() || kind.name().to_lowercase().contains(&query) || kind.keywords().contains(&query))
        .collect()
}

/// Inline marks of one piece of block text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
}

/// One run of block text with the same marks. `marker` runs are the `**`, `*`, `~~`, `` ` ``,
/// `[` and `](https://…)` characters themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub marks: Marks,
    pub marker: bool,
    /// Where the address of the link is.
    pub url: Option<Range<usize>>,
}

/// The link `text` has at its `[`, the byte at `start`: where its name ends, where its address is
/// and where it ends.
fn link_at(text: &str, start: usize) -> Option<(usize, Range<usize>, usize)> {
    let close = start + 1 + text[start + 1..].find(['[', ']', '\n'])?;
    let url = close + 2;
    let after = text[close..].strip_prefix("](")?;
    if close == start + 1 || !(after.starts_with("https://") || after.starts_with("http://")) {
        return None;
    }
    let len = after.find([')', ' ', '\n']).filter(|len| after[*len..].starts_with(')'))?;
    Some((close, url..url + len, url + len + 1))
}

/// Split `text` into runs by its inline Markdown marks. A marker counts only when it is
/// closed later on the same text; inside `` `code` `` no other mark applies.
///
/// Two stars that mark nothing are not one star that does: `**chào*` is still being typed.
pub fn inline_spans(text: &str) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let mut marks = Marks::default();
    let mut link: Option<(usize, Range<usize>, usize)> = None;
    let mut start = 0;
    let mut index = 0;
    let push = |spans: &mut Vec<Span>, range: Range<usize>, marks: Marks, marker: bool, url: Option<Range<usize>>| {
        if range.is_empty() {
            return;
        }
        match spans.last_mut() {
            Some(last) if last.marks == marks && last.marker == marker && last.url == url && last.range.end == range.start => last.range.end = range.end,
            _ => spans.push(Span { range, marks, marker, url }),
        }
    };
    let address = |link: &Option<(usize, Range<usize>, usize)>| link.as_ref().map(|(_, url, _)| url.clone());
    while index < text.len() {
        let rest = &text[index..];
        if let Some((_, url, end)) = link.take_if(|(close, ..)| *close == index) {
            push(&mut spans, start..index, marks, false, Some(url.clone()));
            push(&mut spans, index..end, marks, true, Some(url));
            marks.link = false;
            (index, start) = (end, end);
            continue;
        }
        if link.is_none() && !marks.code && rest.starts_with('[') {
            if let Some(found) = link_at(text, index) {
                push(&mut spans, start..index, marks, false, None);
                marks.link = true;
                link = Some(found);
                push(&mut spans, index..index + 1, marks, true, address(&link));
                index += 1;
                start = index;
                continue;
            }
        }
        let marker = if rest.starts_with('`') {
            Some("`")
        } else if marks.code {
            None
        } else if rest.starts_with("**") {
            Some("**")
        } else if rest.starts_with("~~") {
            Some("~~")
        } else if rest.starts_with('*') {
            Some("*")
        } else {
            None
        };
        let usable = marker.is_some_and(|marker| {
            let after = &rest[marker.len()..];
            *mark_flag(&mut marks.clone(), marker) || (after.contains(marker) && after.chars().next().is_some_and(|c| !c.is_whitespace()) && !after.starts_with(marker))
        });
        match marker {
            Some(marker) if usable => {
                push(&mut spans, start..index, marks, false, address(&link));
                let flag = mark_flag(&mut marks, marker);
                let closing = *flag;
                *flag = true;
                push(&mut spans, index..index + marker.len(), marks, true, address(&link));
                *mark_flag(&mut marks, marker) = !closing;
                index += marker.len();
                start = index;
            }
            Some(marker) => index += marker.len(),
            None => index += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    push(&mut spans, start..text.len(), marks, false, address(&link));
    spans
}

/// The flag of `marks` that `marker` switches.
fn mark_flag<'a>(marks: &'a mut Marks, marker: &str) -> &'a mut bool {
    match marker {
        "`" => &mut marks.code,
        "**" => &mut marks.bold,
        "~~" => &mut marks.strike,
        _ => &mut marks.italic,
    }
}

/// `text` without its inline mark characters.
pub fn plain(text: &str) -> String {
    inline_spans(text).into_iter().filter(|span| !span.marker).map(|span| &text[span.range]).collect()
}

/// Check stored blocks before a save.
///
/// # Errors
/// Fails with a Vietnamese message when the note holds too many blocks.
pub fn validate(blocks: &[NoteBlock]) -> anyhow::Result<()> {
    if blocks.len() > MAX_BLOCKS {
        anyhow::bail!("Ghi chú có quá nhiều khối (tối đa {MAX_BLOCKS}).");
    }
    Ok(())
}
