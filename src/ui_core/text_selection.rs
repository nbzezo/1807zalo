//! Text selected with the mouse across the texts of several messages.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::ui_core::hover_bar::Area;

/// A text on screen. Several are listed in reading order.
#[derive(Debug, Clone, Copy)]
pub struct Shown<'a, K> {
    pub key: &'a K,
    pub text: &'a str,
    pub area: Area,
}

/// What a press selects, and the drag after it extends by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Letter,
    Word,
    Line,
}

impl Unit {
    /// `clicks`: how many followed each other, with this one.
    pub fn of_clicks(clicks: usize) -> Self {
        match clicks {
            0 | 1 => Self::Letter,
            2 => Self::Word,
            _ => Self::Line,
        }
    }

    /// The unit of `text` around the byte `at`.
    pub fn around(self, text: &str, at: usize) -> Range<usize> {
        let at = text.floor_char_boundary(at);
        match self {
            Self::Letter => at..at,
            Self::Word => word_around(text, at),
            Self::Line => line_around(text, at),
        }
    }
}

fn line_around(text: &str, at: usize) -> Range<usize> {
    let (before, after) = text.split_at(at);
    let end = after.find('\n').unwrap_or(after.len());
    let end = after[..end].strip_suffix('\r').map_or(end, str::len);
    before.rfind('\n').map_or(0, |place| place + 1)..at + end
}

/// Between two words this takes both, and marks after a word stay out of it.
fn word_around(text: &str, at: usize) -> Range<usize> {
    let line = line_around(text, at);
    let (before, after) = (&text[line.start..at], &text[at..line.end]);
    let whole = &text[line.clone()];
    let reversed: String = whole.graphemes(true).rev().collect();
    line.end - word_end(&reversed, after.len())..line.start + word_end(whole, before.len())
}

/// Where the word at the byte `at` ends, or the next one when no word is there. A dot ends a word
/// too, to tell the parts of an address apart.
fn word_end(text: &str, at: usize) -> usize {
    let is_word = |part: &str| part.chars().all(|letter| letter.is_alphanumeric() || letter == '_');
    for (start, part) in text.split_word_bound_indices() {
        if let Some((dot, _)) = part.match_indices('.').find(|(dot, _)| at < start + dot) {
            return start + dot;
        }
        if at < start && !is_word(part) {
            return start;
        }
    }
    text.len()
}

/// The text that an end of a selection is in, as it was then.
#[derive(Debug, Clone, PartialEq)]
struct End<K> {
    key: K,
    text: String,
}

impl<K: Clone + PartialEq> End<K> {
    fn of(text: &Shown<K>) -> Self {
        Self { key: text.key.clone(), text: text.text.to_owned() }
    }

    fn place(&self, shown: &[Shown<K>]) -> Option<usize> {
        shown.iter().position(|text| *text.key == self.key && text.text == self.text)
    }
}

/// From where the mouse was pressed to where it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Selection<K> {
    unit: Unit,
    /// Always stays selected.
    anchor: (End<K>, Range<usize>),
    head: (End<K>, usize),
}

impl<K: Clone + PartialEq> Selection<K> {
    pub fn press(text: &Shown<K>, at: usize, unit: Unit) -> Self {
        let anchor = unit.around(text.text, at);
        Self { unit, anchor: (End::of(text), anchor), head: (End::of(text), at) }
    }

    /// Follow the pointer. `hit`: the text under it, by its place in `shown`, and the byte there.
    /// Over none of them the selection reaches to the texts it passed.
    pub fn extend(&mut self, shown: &[Shown<K>], pointer: (f32, f32), hit: Option<(usize, usize)>) {
        let hit = hit.and_then(|(place, at)| Some((shown.get(place)?, at)));
        if let Some((text, at)) = hit {
            self.head = (End::of(text), at);
            return;
        }
        let Some(selected) = self.ranges(shown) else { return };
        let Some(start) = self.anchor.0.place(shown) else { return };
        let areas = shown.iter().filter(|text| selected.iter().any(|(key, _)| key == text.key));
        let column = areas.map(|text| text.area).fold(shown[start].area, Area::union);
        let beside = |area: Area| area.left < column.right && column.left < area.right;
        let below = shown[start..].iter().rev().find(|text| beside(text.area) && text.area.bottom <= pointer.1);
        let above = shown[..=start].iter().find(|text| beside(text.area) && text.area.top >= pointer.1);
        if let Some(text) = below {
            self.head = (End::of(text), text.text.len());
        } else if let Some(text) = above {
            self.head = (End::of(text), 0);
        }
    }

    /// What is selected of each text, or `None` when a text with an end of the
    /// selection changed or is no longer shown.
    pub fn ranges(&self, shown: &[Shown<K>]) -> Option<Vec<(K, Range<usize>)>> {
        let (from, to) = (self.anchor.0.place(shown)?, self.head.0.place(shown)?);
        let head = self.unit.around(shown[to].text, self.head.1);
        let anchor = self.anchor.1.clone();
        let ranges = shown.iter().enumerate().take(from.max(to) + 1).skip(from.min(to)).map(|(at, text)| {
            let whole = text.text.len();
            let range = if from == to {
                anchor.start.min(head.start)..anchor.end.max(head.end)
            } else if at == from {
                if from < to {
                    anchor.start..whole
                } else {
                    0..anchor.end
                }
            } else if at == to {
                if from < to {
                    0..head.end
                } else {
                    head.start..whole
                }
            } else {
                0..whole
            };
            (text.key.clone(), range)
        });
        Some(ranges.filter(|(_, range)| !range.is_empty()).collect())
    }
}

/// The selected `parts` as one text: their words, where they are, and the height of a line in them.
pub fn joined<'a>(parts: impl IntoIterator<Item = (&'a str, Area, f32)>) -> String {
    let mut all = String::new();
    let mut last: Option<Area> = None;
    for (text, area, line) in parts {
        if let Some(last) = last {
            if last.bottom <= area.top {
                all.push('\n');
                if line * 0.5 < area.top - last.bottom {
                    all.push('\n');
                }
            } else {
                let apart = all.ends_with(char::is_whitespace)
                    || text.starts_with(|letter: char| letter.is_whitespace() || letter.is_ascii_punctuation());
                if !apart {
                    all.push(' ');
                }
            }
        }
        all.push_str(text);
        last = Some(area);
    }
    all
}
