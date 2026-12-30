//! Editing a note as blocks, the page tree and the wording of notes, shared by both frontends.

use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::note_blocks::{checklist, reconcile, to_body, BlockKind, NoteBlock};
use zalo_rust::note_draft::NoteDraft;
use zalo_rust::personal_notes::{
    ChecklistItem, MessageSource, NoteColor, NoteReminder, NoteRepeat, NoteView, PersonalNote,
};
use zalo_rust::ui_core::note_block_edit::{
    drop_levels, leaves_empty_line, placeholder, push_block, reveal, typed_line, BlockEdit, CardPreview, Op, EMPTY_NOTE_HINT,
};
use zalo_rust::ui_core::note_source::SourceCard;
use zalo_rust::ui_core::type_scale::TextRole;
use zalo_rust::ui_core::{note_board, note_editor, note_tree};

fn text(text: &str) -> NoteBlock {
    NoteBlock::new(BlockKind::Text, text)
}

fn block(kind: BlockKind, text: &str) -> NoteBlock {
    NoteBlock::new(kind, text)
}

fn picture(caption: &str) -> NoteBlock {
    NoteBlock { image: Some("a.png".into()), ..block(BlockKind::Image, caption) }
}

/// `op` on `blocks` with a fresh editor.
fn after(blocks: &[NoteBlock], op: Op) -> (Vec<NoteBlock>, BlockEdit) {
    let (mut blocks, mut edit) = (blocks.to_vec(), BlockEdit::default());
    edit.apply(&mut blocks, op);
    (blocks, edit)
}

fn page(id: i64, parent: Option<i64>) -> PersonalNote {
    PersonalNote { id: Some(id), parent_id: parent, ..PersonalNote::new("1001").unwrap() }
}

#[test]
fn enter_continues_a_list_and_ends_it_on_an_empty_item() {
    let (blocks, edit) = after(&[block(BlockKind::Bullet, "một hai")], Op::Split { index: 0, from: 3, to: 4 });
    assert_eq!(blocks, [block(BlockKind::Bullet, "một"), block(BlockKind::Bullet, "hai")]);
    assert_eq!(edit.focus, Some((1, Some(0))));
    let (blocks, _) = after(&[block(BlockKind::Bullet, "")], Op::Split { index: 0, from: 0, to: 0 });
    assert_eq!(blocks, [text("")]);
    let (blocks, _) = after(&[block(BlockKind::Heading1, "Đầu")], Op::Split { index: 0, from: 3, to: 3 });
    assert_eq!(blocks, [block(BlockKind::Heading1, "Đầu"), text("")]);
}

#[test]
fn a_picture_survives_a_new_block_and_a_paste_at_its_empty_caption() {
    let (blocks, _) = after(&[picture("")], Op::Split { index: 0, from: 0, to: 0 });
    assert_eq!(blocks, [picture(""), text("")]);
    let (blocks, _) = after(&[picture("")], Op::Paste { index: 0, from: 0, to: 0, text: "một\n- hai".into() });
    assert_eq!(blocks, [picture("một"), block(BlockKind::Bullet, "hai")]);
    let (blocks, _) = after(&[text("")], Op::Paste { index: 0, from: 0, to: 0, text: "# một\nhai".into() });
    assert_eq!(blocks, [block(BlockKind::Heading1, "một"), text("hai")]);
}

#[test]
fn a_paste_replaces_the_selection_and_keeps_what_is_around_it() {
    let (blocks, edit) = after(&[text("đầu XX cuối")], Op::Paste { index: 0, from: 6, to: 4, text: "a\n- b".into() });
    assert_eq!(blocks, [text("đầu a"), block(BlockKind::Bullet, "b cuối")]);
    assert_eq!((edit.focus, edit.scroll_to), (Some((1, Some(1))), Some(1)));
}

#[test]
fn backspace_joins_blocks_and_removes_a_divider_above() {
    let (blocks, edit) = after(&[text("một"), text("hai")], Op::MergeUp(1));
    assert_eq!((blocks, edit.focus), (vec![text("mộthai")], Some((0, Some(3)))));
    let (blocks, edit) = after(&[block(BlockKind::Divider, ""), text("hai")], Op::MergeUp(1));
    assert_eq!((blocks, edit.focus), (vec![text("hai")], Some((0, Some(0)))));
    assert_eq!(after(&[text("một")], Op::MergeUp(0)).0, [text("một")]);
}

