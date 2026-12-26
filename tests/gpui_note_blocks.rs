//! The block editor of a note, on GPUI's test platform: no display, no network, no files.
#![cfg(feature = "gpui-tests")]

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    div, point, px, AppContext, ClipboardItem, Context, Entity, EntityInputHandler, Image, ImageFormat,
    InteractiveElement, IntoElement, Modifiers, ParentElement, Render, RenderImage, ScrollHandle,
    StatefulInteractiveElement, Styled, TestAppContext, VisualTestContext, Window,
};
use gpui_component::Root;
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::gpui_ui::views::note_blocks::{NoteBlocks, NoteBlocksEvent};
use zalo_rust::note_blocks::{from_legacy, BlockKind, NoteBlock, MAX_BLOCKS};
use zalo_rust::personal_notes::{MessageSource, NoteColor};
use zalo_rust::ui_core::note_block_edit::BlockEdit;

const PASTE: &str = if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" };
const UNDO: &str = if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" };
const SELECT_ALL: &str = if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" };

struct Page {
    blocks: Entity<NoteBlocks>,
    scroll: ScrollHandle,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().id("page").size_full().overflow_y_scroll().track_scroll(&self.scroll).child(self.blocks.clone())
    }
}

struct Note<'a> {
    view: Entity<NoteBlocks>,
    scroll: ScrollHandle,
    events: Rc<RefCell<Vec<String>>>,
    cx: &'a mut VisualTestContext,
}

fn open(blocks: Vec<NoteBlock>, cx: &mut TestAppContext) -> Note<'_> {
    cx.update(|cx| zalo_rust::gpui_ui::init(Palette::built_in(true), "", cx).unwrap());
    let scroll = ScrollHandle::new();
    let (events, mut view) = (Rc::new(RefCell::new(Vec::new())), None);
    let (heard, handle) = (events.clone(), scroll.clone());
    let (_, cx) = cx.add_window_view(|window, cx| {
        let blocks = cx.new(|_| NoteBlocks::new(blocks, handle.clone()));
        cx.subscribe(&blocks, move |_, _, event: &NoteBlocksEvent, _| {
            heard.borrow_mut().push(match event {
                NoteBlocksEvent::Changed => "changed".to_owned(),
                NoteBlocksEvent::OpenSource(source) => format!("message {}", source.message_id),
                NoteBlocksEvent::OpenImage(path) => format!("image {path}"),
                NoteBlocksEvent::PasteFiles => "files".to_owned(),
            });
        })
        .detach();
        view = Some(blocks.clone());
        let page = cx.new(|_| Page { blocks, scroll: handle });
        Root::new(page, window, cx)
    });
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(gpui::size(px(700.0), px(600.0)));
    cx.run_until_parked();
    Note { view: view.unwrap(), scroll, events, cx }
}

fn text(text: &str) -> NoteBlock {
    NoteBlock::new(BlockKind::Text, text)
}

