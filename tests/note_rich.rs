//! Text of a note block without its Markdown marks, and undo.

use zalo_rust::note_blocks::{plain, BlockKind, NoteBlock};
use zalo_rust::note_rich::{typed, web_address, Pending, Rich};
use zalo_rust::ui_core::note_undo::History;

/// Type `letters` one by one at the end of `text` as the editor does; gives back the stored text
/// and what the field shows.
fn write(text: &str, letters: &str) -> (String, String) {
    let (mut text, mut pending): (String, Option<Pending>) = (text.to_owned(), None);
    let mut field = plain(&text);
    for letter in letters.chars() {
        field.push(letter);
        let now = typed(&text, &field, field.chars().count(), pending.as_ref());
        if let Some((shown, caret)) = now.shown {
            assert_eq!(caret, shown.chars().count());
            field = shown;
        }
        (text, pending) = (now.text, now.pending);
        assert_eq!(plain(&text), field, "the field shows what is stored");
    }
    (text, field)
}

#[test]
fn texts_come_back_as_they_were_written() {
    let same = [
        "a **b** *c* ~~d~~ `e*f`",
        "**a *b* c**",
        "xem [trang này](https://example.com/a) nhé",
        "[**đậm** và thường](https://a.vn)",
        "2 * 3 = 6",
        "**chưa đóng",
        "[không phải liên kết](a)",
        "một\n**hai**",
        "",
    ];
    for text in same {
        assert_eq!(Rich::of(text).markdown(), text);
    }
}

#[test]
fn marks_typed_by_hand_turn_into_looks() {
    assert_eq!(write("", "xin **chào** bạn"), ("xin **chào** bạn".into(), "xin chào bạn".into()));
    assert_eq!(write("", "a *b* c ~~d~~ `e` f").1, "a b c d e f");
    assert_eq!(write("", "2 * 3 * 4"), ("2 * 3 * 4".into(), "2 * 3 * 4".into()));
}

#[test]
fn letters_after_a_mark_look_like_the_one_before() {
    assert_eq!(write("**đậm**", " và").0, "**đậm và**");
    assert_eq!(write("`mã`", " và").0, "`mã` và", "code ends with its last letter");
    assert_eq!(write("[a](https://a.vn)", " b").0, "[a](https://a.vn) b", "so does a link");
}

#[test]
fn a_letter_taken_back_and_written_again_keeps_its_look() {
    // How Vietnamese input methods write "đ" over "d".
    let first = typed("a **d**", "a ", 2, None);
    assert_eq!(first.text, "a ");
    let again = typed(&first.text, "a đ", 3, first.pending.as_ref());
    assert_eq!(again.text, "a **đ**");
    let inside = typed("[mo](https://a.vn)", "m", 1, None);
    let inside = typed(&inside.text, "mở", 2, inside.pending.as_ref());
    assert_eq!(inside.text, "[mở](https://a.vn)");
}

#[test]
fn an_edit_changes_only_its_letters() {
    assert_eq!(typed("**ab** cd", "ab Xcd", 4, None).text, "**ab** Xcd");
    assert_eq!(typed("**aa** a", "aaa a", 3, None).text, "**aaa** a", "the cursor tells which letter is new");
    assert_eq!(typed("a **bcd** e", "a  e", 2, None).text, "a  e");
}

#[test]
fn marks_go_on_and_off() {
    let mut text = Rich::of("xin chào bạn");
    text.toggle(4, 8, "**");
    assert_eq!(text.markdown(), "xin **chào** bạn");
    assert!(text.all_have(4, 8, "**") && !text.all_have(3, 8, "**"));
    text.toggle(0, 12, "**");
    assert_eq!(text.markdown(), "**xin chào bạn**");
    text.toggle(0, 4, "**");
    assert_eq!(text.markdown(), "xin **chào bạn**", "no mark before a space");
    text.toggle(4, 8, "*");
    assert_eq!(plain(&text.markdown()), "xin chào bạn");
}