#[test]
fn blocks_move_copy_and_go_but_one_always_stays() {
    let list = [text("a"), text("b")];
    assert_eq!(after(&list, Op::Move(0, 1)).0, [text("b"), text("a")]);
    assert_eq!(after(&list, Op::Move(0, -1)).0, list);
    assert_eq!(after(&list, Op::Move(1, 1)).0, list);
    assert_eq!(after(&list, Op::Duplicate(0)).0, [text("a"), text("a"), text("b")]);
    let (blocks, edit) = after(&[text("a")], Op::Remove(0));
    assert_eq!((blocks, edit.focus), (vec![text("")], Some((0, None))));
    assert_eq!(after(&list, Op::Color(1, NoteColor::Blue)).0[1].color, NoteColor::Blue);
    assert_eq!(after(&list, Op::Append).0.len(), 3);
    assert_eq!(after(&[text("a"), text("")], Op::Append).0.len(), 2, "the empty last block is used");
}

#[test]
fn arrows_skip_blocks_without_text() {
    let blocks = [text("a"), block(BlockKind::Divider, ""), text("c")];
    assert_eq!(after(&blocks, Op::FocusNext(0)).1.focus, Some((2, Some(0))));
    assert_eq!(after(&blocks, Op::FocusPrev(2)).1.focus, Some((0, None)));
    assert_eq!(after(&blocks, Op::FocusPrev(0)).1.focus, None);
}

#[test]
fn a_new_kind_drops_what_only_the_former_kind_has() {
    let todo = NoteBlock { checked: true, ..block(BlockKind::Todo, "việc") };
    assert_eq!(after(&[todo], Op::Convert(0, BlockKind::Text)).0, [text("việc")]);
    assert_eq!(
        after(&[picture("chú thích")], Op::Convert(0, BlockKind::Quote)).0,
        [block(BlockKind::Quote, "chú thích")]
    );
    let (blocks, edit) = after(&[text("---")], Op::Slash(0, BlockKind::Divider));
    assert_eq!(blocks, [block(BlockKind::Divider, ""), text("")]);
    assert_eq!(edit.focus, Some((1, Some(0))));
}

#[test]
fn backspace_at_the_start_leaves_the_cursor_there() {
    let (blocks, edit) = after(&[block(BlockKind::Todo, "việc")], Op::DropKind(0));
    assert_eq!((blocks, edit.focus), (vec![text("việc")], Some((0, Some(0)))));
}

#[test]
fn code_that_looks_like_markdown_stays_code() {
    for line in ["# chú thích", "- a", "> b", "---"] {
        let (mut code, mut edit) = (block(BlockKind::Code, line), BlockEdit::default());
        assert_eq!(edit.typed(&mut code, 0, false), None);
        assert_eq!(code, block(BlockKind::Code, line));
    }
}

#[test]
fn the_slash_menu_opens_filters_and_closes_while_typing() {
    let mut edit = BlockEdit::default();
    let mut line = text("/");
    assert_eq!(edit.typed(&mut line, 0, false), None);
    assert!(edit.slash_open(0, &line) && !edit.slash_open(1, &line));
    assert_eq!(edit.slash_choice(""), Some(BlockKind::ALL[0]));
    edit.slash_step(1, 11);
    assert_eq!(edit.slash_choice(""), Some(BlockKind::ALL[1]));
    edit.slash_step(-5, 11);
    assert_eq!(edit.slash_pick, 0);
    edit.slash_step(50, 3);
    assert_eq!(edit.slash_pick, 2);
    assert_eq!(edit.slash_choice("không có loại này"), None);
    line.text = "chữ".into();
    edit.typed(&mut line, 0, false);
    assert_eq!(edit.slash, None);
}