impl Note<'_> {
    fn sync(&mut self, blocks: Option<Vec<NoteBlock>>, mut edit: BlockEdit) -> BlockEdit {
        let blocks = blocks.unwrap_or_else(|| self.blocks());
        self.view.update(self.cx, |view, cx| view.sync(blocks, &mut edit, cx));
        self.cx.run_until_parked();
        edit
    }

    fn focus(&mut self, index: usize, place: Option<usize>) {
        self.sync(None, BlockEdit { focus: Some((index, place)), ..BlockEdit::default() });
        assert_eq!(self.focused(), Some(index));
    }

    fn keys(&mut self, keys: &str) {
        for key in keys.split(' ') {
            self.cx.simulate_keystrokes(key);
            self.cx.run_until_parked();
        }
    }

    fn type_text(&mut self, text: &str) {
        for letter in text.chars() {
            self.cx.simulate_input(&letter.to_string());
            self.cx.run_until_parked();
        }
    }

    /// Let an input method put `text` together at the text cursor.
    fn compose(&mut self, index: usize, text: &str) {
        let field = self.read(|view| view.field(index).cloned()).expect("drawn");
        self.cx.update(|window, cx| {
            field.update(cx, |field, cx| field.replace_and_mark_text_in_range(None, text, None, window, cx));
        });
        self.cx.run_until_parked();
    }

    fn read<R>(&self, read: impl FnOnce(&NoteBlocks) -> R) -> R {
        self.cx.read(|cx| read(self.view.read(cx)))
    }

    fn blocks(&self) -> Vec<NoteBlock> {
        self.read(|view| view.blocks().to_vec())
    }

    fn focused(&self) -> Option<usize> {
        self.read(NoteBlocks::focused_block)
    }

    fn shown(&self) -> Vec<(BlockKind, String)> {
        self.blocks().into_iter().map(|block| (block.kind, block.text)).collect()
    }

    /// Text of the field of a block and its selection in bytes.
    fn field(&self, index: usize) -> (String, std::ops::Range<usize>) {
        self.cx.read(|cx| {
            let field = self.view.read(cx).field(index).expect("drawn").read(cx);
            (field.value().to_string(), field.selected_range())
        })
    }

    fn field_area(&self, index: usize) -> gpui::Bounds<gpui::Pixels> {
        self.cx.read(|cx| self.view.read(cx).field(index).expect("drawn").read(cx).input_bounds())
    }

    fn click(&mut self, x: f32, y: f32) {
        self.cx.simulate_mouse_move(point(px(x), px(y)), None, Modifiers::none());
        self.cx.run_until_parked();
        self.cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn heard(&self) -> Vec<String> {
        self.events.take()
    }
}

#[gpui::test]
fn markdown_prefixes_change_the_kind_as_they_are_typed(cx: &mut TestAppContext) {
    let mut note = open(Vec::new(), cx);
    assert_eq!(note.blocks(), [NoteBlock::default()]);
    assert_eq!(note.heard(), [""; 0], "an empty note is not changed by being shown");
    let kinds = [
        ("# ", BlockKind::Heading1),
        ("## ", BlockKind::Heading2),
        ("### ", BlockKind::Heading3),
        ("- ", BlockKind::Bullet),
        ("1. ", BlockKind::Numbered),
        ("[x] ", BlockKind::Todo),
        ("> ", BlockKind::Quote),
        ("!> ", BlockKind::Callout),
        ("```", BlockKind::Code),
    ];
    for (prefix, kind) in kinds {
        note.sync(Some(vec![text("")]), BlockEdit::default());
        note.focus(0, None);
        note.type_text(prefix);
        note.type_text("Chào");
        assert_eq!(note.shown(), [(kind, "Chào".to_owned())], "{prefix}");
        assert_eq!(note.field(0).0, "Chào");
        assert_eq!(note.blocks()[0].checked, prefix == "[x] ");
    }
    assert!(note.heard().contains(&"changed".to_owned()));
    note.sync(Some(vec![text("")]), BlockEdit::default());
    note.focus(0, None);
    note.type_text("---");
    note.type_text("Sau");
    assert_eq!(note.shown(), [(BlockKind::Divider, String::new()), (BlockKind::Text, "Sau".into())]);
}

#[gpui::test]
fn enter_starts_the_next_item_or_breaks_the_line(cx: &mut TestAppContext) {
    let mut note = open(vec![NoteBlock::new(BlockKind::Bullet, "Vé tàu")], cx);
    note.focus(0, Some(2));
    note.keys("enter");
    assert_eq!(note.shown(), [(BlockKind::Bullet, "Vé".into()), (BlockKind::Bullet, " tàu".into())]);
    assert_eq!((note.focused(), note.field(1).1), (Some(1), 0..0));
    assert_eq!(note.field(0).0, "Vé");
    note.keys("end enter");
    assert_eq!(note.shown()[2], (BlockKind::Bullet, String::new()));
    note.keys("enter");
    assert_eq!(note.shown()[2], (BlockKind::Text, String::new()), "Enter in an empty item ends the list");
    note.type_text("a");
    note.keys("enter");
    note.type_text("b");
    assert_eq!(note.shown()[2], (BlockKind::Text, "a\nb".into()));
    note.keys(if cfg!(target_os = "macos") { "cmd-enter" } else { "ctrl-enter" });
    note.type_text("c");
    assert_eq!(note.shown()[3], (BlockKind::Text, "c".into()));
    note.sync(Some(vec![NoteBlock::new(BlockKind::Heading1, "A")]), BlockEdit::default());
    note.focus(0, None);
    note.keys("shift-enter");
    assert_eq!(note.shown(), [(BlockKind::Heading1, "A\n".into())]);
}

