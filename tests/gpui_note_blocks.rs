//! The block editor of a note, on GPUI's test platform: no display, no network, no files.
#![cfg(feature = "gpui-tests")]

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    div, point, px, AppContext, ClipboardItem, Context, Entity, EntityInputHandler, Image, ImageFormat,
    InteractiveElement, IntoElement, Modifiers, MouseButton, ParentElement, Render, RenderImage, ScrollHandle,
    StatefulInteractiveElement, Styled, TestAppContext, VisualTestContext, Window,
};
use gpui_component::Root;
use zalo_rust::gpui_ui::theme::Palette;
use zalo_rust::gpui_ui::views::note_blocks::{NoteBlocks, NoteBlocksEvent};
use zalo_rust::note_blocks::{from_legacy, BlockKind, NoteBlock, MAX_BLOCKS};
use zalo_rust::personal_notes::{MessageSource, NoteColor};
use zalo_rust::ui_core::note_block_edit::BlockEdit;

const PASTE: &str = if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" };
const NEW_BLOCK: &str = if cfg!(target_os = "macos") { "cmd-enter" } else { "ctrl-enter" };
const UNDO: &str = if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" };
const REDO: &str = if cfg!(target_os = "macos") { "cmd-shift-z" } else { "ctrl-y" };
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
                NoteBlocksEvent::OpenLink(url) => format!("link {url}"),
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

    /// Click the middle of the control with this name.
    fn press(&mut self, name: &'static str) {
        let area = self.area(name).unwrap_or_else(|| panic!("no {name}"));
        self.click(area.center().x.as_f32(), area.center().y.as_f32());
    }

    fn area(&mut self, name: &'static str) -> Option<gpui::Bounds<gpui::Pixels>> {
        self.cx.debug_bounds(name)
    }

    /// Pull the handle of the block at `index` to a place.
    fn drag(&mut self, index: usize, to: (f32, f32)) {
        self.focus(index, None);
        let row = self.field_area(index).top().as_f32() + 9.0;
        let handle = self.area("Tùy chọn khối").expect("a handle").center();
        assert!((handle.y.as_f32() - row).abs() < 8.0, "{handle:?} is not beside {row}");
        self.cx.simulate_mouse_move(handle, None, Modifiers::none());
        self.cx.simulate_mouse_down(handle, MouseButton::Left, Modifiers::none());
        for at in [(handle.x.as_f32() + 9.0, handle.y.as_f32() + 9.0), to, to] {
            self.cx.simulate_mouse_move(point(px(at.0), px(at.1)), Some(MouseButton::Left), Modifiers::none());
            self.cx.run_until_parked();
        }
        self.cx.simulate_mouse_up(point(px(to.0), px(to.1)), MouseButton::Left, Modifiers::none());
        self.cx.run_until_parked();
    }

    fn levels(&self) -> Vec<(u8, String)> {
        self.blocks().into_iter().map(|block| (block.indent, block.text)).collect()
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
        (">> ", BlockKind::Toggle),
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
    assert_eq!(note.shown()[2..], [(BlockKind::Text, "a\nb".into())]);
    note.keys("backspace backspace shift-enter");
    note.type_text("b");
    assert_eq!(note.shown()[2], (BlockKind::Text, "a\nb".into()));
    note.keys(NEW_BLOCK);
    note.type_text("c");
    assert_eq!(note.shown()[3], (BlockKind::Text, "c".into()));
    note.sync(Some(vec![NoteBlock::new(BlockKind::Heading1, "A")]), BlockEdit::default());
    note.focus(0, None);
    note.keys("enter");
    assert_eq!(note.shown(), [(BlockKind::Heading1, "A\n".into())]);
    note.keys(NEW_BLOCK);
    assert_eq!(note.shown(), [(BlockKind::Heading1, "A".into()), (BlockKind::Text, String::new())]);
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
    assert_eq!((note.focused(), note.field(2).1), (Some(2), 3..3));
    note.keys("up");
    assert_eq!((note.focused(), note.field(0).1), (Some(0), 5..5));
    assert_eq!(note.heard(), [""; 0]);
}