#[test]
fn markdown_prefixes_change_the_kind_unless_a_change_is_on_its_way() {
    let mut edit = BlockEdit::default();
    let mut line = text("- mục");
    assert_eq!(edit.typed(&mut line, 2, true), None);
    assert_eq!(line, text("- mục"));
    assert_eq!(edit.typed(&mut line, 2, false), None);
    assert_eq!((line, edit.focus), (block(BlockKind::Bullet, "mục"), Some((2, Some(0)))));
}

#[test]
fn an_empty_block_says_what_it_is_for() {
    assert_eq!(placeholder(&text("a"), true, true), "");
    assert_eq!(placeholder(&text(""), true, false), EMPTY_NOTE_HINT);
    assert_eq!(placeholder(&text(""), false, false), "");
    assert_eq!(placeholder(&block(BlockKind::Todo, ""), false, true), "Việc cần làm");
    assert_eq!(placeholder(&picture(""), false, false), "Thêm chú thích ảnh");
}

#[test]
fn a_card_shows_the_first_blocks_and_counts_the_hidden_todos() {
    let done = NoteBlock { checked: true, ..block(BlockKind::Todo, "xong") };
    let blocks = [block(BlockKind::Heading1, "Đầu"), text(""), done, block(BlockKind::Todo, ""), text("cuối")];
    let card = CardPreview::of(&blocks, 2);
    assert_eq!(card.rows.iter().map(|row| row.block).collect::<Vec<_>>(), [0, 2]);
    assert_eq!((card.rows[0].role, card.rows[0].strong), (TextRole::Title, true));
    assert!(card.rows[1].checked);
    assert_eq!(card.hidden_todos, 1);
    let numbered = [block(BlockKind::Numbered, "a"), block(BlockKind::Numbered, "b")];
    assert_eq!(CardPreview::of(&numbered, 8).rows[1].number, 2);
}

#[test]
fn a_changed_body_keeps_the_blocks_around_the_change() {
    let blocks = [
        text("mở đầu"),
        picture(""),
        block(BlockKind::Todo, "việc"),
        text("giữa"),
        NoteBlock { color: NoteColor::Green, ..block(BlockKind::Quote, "cuối") },
    ];
    let items = checklist(&blocks);
    let added = format!("{}\n\nthêm vào", to_body(&blocks));
    let merged = reconcile(&blocks, &added, &items);
    assert_eq!(merged[..5], blocks);
    assert_eq!(to_body(&merged), added);
    let edited = to_body(&blocks).replace("giữa", "đã sửa\nhai dòng");
    let merged = reconcile(&blocks, &edited, &items);
    assert_eq!((&merged[1], &merged[4]), (&blocks[1], &blocks[4]));
    assert_eq!((to_body(&merged), checklist(&merged)), (edited, items.clone()));
    let ticked = [ChecklistItem { text: "việc".into(), checked: true }];
    let merged = reconcile(&blocks, &added, &ticked);
    assert_eq!(checklist(&merged), ticked);
    assert!(merged.contains(&blocks[1]));
}

#[test]
fn a_block_put_last_takes_the_place_of_an_empty_line() {
    let mut blocks = vec![text("a"), text("")];
    assert_eq!(push_block(&mut blocks, block(BlockKind::Todo, "")), 1);
    assert_eq!(blocks, [text("a"), block(BlockKind::Todo, "")]);
}

#[test]
fn a_page_is_never_moved_below_itself() {
    let notes = [page(1, None), page(2, Some(1)), page(3, Some(2)), page(4, None)];
    assert!(note_tree::is_ancestor(&notes, 1, 3));
    assert!(!note_tree::can_move(&notes, 1, Some(3)));
    assert!(!note_tree::can_move(&notes, 1, Some(1)));
    assert!(!note_tree::can_move(&notes, 2, Some(1)), "it is there already");
    assert!(note_tree::can_move(&notes, 3, Some(4)));
    assert!(note_tree::can_move(&notes, 3, None));
    assert!(!note_tree::can_move(&notes, 4, None));
    let cycle = [page(1, Some(2)), page(2, Some(1))];
    assert!(note_tree::is_ancestor(&cycle, 9, 1), "a damaged tree takes no drops");
}