#[gpui::test]
fn backspace_at_the_start_drops_the_kind_and_then_joins(cx: &mut TestAppContext) {
    let mut note = open(vec![text("Mua"), NoteBlock::new(BlockKind::Todo, "sữa")], cx);
    note.focus(1, Some(0));
    note.keys("backspace");
    assert_eq!(note.shown()[1], (BlockKind::Text, "sữa".into()));
    note.keys("backspace");
    assert_eq!(note.shown(), [(BlockKind::Text, "Muasữa".into())]);
    note.type_text(" ");
    assert_eq!(note.shown()[0].1, "Mua sữa");
    note.keys("backspace");
    assert_eq!(note.shown()[0].1, "Muasữa", "elsewhere it takes a letter");
}

#[gpui::test]
fn the_arrows_go_on_to_the_next_block(cx: &mut TestAppContext) {
    let blocks = vec![text("một"), NoteBlock::new(BlockKind::Divider, ""), text("hai")];
    let mut note = open(blocks, cx);
    note.focus(0, None);
    note.keys("down");
    assert_eq!((note.focused(), note.field(2).1), (Some(2), 0..0));
    note.keys("up");
    assert_eq!((note.focused(), note.field(0).1), (Some(0), 5..5));
    assert_eq!(note.heard(), [""; 0]);
}

#[gpui::test]
fn the_arrows_reach_the_edge_of_the_text_first(cx: &mut TestAppContext) {
    let mut note = open(vec![text("một hai"), text("trên\ndưới"), text("ba")], cx);
    note.focus(0, Some(3));
    note.keys("down");
    assert_eq!((note.focused(), note.field(0).1), (Some(0), 9..9));
    note.keys("down right down");
    assert_eq!(note.focused(), Some(1), "the first of two lines leads to the second");
    note.keys("down down");
    assert_eq!(note.focused(), Some(2));
    note.focus(0, Some(3));
    note.keys("up");
    assert_eq!((note.focused(), note.field(0).1), (Some(0), 0..0));
}

#[gpui::test]
fn a_given_up_word_leaves_the_note(cx: &mut TestAppContext) {
    let mut note = open(vec![text("")], cx);
    note.focus(0, None);
    note.type_text("xin ");
    note.compose(0, "chaof");
    assert_eq!(note.view.update(note.cx, NoteBlocks::take_blocks)[0].text, "xin chaof");
    note.heard();
    note.compose(0, "");
    assert_eq!(note.shown()[0].1, "xin ");
    assert_eq!(note.heard(), ["changed"]);
}

#[gpui::test]
fn a_letter_right_after_enter_goes_to_the_new_block(cx: &mut TestAppContext) {
    let mut note = open(vec![NoteBlock::new(BlockKind::Bullet, "một")], cx);
    note.focus(0, None);
    note.cx.update(|window, cx| {
        for key in ["enter", "a"] {
            window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
        }
    });
    note.cx.run_until_parked();
    assert_eq!(note.shown().iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>(), ["một", "a"]);
}

#[gpui::test]
fn the_keys_come_back_to_a_block_out_of_sight(cx: &mut TestAppContext) {
    let mut note = open(long_note(), cx);
    note.focus(0, None);
    note.scroll.set_offset(point(px(0.0), px(-3000.0)));
    note.view.update(note.cx, |_, cx| cx.notify());
    note.cx.deactivate_window();
    note.cx.run_until_parked();
    note.cx.update(|window, _| window.activate_window());
    note.cx.run_until_parked();
    assert!(note.scroll.offset().y < px(-2900.0), "the page stays: {:?}", note.scroll.offset());
    note.type_text("a");
    assert!(note.blocks()[0].text.ends_with('a'));
}

