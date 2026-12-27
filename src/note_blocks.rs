//! Note content as an ordered list of blocks, Notion style. The block list is stored next to
//! the note's plain `body` and `checklist`, which stay derived from it so search, stickies,
//! reminders and older builds keep reading the note.
//!
//! Inline marks live in the block text as Markdown markers (`**bold**`, `*italic*`,
//! `~~strike~~`, `` `code` ``); [`inline_spans`] splits them for display.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::personal_notes::ChecklistItem;

/// Most blocks one note may hold.
pub const MAX_BLOCKS: usize = 2000;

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
}

impl BlockKind {
    /// Every kind, in the order of the "/" menu.
    pub const ALL: [BlockKind; 11] = [
        BlockKind::Text,
        BlockKind::Heading1,
        BlockKind::Heading2,
        BlockKind::Heading3,
        BlockKind::Todo,
        BlockKind::Bullet,
        BlockKind::Numbered,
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
        }
    }

    /// Whether the block has text to edit.
    pub fn has_text(self) -> bool {
        self != BlockKind::Divider
    }

    /// Whether plain Enter starts a new block: the next list item, or the text under a
    /// heading. In every other kind Enter is a line break inside the block.
    pub fn enter_splits(self) -> bool {
        self.continues() || matches!(self, BlockKind::Heading1 | BlockKind::Heading2 | BlockKind::Heading3)
    }

    /// Whether Enter at the end of this block continues with the same kind.
    pub fn continues(self) -> bool {
        matches!(self, BlockKind::Bullet | BlockKind::Numbered | BlockKind::Todo)
    }
}

/// One block of a note.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteBlock {
    pub kind: BlockKind,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub checked: bool,
    /// The conversation message a [`BlockKind::Message`] block quotes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<crate::personal_notes::MessageSource>,
    /// Attachment path (relative, as in `NoteAttachment::LocalCopy`) an image block shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Background of the block, from the note paper colors.
    #[serde(default, skip_serializing_if = "default_color")]
    pub color: crate::personal_notes::NoteColor,
}

/// Whether a block color is the default (not stored).
fn default_color(color: &crate::personal_notes::NoteColor) -> bool {
    *color == crate::personal_notes::NoteColor::Default
}

impl NoteBlock {
    pub fn new(kind: BlockKind, text: impl Into<String>) -> Self {
        Self { kind, text: text.into(), checked: false, source: None, image: None, color: Default::default() }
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
        BlockKind::Bullet => vec![format!("- {text}")],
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

/// The plain body the blocks stand for: every block but to-dos, one Markdown line each.
pub fn to_body(blocks: &[NoteBlock]) -> String {
    let lines: Vec<String> = blocks.iter().zip(numbering(blocks)).flat_map(|(block, number)| body_lines(block, number)).collect();
    lines.join("\n")
}

/// Every block as Markdown, to-dos included (`[ ] ` / `[x] `): a task description, which has
/// no separate checklist to hold them. [`from_legacy`] reads it back.
pub fn to_markdown(blocks: &[NoteBlock]) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut run: Vec<NoteBlock> = Vec::new();
    for block in blocks {
        if block.kind == BlockKind::Todo {
            if !run.is_empty() {
                lines.push(to_body(&run));
                run.clear();
            }
            lines.push(format!("{} {}", if block.checked { "[x]" } else { "[ ]" }, block.text));
        } else {
            run.push(block.clone());
        }
    }
    if !run.is_empty() {
        lines.push(to_body(&run));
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
            match shortcut(line) {
                Some(found) if found.kind != BlockKind::Code => {
                    let mut block = NoteBlock::new(found.kind, &line[found.len..]);
                    block.checked = found.checked;
                    blocks.push(block);
                }
                _ => push_text_line(&mut blocks, line),
            }
        }
    }
    blocks.extend(items.iter().map(|item| NoteBlock { checked: item.checked, ..NoteBlock::new(BlockKind::Todo, item.text.clone()) }));
    blocks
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
    let mut at = after.filter(|at| *at < blocks.len()).map_or(blocks.len(), |at| at + 1);
    if at > 0 && blocks.get(at - 1).is_some_and(|block| block.kind == BlockKind::Text && block.text.is_empty()) {
        at -= 1;
        blocks.remove(at);
    }
    for (offset, block) in images.into_iter().enumerate() {
        blocks.insert(at + offset, block);
    }
    Some(at + count - 1)
}