#[test]
fn the_tree_lists_roots_shortcuts_and_the_family_of_a_page() {
    let mut notes = vec![page(1, None), page(2, Some(1)), page(3, Some(2)), page(4, Some(99))];
    notes[0].updated_at_ms = 5;
    notes[3].updated_at_ms = 9;
    notes[2].archived = true;
    let ids = |list: Vec<&PersonalNote>| list.iter().filter_map(|note| note.id).collect::<Vec<_>>();
    assert_eq!(ids(note_tree::roots(&notes)), [1, 4], "a page whose parent is not loaded is a root");
    assert_eq!(ids(note_tree::recent(&notes)), [4, 1, 2]);
    notes[1].reminder = Some(NoteReminder { due_at_ms: 1, repeat: NoteRepeat::Once, last_delivered_at_ms: None });
    assert_eq!(ids(note_tree::reminded(&notes)), [2]);
    let family = note_tree::Family::of(&notes, Some(2), Some(1));
    assert_eq!(ids(family.ancestors.iter().collect()), [1]);
    assert_eq!(ids(family.children.iter().collect()), [3]);
}

#[test]
fn the_outline_lists_headings_with_text() {
    let mut note = page(1, None);
    note.set_blocks(vec![
        block(BlockKind::Heading1, "**Một**"),
        text("a"),
        block(BlockKind::Heading2, " "),
        block(BlockKind::Heading3, "Ba"),
    ]);
    let outline = note_tree::outline(&note);
    let seen: Vec<_> = outline.iter().map(|heading| (heading.block, heading.level, heading.text.as_str())).collect();
    assert_eq!(seen, [(0, 1, "Một"), (3, 3, "Ba")]);
}

#[test]
fn the_board_fits_columns_and_words_each_view() {
    assert_eq!(note_board::columns(1000.0, false), (1000.0, 4));
    assert_eq!(note_board::columns(100.0, false), (100.0, 1));
    assert_eq!(note_board::columns(1000.0, true), (720.0, 1));
    assert_eq!(note_board::count_text(NoteView::Trash, 3), "3 ghi chú trong thùng rác");
    let mut note = page(1, None);
    assert_eq!(note_board::delete_question(&note), "Ghi chú này sẽ bị xóa khỏi máy. Không thể khôi phục.");
    note.title = "Họp".into();
    note.attachments = vec![zalo_rust::personal_notes::NoteAttachment::LocalCopy {
        relative_path: "a".into(),
        display_name: "a".into(),
        is_image: false,
    }];
    assert_eq!(note_board::delete_question(&note), "“Họp” và 1 tệp đính kèm sẽ bị xóa khỏi máy. Không thể khôi phục.");
}

#[test]
fn the_editor_says_whether_the_note_is_saved() {
    let mut draft = NoteDraft::new(PersonalNote::new("1001").unwrap());
    assert_eq!(note_editor::save_status(&draft), "Bản nháp mới · tự lưu khi bạn gõ");
    draft.changed(1);
    assert_eq!(note_editor::save_status(&draft), "Đang chờ tự lưu…");
    draft.error = Some("đĩa".into());
    assert_eq!(note_editor::save_status(&draft), "Chưa lưu được");
    draft.note.set_blocks(vec![text("hai chữ"), block(BlockKind::Todo, "ba chữ nữa")]);
    draft.note.title = "Một".into();
    assert_eq!(note_editor::footer_texts(&draft.note, chrono::Local::now()).0, "Ghi chú mới · 6 từ");
}

#[test]
fn reminder_picks_leave_out_an_evening_that_is_over() {
    let at = |hour| chrono::NaiveDate::from_ymd_opt(2026, 12, 26).unwrap().and_hms_opt(hour, 0, 0).unwrap();
    let names = |hour| note_editor::reminder_picks(at(hour)).into_iter().map(|(name, _)| name).collect::<Vec<_>>();
    assert_eq!(names(9), ["Sau 15 phút", "Sau 30 phút", "Hôm nay 18:30", "Mai 08:00"]);
    assert_eq!(names(19), ["Sau 15 phút", "Sau 30 phút", "Mai 08:00"]);
    assert_eq!(note_editor::reminder_picks(at(9)).last().unwrap().1, "27/12/2026 08:00");
}

