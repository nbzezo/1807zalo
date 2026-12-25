//! Finding emoji in text, so that they are drawn in color and not by a text font that has
//! one-color signs for some of them.

use std::ops::Range;

const JOINER: char = '\u{200d}';
const AS_EMOJI: char = '\u{fe0f}';
const AS_TEXT: char = '\u{fe0e}';
const KEYCAP: char = '\u{20e3}';

/// Shown as a picture unless [`AS_TEXT`] follows.
fn is_picture(c: char) -> bool {
    matches!(c, '\u{2600}'..='\u{27bf}' | '\u{2b00}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}')
}

/// Changes or continues the picture before it.
fn continues(c: char) -> bool {
    matches!(c, JOINER | AS_EMOJI | KEYCAP | '\u{1f3fb}'..='\u{1f3ff}' | '\u{e0020}'..='\u{e007f}')
}

/// Byte ranges of the emoji in `text`; emoji side by side share one.
pub fn emoji_ranges(text: &str) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    let mut chars = text.char_indices().peekable();
    let mut joined = false;
    while let Some((start, c)) = chars.next() {
        let next = chars.peek().map(|(_, next)| *next);
        let starts = next == Some(AS_EMOJI) || (is_picture(c) && next != Some(AS_TEXT));
        let inside = found.last().is_some_and(|last| last.end == start);
        if starts || (inside && (joined || continues(c))) {
            let end = start + c.len_utf8();
            match found.last_mut().filter(|_| inside) {
                Some(last) => last.end = end,
                None => found.push(start..end),
            }
        }
        joined = c == JOINER;
    }
    found
}