/// Blocks for text pasted into the editor: plain lines stay together in one text block,
/// Markdown prefixes (`# `, `- `, `[ ] `, ``` fences...) are recognized the same way as typed
/// shortcuts, and blank lines around those are dropped.
pub fn paste_blocks(text: &str) -> Vec<NoteBlock> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut blocks = from_legacy(text.trim_matches('\n'), &[]);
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
        .zip(numbering(blocks))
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

/// The number shown before each numbered block (counting restarts after any other block).
pub fn numbering(blocks: &[NoteBlock]) -> Vec<Option<usize>> {
    let mut count = 0;
    blocks
        .iter()
        .map(|block| {
            if block.kind == BlockKind::Numbered {
                count += 1;
                Some(count)
            } else {
                count = 0;
                None
            }
        })
        .collect()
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
/// `[ ] `, `[x] `, `> `, `!> `, a whole ```` ``` ```` or `---`.
pub fn shortcut(text: &str) -> Option<Shortcut> {
    const PREFIXES: [(&str, BlockKind, bool); 13] = [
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
}

/// One run of block text with the same marks. `marker` runs are the `**`, `*`, `~~` and
/// `` ` `` characters themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub marks: Marks,
    pub marker: bool,
}

/// Split `text` into runs by its inline Markdown marks. A marker counts only when it is
/// closed later on the same text; inside `` `code` `` no other mark applies.
pub fn inline_spans(text: &str) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let mut marks = Marks::default();
    let mut start = 0;
    let mut index = 0;
    let push = |spans: &mut Vec<Span>, range: Range<usize>, marks: Marks, marker: bool| {
        if range.is_empty() {
            return;
        }
        match spans.last_mut() {
            Some(last) if last.marks == marks && last.marker == marker && last.range.end == range.start => last.range.end = range.end,
            _ => spans.push(Span { range, marks, marker }),
        }
    };
    while index < text.len() {
        let rest = &text[index..];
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
                push(&mut spans, start..index, marks, false);
                let flag = mark_flag(&mut marks, marker);
                let closing = *flag;
                if closing {
                    push(&mut spans, index..index + marker.len(), marks, true);
                    *mark_flag(&mut marks, marker) = false;
                } else {
                    *flag = true;
                    push(&mut spans, index..index + marker.len(), marks, true);
                }
                index += marker.len();
                start = index;
            }
            _ => index += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    push(&mut spans, start..text.len(), marks, false);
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

/// Wrap the selected characters `from..to` (char indices) in `marker`, or unwrap them when
/// they already are. Returns the new text and the new selection in char indices.
pub fn toggle_mark(text: &str, from: usize, to: usize, marker: &str) -> (String, usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    let (from, to) = (from.min(to).min(chars.len()), to.max(from).min(chars.len()));
    let mark: Vec<char> = marker.chars().collect();
    let width = mark.len();
    let before = from >= width && chars[from - width..from] == mark[..];
    let after = to + width <= chars.len() && chars[to..to + width] == mark[..];
    if before && after {
        let mut out: Vec<char> = chars[..from - width].to_vec();
        out.extend_from_slice(&chars[from..to]);
        out.extend_from_slice(&chars[to + width..]);
        return (out.into_iter().collect(), from - width, to - width);
    }
    let mut out: Vec<char> = chars[..from].to_vec();
    out.extend_from_slice(&mark);
    out.extend_from_slice(&chars[from..to]);
    out.extend_from_slice(&mark);
    out.extend_from_slice(&chars[to..]);
    (out.into_iter().collect(), from + width, to + width)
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