#[test]
fn a_source_card_names_the_sender_and_says_why_it_cannot_open() {
    let source = MessageSource {
        thread_id: "t".into(),
        message_id: "m".into(),
        file_id: None,
        display_name: "Tin nhắn văn bản".into(),
    };
    let message = ChatMessage {
        id: "m".into(),
        sender: "An".into(),
        text: "chào".into(),
        ts: 1_760_000_000_000,
        ..Default::default()
    };
    let thread = Thread { id: "t".into(), name: "Nhóm".into(), messages: vec![message.clone()], ..Default::default() };
    let card = SourceCard::of(std::slice::from_ref(&thread), &source);
    assert!(card.line.starts_with("An · Nhóm · ") && card.loaded && card.problem.is_none());
    let card = SourceCard::of(&[], &source);
    assert_eq!((card.sender.as_str(), card.loaded), ("Tin nhắn văn bản", false));
    assert!(card.problem.unwrap().contains("Chưa có hội thoại"));
    assert!(SourceCard::of(&[thread.clone(), thread.clone()], &source).problem.unwrap().contains("trùng"));
    let recalled = ChatMessage { text: "[Tin nhắn đã thu hồi]".into(), ..message.clone() };
    let gone = Thread { messages: vec![recalled], ..thread.clone() };
    assert!(SourceCard::of(&[gone], &source).problem.unwrap().contains("thu hồi"));
    let twice = Thread { messages: vec![message.clone(), message], ..thread };
    assert!(SourceCard::of(&[twice], &source).problem.unwrap().contains("Định danh tin gốc"));
}

/// Blocks written as "level kind text": `-` a list item, `>` an open toggle, `+` a folded one and
/// `.` plain text.
fn tree(lines: &[&str]) -> Vec<NoteBlock> {
    let read = |line: &&str| {
        let mut parts = line.splitn(3, ' ');
        let indent = parts.next().unwrap().parse().unwrap();
        let sign = parts.next().unwrap();
        let kind = match sign {
            "-" => BlockKind::Bullet,
            "." => BlockKind::Text,
            _ => BlockKind::Toggle,
        };
        NoteBlock { indent, folded: sign == "+", ..block(kind, parts.next().unwrap_or_default()) }
    };
    lines.iter().map(read).collect()
}

#[test]
fn enter_minds_levels_and_folded_blocks() {
    let split = |lines: &[&str], index, from| after(&tree(lines), Op::Split { index, from, to: from });
    let (blocks, edit) = split(&["0 > a", "1 - b"], 0, 1);
    assert_eq!((blocks, edit.focus), (tree(&["0 > a", "1 .", "1 - b"]), Some((1, Some(0)))), "open: a child");
    let (blocks, edit) = split(&["0 + a", "1 - b", "0 - c"], 0, 1);
    assert_eq!(
        (blocks, edit.focus),
        (tree(&["0 + a", "1 - b", "0 >", "0 - c"]), Some((2, Some(0)))),
        "folded: after it"
    );
    assert_eq!(split(&["0 - a", "1 - b"], 0, 1).0, tree(&["0 - a", "1 -", "1 - b"]), "b stays below a");
    assert_eq!(split(&["0 - a", "1 -"], 1, 0).0, tree(&["0 - a", "0 -"]), "an empty item goes back a level");
    assert_eq!(split(&["0 -"], 0, 0).0, tree(&["0 ."]));
}

#[test]
fn backspace_goes_back_level_by_level() {
    assert_eq!(after(&tree(&["0 - a", "1 . b"]), Op::MergeUp(1)).0, tree(&["0 - a", "0 . b"]));
    let (blocks, edit) = after(&tree(&["0 + a", "1 - x", "0 . b"]), Op::MergeUp(2));
    assert_eq!((blocks, edit.focus), (tree(&["0 + ab", "1 - x"]), Some((0, Some(1)))), "not into what is hidden");
}

