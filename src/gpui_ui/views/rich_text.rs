//! Text of a message with its formatting: marks inside a line, titles, lists, code and tables.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, ClipboardItem, Div, Entity, FontStyle, FontWeight, Hsla, InteractiveElement, InteractiveText,
    IntoElement, MouseButton, ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement,
    StrikethroughStyle, Styled, TextRun, UnderlineStyle, Window,
};
use gpui_component::ActiveTheme;

use super::selected_text::MessageTexts;
use crate::app_core::desktop::open_external_url;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::{is_drag, ClickHandler};
use crate::gpui_ui::components::tooltip;
use crate::gpui_ui::text::{color_emoji, measure_runs, Measured, TextRoleExt};
use crate::gpui_ui::theme::{pt, pt_px, white, Palette};
use crate::text_norm::nfc;
use crate::ui_core::lucide;
use crate::ui_core::markdown::{
    is_all_mention, parse_named_md_runs, split_md_blocks, InlineMdRun, MdBlock, MdLine, MdOptions, CELL_SIZE,
    CODE_COPIED_FEEDBACK_SECS, CODE_COPIED_LABEL, CODE_COPY_LABEL, CODE_COPY_TOOLTIP, LINE_SIZE, QUOTE_SIZE,
};
use crate::ui_core::type_scale::{self, TextRole};

/// Between two lines of a message, and other parts of it.
pub(super) const GAP: f32 = 6.0;
/// Above a line that shares its row with a link, a tag or the time.
const ROW_PAD: f32 = 3.0;

/// Where a bubble shows its time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum TimePlace {
    /// Over the free end of the last line.
    Beside,
    /// On a line of its own.
    Below,
    /// Apart from what is not plain text.
    Foot,
}

/// Where the mouse is on a line.
#[derive(Default)]
struct Pointer {
    /// The spot under it.
    over: Option<usize>,
    /// Its main button was pressed last.
    main: bool,
    /// Where that was.
    down: Point<Pixels>,
}

impl Pointer {
    /// Its main button was pressed and released at one place.
    fn clicked(&self, window: &Window) -> bool {
        self.main && !is_drag(window.mouse_position() - self.down, window)
    }
}

/// Room for a line, in points.
#[derive(Clone, Copy)]
struct Room {
    width: f32,
    /// Width of the time that comes after it.
    note: Option<f32>,
}

/// Let a button say for a while that it copied something.
pub(super) fn tell_copied(copied: &Entity<bool>, cx: &mut App) {
    copied.update(cx, |copied, cx| {
        *copied = true;
        cx.notify();
        cx.spawn(async move |copied, cx| {
            cx.background_executor().timer(Duration::from_secs_f64(CODE_COPIED_FEEDBACK_SECS)).await;
            let _ = copied.update(cx, |copied, cx| {
                *copied = false;
                cx.notify();
            });
        })
        .detach();
    });
}

/// How the text of a message is drawn.
pub(super) struct RichText<'a> {
    pub pal: &'a Palette,
    pub ink: Hsla,
    pub options: MdOptions,
    /// Who is tagged in the message.
    pub names: Option<Vec<String>>,
    /// Opens the profile of a tagged person.
    pub on_person: TagHandler,
    /// Names of the tags drawn so far.
    pub tags: Rc<RefCell<Vec<SharedString>>>,
    pub words: &'a MessageTexts,
}

pub(super) type TagHandler = Rc<dyn Fn(&Tagged, &mut Window, &mut App)>;

/// A tag that was clicked: its name, how many with that name come before it and how many there are.
pub(super) struct Tagged {
    pub name: SharedString,
    pub nth: usize,
    pub drawn: usize,
}

/// A part of a line that answers a click.
#[derive(Clone)]
enum Spot {
    Link(SharedString),
    /// Name, and how many tags with that name come before it.
    Person(SharedString, usize),
}

impl Spot {
    /// Where a link leads. A name says enough itself, and a hint would cover the message.
    fn hint(&self) -> Option<SharedString> {
        match self {
            Self::Link(url) => Some(url.clone()),
            Self::Person(..) => None,
        }
    }
}

/// A line of text ready to be drawn.
struct Line {
    text: String,
    runs: Vec<TextRun>,
    spots: Vec<(Range<usize>, Spot)>,
}