#[test]
fn links_are_put_on_and_taken_off() {
    let mut text = Rich::of("xem trang này");
    text.link(4, 13, web_address("example.com/a(b)").as_deref());
    assert_eq!(text.markdown(), "xem [trang này](https://example.com/a%28b%29)");
    let again = Rich::of(&text.markdown());
    let (from, to, url) = again.link_around(6).expect("a link");
    assert_eq!((from, to, url.as_ref()), (4, 13, "https://example.com/a%28b%29"));
    assert!(again.link_around(2).is_none());
    text.link(4, 13, None);
    assert_eq!(text.markdown(), "xem trang này");
    for typed in ["", "abc", "javascript:alert(1)", "file:///etc/a.b", "a b.c", "an@example.com", "ftp://a.vn"] {
        assert_eq!(web_address(typed), None, "{typed}");
    }
    assert_eq!(web_address(" http://a.vn ").as_deref(), Some("http://a.vn"));
}

#[test]
fn pieces_keep_their_looks() {
    let text = Rich::of("**đậm** thường");
    assert_eq!(text.slice(2, 6).markdown(), "**m** th");
    let mut joined = text.slice(0, 3);
    joined.push(Rich::of("*x*"));
    assert_eq!(plain(&joined.markdown()), "đậmx");
}

fn text(text: &str) -> NoteBlock {
    NoteBlock::new(BlockKind::Text, text)
}

/// Type `words` into the only block, letter by letter.
fn type_words(history: &mut History, blocks: &mut [NoteBlock], words: &str) {
    for letter in words.chars() {
        let old = blocks[0].clone();
        let place = old.text.chars().count();
        blocks[0].text.push(letter);
        history.typed(0, old, &blocks[0], Some((0, place)), Some((0, place + 1)));
    }
}

#[test]
fn undo_goes_back_word_by_word() {
    let (mut history, mut blocks) = (History::default(), vec![text("")]);
    type_words(&mut history, &mut blocks, "xin chào bạn");
    let mut seen = Vec::new();
    while let Some(caret) = history.undo(&mut blocks) {
        seen.push((blocks[0].text.clone(), caret));
    }
    let was = [("xin chào ", 9), ("xin ", 4), ("", 0)];
    assert_eq!(seen, was.map(|(text, place)| (text.to_owned(), Some((0, place)))));
    assert_eq!(history.redo(&mut blocks), Some(Some((0, 4))));
    assert_eq!(blocks[0].text, "xin ");
    type_words(&mut history, &mut blocks, "a");
    assert_eq!(history.redo(&mut blocks), None, "something else was typed");
}

#[test]
fn letters_an_input_method_writes_again_stay_in_the_step() {
    let (mut history, mut blocks) = (History::default(), vec![text("")]);
    for (now, place) in [("c", 1), ("ch", 2), ("cha", 3), ("ch", 2), ("chà", 3), ("chào", 4)] {
        let old = std::mem::replace(&mut blocks[0], text(now));
        let before = old.text.chars().count();
        history.typed(0, old, &blocks[0], Some((0, before)), Some((0, place)));
    }
    assert!(history.undo(&mut blocks).is_some());
    assert_eq!(blocks[0].text, "");
}

#[test]
fn undo_puts_moved_and_removed_blocks_back() {
    let (mut history, first) = (History::default(), vec![text("a"), text("b"), text("c")]);
    let moved = vec![text("b"), text("a"), text("c")];
    history.changed(&first, &moved, Some((0, 1)), Some((1, 1)));
    let removed = vec![text("b"), text("c")];
    history.changed(&moved, &removed, Some((1, 1)), Some((0, 1)));
    history.changed(&removed, &removed, None, None);
    let mut blocks = removed.clone();
    assert_eq!(history.undo(&mut blocks), Some(Some((1, 1))));
    assert_eq!(blocks, moved);
    assert_eq!(history.undo(&mut blocks), Some(Some((0, 1))));
    assert_eq!(blocks, first);
    assert_eq!(history.undo(&mut blocks), None);
    assert!(history.redo(&mut blocks).is_some());
    assert_eq!(blocks, moved);
    let mut other = vec![text("khác")];
    assert_eq!(history.redo(&mut other), None, "the note is another one by now");
    assert_eq!(other, [text("khác")]);
}
