//! The text of a note block without its Markdown marks: every letter knows how it looks. Editors
//! work on this and write Markdown again, so nobody sees a `**`.

use std::sync::Arc;

use crate::note_blocks::{inline_spans, Marks};

/// How a letter looks and where it leads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub marks: Marks,
    pub url: Option<Arc<str>>,
}

impl Style {
    fn has(&self, marker: &str) -> bool {
        match marker {
            "`" => self.marks.code,
            "**" => self.marks.bold,
            "~~" => self.marks.strike,
            _ => self.marks.italic,
        }
    }

    /// Take `marker` off, or put it on.
    pub fn toggle(&mut self, marker: &str) {
        self.set(marker, !self.has(marker));
    }

    fn set(&mut self, marker: &str, on: bool) {
        match marker {
            "`" => self.marks.code = on,
            "**" => self.marks.bold = on,
            "~~" => self.marks.strike = on,
            _ => self.marks.italic = on,
        }
    }
}

/// Style that the next letter typed at a place (counted in letters) gets.
pub type Pending = (usize, Style);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rich {
    letters: Vec<(char, Style)>,
}

/// A text after someone typed into it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typed {
    /// The block's text, with marks.
    pub text: String,
    /// What the field must show, and the place of its cursor, when typed marks turned into looks.
    pub shown: Option<(String, usize)>,
    pub pending: Option<Pending>,
}

/// A web address as it can stand in a link; `None` when `typed` is none.
pub fn web_address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let is_web = typed.starts_with("https://") || typed.starts_with("http://");
    let host = typed.split_once("://").map_or(typed, |(_, host)| host);
    let fits = host.contains('.') && !host.starts_with('.') && !typed.contains(char::is_whitespace);
    if !fits || (!is_web && (typed.contains("://") || typed.contains('@'))) {
        return None;
    }
    let mut address = if is_web { String::new() } else { "https://".to_owned() };
    for letter in typed.chars() {
        match letter {
            '(' => address.push_str("%28"),
            ')' => address.push_str("%29"),
            '*' => address.push_str("%2A"),
            '`' => address.push_str("%60"),
            '~' => address.push_str("%7E"),
            letter => address.push(letter),
        }
    }
    Some(address)
}

impl Rich {
    /// Read the marks of `text`.
    pub fn of(text: &str) -> Self {
        let mut letters = Vec::with_capacity(text.len());
        let mut last: Option<(std::ops::Range<usize>, Arc<str>)> = None;
        for span in inline_spans(text).into_iter().filter(|span| !span.marker) {
            let url = span.url.map(|at| match &last {
                Some((place, url)) if *place == at => url.clone(),
                _ => {
                    let url: Arc<str> = text[at.clone()].into();
                    last = Some((at, url.clone()));
                    url
                }
            });
            let style = Style { marks: span.marks, url };
            letters.extend(text[span.range].chars().map(|letter| (letter, style.clone())));
        }
        Self { letters }
    }

    /// Text whose stars are only stars.
    pub fn plain_text(text: &str) -> Self {
        Self { letters: text.chars().map(|letter| (letter, Style::default())).collect() }
    }

    pub fn len(&self) -> usize {
        self.letters.len()
    }

    pub fn is_empty(&self) -> bool {
        self.letters.is_empty()
    }

    pub fn text(&self) -> String {
        self.letters.iter().map(|(letter, _)| letter).collect()
    }

    /// The letters `from..to`.
    pub fn slice(&self, from: usize, to: usize) -> Self {
        let to = to.min(self.len());
        Self { letters: self.letters[from.min(to)..to].to_vec() }
    }

    pub fn push(&mut self, more: Self) {
        self.letters.extend(more.letters);
    }

    /// Style of the letter at `place`.
    pub fn style(&self, place: usize) -> Option<&Style> {
        self.letters.get(place).map(|(_, style)| style)
    }

    /// Whether all letters `from..to` have `marker`.
    pub fn all_have(&self, from: usize, to: usize, marker: &str) -> bool {
        let part = self.letters.get(from..to).unwrap_or_default();
        !part.is_empty() && part.iter().all(|(_, style)| style.has(marker))
    }

    /// Put `marker` on the letters `from..to`, or take it off when all have it.
    pub fn toggle(&mut self, from: usize, to: usize, marker: &str) {
        let on = !self.all_have(from, to, marker);
        for (_, style) in self.letters.iter_mut().take(to).skip(from) {
            style.set(marker, on);
        }
    }

    /// Lead the letters `from..to` to `url`, or nowhere.
    pub fn link(&mut self, from: usize, to: usize, url: Option<&str>) {
        let url: Option<Arc<str>> = url.map(Into::into);
        for (_, style) in self.letters.iter_mut().take(to).skip(from) {
            style.url.clone_from(&url);
            style.marks.link = url.is_some();
        }
    }

    /// The link around `place` and the letters it covers.
    pub fn link_around(&self, place: usize) -> Option<(usize, usize, Arc<str>)> {
        let url = self.style(place)?.url.clone()?;
        let same = |(_, style): &&(char, Style)| style.url.as_ref() == Some(&url);
        let from = place - self.letters[..place].iter().rev().take_while(same).count();
        let to = place + self.letters[place..].iter().take_while(same).count();
        Some((from, to, url))
    }