impl RichText<'_> {
    /// Rows of `text`, at most `width` points wide, and where its time goes. `note`: width of that
    /// time.
    pub fn draw(
        &self,
        text: &str,
        width: f32,
        note: Option<f32>,
        window: &mut Window,
        cx: &mut App,
    ) -> (Vec<AnyElement>, TimePlace) {
        let text = nfc(text);
        if !self.options.enabled {
            let (size, room) = (type_scale::size(TextRole::Body), Room { width, note });
            let (row, place) = self.finish(self.plain(text.into_owned(), window), 0, size, room, window, cx);
            return (vec![row], place);
        }
        let mut rows = Vec::new();
        let mut place = TimePlace::Foot;
        let blocks = split_md_blocks(&text);
        let count = blocks.len();
        for (index, block) in blocks.into_iter().enumerate() {
            place = TimePlace::Foot;
            let id = rows.len();
            match block {
                MdBlock::Code { lang, body } => rows.push(self.code(id, &lang, body, window, cx)),
                MdBlock::Table { headers, rows: cells } => {
                    rows.push(self.table(id, &headers, &cells, window, cx).into_any_element());
                }
                MdBlock::Lines(lines) => {
                    let ending = lines.len().saturating_sub(1);
                    for (at, line) in lines.iter().enumerate() {
                        let note = note.filter(|_| index + 1 == count && at == ending);
                        let room = Room { width, note };
                        let (row, end) = self.row(rows.len(), MdLine::of(line), room, window, cx);
                        rows.push(row);
                        place = end;
                    }
                }
            }
        }
        (rows, place)
    }

    fn row(
        &self,
        id: usize,
        line: MdLine<'_>,
        room: Room,
        window: &mut Window,
        cx: &mut App,
    ) -> (AnyElement, TimePlace) {
        let row = match line {
            MdLine::Blank => div().h(pt(type_scale::size(TextRole::Body) * crate::gpui_ui::fonts::line_ratio())),
            MdLine::Text(text, size) => {
                return self.finish(self.marked(&text, self.ink, window, cx), id, size, room, window, cx);
            }
            MdLine::Quote(text) => {
                let line = self.marked(text, self.ink.opacity(0.88), window, cx);
                let bar = div().flex_none().w(pt(3.0)).h(pt(16.0)).mt(pt(1.0)).rounded(pt(2.0));
                let text = self.show(line, id, QUOTE_SIZE, false, window, cx);
                div().flex().gap(pt(8.0)).child(bar.bg(self.pal.primary_hover)).child(text.flex_1().min_w_0())
            }
            MdLine::Item(number, indent, text) => {
                let line = self.marked(&text, self.ink, window, cx);
                let number =
                    div().flex_none().role_text(TextRole::Body).child(self.words.written(format!("{number}.")));
                let text = self.show(line, id, LINE_SIZE, false, window, cx);
                let row = div().flex().gap(pt(8.0)).pl(pt(f32::from(u8::try_from(indent).unwrap_or(0)) * 4.0));
                row.child(number).child(text.flex_1().min_w_0())
            }
        };
        (row.into_any_element(), TimePlace::Foot)
    }

    /// A line that may have the time of the message at its end.
    fn finish(
        &self,
        line: Line,
        id: usize,
        size: f32,
        room: Room,
        window: &mut Window,
        cx: &mut App,
    ) -> (AnyElement, TimePlace) {
        let Room { width, note } = room;
        let Measured { last, .. } = measure_runs(&line.text, &line.runs, size, width, window);
        let beside = last + note.unwrap_or(0.0) <= width;
        let links = line.spots.iter().filter(|(_, spot)| matches!(spot, Spot::Link(_))).count();
        let shares_row = note.is_some() || links > 1 || links < line.spots.len();
        // The whole line is a link when nothing else is in it.
        let whole = !shares_row && links == 1;
        let row = self.show(line, id, size, whole, window, cx);
        let row = row.when(shares_row, |el| el.pt(pt(ROW_PAD)));
        (row.into_any_element(), if beside { TimePlace::Beside } else { TimePlace::Below })
    }

    /// Count a tag that is being drawn.
    fn person(&self, name: SharedString) -> Spot {
        let mut tags = self.tags.borrow_mut();
        let nth = tags.iter().filter(|tag| **tag == name).count();
        tags.push(name.clone());
        Spot::Person(name, nth)
    }

    fn plain(&self, text: String, window: &Window) -> Line {
        let run = TextRun { color: self.ink, ..window.text_style().to_run(text.len()) };
        Line { runs: color_emoji(&text, vec![run]), text, spots: Vec::new() }
    }

    fn marked(&self, text: &str, ink: Hsla, window: &Window, cx: &App) -> Line {
        let pal = self.pal;
        let mut line = Line { text: String::new(), runs: Vec::new(), spots: Vec::new() };
        let thickness = pt_px(1.0, window);
        let under = |color| Some(UnderlineStyle { thickness, color: Some(color), wavy: false });
        for part in parse_named_md_runs(text, self.options.zalo_bold, self.names.as_deref()) {
            let start = line.text.len();
            let mut run = TextRun { color: ink, ..window.text_style().to_run(0) };
            let (label, spot) = match part {
                InlineMdRun::Plain(label) => (label, None),
                InlineMdRun::Bold(label) => {
                    run.font.weight = FontWeight::SEMIBOLD;
                    run.color = if pal.is_dark { white() } else { pal.text_primary };
                    (label, None)
                }
                InlineMdRun::Underline(label) => {
                    run.underline = under(ink);
                    (label, None)
                }
                InlineMdRun::Strike(label) => {
                    run.color = ink.opacity(0.75);
                    run.strikethrough = Some(StrikethroughStyle { thickness, color: Some(ink) });
                    (label, None)
                }
                InlineMdRun::Italic(label) => {
                    run.font.style = FontStyle::Italic;
                    (label, None)
                }
                InlineMdRun::Code(label) => {
                    run.font.family = cx.theme().mono_font_family.clone();
                    run.color = pal.link_text;
                    run.background_color = Some(pal.code_bg);
                    (label, None)
                }
                InlineMdRun::Mention(label) => {
                    run.font.weight = FontWeight::SEMIBOLD;
                    run.color = pal.link_text;
                    let name = label.trim_start_matches('@').to_owned();
                    let spot = (!is_all_mention(&label)).then(|| self.person(name.into()));
                    (label, spot)
                }
                InlineMdRun::Link { label, url } => {
                    run.color = pal.link_text;
                    run.underline = under(pal.link_text);
                    (label, is_web(&url).then(|| Spot::Link(url.into())))
                }
            };
            if label.is_empty() {
                continue;
            }
            run.len = label.len();
            line.text.push_str(&label);
            line.runs.push(run);
            line.spots.extend(spot.map(|spot| (start..line.text.len(), spot)));
        }
        line.runs = color_emoji(&line.text, line.runs);
        line
    }

    /// `whole`: a click anywhere on the line is a click on its first link.
    fn show(&self, line: Line, id: usize, size: f32, whole: bool, window: &mut Window, cx: &mut App) -> Div {
        let Line { text, mut runs, spots } = line;
        let row = div().w_full().sized_text(size);
        if spots.is_empty() {
            let (text, mark) = self.words.runs(&text, runs, true);
            return row.child(text).child(mark);
        }
        let (mut ranges, spots): (Vec<_>, Vec<_>) = spots.into_iter().unzip();
        if whole {
            ranges.iter_mut().for_each(|range| *range = 0..text.len());
        }
        let pointer = window.use_keyed_state(("pointer", id), cx, |_, _| Pointer::default());
        let over = pointer.read(cx).over;
        if let Some(Spot::Person(..)) = over.and_then(|index| spots.get(index)) {
            let range = over.and_then(|index| ranges.get(index)).cloned().unwrap_or_default();
            let mut at = 0;
            for run in &mut runs {
                if range.contains(&at) {
                    run.background_color = Some(self.pal.primary.opacity(0.10));
                }
                at += run.len;
            }
        }
        let find = {
            let ranges = ranges.clone();
            move |at: usize| ranges.iter().position(|range| range.contains(&at))
        };
        let (find_hint, hints) = (find.clone(), spots.clone());
        let (on_person, tags) = (self.on_person.clone(), self.tags.clone());
        let (pressed, left, moved) = (pointer.clone(), pointer.clone(), pointer.clone());
        let point_at = |pointer: &Entity<Pointer>, over: Option<usize>, cx: &mut App| {
            if pointer.read(cx).over != over {
                pointer.update(cx, |pointer, cx| {
                    pointer.over = over;
                    cx.notify();
                });
            }
        };
        let (text, mark) = self.words.runs(&text, runs, over.is_none());
        let text = InteractiveText::new(("text", id), text)
            .on_click(ranges, move |index, window, cx| {
                match spots.get(index).filter(|_| pointer.read(cx).clicked(window)) {
                    Some(Spot::Link(url)) => {
                        let _ = open_external_url(url);
                    }
                    Some(Spot::Person(name, nth)) => {
                        let drawn = tags.borrow().iter().filter(|tag| *tag == name).count();
                        on_person(&Tagged { name: name.clone(), nth: *nth, drawn }, window, cx);
                    }
                    None => {}
                }
            })
            .on_hover(move |at, _, _, cx| {
                point_at(&moved, at.and_then(&find), cx);
            })
            .tooltip(move |at, _, cx| {
                let hint = hints.get(find_hint(at)?)?.hint()?;
                Some(tooltip::card(move |_| hint.clone().into_any_element(), cx))
            });
        // GPUI tells neither which button was used on a text nor that the mouse left it.
        let row = row.id(("line", id)).on_hover(move |inside, _, cx| {
            if !inside {
                point_at(&left, None, cx);
            }
        });
        let row = row.capture_any_mouse_down(move |event, _, cx| {
            let main = event.button == MouseButton::Left;
            let down = event.position;
            pressed.update(cx, |pointer, _| (pointer.main, pointer.down) = (main, down));
        });
        div().w_full().child(row.child(text).child(mark))
    }

    fn code(&self, id: usize, lang: &str, body: String, window: &mut Window, cx: &mut App) -> AnyElement {
        let pal = self.pal;
        let mono = cx.theme().mono_font_family.clone();
        let copied = window.use_keyed_state(("copied", id), cx, |_, _| false);
        let (label, glyph) =
            if *copied.read(cx) { (CODE_COPIED_LABEL, lucide::CHECK) } else { (CODE_COPY_LABEL, lucide::COPY) };
        let source = body.clone();
        let copy = FormButton::plain(("copy", id), label)
            .small()
            .glyph(glyph)
            .ink(pal.text_secondary)
            .tooltip(CODE_COPY_TOOLTIP)
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(source.clone()));
                tell_copied(&copied, cx);
            });
        let title = if lang.is_empty() { "code" } else { lang }.to_owned();
        let title = div()
            .role_text(TextRole::Caption)
            .text_color(pal.text_muted)
            .font_family(mono.clone())
            .child(self.words.written(title));
        let code = div()
            .role_text(TextRole::Mono)
            .text_color(pal.primary_hover)
            .font_family(mono)
            .child(self.words.written(body));
        framed(pal)
            .px(pt(9.0))
            .py(pt(6.0))
            .child(div().flex().items_center().justify_between().child(title).child(copy))
            .child(code.pt(pt(GAP + 2.0)))
            .into_any_element()
    }

    fn table(&self, id: usize, heads: &[String], cells: &[Vec<String>], window: &mut Window, cx: &mut App) -> Div {
        const COLUMN_GAP: f32 = 10.0;
        const ROW: f32 = 24.0;
        let pal = self.pal;
        let heads = heads.iter().map(|text| {
            let run = TextRun { color: pal.text_primary, ..window.text_style().to_run(text.len()) };
            Line { text: text.clone(), runs: color_emoji(text, vec![run]), spots: Vec::new() }
        });
        let mut rows = vec![heads.collect::<Vec<_>>()];
        rows.extend(cells.iter().map(|row| row.iter().map(|cell| self.marked(cell, self.ink, window, cx)).collect()));
        let mut widths = vec![0.0_f32; rows.first().map_or(0, Vec::len)];
        for row in &rows {
            for (cell, width) in row.iter().zip(&mut widths) {
                let size = measure_runs(&cell.text, &cell.runs, CELL_SIZE, f32::MAX, window);
                *width = width.max(size.longest.ceil() + 1.0);
            }
        }
        let columns = widths.len();
        let rows = rows.into_iter().enumerate().map(|(at, row)| {
            let cells = row.into_iter().zip(&widths).enumerate().map(|(column, (cell, width))| {
                let cell = window.with_id(("table", id), |window| {
                    self.show(cell, at * columns + column, CELL_SIZE, false, window, cx)
                });
                cell.flex_none().w(pt(*width)).whitespace_nowrap()
            });
            let cells: Vec<_> = cells.collect();
            let row = div().flex().gap(pt(COLUMN_GAP)).px(pt(2.0)).h(pt(ROW)).items_center();
            row.when(at % 2 == 1, |el| el.rounded(pt(2.0)).bg(pal.bg_hover)).children(cells)
        });
        let rows: Vec<_> = rows.collect();
        let table = div().id(("table", id)).w_full().overflow_x_scroll();
        framed(pal).px(pt(5.0)).py(pt(3.0)).child(table.child(div().flex().flex_col().min_w_full().children(rows)))
    }
}

fn framed(pal: &Palette) -> Div {
    let frame = div().w_full().flex().flex_col().rounded(pt(6.0));
    frame.bg(pal.bg_input).border(pt(1.0)).border_color(pal.border)
}

pub(super) fn is_web(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// Handler that opens `url`.
pub(super) fn opens(url: &str) -> ClickHandler {
    let url = url.to_owned();
    Rc::new(move |_, _, _| {
        if is_web(&url) {
            let _ = open_external_url(&url);
        }
    })
}