#[gpui::test]
fn text_the_page_found_goes_in_and_a_repeated_sync_asks_for_nothing(cx: &mut TestAppContext) {
    let mut note = open(vec![text("ab")], cx);
    note.focus(0, Some(1));
    note.cx.update(|window, cx| note.view.update(cx, |view, cx| view.insert_text("x\n- y", window, cx)));
    note.cx.run_until_parked();
    assert_eq!(note.shown(), [(BlockKind::Text, "ax".into()), (BlockKind::Bullet, "yb".into())]);
    assert_eq!(note.read(NoteBlocks::current), Some(1));
    let drawn = Rc::new(RefCell::new(0));
    let count = drawn.clone();
    let _watch = note.cx.update(|_, cx| cx.observe(&note.view, move |_, _| *count.borrow_mut() += 1));
    let edit = note.sync(None, BlockEdit::default());
    assert_eq!((edit.current, *drawn.borrow()), (Some(1), 0));
}

#[gpui::test]
fn the_slash_menu_picks_a_kind(cx: &mut TestAppContext) {
    let mut note = open(vec![text("")], cx);
    note.focus(0, None);
    note.type_text("/");
    assert_eq!(note.read(NoteBlocks::slash_block), Some(0));
    note.keys("down down enter");
    assert_eq!(note.shown(), [(BlockKind::Heading2, String::new())]);
    assert_eq!(note.read(NoteBlocks::slash_block), None);
    note.type_text("/ma");
    note.keys("enter");
    assert_eq!(note.shown()[0].0, BlockKind::Code);
    note.keys("backspace");
    note.type_text("/khong co");
    note.keys("enter");
    assert_eq!(note.shown(), [(BlockKind::Text, "/khong co".into())], "nothing fits");
    note.keys("escape");
    assert_eq!(note.read(NoteBlocks::slash_block), None);
    assert_eq!(note.shown()[0].1, "/khong co");
    note.keys("enter");
    assert_eq!(note.shown()[0].1, "/khong co\n");
}

#[gpui::test]
fn the_slash_menu_takes_clicks_and_closes_with_the_text_cursor(cx: &mut TestAppContext) {
    let mut note = open(vec![text(""), text("sau")], cx);
    note.focus(0, None);
    note.type_text("/");
    let field = note.field_area(0);
    let left = field.left().as_f32() + 40.0;
    note.click(left, field.bottom().as_f32() + 45.0);
    assert_eq!(note.shown()[0], (BlockKind::Text, String::new()));
    assert_eq!((note.focused(), note.read(NoteBlocks::slash_block)), (Some(0), None));
    note.type_text("/");
    note.click(650.0, 590.0);
    assert_eq!(note.read(NoteBlocks::slash_block), None, "a click beside it");
    note.keys("backspace");
    note.type_text("/");
    note.focus(1, None);
    assert_eq!(note.read(NoteBlocks::slash_block), None);
}

#[gpui::test]
fn a_word_being_composed_is_not_cut(cx: &mut TestAppContext) {
    let mut note = open(vec![text(""), text("hai")], cx);
    note.focus(0, None);
    note.type_text("xin ");
    note.compose(0, "chaof");
    note.keys("backspace enter up escape");
    assert_eq!(note.blocks().len(), 2, "the keys belong to the input method");
    note.view.update(note.cx, |view, cx| view.set_enabled(true, cx));
    let taken = note.view.update(note.cx, NoteBlocks::take_blocks);
    assert!(taken[0].text.starts_with("xin "), "{:?}", taken[0].text);
}