#[test]
fn levels_change_with_all_below() {
    let blocks = tree(&["0 - a", "0 - b", "1 - c", "0 - d"]);
    let deeper = after(&blocks, Op::Indent(1, 1)).0;
    assert_eq!(deeper, tree(&["0 - a", "1 - b", "2 - c", "0 - d"]));
    assert_eq!(after(&deeper, Op::Indent(1, 1)).0, deeper, "one below the block before it at most");
    assert_eq!(after(&deeper, Op::Indent(1, -1)).0, blocks);
    assert_eq!(after(&blocks, Op::Indent(0, 1)).0, blocks);
    assert_eq!(after(&blocks, Op::Indent(0, -1)).0, blocks);
    let (blocks, _) = after(&tree(&["0 + a", "1 - x", "0 - b"]), Op::Indent(2, 1));
    assert_eq!(blocks, tree(&["0 > a", "1 - x", "1 - b"]), "it does not vanish");
}

#[test]
fn a_block_moves_copies_and_goes_with_all_below() {
    let blocks = tree(&["0 - a", "1 - b", "0 - c", "1 - d", "0 - e"]);
    let (down, edit) = after(&blocks, Op::Move(0, 1));
    assert_eq!((down.clone(), edit.focus), (tree(&["0 - c", "1 - d", "0 - a", "1 - b", "0 - e"]), Some((2, None))));
    assert_eq!(after(&down, Op::Move(2, -1)).0, blocks);
    assert_eq!(after(&blocks, Op::Move(1, 1)).0, blocks, "the last one below a stays there");
    assert_eq!(after(&blocks, Op::Duplicate(0)).0[..4], tree(&["0 - a", "1 - b", "0 - a", "1 - b"]));
    assert_eq!(after(&blocks, Op::Remove(2)).0, tree(&["0 - a", "1 - b", "0 - e"]));
}

#[test]
fn a_dragged_block_goes_where_the_line_is() {
    let blocks = tree(&["0 - a", "1 - b", "0 > c", "0 - d"]);
    let moved = |index, to, indent| after(&blocks, Op::MoveTo { index, to, indent }).0;
    assert_eq!(moved(0, 3, 1), tree(&["0 > c", "1 - a", "2 - b", "0 - d"]));
    assert_eq!(moved(3, 0, 0), tree(&["0 - d", "0 - a", "1 - b", "0 > c"]));
    assert_eq!(moved(0, 1, 0), blocks, "not into itself");
    assert_eq!(moved(3, 3, 1), tree(&["0 - a", "1 - b", "0 > c", "1 - d"]), "only its level changes");
    assert_eq!(drop_levels(None, blocks.first()), (0, 0));
    assert_eq!(drop_levels(blocks.first(), blocks.get(1)), (1, 1), "b stays below a");
    assert_eq!(drop_levels(blocks.get(1), blocks.get(2)), (0, 2));
}

#[test]
fn folding_hides_blocks_from_the_arrows_and_the_card() {
    let blocks = tree(&["0 > a", "1 - b", "0 - c"]);
    let (mut folded, _) = after(&blocks, Op::Fold(0));
    assert_eq!(folded, tree(&["0 + a", "1 - b", "0 - c"]));
    assert_eq!(after(&folded, Op::FocusNext(0)).1.focus, Some((2, Some(0))));
    assert_eq!(after(&blocks, Op::Fold(2)).0, blocks);
    let card = CardPreview::of(&folded, 8);
    assert_eq!(card.rows.iter().map(|row| row.block).collect::<Vec<_>>(), [0, 2]);
    assert!(reveal(&mut folded, 1) && !reveal(&mut folded, 1));
    assert_eq!(folded, blocks);
    let (blocks, _) = after(&tree(&["0 + a", "1 - b"]), Op::Convert(0, BlockKind::Text));
    assert_eq!(blocks, tree(&["0 . a", "1 - b"]), "nothing stays hidden without its toggle");
}

#[test]
fn marks_stay_with_their_letters_when_a_text_is_cut_or_joined() {
    let bold = [block(BlockKind::Bullet, "xin **chào bạn** nhé")];
    let (blocks, _) = after(&bold, Op::Split { index: 0, from: 8, to: 9 });
    assert_eq!(blocks, [block(BlockKind::Bullet, "xin **chào**"), block(BlockKind::Bullet, "**bạn** nhé")]);
    let (blocks, edit) = after(&[text("**a**"), text("**b**")], Op::MergeUp(1));
    assert_eq!((blocks, edit.focus), (vec![text("**ab**")], Some((0, Some(1)))));
    let (blocks, _) = after(&bold, Op::Convert(0, BlockKind::Code));
    assert_eq!(blocks, [block(BlockKind::Code, "xin chào bạn nhé")]);
}