#[gpui::test]
fn the_arrows_keep_their_place_from_block_to_block(cx: &mut TestAppContext) {
    let mut note = open(vec![text("một hai"), text("dong tren\nduoi"), text("ba")], cx);
    note.focus(0, Some(2));
    note.keys("down");
    assert_eq!(note.focused(), Some(1));
    let place = note.field(1).1.start;
    assert!((1..9).contains(&place), "not at an edge: {place}");
    note.keys("down");
    assert_eq!(note.focused(), Some(1), "the first of two lines leads to the second");
    note.keys("down");
    assert_eq!(note.focused(), Some(2));
    note.keys("end down");
    assert_eq!((note.focused(), note.field(2).1), (Some(2), 2..2));
    note.sync(Some(vec![text("mot hai ba"), text(""), text("mot hai ba")]), BlockEdit::default());
    note.focus(0, Some(6));
    note.keys("down down");
    assert_eq!((note.focused(), note.field(2).1), (Some(2), 6..6), "an empty line between does not matter");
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
    note.keys("escape");
    assert_eq!(note.read(NoteBlocks::slash_block), None);
    assert_eq!(note.shown()[0].1, "/khong co");
    note.keys("shift-enter");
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
    note.keys("enter up escape");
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
    assert_eq!(note.field(0), ("chào bạn".into(), 0..11), "the marks are not in the text people see");
    note.keys(bold);
    assert_eq!(note.shown()[0].1, "chào bạn");
    note.keys(UNDO);
    assert_eq!(note.shown()[0].1, "**chào bạn**");
    note.keys(UNDO);
    assert_eq!(note.shown()[0].1, "chào bạn");
    note.keys(REDO);
    assert_eq!(note.shown()[0].1, "**chào bạn**");
    // Marks at the start of the text are not a list.
    note.sync(Some(vec![text(" ab")]), BlockEdit::default());
    note.focus(0, None);
    note.keys(SELECT_ALL);
    note.keys(if cfg!(target_os = "macos") { "cmd-i" } else { "ctrl-i" });
    assert_eq!(note.shown(), [(BlockKind::Text, " *ab*".into())]);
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
    let source =
        MessageSource { thread_id: "7".into(), message_id: "m1".into(), file_id: None, display_name: "An".into() };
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
    note.press("Chuyển thành");
    note.press("Tiêu đề 1");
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

fn levels(of: &[(u8, &str)]) -> Vec<(u8, String)> {
    of.iter().map(|(level, text)| (*level, (*text).to_owned())).collect()
}

fn item(indent: u8, text: &str) -> NoteBlock {
    NoteBlock { indent, ..NoteBlock::new(BlockKind::Bullet, text) }
}

#[gpui::test]
fn marks_vanish_as_they_are_typed(cx: &mut TestAppContext) {
    let mut note = open(vec![text("")], cx);
    note.focus(0, None);
    note.type_text("xin **chào** bạn");
    assert_eq!(note.shown()[0].1, "xin **chào** bạn");
    assert_eq!(note.field(0), ("xin chào bạn".into(), 15..15));
    note.focus(0, Some(4));
    note.keys("backspace");
    assert_eq!(note.shown()[0].1, "xin**chào** bạn");
    note.keys(UNDO);
    assert_eq!((note.shown()[0].1.as_str(), note.field(0).1), ("xin **chào** bạn", 4..4));
}

#[gpui::test]
fn the_keys_of_a_mark_work_before_its_letters(cx: &mut TestAppContext) {
    let mut note = open(vec![text("a ")], cx);
    note.focus(0, None);
    let bold = if cfg!(target_os = "macos") { "cmd-b" } else { "ctrl-b" };
    note.keys(bold);
    note.type_text("bc");
    note.keys(bold);
    note.type_text(" d");
    assert_eq!(note.shown()[0].1, "a **bc** d");
    note.compose(0, " chaof");
    note.keys(bold);
    assert_eq!(note.view.update(note.cx, NoteBlocks::take_blocks)[0].text, "a **bc** d chaof");
}

#[gpui::test]
fn undo_covers_blocks_too(cx: &mut TestAppContext) {
    let mut note = open(vec![item(0, "một hai"), text("ba")], cx);
    note.focus(0, Some(3));
    note.keys("enter alt-shift-down");
    assert_eq!(note.shown().iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>(), ["một", "ba", " hai"]);
    note.keys(UNDO);
    assert_eq!(note.shown()[1].1, " hai");
    note.keys(UNDO);
    assert_eq!(note.shown().len(), 2);
    assert_eq!((note.focused(), note.field(0)), (Some(0), ("một hai".into(), 5..5)));
    note.keys(&format!("{REDO} {REDO}"));
    assert_eq!(note.shown()[2].1, " hai");
    assert_eq!(note.focused(), Some(2));
    // A prefix that became a list is text again and stays so.
    note.sync(Some(vec![text("")]), BlockEdit::default());
    note.focus(0, None);
    note.type_text("- ");
    note.keys(UNDO);
    note.type_text("a");
    assert_eq!(note.shown(), [(BlockKind::Text, "- a".into())]);
}

#[gpui::test]
fn the_bar_shows_over_selected_text(cx: &mut TestAppContext) {
    let mut note = open(vec![text(""), text("chào bạn"), text("sau")], cx);
    note.focus(1, None);
    assert!(note.area("Chữ đậm").is_none());
    note.keys(SELECT_ALL);
    note.press("Chữ đậm");
    assert_eq!(note.shown()[1].1, "**chào bạn**");
    assert_eq!((note.focused(), note.field(1).1), (Some(1), 0..11), "the text stays selected");
    note.press("Chuyển thành");
    note.press("Trích dẫn");
    assert_eq!(note.shown()[1], (BlockKind::Quote, "**chào bạn**".into()));
    assert_eq!(note.field(1).1, 0..11);
    note.press("Tùy chọn khối");
    note.press("Nhân bản");
    assert_eq!(note.shown().len(), 4);
    note.keys("left");
    assert!(note.area("Chữ đậm").is_none());
    note.sync(Some(vec![NoteBlock::new(BlockKind::Code, "mã")]), BlockEdit::default());
    note.focus(0, None);
    note.keys(SELECT_ALL);
    assert!(note.area("Chữ đậm").is_none(), "code has no marks");
}

#[gpui::test]
fn the_bar_waits_for_the_mouse(cx: &mut TestAppContext) {
    let mut note = open(vec![text("chào bạn")], cx);
    let area = note.field_area(0);
    let at = |x: f32| point(area.left() + px(x), area.center().y);
    note.cx.simulate_mouse_down(at(3.0), MouseButton::Left, Modifiers::none());
    note.cx.simulate_mouse_move(at(40.0), Some(MouseButton::Left), Modifiers::none());
    note.cx.run_until_parked();
    assert!(!note.field(0).1.is_empty() && note.area("Chữ đậm").is_none());
    note.cx.simulate_mouse_up(at(40.0), MouseButton::Left, Modifiers::none());
    note.cx.run_until_parked();
    assert!(note.area("Chữ đậm").is_some());
}

#[gpui::test]
fn links_are_made_opened_and_removed(cx: &mut TestAppContext) {
    let mut note = open(vec![text(""), text("xem trang")], cx);
    note.focus(1, None);
    note.keys(SELECT_ALL);
    note.press("Liên kết");
    note.type_text("sai");
    note.keys("enter");
    assert_eq!(note.shown()[1].1, "xem trang");
    note.type_text(".vn");
    note.keys("enter");
    assert_eq!(note.shown()[1].1, "[xem trang](https://sai.vn)");
    assert_eq!((note.focused(), note.field(1).0.as_str()), (Some(1), "xem trang"));
    note.heard();
    note.focus(1, Some(3));
    note.press("Mở liên kết");
    let area = note.field_area(1);
    let at = point(area.left() + px(30.0), area.center().y);
    let ctrl =
        Modifiers { control: !cfg!(target_os = "macos"), platform: cfg!(target_os = "macos"), ..Modifiers::none() };
    note.cx.simulate_click(at, ctrl);
    note.cx.run_until_parked();
    assert_eq!(note.heard(), ["link https://sai.vn", "link https://sai.vn"]);
    note.press("Sửa liên kết");
    note.keys("escape");
    assert_eq!(note.focused(), Some(1), "Escape leaves the address alone");
    note.press("Gỡ liên kết");
    assert_eq!(note.shown()[1].1, "xem trang");
    note.focus(1, None);
    note.keys(SELECT_ALL);
    note.cx.write_to_clipboard(ClipboardItem::new_string("https://a.vn/x".into()));
    note.keys(PASTE);
    assert_eq!(note.shown()[1].1, "[xem trang](https://a.vn/x)", "an address goes on the selected text");
}

#[gpui::test]
fn copied_text_keeps_its_marks_here_and_loses_them_elsewhere(cx: &mut TestAppContext) {
    let (copy, cut) = if cfg!(target_os = "macos") { ("cmd-c", "cmd-x") } else { ("ctrl-c", "ctrl-x") };
    let mut note = open(vec![text("**a** b"), text("")], cx);
    note.focus(0, None);
    note.keys(SELECT_ALL);
    note.keys(copy);
    assert_eq!(note.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("a b"));
    note.focus(1, None);
    note.keys(PASTE);
    assert_eq!(note.shown()[1].1, "**a** b");
    note.keys(SELECT_ALL);
    note.keys(cut);
    assert_eq!(note.shown()[1].1, "");
}

#[gpui::test]
fn tab_changes_the_level(cx: &mut TestAppContext) {
    let mut note = open(vec![item(0, "a"), item(0, "b"), item(0, "c")], cx);
    note.focus(2, Some(0));
    note.keys("tab");
    note.focus(1, None);
    note.keys("tab tab");
    assert_eq!(note.levels(), levels(&[(0, "a"), (1, "b"), (2, "c")]));
    let step = note.field_area(1).left() - note.field_area(0).left();
    assert!((step.as_f32() - 26.0).abs() < 0.5, "{step:?}");
    assert_eq!((note.focused(), note.field(1).1), (Some(1), 1..1));
    note.keys("shift-tab");
    assert_eq!(note.levels(), levels(&[(0, "a"), (0, "b"), (1, "c")]));
}

#[gpui::test]
fn a_toggle_hides_what_is_below(cx: &mut TestAppContext) {
    let mut note = open(vec![NoteBlock::new(BlockKind::Toggle, "Chuyến đi"), text("sau")], cx);
    note.focus(0, None);
    note.keys("enter");
    note.type_text("vé");
    assert_eq!(note.levels(), levels(&[(0, "Chuyến đi"), (1, "vé"), (0, "sau")]));
    let below = note.field_area(2).top();
    note.press("Thu gọn");
    assert!(note.blocks()[0].folded);
    assert_eq!(note.focused(), Some(0), "the text cursor does not stay out of sight");
    assert!(note.field_area(2).top() < below - px(15.0));
    note.keys("down");
    assert_eq!(note.focused(), Some(2));
    let edit = BlockEdit { scroll_to: Some(1), ..BlockEdit::default() };
    note.sync(None, edit);
    assert!(!note.blocks()[0].folded, "a block that is looked for shows");
    note.keys("up");
    assert_eq!(note.focused(), Some(1));
}

#[gpui::test]
fn blocks_are_dragged_with_all_below(cx: &mut TestAppContext) {
    let mut note = open(vec![item(0, "a"), item(1, "b"), item(0, "c"), text("d")], cx);
    note.heard();
    let y = note.field_area(3).top().as_f32() + 2.0;
    note.drag(0, (28.0, y));
    assert_eq!(note.levels(), levels(&[(0, "c"), (0, "a"), (1, "b"), (0, "d")]));
    assert_eq!(note.heard(), ["changed"]);
    let y = note.field_area(1).top().as_f32() + 2.0;
    note.drag(3, (28.0 + 26.0, y));
    assert_eq!(note.levels(), levels(&[(0, "c"), (1, "d"), (0, "a"), (1, "b")]));
    note.keys(UNDO);
    assert_eq!(note.levels(), levels(&[(0, "c"), (0, "a"), (1, "b"), (0, "d")]));
    note.heard();
    note.drag(0, (28.0, 6.0));
    assert_eq!(note.heard(), [""; 0], "it was let go where it was");
}

#[gpui::test]
fn the_keys_work_in_the_block_menu(cx: &mut TestAppContext) {
    let mut note = open(vec![text("một"), text("hai")], cx);
    note.focus(0, Some(1));
    note.click(28.0, 12.0);
    assert!(note.area("Xóa khối").is_some());
    note.keys("escape");
    assert!(note.area("Xóa khối").is_none());
    assert_eq!((note.focused(), note.field(0).1), (Some(0), 1..1));
    note.click(28.0, 12.0);
    note.keys(if cfg!(target_os = "macos") { "cmd-d" } else { "ctrl-d" });
    assert_eq!((note.shown().len(), note.focused()), (3, Some(1)));
    note.click(28.0, 12.0 + 26.0);
    note.keys("delete");
    assert_eq!((note.shown().len(), note.focused()), (2, Some(0)));
    note.click(28.0, 12.0);
    note.click(28.0, 12.0);
    assert!(note.area("Xóa khối").is_none(), "the handle closes it again");
}

#[gpui::test]
fn the_slash_menu_stays_clear_of_what_is_typed(cx: &mut TestAppContext) {
    let mut note = open((0..30).map(|_| text("a")).chain([text("")]).collect(), cx);
    for index in [0, 30] {
        note.focus(index, None);
        note.keys(NEW_BLOCK);
        note.type_text("/");
        let at = note.focused().expect("a text cursor");
        let line = note.field_area(at);
        let first = note.area("Văn bản").expect("the menu");
        assert!(first.top() >= line.bottom() || first.bottom() <= line.top(), "{first:?} covers {line:?}");
        note.keys("escape");
    }
}

#[gpui::test]
fn the_slash_menu_opens_at_the_line_being_typed(cx: &mut TestAppContext) {
    let mut note = open(vec![text("một\n\nba\nbốn\nnăm\nsáu\nbảy")], cx);
    note.focus(0, Some(4));
    note.type_text("/");
    let field = note.field_area(0);
    let first = note.area("Văn bản").expect("the menu");
    let line = field.size.height / 7.0;
    assert!(first.top() >= field.top() + line * 2.0, "{first:?} covers its line in {field:?}");
    assert!(first.top() < field.bottom(), "{first:?} is far from its line in {field:?}");
    note.keys("escape");
    assert_eq!(note.blocks().len(), 1);
}

#[gpui::test]
fn every_line_takes_its_own_kind(cx: &mut TestAppContext) {
    let mut note = open(Vec::new(), cx);
    note.focus(0, None);
    note.type_text("Chợ");
    note.keys("enter");
    note.type_text("sáng");
    note.keys("enter");
    note.type_text("- cá");
    note.keys("enter");
    note.type_text("rau");
    note.keys("enter enter");
    note.type_text("1. xe");
    note.keys("enter");
    note.type_text("vé");
    note.keys("enter enter");
    note.type_text("/");
    assert_eq!(note.read(NoteBlocks::slash_block), Some(5));
    note.type_text("trich");
    note.keys("enter");
    note.type_text("hết");
    let is = |kind, text: &str| (kind, text.to_owned());
    let all = [
        is(BlockKind::Text, "Chợ\nsáng"),
        is(BlockKind::Bullet, "cá"),
        is(BlockKind::Bullet, "rau"),
        is(BlockKind::Numbered, "xe"),
        is(BlockKind::Numbered, "vé"),
        is(BlockKind::Quote, "hết"),
    ];
    assert_eq!(note.shown(), all);
    note.keys("enter");
    note.keys(NEW_BLOCK);
    note.type_text("x");
    assert_eq!(note.shown()[5..], [is(BlockKind::Quote, "hết"), is(BlockKind::Text, "x")]);
}

#[gpui::test]
fn a_line_of_an_older_text_takes_its_own_kind(cx: &mut TestAppContext) {
    let mut note = open(vec![text("một\nhai\nba")], cx);
    note.focus(0, Some(4));
    note.type_text("- ");
    note.type_text("x");
    let is = |kind, text: &str| (kind, text.to_owned());
    let all = [is(BlockKind::Text, "một"), is(BlockKind::Bullet, "xhai"), is(BlockKind::Text, "ba")];
    assert_eq!(note.shown(), all);
    assert_eq!((note.focused(), note.field(1)), (Some(1), ("xhai".into(), 1..1)));
    note.keys(UNDO);
    note.keys(UNDO);
    assert_eq!(note.shown(), [is(BlockKind::Text, "một\n- hai\nba")], "undo leaves what was typed");
    note.type_text("y");
    assert_eq!(note.shown(), [is(BlockKind::Text, "một\n- yhai\nba")]);
    note.sync(Some(vec![text("một")]), BlockEdit::default());
    note.focus(0, None);
    note.keys("enter");
    note.type_text("/");
    assert_eq!(note.read(NoteBlocks::slash_block), Some(0));
    assert_eq!(note.shown(), [is(BlockKind::Text, "một\n/")], "the sign alone makes no block");
    note.keys("escape");
    assert_eq!((note.read(NoteBlocks::slash_block), note.shown().len()), (None, 1));
    note.keys("backspace");
    note.type_text("/trich");
    note.keys("enter");
    assert_eq!(note.shown(), [is(BlockKind::Text, "một"), is(BlockKind::Quote, "")]);
    note.type_text("x");
    assert_eq!(note.shown()[1], is(BlockKind::Quote, "x"));
}

#[gpui::test]
fn enter_goes_on_when_nothing_fits_the_slash(cx: &mut TestAppContext) {
    let mut note = open(vec![text("")], cx);
    note.focus(0, None);
    note.type_text("/zzz");
    note.keys("enter");
    note.type_text("a");
    assert_eq!(note.shown(), [(BlockKind::Text, "/zzz\na".into())]);
}

#[gpui::test]
fn left_right_and_delete_cross_blocks(cx: &mut TestAppContext) {
    let mut note = open(vec![text("ab"), text("cd")], cx);
    note.focus(0, None);
    note.keys("right");
    assert_eq!((note.focused(), note.field(1).1), (Some(1), 0..0));
    note.keys("left");
    assert_eq!((note.focused(), note.field(0).1), (Some(0), 2..2));
    note.keys("delete");
    assert_eq!(note.shown(), [(BlockKind::Text, "abcd".into())]);
    note.type_text("x");
    assert_eq!(note.shown()[0].1, "abxcd");
}

#[gpui::test]
fn whole_blocks_are_chosen_with_the_keys(cx: &mut TestAppContext) {
    let todo = NoteBlock { checked: true, ..NoteBlock::new(BlockKind::Todo, "**hai**") };
    let blocks = vec![text("một"), todo.clone(), text("ba")];
    let mut note = open(blocks.clone(), cx);
    note.focus(0, Some(1));
    note.keys(SELECT_ALL);
    assert_eq!((note.field(0).1, note.read(NoteBlocks::chosen_blocks)), (0..5, None), "the text first");
    note.keys(SELECT_ALL);
    assert_eq!(note.read(NoteBlocks::chosen_blocks), Some((0, 2)));
    note.keys("escape");
    assert_eq!((note.focused(), note.read(NoteBlocks::chosen_blocks)), (Some(2), None));
    note.focus(0, None);
    note.keys("shift-down");
    assert_eq!(note.read(NoteBlocks::chosen_blocks), Some((0, 1)));
    let modifier = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
    note.keys(&format!("{modifier}-c"));
    let copied = note.cx.update(|_, cx| cx.read_from_clipboard()).and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("một\n[x] hai"));
    note.keys("backspace");
    assert_eq!((note.shown(), note.focused()), (vec![(BlockKind::Text, "ba".into())], Some(0)));
    note.keys(UNDO);
    assert_eq!(note.blocks(), blocks);
    note.focus(2, None);
    note.keys(NEW_BLOCK);
    note.keys(PASTE);
    assert_eq!(note.blocks(), [text("một"), todo.clone(), text("ba"), text("một"), todo.clone()]);
    note.keys("shift-up tab");
    assert_eq!(note.levels()[3..], [(1, "một".into()), (1, "**hai**".into())]);
    note.type_text("x");
    assert_eq!(note.blocks(), [text("một"), todo, text("ba"), text("x")], "a letter goes in their place");
    note.type_text("y");
    assert_eq!(note.blocks()[3].text, "xy");
}

