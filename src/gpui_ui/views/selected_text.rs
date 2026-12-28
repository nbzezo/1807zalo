//! Texts of the messages that can be selected with the mouse, and copied.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    canvas, div, point, AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, Div, Hitbox, HitboxBehavior,
    Hsla, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    SharedString, Styled, StyledText, TextLayout, TextRun, Window, WrappedLineLayout,
};
use unicode_segmentation::UnicodeSegmentation;

use super::message_actions::{area_of, message_id, MessageId};
use super::workspace::Workspace;
use crate::chat::ChatMessage;
use crate::gpui_ui::text::written_with;
use crate::gpui_ui::theme::{palette, pt_px};
use crate::ui_core::hover_bar::Area;
use crate::ui_core::text_selection::{joined, Selection, Shown, Unit};

/// A text of a message, by its place among the others in there.
type TextId = (MessageId, usize);

/// The address that a text stands for, which is shown shorter.
#[derive(Clone)]
struct Address {
    url: SharedString,
    /// Points before the text, taken by its icon. A press there begins at the first letter.
    lead: f32,
}

/// A text on screen.
struct Drawn {
    id: TextId,
    text: SharedString,
    layout: TextLayout,
    /// The part of it that can be seen.
    seen: Bounds<Pixels>,
    /// A press on it starts a selection.
    starts: bool,
    address: Option<Address>,
}

impl Drawn {
    /// Where its letters are. A short text does not fill the row it stands in.
    fn area(&self) -> Bounds<Pixels> {
        let mut area = self.layout.bounds();
        let height = self.layout.line_height();
        let lines = self.layout.line_layouts();
        let longest = lines.iter().map(|line| line.size(height).width).fold(Pixels::ZERO, Pixels::max);
        area.size.width = area.size.width.min(longest);
        area
    }

    /// What of `range` is copied: the whole address when all that is shown of it is selected.
    fn copied(&self, range: Range<usize>) -> Option<&str> {
        match &self.address {
            Some(address) if range == (0..self.text.len()) => Some(&address.url),
            _ => self.text.get(range),
        }
    }

    /// The gap between two letters that is the nearest to `position`.
    fn nearest(&self, position: Point<Pixels>) -> usize {
        let height = self.layout.line_height();
        let mut inside = position - self.layout.bounds().origin;
        let lines = self.layout.line_layouts();
        let drawn = lines.iter().map(|line| line.len() + 1).sum::<usize>().saturating_sub(1);
        let kept = if drawn == self.text.len() { drawn } else { drawn.saturating_sub("…".len()) };
        let mut start = 0;
        for line in lines {
            let down = line.size(height).height;
            if inside.y < down {
                let (Ok(at) | Err(at)) = line.closest_index_for_position(inside, height);
                let at = if at == line.len() { start + self.end_of(&line, start, inside) } else { start + at };
                // The end of a name cut short stands for all that was cut.
                return if at > kept { self.text.len() } else { at };
            }
            inside.y -= down;
            start += line.len() + 1;
        }
        self.text.len()
    }

    /// The gap before or after the last letter of `line`, which GPUI does not tell apart.
    fn end_of(&self, line: &WrappedLineLayout, start: usize, inside: Point<Pixels>) -> usize {
        let (end, height) = (line.len(), self.layout.line_height());
        let letters = self.text.get(start..start + end).unwrap_or_default();
        let Some((last, _)) = letters.grapheme_indices(true).next_back() else { return end };
        let place = |at: usize| line.position_for_index(at, height);
        match (place(last), place(end)) {
            (Some(left), Some(right)) if left.y == right.y && inside.x < (left.x + right.x) / 2.0 => last,
            _ => end,
        }
    }
}

/// What is selected of a text.
#[derive(Debug, PartialEq)]
struct Marked {
    id: TextId,
    /// The text may be another one by the next frame.
    text: SharedString,
    range: Range<usize>,
}

/// The texts on screen and what is selected of them.
#[derive(Clone, Default)]
pub(super) struct Texts {
    drawn: Rc<RefCell<Vec<Drawn>>>,
    selection: Option<Selection<TextId>>,
    ranges: Rc<Vec<Marked>>,
    /// The button that began the selection is still down.
    pressed: bool,
}

impl Texts {
    pub fn clear_drawn(&self) {
        self.drawn.borrow_mut().clear();
    }

    /// `ink` and `fill`: colors of selected letters and what is behind them.
    pub fn of(&self, msg: &ChatMessage, cx: &App) -> MessageTexts {
        self.with_id(message_id(msg), cx)
    }

    /// Texts outside of the messages, by a name no other has.
    pub fn named(&self, name: String, cx: &App) -> MessageTexts {
        self.with_id((name, 0), cx)
    }

    fn with_id(&self, id: MessageId, cx: &App) -> MessageTexts {
        let pal = palette(cx);
        MessageTexts {
            drawn: self.drawn.clone(),
            ranges: self.ranges.clone(),
            id,
            next: Rc::default(),
            ink: pal.primary,
            fill: pal.bg_selected,
        }
    }