#[gpui::test]
fn composing_neither_loses_letters_nor_changes_the_kind_early(cx: &mut TestAppContext) {
    let mut note = open(vec![text(""), NoteBlock::new(BlockKind::Todo, "sữa")], cx);
    note.focus(0, None);
    note.compose(0, "- vieejt");
    assert_eq!(note.shown()[0], (BlockKind::Text, String::new()));
    assert_eq!(note.view.update(note.cx, NoteBlocks::take_blocks)[0].text, "- vieejt");
    // A box ticked elsewhere keeps the word, and so does the end of the composition.
    note.compose(0, "việt");
    let y = note.field_area(1).center().y.as_f32();
    note.click(48.0, y);
    assert!(note.blocks()[1].checked);
    assert_eq!(note.shown()[0].1, "việt");
    note.compose(0, "việt nam");
    let field = note.read(|view| view.field(0).cloned()).unwrap();
    note.cx.update(|window, cx| field.update(cx, |field, cx| field.unmark_text(window, cx)));
    note.cx.run_until_parked();
    assert_eq!((note.shown()[0].1.as_str(), note.field(0).0.as_str()), ("việt nam", "việt nam"));
    note.compose(0, " ơi");
    note.view.update(note.cx, |view, cx| {
        let blocks = view.take_blocks(cx);
        let mut more = blocks.clone();
        more.push(NoteBlock::new(BlockKind::Todo, ""));
        view.sync(more, &mut BlockEdit::default(), cx);
    });
    note.cx.run_until_parked();
    assert_eq!((note.shown()[0].1.as_str(), note.field(0).0.as_str()), ("việt nam ơi", "việt nam ơi"));
}

#[gpui::test]
fn pasted_lines_become_blocks(cx: &mut TestAppContext) {
    let mut note = open(vec![text("đầu cuối")], cx);
    note.focus(0, Some(4));
    note.cx.write_to_clipboard(ClipboardItem::new_string("A\n- b\n- c".into()));
    note.keys(PASTE);
    let kinds = [(BlockKind::Text, "đầu A"), (BlockKind::Bullet, "b"), (BlockKind::Bullet, "ccuối")];
    assert_eq!(note.shown(), kinds.map(|(kind, text)| (kind, text.to_owned())));
    assert_eq!((note.focused(), note.field(2).1), (Some(2), 1..1));
    note.cx.write_to_clipboard(ClipboardItem::new_string("một dòng".into()));
    note.keys(PASTE);
    assert_eq!(note.shown()[2].1, "cmột dòngcuối");
    note.sync(Some(vec![NoteBlock::new(BlockKind::Code, "")]), BlockEdit::default());
    note.focus(0, None);
    note.cx.write_to_clipboard(ClipboardItem::new_string("# a\nb".into()));
    note.keys(PASTE);
    assert_eq!(note.shown(), [(BlockKind::Code, "# a\nb".into())]);
    note.heard();
    note.cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, vec![1])));
    note.keys(PASTE);
    assert_eq!(note.heard(), ["files"]);
    assert_eq!(note.shown()[0].1, "# a\nb");
}

#[gpui::test]
fn marks_go_around_the_selection_and_undo_takes_them_off(cx: &mut TestAppContext) {
    let mut note = open(vec![text("chào bạn")], cx);
    note.focus(0, None);
    note.keys(SELECT_ALL);
    let bold = if cfg!(target_os = "macos") { "cmd-b" } else { "ctrl-b" };
    note.keys(bold);
    assert_eq!(note.shown()[0].1, "**chào bạn**");
    assert_eq!(note.field(0), ("**chào bạn**".into(), 2..13));
    note.keys(bold);
    assert_eq!(note.shown()[0].1, "chào bạn");
    note.keys(&format!("{UNDO} {UNDO}"));
    assert_eq!(note.shown()[0].1, "chào bạn");
    // Marks at the start of the text are not a list.
    note.sync(Some(vec![text(" ab")]), BlockEdit::default());
    note.focus(0, None);
    note.keys(SELECT_ALL);
    note.keys(if cfg!(target_os = "macos") { "cmd-i" } else { "ctrl-i" });
    assert_eq!(note.shown(), [(BlockKind::Text, "* ab*".into())]);
}