#[gpui::test]
fn whole_blocks_are_chosen_with_the_mouse(cx: &mut TestAppContext) {
    let mut note = open(vec![text("một"), text("hai"), text("ba")], cx);
    let at = |note: &Note, index| note.field_area(index).origin + point(px(8.0), px(6.0));
    let places = [at(&note, 0), at(&note, 1), at(&note, 2)];
    let left = Some(MouseButton::Left);
    note.cx.simulate_mouse_move(places[0], None, Modifiers::none());
    note.cx.simulate_mouse_down(places[0], MouseButton::Left, Modifiers::none());
    note.cx.run_until_parked();
    for (to, chosen) in [(2, Some((0, 2))), (0, None), (1, Some((0, 1)))] {
        note.cx.simulate_mouse_move(places[to], left, Modifiers::none());
        note.cx.run_until_parked();
        assert_eq!(note.read(NoteBlocks::chosen_blocks), chosen);
    }
    note.cx.simulate_mouse_up(places[1], MouseButton::Left, Modifiers::none());
    note.cx.run_until_parked();
    note.cx.simulate_mouse_move(places[2], None, Modifiers::none());
    assert_eq!(note.read(NoteBlocks::chosen_blocks), Some((0, 1)));
    note.click(places[2].x.as_f32(), places[2].y.as_f32());
    assert_eq!((note.read(NoteBlocks::chosen_blocks), note.focused()), (None, Some(2)));
    note.cx.simulate_click(places[1], Modifiers::shift());
    note.cx.run_until_parked();
    assert_eq!(note.read(NoteBlocks::chosen_blocks), Some((1, 2)));
    note.keys("delete");
    assert_eq!(note.blocks(), [text("một")]);
}