    fn with_shown<R>(&self, unit: Pixels, read: impl FnOnce(&[Shown<TextId>]) -> R) -> R {
        let drawn = self.drawn.borrow();
        let shown =
            drawn.iter().map(|text| Shown { key: &text.id, text: &text.text, area: area_of(text.area(), unit) });
        read(&shown.collect::<Vec<_>>())
    }

    /// The text under `position`, and the byte there.
    fn hit(&self, position: Point<Pixels>, unit: Pixels) -> Option<(usize, usize)> {
        let drawn = self.drawn.borrow();
        let place = drawn.iter().position(|text| {
            let lead = text.address.as_ref().map_or(0.0, |address| address.lead) * unit;
            let moved = point(position.x.max(text.area().left().min(position.x + lead)), position.y);
            text.seen.contains(&moved) && text.area().contains(&moved)
        })?;
        Some((place, drawn.get(place)?.nearest(position)))
    }

    /// Bring what is selected up to date with the texts on screen. Returns whether it changed.
    fn settle(&mut self, unit: Pixels) -> bool {
        let Some(selection) = &self.selection else { return !std::mem::take(&mut self.ranges).is_empty() };
        let ranges = self.with_shown(unit, |shown| selection.ranges(shown));
        if ranges.is_none() {
            // One end scrolled away or its message is gone.
            self.selection = None;
        }
        let drawn = self.drawn.borrow();
        let ranges = ranges.unwrap_or_default().into_iter().filter_map(|(id, range)| {
            let text = drawn.iter().find(|text| text.id == id)?.text.clone();
            Some(Marked { id, text, range })
        });
        let ranges: Vec<_> = ranges.collect();
        let changed = *self.ranges != ranges;
        self.ranges = Rc::new(ranges);
        changed
    }

    /// Everything that is selected, as one text.
    fn selected(&self, unit: Pixels) -> String {
        let drawn = self.drawn.borrow();
        let parts = self.ranges.iter().filter_map(|marked| {
            let text = drawn.iter().find(|text| text.id == marked.id && text.text == marked.text)?;
            Some((text.copied(marked.range.clone())?, area_of(text.area(), unit), text.layout.line_height() / unit))
        });
        joined(parts)
    }

    /// Copy what is selected. Returns `false` when nothing is.
    pub fn copy(&self, window: &Window, cx: &mut App) -> bool {
        let text = self.selected(pt_px(1.0, window));
        if text.is_empty() {
            return false;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        true
    }
}

/// Makes the texts of one message selectable. They must be asked for in the same order each time.
#[derive(Clone)]
pub(super) struct MessageTexts {
    drawn: Rc<RefCell<Vec<Drawn>>>,
    ranges: Rc<Vec<Marked>>,
    id: MessageId,
    next: Rc<Cell<usize>>,
    ink: Hsla,
    fill: Hsla,
}

impl MessageTexts {
    fn claim(&self, text: &str) -> (TextId, Range<usize>) {
        let place = self.next.replace(self.next.get() + 1);
        let id = (self.id.clone(), place);
        let range =
            self.ranges.iter().find(|marked| marked.id == id && marked.text == text).map(|marked| marked.range.clone());
        (id, range.unwrap_or_default())
    }

    /// `runs` of `text` with the selected part marked, and the element that goes after the text.
    /// `reads`: the pointer is not over a link in it.
    pub fn runs(&self, text: &str, runs: Vec<TextRun>, reads: bool) -> (StyledText, AnyElement) {
        let (id, range) = self.claim(text);
        let mut start = 0;
        let mut parts = Vec::with_capacity(runs.len() + 2);
        for run in runs {
            let end = start + run.len;
            let (from, to) = (range.start.clamp(start, end), range.end.clamp(start, end));
            let before = TextRun { len: from - start, ..run.clone() };
            let marked = TextRun { len: to - from, color: self.ink, background_color: Some(self.fill), ..run.clone() };
            let after = TextRun { len: end - to, ..run };
            parts.extend([before, marked, after].into_iter().filter(|run| run.len > 0));
            start = end;
        }
        let text = SharedString::from(text.to_owned());
        let styled = StyledText::new(text.clone()).with_runs(parts);
        let mark = self.mark(id, text, &styled, (true, reads), None);
        (styled, mark)
    }

    /// Text that people wrote, with its emoji in color.
    pub fn written(&self, text: impl Into<SharedString>) -> Div {
        self.draw(text.into(), (true, true), None)
    }

    /// The same inside a link.
    pub fn linked(&self, text: impl Into<SharedString>) -> Div {
        self.draw(text.into(), (true, false), None)
    }

    /// `text` shows the address `url`, after an icon that takes `lead` points.
    pub fn address(&self, text: String, url: &str, lead: f32) -> Div {
        self.draw(text.into(), (true, false), Some(Address { url: url.to_owned().into(), lead }))
    }

    /// The same where a press does something else. A selection that began elsewhere goes over it.
    pub fn passed(&self, text: impl Into<SharedString>) -> Div {
        self.draw(text.into(), (false, false), None)
    }

