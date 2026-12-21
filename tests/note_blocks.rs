//! Note block model: Markdown round trips, reconciliation, shortcuts and inline marks.

use zalo_rust::note_blocks::{self, BlockKind, NoteBlock};
use zalo_rust::personal_notes::{ChecklistItem, PersonalNote, PersonalNotes};
use zalo_rust::store::MessageStore;

fn block(kind: BlockKind, text: &str) -> NoteBlock {
    NoteBlock::new(kind, text)
}

fn sample() -> Vec<NoteBlock> {
    vec![
        block(BlockKind::Heading1, "Kế hoạch"),
        block(BlockKind::Text, "Họp với **khách** lúc 9h"),
        block(BlockKind::Bullet, "Chuẩn bị slide"),
        block(BlockKind::Numbered, "Mở đầu"),
        block(BlockKind::Numbered, "Demo"),
        block(BlockKind::Todo, "Gửi báo giá"),
        block(BlockKind::Quote, "Khách cần bản tiếng Anh"),
        block(BlockKind::Callout, "Nhớ mang laptop"),
        block(BlockKind::Code, "let x = 1;\nlet y = 2;"),
        block(BlockKind::Divider, ""),
        block(BlockKind::Heading3, "Ghi chú thêm"),
    ]
}

#[test]
fn blocks_derive_a_readable_body_and_checklist() {
    let blocks = sample();
    let body = note_blocks::to_body(&blocks);
    assert_eq!(
        body,
        "# Kế hoạch\nHọp với **khách** lúc 9h\n- Chuẩn bị slide\n1. Mở đầu\n2. Demo\n> Khách cần bản tiếng Anh\n!> Nhớ mang laptop\n```\nlet x = 1;\nlet y = 2;\n```\n---\n### Ghi chú thêm"
    );
    assert_eq!(note_blocks::checklist(&blocks), vec![ChecklistItem { text: "Gửi báo giá".into(), checked: false }]);
}

#[test]
fn legacy_notes_read_as_blocks_and_round_trip() {
    let items = vec![ChecklistItem { text: "Mua sữa".into(), checked: true }];
    let blocks = note_blocks::from_legacy("Dòng một\n\n- gạch đầu dòng\n## Mục", &items);
    let kinds: Vec<BlockKind> = blocks.iter().map(|b| b.kind).collect();
    assert_eq!(kinds, [BlockKind::Text, BlockKind::Text, BlockKind::Bullet, BlockKind::Heading2, BlockKind::Todo]);
    assert!(blocks[4].checked);
    assert_eq!(note_blocks::to_body(&blocks), "Dòng một\n\n- gạch đầu dòng\n## Mục");
    let back = note_blocks::from_legacy(&note_blocks::to_body(&sample()), &[]);
    let without_todo: Vec<NoteBlock> = sample().into_iter().filter(|b| b.kind != BlockKind::Todo).collect();
    assert_eq!(back, without_todo);
    assert!(note_blocks::from_legacy("", &[]).is_empty());
}

#[test]
fn reconcile_keeps_blocks_and_follows_checklist_ticks() {
    let blocks = sample();
    let body = note_blocks::to_body(&blocks);
    let mut items = note_blocks::checklist(&blocks);
    assert_eq!(note_blocks::reconcile(&blocks, &body, &items), blocks);
    items[0].checked = true;
    let ticked = note_blocks::reconcile(&blocks, &body, &items);
    assert_eq!(ticked.len(), blocks.len());
    assert!(ticked[5].checked, "the to-do keeps its place among the blocks");
    let rebuilt = note_blocks::reconcile(&blocks, "Sửa ở nơi khác", &items);
    assert_eq!(rebuilt[0], block(BlockKind::Text, "Sửa ở nơi khác"));
}

#[test]
fn markdown_shortcuts_and_slash_menu() {
    let found = note_blocks::shortcut("## Tiêu đề").expect("heading 2");
    assert_eq!((found.kind, found.len), (BlockKind::Heading2, 3));
    assert_eq!(note_blocks::shortcut("12. bước").map(|s| s.kind), Some(BlockKind::Numbered));
    assert_eq!(note_blocks::shortcut("[x] xong").map(|s| (s.kind, s.checked)), Some((BlockKind::Todo, true)));
    assert_eq!(note_blocks::shortcut("---").map(|s| s.kind), Some(BlockKind::Divider));
    assert_eq!(note_blocks::shortcut("```rust"), None);
    assert_eq!(note_blocks::shortcut("#hashtag"), None);
    assert_eq!(note_blocks::slash_matches("tiêu"), [BlockKind::Heading1, BlockKind::Heading2, BlockKind::Heading3]);
    assert_eq!(note_blocks::slash_matches("todo"), [BlockKind::Todo]);
    assert_eq!(note_blocks::slash_matches("").len(), BlockKind::ALL.len());
}

#[test]
fn inline_marks_split_and_toggle() {
    let text = "a **b** *c* ~~d~~ `e*f`";
    assert_eq!(note_blocks::plain(text), "a b c d e*f");
    let spans = note_blocks::inline_spans(text);
    let bold: String = spans.iter().filter(|s| s.marks.bold && !s.marker).map(|s| &text[s.range.clone()]).collect();
    assert_eq!(bold, "b");
    let code: String = spans.iter().filter(|s| s.marks.code && !s.marker).map(|s| &text[s.range.clone()]).collect();
    assert_eq!(code, "e*f");
    assert_eq!(note_blocks::plain("2 * 3 = 6"), "2 * 3 = 6", "a lone star is not a mark");
    assert_eq!(note_blocks::plain("**chưa đóng"), "**chưa đóng");
    let (wrapped, from, to) = note_blocks::toggle_mark("xin chào", 4, 8, "**");
    assert_eq!((wrapped.as_str(), from, to), ("xin **chào**", 6, 10));
    let (back, from, to) = note_blocks::toggle_mark(&wrapped, from, to, "**");
    assert_eq!((back.as_str(), from, to), ("xin chào", 4, 8));
}

#[test]
fn notes_store_blocks_and_subpages() {
    let store = MessageStore::open(":memory:").expect("store");
    let notes = PersonalNotes::new(&store.conn, "acct").expect("notes");
    let mut draft = PersonalNote::new("acct").expect("draft");
    draft.title = "Trang".into();
    draft.set_blocks(sample());
    let saved = notes.save(&draft, 1).expect("save");
    let loaded = notes.load(saved.id.expect("id")).expect("load").expect("note");
    assert_eq!(loaded.blocks, sample());
    assert_eq!(loaded.checklist.len(), 1);

    let mut ticked = loaded.clone();
    ticked.checklist[0].checked = true;
    let ticked = notes.save(&ticked, 2).expect("tick");
    assert!(ticked.blocks[5].checked);

    let mut child = PersonalNote::new("acct").expect("child");
    child.parent_id = saved.id;
    let child = notes.save(&child, 3).expect("child save");
    assert_eq!(child.parent_id, saved.id);
    let mut cycle = ticked.clone();
    cycle.parent_id = child.id;
    assert!(notes.save(&cycle, 4).is_err(), "a page cannot sit under its own subpage");

    let mut trashed = ticked.clone();
    trashed.deleted_at_ms = Some(5);
    let trashed = notes.save(&trashed, 5).expect("trash");
    notes.delete_permanently(trashed.id.expect("id"), trashed.revision).expect("delete");
    let orphan = notes.load(child.id.expect("id")).expect("load").expect("child");
    assert_eq!(orphan.parent_id, None, "subpages of a deleted page become top pages");
}
