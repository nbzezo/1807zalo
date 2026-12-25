//! Selecting text of messages with the mouse.

use zalo_rust::ui_core::hover_bar::Area;
use zalo_rust::ui_core::text_selection::{joined, Selection, Shown, Unit};

const LINE: f32 = 20.0;

/// Texts of one line below each other, 10 points apart, starting at `lefts`.
fn column(texts: &[(&'static str, f32)]) -> Vec<Shown<'static, usize>> {
    const KEYS: [usize; 5] = [0, 1, 2, 3, 4];
    let place = |at: usize, left: f32| Area::sized(left, at as f32 * 30.0, 100.0, LINE);
    let texts = KEYS.iter().zip(texts).map(|(key, (text, left))| Shown { key, text, area: place(*key, *left) });
    texts.collect()
}

fn selected(selection: &Selection<usize>, shown: &[Shown<usize>]) -> Vec<String> {
    let ranges = selection.ranges(shown).expect("both ends are shown");
    ranges.into_iter().map(|(key, range)| shown[key].text[range].to_owned()).collect()
}

#[test]
fn a_drag_selects_across_texts_both_ways() {
    let shown = column(&[("Chào cả nhà", 0.0), ("họp nhé", 0.0), ("Đồng ý", 0.0)]);
    let mut selection = Selection::press(&shown[0], "Chào ".len(), Unit::Letter);
    assert!(selected(&selection, &shown).is_empty(), "a click selects nothing");
    selection.extend(&shown, (0.0, 0.0), Some((0, "Chào cả".len())));
    assert_eq!(selected(&selection, &shown), ["cả"]);
    selection.extend(&shown, (0.0, 0.0), Some((2, "Đồng".len())));
    assert_eq!(selected(&selection, &shown), ["cả nhà", "họp nhé", "Đồng"]);

    let mut selection = Selection::press(&shown[2], "Đồng".len(), Unit::Letter);
    selection.extend(&shown, (0.0, 0.0), Some((0, "Chào ".len())));
    assert_eq!(selected(&selection, &shown), ["cả nhà", "họp nhé", "Đồng"]);
}

#[test]
fn past_the_texts_the_selection_takes_what_it_passed() {
    let shown = column(&[("một", 0.0), ("hai", 0.0), ("ba", 500.0)]);
    let mut selection = Selection::press(&shown[0], 1, Unit::Letter);
    selection.extend(&shown, (50.0, 25.0), None);
    assert_eq!(selected(&selection, &shown), ["ột"]);
    selection.extend(&shown, (50.0, 300.0), None);
    assert_eq!(selected(&selection, &shown), ["ột", "hai"], "the last one stands elsewhere");

    let mut selection = Selection::press(&shown[1], 1, Unit::Letter);
    selection.extend(&shown, (50.0, -5.0), None);
    assert_eq!(selected(&selection, &shown), ["một", "h"]);
}

#[test]
fn more_clicks_select_words_and_lines() {
    let text = "Xin chào các_bạn, 10h họp\nở www.example.com";
    let around = |unit: Unit, part: &str| &text[unit.around(text, text.find(part).expect("there") + part.len())];
    assert_eq!(around(Unit::of_clicks(2), "ch"), "chào");
    assert_eq!(around(Unit::of_clicks(2), "chào"), "chào các_bạn", "between two words both are taken");
    assert_eq!(around(Unit::of_clicks(2), "các"), "các_bạn");
    assert_eq!(around(Unit::of_clicks(2), "exam"), "example");
    assert_eq!(around(Unit::of_clicks(3), "10"), "Xin chào các_bạn, 10h họp");
    assert_eq!(around(Unit::of_clicks(4), "ở "), "ở www.example.com");
    assert_eq!(Unit::Word.around("", 0), 0..0);
    assert_eq!(Unit::Line.around("một\r\nhai", 1), 0.."một".len());
    assert_eq!(Unit::Word.around("ả", 1), 0..3, "never inside a letter");

    let shown = column(&[("một hai ba bốn", 0.0)]);
    let mut selection = Selection::press(&shown[0], "một h".len(), Unit::Word);
    assert_eq!(selected(&selection, &shown), ["hai"]);
    selection.extend(&shown, (0.0, 0.0), Some((0, "một hai b".len())));
    assert_eq!(selected(&selection, &shown), ["hai ba"]);
    selection.extend(&shown, (0.0, 0.0), Some((0, 1)));
    assert_eq!(selected(&selection, &shown), ["một hai"], "the first word stays");
}

#[test]
fn it_ends_with_the_texts_it_stands_in() {
    let shown = column(&[("một", 0.0), ("hai", 0.0), ("ba", 0.0)]);
    let mut selection = Selection::press(&shown[0], 0, Unit::Letter);
    selection.extend(&shown, (0.0, 0.0), Some((1, 3)));
    assert!(selection.ranges(&shown[1..]).is_none(), "the first one scrolled away");
    assert!(selection.ranges(&shown[..2]).is_some());
    let edited = column(&[("một", 0.0), ("hại", 0.0)]);
    assert!(selection.ranges(&edited).is_none(), "its end was in other words");
    selection.extend(&shown, (0.0, 0.0), Some((2, 2)));
    let between = column(&[("một", 0.0), ("ạ", 0.0), ("ba", 0.0)]);
    assert_eq!(selected(&selection, &between), ["một", "ạ", "ba"]);
}

#[test]
fn copied_texts_keep_their_lines() {
    let at = |left: f32, top: f32| Area::sized(left, top, 50.0, LINE);
    let parts = [("1.", at(0.0, 0.0)), ("Mua sữa", at(60.0, 0.0)), (", trứng", at(120.0, 0.0))];
    let copied = |parts: &[(&str, Area)]| joined(parts.iter().map(|(text, area)| (*text, *area, LINE)));
    assert_eq!(copied(&parts), "1. Mua sữa, trứng");
    assert_eq!(copied(&[("một", at(0.0, 0.0)), ("hai", at(0.0, 26.0))]), "một\nhai");
    assert_eq!(copied(&[("một", at(0.0, 0.0)), ("hai", at(0.0, 50.0))]), "một\n\nhai");
    assert_eq!(copied(&[]), "");
}