#[test]
fn enter_at_the_start_moves_the_block_down_as_it_is() {
    let split = |lines: &[&str]| after(&tree(lines), Op::Split { index: 0, from: 0, to: 0 });
    let (blocks, edit) = split(&["0 - a", "1 - b"]);
    assert_eq!((blocks, edit.focus), (tree(&["0 -", "0 - a", "1 - b"]), Some((1, Some(0)))));
    let done = NoteBlock { checked: true, ..block(BlockKind::Todo, "a") };
    let (blocks, _) = after(std::slice::from_ref(&done), Op::Split { index: 0, from: 0, to: 0 });
    assert_eq!(blocks, [block(BlockKind::Todo, ""), done]);
    let (blocks, _) = after(&[block(BlockKind::Heading1, "a")], Op::Split { index: 0, from: 0, to: 0 });
    assert_eq!(blocks, [text(""), block(BlockKind::Heading1, "a")]);
}

#[test]
fn a_new_block_takes_the_place_of_an_empty_last_line() {
    let quote = |text| block(BlockKind::Quote, text);
    assert!(!leaves_empty_line(&quote("a"), 1, 1));
    assert!(!leaves_empty_line(&quote("a\n\nb"), 2, 2));
    assert!(!leaves_empty_line(&block(BlockKind::Code, "a\n"), 2, 2), "code may have empty lines");
    assert!(leaves_empty_line(&quote("a\n"), 2, 2));
    assert_eq!(after(&[text("a\n")], Op::Split { index: 0, from: 2, to: 2 }).0, [text("a"), text("")]);
    assert_eq!(after(&[quote("a\n")], Op::Split { index: 0, from: 2, to: 2 }).0, [quote("a"), text("")]);
}

#[test]
fn a_prefix_in_one_of_several_lines_changes_that_line() {
    let blocks = [text("**một**\n- \nba")];
    let line = typed_line(&blocks[0], 0, 6).expect("a list item");
    let (now, edit) = after(&blocks, line);
    assert_eq!(
        (now, edit.focus),
        (vec![text("**một**"), block(BlockKind::Bullet, ""), text("ba")], Some((1, Some(0))))
    );
    let (now, _) = after(&[text("1) hai\nba")], typed_line(&text("1) hai\nba"), 0, 3).expect("a number"));
    assert_eq!(now, [block(BlockKind::Numbered, "hai"), text("ba")]);
    let (now, _) = after(&[block(BlockKind::Heading1, "a\n- ")], typed_line(&block(BlockKind::Heading1, "a\n- "), 0, 4).expect("an item"));
    assert_eq!(now, [block(BlockKind::Heading1, "a"), block(BlockKind::Bullet, "")]);
    let (now, edit) = after(&[text("a\n---")], typed_line(&text("a\n---"), 0, 5).expect("a line"));
    assert_eq!((now, edit.focus), (vec![text("a"), block(BlockKind::Divider, ""), text("")], Some((2, Some(0)))));
    assert_eq!(typed_line(&text("a\n- b"), 0, 5), None, "it was there before");
    assert_eq!(typed_line(&text("- a"), 0, 2), None, "one line is up to the whole block");
    assert_eq!(typed_line(&block(BlockKind::Quote, "a\n- "), 0, 4), None);
}

