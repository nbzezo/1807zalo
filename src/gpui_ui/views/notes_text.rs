//! Text of notes with its marks, and the first blocks of a note as its card shows them.

use std::ops::Range;

use gpui::{
    div, App, Div, FontStyle, FontWeight, HighlightStyle, Hsla, InteractiveElement, ParentElement, SharedString,
    StatefulInteractiveElement, StrikethroughStyle, Styled, StyledText,
};
use gpui_component::ActiveTheme;

use crate::gpui_ui::components::press::ClickHandler;
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, solid, Palette};
use crate::note_blocks::{inline_spans, numbering, BlockKind, NoteBlock};
use crate::personal_notes::NoteColor;
use crate::ui_core::lucide;
use crate::ui_core::note_block_edit::{kind_role, CardPreview, PreviewRow};
use crate::ui_core::tokens::fixed;
use crate::ui_core::type_scale::{self, TextRole};

/// Paper and ink of a colored note; `None` for the default color.
pub(super) fn note_paper(pal: &Palette, color: NoteColor) -> Option<(Hsla, Hsla)> {
    fixed::note_paper(color).map(|paper| {
        if pal.is_dark {
            (solid(paper.dark_bg), solid(paper.dark_text))
        } else {
            (solid(paper.light_bg), solid(paper.light_text))
        }
    })
}

/// The colors a note is written in.
#[derive(Clone, Copy)]
pub(super) struct Ink {
    pub paper: Hsla,
    pub ink: Hsla,
    pub soft: Hsla,
    pub faint: Hsla,
    /// Behind marked code.
    pub code: Hsla,
}

impl Ink {
    pub fn of(pal: &Palette, color: NoteColor) -> Self {
        let faded = |ink: Hsla, alpha: f32| ink.opacity(alpha / 255.0);
        match note_paper(pal, color) {
            Some((paper, ink)) => {
                Self { paper, ink, soft: faded(ink, 215.0), faint: faded(ink, 185.0), code: faded(ink, 22.0) }
            }
            None => Self {
                paper: pal.bg_elevated,
                ink: pal.text_primary,
                soft: pal.text_secondary,
                faint: pal.text_muted,
                code: faded(pal.text_primary, 22.0),
            },
        }
    }
}

/// `text` with its bold, italic, struck and code parts drawn so, and without the marks themselves.
/// `struck`: all of it is done with.
fn marked(text: &str, ink: Ink, struck: bool, cx: &App) -> StyledText {
    let mut shown = String::with_capacity(text.len());
    let mut styles: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let mut code = Vec::new();
    for span in inline_spans(text).into_iter().filter(|span| !span.marker) {
        let start = shown.len();
        shown.push_str(&text[span.range]);
        let range = start..shown.len();
        // GPUI lays the color of a part over that of the whole text.
        let color = if struck { ink.paper.blend(ink.faint) } else { ink.ink };
        let line = StrikethroughStyle { thickness: gpui::px(1.0), color: Some(color) };
        styles.push((
            range.clone(),
            HighlightStyle {
                color: Some(color),
                font_weight: span.marks.bold.then_some(FontWeight::SEMIBOLD),
                font_style: span.marks.italic.then_some(FontStyle::Italic),
                strikethrough: (span.marks.strike || struck).then_some(line),
                background_color: span.marks.code.then_some(ink.code),
                ..HighlightStyle::default()
            },
        ));
        if span.marks.code {
            code.push((range, cx.theme().mono_font_family.clone()));
        }
    }
    let styled = StyledText::new(shown).with_highlights(styles);
    if code.is_empty() {
        styled
    } else {
        styled.with_font_family_overrides(code)
    }
}

/// The square of a to-do, with `size` points of side.
fn todo_box(checked: bool, size: f32, ink: Ink) -> Div {
    let square = div().flex().flex_none().items_center().justify_center().size(pt(size)).rounded(pt(4.0));
    if checked {
        square.bg(ink.faint).text_color(ink.paper).child(icon(lucide::CHECK, 10.0))
    } else {
        square.size(pt(size + 1.2)).border(pt(1.2)).border_color(ink.soft)
    }
}