#[gpui::test]
fn blocks_move_with_their_text_cursor(cx: &mut TestAppContext) {
    let mut note = open(vec![text("một"), text("hai"), text("ba")], cx);
    note.focus(0, None);
    note.keys("alt-shift-down");
    assert_eq!(note.shown().iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>(), ["hai", "một", "ba"]);
    assert_eq!((note.focused(), note.field(1).0.as_str()), (Some(1), "một"));
    note.keys("alt-shift-up alt-shift-up");
    assert_eq!((note.focused(), note.shown()[0].1.as_str()), (Some(0), "một"));
}

#[gpui::test]
fn clicks_tick_open_and_add(cx: &mut TestAppContext) {
    let source = MessageSource {
        thread_id: "7".into(),
        message_id: "m1".into(),
        file_id: None,
        display_name: "An".into(),
    };
    let blocks = vec![
        NoteBlock::new(BlockKind::Todo, "sữa"),
        NoteBlock { source: Some(source), ..NoteBlock::new(BlockKind::Message, "mai nhé") },
        NoteBlock { image: Some("a.png".into()), ..NoteBlock::new(BlockKind::Image, "") },
    ];
    let mut note = open(blocks, cx);
    let picture = image::RgbaImage::from_pixel(200, 100, image::Rgba([9, 9, 9, 255]));
    let picture = std::sync::Arc::new(RenderImage::new(vec![image::Frame::new(picture)]));
    note.view.update(note.cx, |view, cx| view.set_previews([("a.png".to_owned(), picture)].into(), cx));
    note.cx.run_until_parked();
    let y = note.field_area(0).center().y.as_f32();
    note.click(48.0, y);
    assert!(note.blocks()[0].checked);
    let (message, caption) = (note.field_area(1), note.field_area(2));
    assert!((message.left() - note.field_area(0).left()).as_f32() < 0.0, "the text starts below the sender");
    note.click(message.left().as_f32() + 55.0, message.top().as_f32() - 14.0);
    note.click(100.0, caption.top().as_f32() - 100.0);
    assert_eq!(note.heard(), ["changed", "message m1", "image a.png"]);
    note.click(60.0, caption.bottom().as_f32() + 14.0);
    assert_eq!((note.blocks().len(), note.focused()), (4, Some(3)), "Thêm khối");
    // "+" left of the first block, which shows while the text cursor is there.
    note.focus(0, None);
    note.click(9.0, 12.0);
    assert_eq!((note.blocks().len(), note.read(NoteBlocks::slash_block)), (5, Some(1)));
}

#[gpui::test]
fn the_handle_menu_changes_its_block(cx: &mut TestAppContext) {
    let mut note = open(vec![text("một"), text("hai")], cx);
    note.cx.simulate_resize(gpui::size(px(700.0), px(900.0)));
    note.focus(0, Some(0));
    note.click(28.0, 12.0);
    // The second kind of the list.
    note.click(60.0, 24.0 + 6.0 + 14.0 + 6.0 + 30.0 + 6.0 + 15.0);
    assert_eq!(note.shown()[0], (BlockKind::Heading1, "một".into()));
    assert_eq!(note.focused(), Some(0), "the text cursor is back in the block");
}

#[gpui::test]
fn the_room_around_a_text_belongs_to_it(cx: &mut TestAppContext) {
    let mut note = open(vec![text("một"), text("hai")], cx);
    let area = note.field_area(1);
    note.click(area.right().as_f32() - 60.0, area.top().as_f32() - 1.5);
    assert_eq!((note.focused(), note.field(1).1), (Some(1), 3..3));
}

#[gpui::test]
fn a_note_in_the_trash_does_not_change(cx: &mut TestAppContext) {
    let mut note = open(vec![NoteBlock::new(BlockKind::Todo, "sữa")], cx);
    note.view.update(note.cx, |view, cx| view.set_enabled(false, cx));
    note.cx.run_until_parked();
    let area = note.field_area(0);
    note.click(48.0, area.center().y.as_f32());
    note.click(area.left().as_f32() + 20.0, area.center().y.as_f32());
    note.type_text("x");
    note.click(60.0, area.bottom().as_f32() + 14.0);
    assert_eq!(note.blocks(), [NoteBlock::new(BlockKind::Todo, "sữa")]);
    assert_eq!(note.heard(), [""; 0]);
}

