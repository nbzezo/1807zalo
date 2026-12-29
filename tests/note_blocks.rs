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
    assert_eq!(kinds, [BlockKind::Text, BlockKind::Bullet, BlockKind::Heading2, BlockKind::Todo]);
    assert_eq!(blocks[0].text, "Dòng một\n", "plain lines stay in one block");
    assert!(blocks[3].checked);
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
    assert_eq!(note_blocks::shortcut("1) a"), None, "stored text stays text");
    assert_eq!(note_blocks::typed_shortcut("1) ").map(|s| (s.kind, s.len)), Some((BlockKind::Numbered, 3)));
    assert_eq!(note_blocks::typed_shortcut("• a").map(|s| (s.kind, s.len)), Some((BlockKind::Bullet, 4)));
    assert_eq!(note_blocks::typed_shortcut("- a"), note_blocks::shortcut("- a"));
    assert_eq!(note_blocks::slash_matches("tiêu"), [BlockKind::Heading1, BlockKind::Heading2, BlockKind::Heading3]);
    assert_eq!(note_blocks::slash_matches("todo"), [BlockKind::Todo]);
    assert_eq!(note_blocks::slash_matches("").len(), BlockKind::ALL.len());
}

#[test]
fn inline_marks_split() {
    let text = "a **b** *c* ~~d~~ `e*f`";
    assert_eq!(note_blocks::plain(text), "a b c d e*f");
    let spans = note_blocks::inline_spans(text);
    let bold: String = spans.iter().filter(|s| s.marks.bold && !s.marker).map(|s| &text[s.range.clone()]).collect();
    assert_eq!(bold, "b");
    let code: String = spans.iter().filter(|s| s.marks.code && !s.marker).map(|s| &text[s.range.clone()]).collect();
    assert_eq!(code, "e*f");
    assert_eq!(note_blocks::plain("2 * 3 = 6"), "2 * 3 = 6", "a lone star is not a mark");
    assert_eq!(note_blocks::plain("**chưa đóng"), "**chưa đóng");
    assert_eq!(note_blocks::plain("**chào*"), "**chào*", "still being typed");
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

#[test]
fn subpages_follow_their_page_to_the_trash_and_back() {
    let store = MessageStore::open(":memory:").expect("store");
    let notes = PersonalNotes::new(&store.conn, "acct").expect("notes");
    let mut page = PersonalNote::new("acct").expect("page");
    page.title = "Sổ tay".into();
    let page = notes.save(&page, 1).expect("page");
    let mut child = PersonalNote::new("acct").expect("child");
    child.parent_id = page.id;
    let child = notes.save(&child, 2).expect("child");
    let mut grandchild = PersonalNote::new("acct").expect("grandchild");
    grandchild.parent_id = child.id;
    let grandchild = notes.save(&grandchild, 3).expect("grandchild");

    let mut trashed = page.clone();
    trashed.deleted_at_ms = Some(10);
    let trashed = notes.save(&trashed, 10).expect("trash");
    for id in [child.id, grandchild.id] {
        let loaded = notes.load(id.expect("id")).expect("load").expect("note");
        assert_eq!(loaded.deleted_at_ms, Some(10));
    }
    let mut restored = trashed.clone();
    restored.deleted_at_ms = None;
    notes.save(&restored, 11).expect("restore");
    for id in [child.id, grandchild.id] {
        let loaded = notes.load(id.expect("id")).expect("load").expect("note");
        assert_eq!(loaded.deleted_at_ms, None, "subpages come back with their page");
    }
}

#[test]
fn task_descriptions_keep_todos_in_markdown() {
    let blocks = vec![
        block(BlockKind::Text, "Chuẩn bị"),
        NoteBlock { checked: true, ..NoteBlock::new(BlockKind::Todo, "In hợp đồng") },
        block(BlockKind::Todo, "Ký"),
        block(BlockKind::Bullet, "Mang con dấu"),
    ];
    let text = note_blocks::to_markdown(&blocks);
    assert_eq!(text, "Chuẩn bị\n[x] In hợp đồng\n[ ] Ký\n- Mang con dấu");
    assert_eq!(note_blocks::from_legacy(&text, &[]), blocks);
    assert_eq!(note_blocks::to_markdown(&[]), "");
}

#[test]
fn pasted_lines_become_blocks() {
    let blocks =
        note_blocks::paste_blocks("# Họp tuần\r\n\r\n- Chốt giá\n[x] Gửi báo giá\n```\nlet a = 1;\n\n```\nCuối\n");
    let kinds: Vec<BlockKind> = blocks.iter().map(|block| block.kind).collect();
    assert_eq!(kinds, vec![BlockKind::Heading1, BlockKind::Bullet, BlockKind::Todo, BlockKind::Code, BlockKind::Text]);
    assert_eq!(blocks[0].text, "Họp tuần");
    assert!(blocks[2].checked);
    assert_eq!(blocks[3].text, "let a = 1;\n");
    assert!(note_blocks::paste_blocks("\n\n").is_empty());
}

#[test]
fn page_search_finds_titles_then_block_text() -> anyhow::Result<()> {
    let mut first = PersonalNote::new("acc")?;
    first.title = "Kế hoạch quý".into();
    first.set_blocks(vec![block(BlockKind::Text, "Mở đầu"), block(BlockKind::Bullet, "Chốt **báo giá** với đối tác")]);
    let mut second = PersonalNote::new("acc")?;
    second.title = "Báo giá tháng 12".into();
    let mut gone = PersonalNote::new("acc")?;
    gone.title = "Báo giá cũ".into();
    gone.deleted_at_ms = Some(1);
    let notes = vec![first, second, gone];
    let hits = zalo_rust::personal_notes::search_pages(&notes, "BÁO GIÁ", 10);
    assert_eq!(hits.len(), 2, "the trashed note is left out");
    assert_eq!((hits[0].note, hits[0].block), (1, None), "title matches come first");
    assert_eq!((hits[1].note, hits[1].block), (0, Some(1)));
    assert!(hits[1].excerpt.contains("báo giá") && !hits[1].excerpt.contains("**"));
    assert!(zalo_rust::personal_notes::search_pages(&notes, "  ", 10).is_empty());
    Ok(())
}

#[test]
fn zalo_message_blocks_keep_their_source() {
    let store = MessageStore::open(":memory:").expect("store");
    let notes = PersonalNotes::new(&store.conn, "acct").expect("notes");
    let mut quoted = block(BlockKind::Message, "Mai giao hàng nhé");
    quoted.source = Some(zalo_rust::personal_notes::MessageSource {
        thread_id: "t1".into(),
        message_id: "m9".into(),
        file_id: None,
        display_name: "Lan".into(),
    });
    let mut draft = PersonalNote::new("acct").expect("draft");
    draft.set_blocks(vec![block(BlockKind::Text, "Ghi lại"), quoted.clone()]);
    assert!(draft.body.ends_with("> Mai giao hàng nhé\n> — Lan"), "{}", draft.body);
    let saved = notes.save(&draft, 1).expect("save");
    let loaded = notes.load(saved.id.expect("id")).expect("load").expect("note");
    assert_eq!(loaded.blocks[1], quoted);
    assert!(
        !note_blocks::slash_matches("tin").contains(&BlockKind::Message),
        "needs a message, not offered in the / menu"
    );
}

#[test]
fn enter_starts_a_block_but_in_quotes_cards_and_code() {
    let splits = [
        BlockKind::Text,
        BlockKind::Image,
        BlockKind::Heading1,
        BlockKind::Heading2,
        BlockKind::Heading3,
        BlockKind::Todo,
        BlockKind::Bullet,
        BlockKind::Numbered,
        BlockKind::Toggle,
    ];
    for kind in BlockKind::ALL.into_iter().chain([BlockKind::Message, BlockKind::Image]) {
        assert_eq!(kind.enter_splits(), splits.contains(&kind), "{kind:?}");
    }
}

#[test]
fn multi_line_text_stays_one_block() {
    let blocks = vec![block(BlockKind::Text, "Dòng một\n\nDòng ba"), block(BlockKind::Bullet, "Mục")];
    assert_eq!(
        note_blocks::from_legacy(&note_blocks::to_markdown(&blocks), &[]),
        blocks,
        "a task description reopens the same"
    );
    assert_eq!(
        note_blocks::paste_blocks("Một\r\nHai\r\n\r\nBa\r\n\r\n- Mục"),
        vec![block(BlockKind::Text, "Một\nHai\n\nBa"), block(BlockKind::Bullet, "Mục")]
    );
    let unclosed = note_blocks::from_legacy("a\n```\nb", &[]);
    assert_eq!(unclosed, vec![block(BlockKind::Text, "a\n```\nb")]);
}

#[test]
fn pasted_images_go_in_after_the_cursor() {
    let mut blocks = vec![block(BlockKind::Text, "Trước"), block(BlockKind::Text, ""), block(BlockKind::Text, "Sau")];
    let last = note_blocks::insert_images(&mut blocks, Some(0), vec!["a.png".into(), "b.png".into()]);
    assert_eq!(last, Some(2));
    let kinds: Vec<BlockKind> = blocks.iter().map(|block| block.kind).collect();
    assert_eq!(kinds, vec![BlockKind::Text, BlockKind::Image, BlockKind::Image, BlockKind::Text, BlockKind::Text]);
    assert_eq!(blocks[1].image.as_deref(), Some("a.png"));

    let mut blocks = vec![block(BlockKind::Text, "Một"), block(BlockKind::Text, "")];
    assert_eq!(
        note_blocks::insert_images(&mut blocks, Some(1), vec!["c.png".into()]),
        Some(1),
        "an empty line is replaced"
    );
    assert_eq!(blocks.len(), 2);
    assert_eq!(note_blocks::insert_images(&mut blocks, None, vec!["d.png".into()]), Some(2), "no cursor: at the end");
    assert!(!blocks[2].is_empty(), "an image without caption still counts");
    assert_eq!(note_blocks::to_body(&blocks), "Một\n[Ảnh]\n[Ảnh]");
}

#[test]
fn page_icons_live_at_the_start_of_the_title() {
    use zalo_rust::personal_notes::{page_icon, title_without_icon, with_page_icon};
    assert_eq!(page_icon("🚀 Kế hoạch"), Some("🚀"));
    assert_eq!(page_icon("Kế hoạch 🚀"), None);
    assert_eq!(page_icon("2026 kế hoạch"), None);
    assert_eq!(title_without_icon("🚀 Kế hoạch"), "Kế hoạch");
    assert_eq!(with_page_icon("Kế hoạch", Some("📌")), "📌 Kế hoạch");
    assert_eq!(with_page_icon("🚀 Kế hoạch", Some("📌")), "📌 Kế hoạch");
    assert_eq!(with_page_icon("🚀 Kế hoạch", None), "Kế hoạch");
    assert_eq!(with_page_icon("", Some("📌")), "📌 ");
}

#[test]
fn block_colors_round_trip_and_default_is_not_stored() {
    let mut colored = block(BlockKind::Callout, "Lưu ý");
    colored.color = zalo_rust::personal_notes::NoteColor::Yellow;
    let json = serde_json::to_string(&vec![colored.clone(), block(BlockKind::Text, "a")]).expect("json");
    assert_eq!(json.matches("color").count(), 1, "{json}");
    let back: Vec<NoteBlock> = serde_json::from_str(&json).expect("parse");
    assert_eq!(back[0], colored);
}

fn at(indent: u8, block: NoteBlock) -> NoteBlock {
    NoteBlock { indent, ..block }
}

#[test]
fn toggles_and_levels_are_stored_so_that_older_builds_read_the_note() -> anyhow::Result<()> {
    /// A block as builds before levels and toggles know it.
    #[derive(serde::Deserialize)]
    struct Older {
        kind: String,
        #[serde(default)]
        text: String,
    }
    let folded = NoteBlock { folded: true, ..block(BlockKind::Toggle, "Chi tiết") };
    let blocks = vec![
        folded,
        at(1, block(BlockKind::Bullet, "Vé")),
        at(2, block(BlockKind::Text, "a")),
        block(BlockKind::Toggle, ""),
    ];
    let json = serde_json::to_string(&blocks)?;
    assert_eq!(serde_json::from_str::<Vec<NoteBlock>>(&json)?, blocks);
    let older: Vec<Older> = serde_json::from_str(&json)?;
    let older: Vec<_> = older.iter().map(|block| (block.kind.as_str(), block.text.as_str())).collect();
    assert_eq!(older, [("Bullet", "Chi tiết"), ("Bullet", "Vé"), ("Text", "a"), ("Bullet", "")]);
    // What such a build derives from the blocks is what the note has, so it keeps them.
    assert_eq!(note_blocks::to_body(&blocks), "- Chi tiết\n- Vé\na\n- ");
    let plain = serde_json::to_string(&[block(BlockKind::Text, "a")])?;
    assert_eq!(plain, r#"[{"kind":"Text","text":"a"}]"#, "other blocks are stored as before");
    Ok(())
}

#[test]
fn a_task_description_keeps_its_levels() {
    let blocks = vec![
        block(BlockKind::Toggle, "Chuyến đi"),
        at(1, block(BlockKind::Bullet, "Vé")),
        at(2, block(BlockKind::Text, "giữ hoá đơn\n\nvà vé")),
        at(1, block(BlockKind::Todo, "Gọi xe")),
        block(BlockKind::Text, "Hết"),
    ];
    let text = note_blocks::to_markdown(&blocks);
    assert_eq!(text, ">> Chuyến đi\n  - Vé\n    giữ hoá đơn\n    \n    và vé\n  [ ] Gọi xe\nHết");
    assert_eq!(note_blocks::from_markdown(&text), blocks);
    let nested = vec![block(BlockKind::Text, "a"), at(1, block(BlockKind::Text, "b"))];
    assert_eq!(note_blocks::to_markdown(&nested), "a\nb", "no stray spaces");
    assert_eq!(note_blocks::from_markdown("    - sâu")[0].indent, 0, "nothing stands above it");
}

#[test]
fn numbers_count_on_past_what_stands_below_an_item() {
    let one = |text: &str| block(BlockKind::Numbered, text);
    let blocks =
        [one("a"), at(1, one("b")), at(1, one("c")), one("d"), at(1, one("e")), block(BlockKind::Text, ""), one("f")];
    let numbers: Vec<_> = note_blocks::numbering(&blocks).into_iter().map(|number| number.unwrap_or(0)).collect();
    assert_eq!(numbers, [1, 1, 2, 2, 1, 0, 1]);
}

#[test]
fn folded_blocks_hide_all_below_them() {
    let fold = |indent, folded| NoteBlock { indent, folded, ..block(BlockKind::Toggle, "x") };
    let blocks = [
        fold(0, true),
        fold(1, false),
        at(2, block(BlockKind::Text, "")),
        fold(0, false),
        at(1, block(BlockKind::Text, "")),
    ];
    assert_eq!(note_blocks::hidden(&blocks), [false, true, true, false, false]);
    assert_eq!(note_blocks::family_end(&blocks, 0), 3);
    let mut loose =
        [at(3, block(BlockKind::Text, "")), at(5, block(BlockKind::Text, "")), at(1, block(BlockKind::Text, ""))];
    note_blocks::settle_levels(&mut loose);
    assert_eq!(loose.map(|block| block.indent), [0, 1, 1]);
}

#[test]
fn pasted_images_stay_out_of_folded_blocks() {
    let mut blocks = vec![
        NoteBlock { folded: true, ..block(BlockKind::Toggle, "x") },
        at(1, block(BlockKind::Bullet, "a")),
        block(BlockKind::Bullet, "b"),
    ];
    assert_eq!(note_blocks::insert_images(&mut blocks, Some(0), vec!["p".into()]), Some(2));
    assert_eq!(blocks[2].indent, 0);
    blocks[0].folded = false;
    assert_eq!(note_blocks::insert_images(&mut blocks, Some(0), vec!["q".into()]), Some(1));
    assert_eq!((blocks[1].indent, blocks[2].indent), (1, 1), "the first of what stands below");
}