    /// Give `text`, which has the cursor at `caret`, the looks of this one. The new letters look
    /// like the one before them, or as `pending` says. Returns that style too.
    fn follow(&self, text: &str, caret: usize, pending: Option<&Pending>) -> (Self, Style) {
        let letters: Vec<char> = text.chars().collect();
        let after = letters.len().saturating_sub(caret).min(self.len());
        let same = |(old, new): &(&(char, Style), &char)| old.0 == **new;
        let tail = self.letters.iter().rev().zip(letters.iter().rev()).take(after).take_while(same).count();
        let most = (self.len() - tail).min(letters.len() - tail);
        let head = self.letters.iter().zip(&letters).take(most).take_while(same).count();
        let gone = self.len() - tail - head;
        let style = match pending.filter(|(at, _)| *at == head && gone == 0) {
            Some((_, style)) => style.clone(),
            None if gone > 0 => {
                let mut style = self.letters[head].1.clone();
                let beside = [head.checked_sub(1), Some(head + gone)].into_iter().flatten();
                if !beside.filter_map(|at| self.style(at)).any(|beside| beside.url == style.url) {
                    style.url = None;
                    style.marks.link = false;
                }
                style
            }
            None => {
                let mut style = head.checked_sub(1).map(|at| self.letters[at].1.clone()).unwrap_or_default();
                let next = self.letters.get(head).map(|(_, style)| style);
                if next.is_none_or(|next| next.url != style.url) {
                    style.url = None;
                    style.marks.link = false;
                }
                style.marks.code &= next.is_some_and(|next| next.marks.code);
                style
            }
        };
        let new = letters[head..letters.len() - tail].iter().map(|letter| (*letter, style.clone()));
        let kept = self.letters[..head].iter().cloned();
        let rest = self.letters[self.len() - tail..].iter().cloned();
        (Self { letters: kept.chain(new).chain(rest).collect() }, style)
    }

    /// The text with its marks, and where each letter and the end are in it.
    fn written(&self) -> (String, Vec<usize>) {
        let (mut text, mut places) = (String::new(), Vec::with_capacity(self.len() + 1));
        let mut now = Style::default();
        for (letter, style) in &self.letters {
            let mut style = style.clone();
            if letter.is_whitespace() {
                style.marks.bold &= now.marks.bold;
                style.marks.italic &= now.marks.italic;
                style.marks.strike &= now.marks.strike;
                style.marks.code &= now.marks.code;
            }
            switch(&mut text, &now, &style);
            now = style;
            places.push(text.len());
            text.push(*letter);
        }
        switch(&mut text, &now, &Style::default());
        places.push(text.len());
        (text, places)
    }

    pub fn markdown(&self) -> String {
        self.written().0
    }
}

/// Write the marks between a letter that looks like `from` and one that looks like `to`.
fn switch(text: &mut String, from: &Style, to: &Style) {
    if from == to {
        return;
    }
    if from.marks.code {
        text.push('`');
    }
    let marks = |style: &Style| [("~~", style.marks.strike), ("**", style.marks.bold), ("*", style.marks.italic)];
    let changes = || marks(from).into_iter().zip(marks(to));
    changes().filter(|((_, was), (_, is))| *was && !is).for_each(|((marker, _), _)| text.push_str(marker));
    if from.url != to.url {
        if let Some(url) = &from.url {
            text.push_str(&format!("]({url})"));
        }
        if to.url.is_some() {
            text.push('[');
        }
    }
    changes().filter(|((_, was), (_, is))| !was && *is).for_each(|((marker, _), _)| text.push_str(marker));
    if to.marks.code {
        text.push('`');
    }
}

/// What becomes of the block text `before` when the field, which shows it without marks, now says
/// `shown` and has the cursor at `caret` (in letters).
///
/// Marks cannot start with a space, and an input method may take a letter back to write it again,
/// so the looks for the next letter are remembered.
pub fn typed(before: &str, shown: &str, caret: usize, pending: Option<&Pending>) -> Typed {
    let (rich, style) = Rich::of(before).follow(shown, caret, pending);
    let (text, places) = rich.written();
    let read = Rich::of(&text);
    let now = read.text();
    if now == shown {
        let last = caret.checked_sub(1).and_then(|at| read.style(at));
        let shorter = shown.chars().count() < Rich::of(before).len();
        let lost = style != Style::default() && (shorter || last.is_some_and(|last| *last != style));
        return Typed { text, shown: None, pending: lost.then_some((caret, style)) };
    }
    let end = places.get(caret).copied().unwrap_or(text.len());
    let visible = inline_spans(&text).into_iter().filter(|span| !span.marker && span.range.start < end);
    let caret = visible.map(|span| text[span.range.start..span.range.end.min(end)].chars().count()).sum();
    Typed { text, shown: Some((now, caret)), pending: Some((caret, style)) }
}