#[test]
fn the_slash_menu_opens_in_any_line_and_only_a_choice_makes_a_block() {
    let mut edit = BlockEdit::default();
    let lines = |kind| block(kind, "**mộ**t\n/\nba");
    for kind in [BlockKind::Text, BlockKind::Heading1, BlockKind::Quote] {
        edit.slash = None;
        edit.typed_slash(&lines(kind), 0, 5);
        assert_eq!(edit.slash_query(0, &lines(kind)).as_deref(), Some(""));
    }
    let typed = [block(BlockKind::Quote, "**mộ**t\n/mã\nba")];
    assert_eq!(edit.slash_query(0, &typed[0]).as_deref(), Some("mã"));
    assert_eq!(edit.slash_query(1, &typed[0]), None);
    let mut blocks = typed.to_vec();
    edit.apply(&mut blocks, Op::Slash(0, BlockKind::Code));
    let quote = |text| block(BlockKind::Quote, text);
    assert_eq!((blocks, edit.slash), (vec![quote("**mộ**t"), block(BlockKind::Code, ""), quote("ba")], None));
    edit.typed_slash(&block(BlockKind::Code, "a\n/"), 0, 3);
    edit.typed_slash(&text("a\n/b"), 0, 3);
    edit.typed_slash(&text("a /"), 0, 3);
    assert_eq!(edit.slash, None);
    edit.typed_slash(&text("a\n/"), 0, 3);
    let mut changed = text("a\nb/");
    edit.typed(&mut changed, 0, false);
    assert_eq!(edit.slash, None, "the sign is not at the start of its line any more");
}

#[test]
fn delete_at_the_end_takes_what_is_below() {
    let delete = |lines: &[&str]| after(&tree(lines), Op::MergeDown(0));
    let (blocks, edit) = delete(&["0 . a", "0 - b"]);
    assert_eq!((blocks, edit.focus), (tree(&["0 . ab"]), Some((0, Some(1)))));
    assert_eq!(delete(&["0 .", "0 - b"]).0, tree(&["0 - b"]), "an empty line goes, not the list");
    assert_eq!(delete(&["0 + a", "1 - x", "0 . b"]).0, tree(&["0 + ab", "1 - x"]));
    assert_eq!(delete(&["0 . a"]).0, tree(&["0 . a"]));
    let (blocks, _) = after(&[text("a"), block(BlockKind::Divider, ""), text("b")], Op::MergeDown(0));
    assert_eq!(blocks, [text("a"), text("b")]);
    assert_eq!(after(&[text("a"), picture("b")], Op::MergeDown(0)).0, [text("a"), picture("b")]);
}

#[test]
fn copied_blocks_go_in_whole() {
    let paste = |blocks: &[NoteBlock], at, pasted: Vec<NoteBlock>| {
        after(blocks, Op::PasteBlocks { index: 0, from: at, to: at, blocks: pasted })
    };
    let (blocks, _) = paste(&[text("ab")], 1, vec![picture(""), block(BlockKind::Todo, "x")]);
    assert_eq!(blocks, [text("a"), picture(""), block(BlockKind::Todo, "xb")]);
    let (blocks, edit) = paste(&[text("ab")], 1, vec![text("x"), block(BlockKind::Divider, "")]);
    assert_eq!(blocks, [text("ax"), block(BlockKind::Divider, ""), text("b")]);
    assert_eq!(edit.focus, Some((2, Some(0))));
    let (blocks, _) = paste(&[text("")], 0, vec![block(BlockKind::Divider, "")]);
    assert_eq!(blocks, [block(BlockKind::Divider, ""), text("")]);
}

#[test]
fn several_blocks_are_replaced_and_moved_in_at_once() {
    let (blocks, edit) =
        after(&tree(&["0 . a", "0 - b", "1 - c", "1 - d"]), Op::Replace { from: 1, to: 3, with: vec![] });
    assert_eq!((blocks, edit.focus), (tree(&["0 . a", "1 - d"]), Some((0, None))));
    let (blocks, _) = after(&tree(&["0 . a", "0 . b"]), Op::Replace { from: 0, to: 2, with: vec![] });
    assert_eq!(blocks, [text("")], "one always stays");
    let (blocks, _) = after(&[block(BlockKind::Divider, ""), text("a")], Op::Replace { from: 1, to: 2, with: vec![] });
    assert_eq!(blocks, [block(BlockKind::Divider, ""), text("")], "there is always a text to go on in");
    let all = |step| Op::IndentAll { from: 1, to: 3, step };
    assert_eq!(after(&tree(&["0 - a", "0 - b", "0 - c"]), all(1)).0, tree(&["0 - a", "1 - b", "1 - c"]));
    assert_eq!(after(&tree(&["0 - a", "1 - b", "1 - c"]), all(-1)).0, tree(&["0 - a", "0 - b", "0 - c"]));
}