/// Every kind, with texts that take several lines.
fn long_note() -> Vec<NoteBlock> {
    let body = "# Tiêu đề khá dài của phần này để xem nó xuống dòng ra sao khi khung ghi chú hẹp lại, rất hẹp\n\
        ## Mục\n### Nhỏ\nĐặt phòng **trước ngày mười hai tháng tới**, nhớ *mang áo ấm* và ~~ô dù~~, mã phòng `DL-204`. \
        Đường đèo buổi tối hay có sương mù nên cả nhóm hẹn nhau đi từ sáng sớm để tới nơi trước giờ ăn trưa.\n- Vé\n\
        1. Gặp ở bến xe rồi cùng nhau ăn sáng, ai tới trễ thì tự bắt xe đi sau và gặp lại mọi người ở khách sạn nhé\n\
        [] Sạc\n> Đi chậm thôi\n!> Quán lẩu đóng cửa thứ Hai và cả những ngày lễ, nên nhớ gọi điện hỏi trước khi tới nơi\n\
        ```\nlet a = 1;\nlet b = 2;\n```\n---\nHết";
    let mut blocks = from_legacy(body, &[]);
    blocks.push(NoteBlock { color: NoteColor::Yellow, ..NoteBlock::new(BlockKind::Message, "Mai đi") });
    blocks.push(NoteBlock { image: Some("x".into()), ..NoteBlock::new(BlockKind::Image, "ảnh") });
    blocks.iter().cycle().take(MAX_BLOCKS).cloned().collect()
}

#[gpui::test]
fn a_long_note_draws_only_what_is_near(cx: &mut TestAppContext) {
    let mut note = open(long_note(), cx);
    let drawn = note.read(NoteBlocks::field_count);
    assert!((10..80).contains(&drawn), "{drawn}");
    let all = note.scroll.max_offset().y.as_f32();
    assert!(all > 40_000.0, "{all}");
    note.sync(None, BlockEdit { scroll_to: Some(1000), ..BlockEdit::default() });
    note.cx.run_until_parked();
    assert!(note.field_area(1000).top().as_f32().abs() < 12.0, "{:?}", note.field_area(1000));
    assert!(note.read(NoteBlocks::field_count) < 160);
    // Blocks above that are drawn for the first time leave the others where they are.
    for _ in 0..60 {
        let before = note.scroll.offset().y;
        let seen = (0..MAX_BLOCKS).find(|index| {
            note.read(|view| view.field(*index).is_some()) && {
                let area = note.field_area(*index);
                area.top() > px(0.0) && area.bottom() < px(600.0) && *index > 700
            }
        });
        let index = seen.expect("a block on screen");
        let top = note.field_area(index).top();
        let moved = px(90.0);
        note.scroll.set_offset(point(px(0.0), before + moved));
        note.view.update(note.cx, |_, cx| cx.notify());
        note.cx.run_until_parked();
        let gone = (note.field_area(index).top() - top - moved).as_f32().abs();
        assert!(gone < 1.5, "block {index} jumped by {gone}");
    }
}

#[gpui::test]
fn the_text_cursor_stays_in_view(cx: &mut TestAppContext) {
    let mut note = open(long_note(), cx);
    note.focus(0, None);
    note.scroll.set_offset(point(px(0.0), px(-3000.0)));
    note.view.update(note.cx, |_, cx| cx.notify());
    note.cx.run_until_parked();
    assert!(note.scroll.offset().y < px(-2900.0), "scrolling away is allowed: {:?}", note.scroll.offset());
    note.type_text("a");
    let area = note.field_area(0);
    assert!(area.bottom() > px(0.0) && area.top() < px(600.0), "{area:?}");
    assert!(note.blocks()[0].text.ends_with('a'));
    note.focus(MAX_BLOCKS - 1, None);
    note.cx.run_until_parked();
    let area = note.field_area(MAX_BLOCKS - 1);
    assert!(area.top() >= px(0.0) && area.bottom() <= px(600.0), "{area:?}");
}