    fn draw(&self, text: SharedString, how: (bool, bool), address: Option<Address>) -> Div {
        let (id, range) = self.claim(&text);
        let styled = written_with(text.clone(), range, self.ink, self.fill);
        let mark = self.mark(id, text, &styled, how, address);
        div().child(styled).child(mark)
    }

    /// `starts`: a press begins a selection. `reads`: the pointer shows that this is text.
    fn mark(
        &self,
        id: TextId,
        text: SharedString,
        styled: &StyledText,
        (starts, reads): (bool, bool),
        address: Option<Address>,
    ) -> AnyElement {
        let (drawn, layout) = (self.drawn.clone(), styled.layout().clone());
        let place = canvas(
            move |_, window, _| {
                let seen = window.content_mask().bounds.intersect(&layout.bounds());
                // Rows are drawn beyond the screen as well.
                if seen.is_empty() {
                    return None;
                }
                let text = Drawn { id, text, layout, seen, starts, address };
                let mut drawn = drawn.borrow_mut();
                drawn.retain(|other| other.id != text.id);
                let letters = text.area().intersect(&text.seen);
                drawn.push(text);
                reads.then(|| window.insert_hitbox(letters, HitboxBehavior::Normal))
            },
            |_, letters, window, _| {
                if let Some(letters) = letters {
                    window.set_cursor_style(CursorStyle::IBeam, &letters);
                }
            },
        );
        place.absolute().into_any_element()
    }
}

/// A view with texts that can be selected.
pub(super) trait SelectsText: Sized + 'static {
    fn texts(&mut self) -> &mut Texts;

    /// Select with the mouse while `area` is on screen. Called when it is painted.
    fn watch_texts(&mut self, area: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        if self.texts().pressed {
            window.set_window_cursor_style(CursorStyle::IBeam);
        }
        let (view, area) = (cx.weak_entity(), area.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.capture() {
                let over = area.is_hovered(window);
                let _ = view.update(cx, |view, cx| view.press_text(event, over, window, cx));
            }
        });
        let view = cx.weak_entity();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase.capture() {
                let _ = view.update(cx, |view, cx| view.drag_text(event, window, cx));
            }
        });
        let view = cx.weak_entity();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase.capture() && event.button == MouseButton::Left {
                let _ = view.update(cx, |view, cx| view.release_text(cx));
            }
        });
    }

    fn press_text(&mut self, event: &MouseDownEvent, over: bool, window: &Window, cx: &mut Context<Self>) {
        let texts = self.texts();
        let begins = |(place, _): &(usize, usize)| texts.drawn.borrow().get(*place).is_some_and(|text| text.starts);
        let unit = pt_px(1.0, window);
        let hit = texts.hit(event.position, unit).filter(begins).filter(|_| over && event.button == MouseButton::Left);
        if let Some((place, at)) = hit {
            texts.pressed = true;
            let begun = texts.selection.take().filter(|_| event.modifiers.shift);
            texts.selection = texts.with_shown(unit, |shown| match begun {
                Some(mut begun) => {
                    begun.extend(shown, pointer(event.position, unit), hit);
                    Some(begun)
                }
                None => Some(Selection::press(shown.get(place)?, at, Unit::of_clicks(event.click_count))),
            });
        } else {
            texts.pressed = false;
            texts.selection = None;
        }
        self.settle_texts(window, cx);
    }

    fn drag_text(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        let texts = self.texts();
        if !texts.pressed {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            // It was released outside of the window.
            texts.pressed = false;
            return cx.notify();
        }
        let unit = pt_px(1.0, window);
        let hit = texts.hit(event.position, unit);
        if let Some(mut selection) = texts.selection.take() {
            texts.with_shown(unit, |shown| selection.extend(shown, pointer(event.position, unit), hit));
            texts.selection = Some(selection);
        }
        self.settle_texts(window, cx);
    }

    fn release_text(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.texts().pressed) {
            cx.notify();
        }
    }

    /// The texts moved, changed or went away. Also runs when no messages are drawn: what cannot be
    /// seen is not selected.
    fn settle_texts(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.texts().settle(pt_px(1.0, window)) {
            cx.notify();
        }
    }
}

impl SelectsText for Workspace {
    fn texts(&mut self) -> &mut Texts {
        &mut self.chat.texts
    }
}

impl Workspace {
    /// What is selected in the messages.
    pub fn selected_text(&self, window: &Window) -> String {
        self.chat.texts.selected(pt_px(1.0, window))
    }

    /// Returns `false` when nothing is selected.
    pub fn copy_selected_text(&self, window: &Window, cx: &mut App) -> bool {
        self.chat.texts.copy(window, cx)
    }

    pub fn deselect_text(&mut self, cx: &mut Context<Self>) {
        self.chat.texts.pressed = false;
        if self.chat.texts.selection.take().is_some() {
            self.chat.texts.ranges = Rc::default();
            cx.notify();
        }
    }
}

fn pointer(position: Point<Pixels>, unit: Pixels) -> (f32, f32) {
    let Area { left, top, .. } = area_of(Bounds::new(position, Default::default()), unit);
    (left, top)
}