/// What stands before the text of a row: its bullet, number, square or icon.
fn mark(row: &PreviewRow, ink: Ink, tick: Option<ClickHandler>) -> Option<Div> {
    let line = type_scale::line_height(row.role);
    let letter = |text: String| div().flex_none().text_color(ink.soft).child(text);
    let glyph = |glyph| div().flex().flex_none().items_center().h(pt(line)).text_color(ink.soft).child(icon(glyph, 12.0));
    Some(match row.kind {
        BlockKind::Bullet => letter("•".into()),
        BlockKind::Numbered => letter(format!("{}.", row.number)),
        BlockKind::Todo => {
            let cell = div().flex().flex_none().items_center().justify_center().w(pt(14.0)).h(pt(line));
            let cell = cell.child(todo_box(row.checked, 12.0, ink));
            match tick {
                None => cell,
                Some(tick) => {
                    let name = SharedString::from(format!("note-tick-{}", row.block));
                    let hit = div().id(name).absolute().inset(pt(-3.0)).cursor_pointer();
                    cell.relative().child(hit.on_click(move |event, window, cx| {
                        cx.stop_propagation();
                        tick(event, window, cx);
                    }))
                }
            }
        }
        BlockKind::Message => glyph(lucide::MESSAGE_SQUARE),
        BlockKind::Image => glyph(lucide::IMAGE),
        BlockKind::Quote => div().flex_none().w(pt(3.0)).h(pt(line)).rounded(pt(2.0)).bg(ink.faint),
        _ => return None,
    })
}

fn block_row(row: &PreviewRow, ink: Ink, tick: Option<ClickHandler>, cx: &App) -> Div {
    if row.kind == BlockKind::Divider {
        let line = div().w_full().h(pt(1.0)).bg(ink.faint);
        return div().flex().flex_none().items_center().w_full().h(pt(8.0)).child(line);
    }
    let text = div().flex_1().min_w_0().line_clamp(row.max_lines);
    let text = if row.kind == BlockKind::Code {
        text.font_family(cx.theme().mono_font_family.clone()).text_color(ink.ink).child(row.text.clone())
    } else {
        text.child(marked(&row.text, ink, row.checked, cx))
    };
    let line = div().flex().flex_none().items_start().w_full().gap(pt(6.0)).role_text(row.role).text_color(ink.ink);
    let line = if row.strong { line.strong() } else { line };
    line.children(mark(row, ink, tick)).child(text)
}

/// The first `most` blocks. `tick` gives what a click on the to-do of a block does.
pub(super) fn preview(
    blocks: &[NoteBlock],
    most: usize,
    ink: Ink,
    tick: impl Fn(usize) -> Option<ClickHandler>,
    cx: &App,
) -> Vec<Div> {
    let card = CardPreview::of(blocks, most);
    let mut rows: Vec<_> = card.rows.iter().map(|row| block_row(row, ink, tick(row.block), cx)).collect();
    if card.hidden_todos > 0 {
        let more = div().role_text(TextRole::Caption).text_color(ink.faint);
        rows.push(more.child(format!("+{} mục", card.hidden_todos)));
    }
    rows
}

/// Every block in full, to be read only.
pub(super) fn all_blocks(blocks: &[NoteBlock], ink: Ink, cx: &App) -> Vec<Div> {
    let numbers = numbering(blocks);
    let rows = blocks.iter().enumerate().zip(numbers).map(|((at, block), number)| {
        let (role, strong) = kind_role(block.kind);
        let row = PreviewRow {
            block: at,
            kind: block.kind,
            text: block.text.clone(),
            checked: block.kind == BlockKind::Todo && block.checked,
            number: number.unwrap_or(1),
            role,
            strong,
            max_lines: usize::MAX,
        };
        block_row(&row, ink, None, cx)
    });
    rows.collect()
}

/// Icon and caption of a fact about a note ("Nhắc lúc 17:00", "2").
pub(super) fn meta(glyph: &'static str, text: impl Into<SharedString>, ink: Hsla) -> Div {
    let line = div().flex().flex_none().items_center().gap(pt(3.0)).role_text(TextRole::Caption).text_color(ink);
    line.child(icon(glyph, 12.0).top_0()).child(div().child(written(text)))
}

/// A color to pick from, for notes and their blocks.
pub(super) fn paper_or_surface(cx: &App, color: NoteColor) -> Hsla {
    let pal = palette(cx);
    note_paper(&pal, color).map_or(pal.bg_elevated, |(paper, _)| paper)
}
