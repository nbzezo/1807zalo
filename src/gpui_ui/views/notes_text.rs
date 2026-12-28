//! Text of notes with its marks, and the first blocks of a note as its card shows them.

use gpui::{
    div, App, Div, Hsla, InteractiveElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::ActiveTheme;

use super::note_block_marks::{marked_text, MarkInk};
use crate::gpui_ui::components::press::ClickHandler;
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, solid, Palette};
use crate::note_blocks::{BlockKind, NoteBlock};
use crate::personal_notes::NoteColor;
use crate::ui_core::lucide;
use crate::ui_core::note_block_edit::{CardPreview, PreviewRow};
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
    let glyph =
        |glyph| div().flex().flex_none().items_center().h(pt(line)).text_color(ink.soft).child(icon(glyph, 12.0));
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
        BlockKind::Toggle => glyph(if row.folded { lucide::CHEVRON_RIGHT } else { lucide::CHEVRON_DOWN }),
        BlockKind::Quote => div().flex_none().w(pt(3.0)).h(pt(line)).rounded(pt(2.0)).bg(ink.faint),
        _ => return None,
    })
}

fn block_row(row: &PreviewRow, ink: Ink, tick: Option<ClickHandler>, window: &Window, cx: &App) -> Div {
    if row.kind == BlockKind::Divider {
        let line = div().w_full().h(pt(1.0)).bg(ink.faint);
        return div().flex().flex_none().items_center().w_full().h(pt(8.0)).child(line);
    }
    let text = div().flex_1().min_w_0().line_clamp(row.max_lines);
    let text = if row.kind == BlockKind::Code {
        text.font_family(cx.theme().mono_font_family.clone()).text_color(ink.ink).child(row.text.clone())
    } else {
        // GPUI lays the color of a part over that of the whole text.
        let marks = MarkInk { text: ink.ink, faint: ink.paper.blend(ink.faint), code_bg: ink.code, link: ink.ink, done: row.checked };
        text.child(marked_text(&row.text, row.strong, marks, window, cx))
    };
    let line = div().flex().flex_none().items_start().w_full().pl(pt(12.0 * f32::from(row.indent))).gap(pt(6.0)).role_text(row.role).text_color(ink.ink);
    let line = if row.strong { line.strong() } else { line };
    line.children(mark(row, ink, tick)).child(text)
}

/// The first `most` blocks. `tick` gives what a click on the to-do of a block does.
pub(super) fn preview(
    blocks: &[NoteBlock],
    most: usize,
    ink: Ink,
    tick: impl Fn(usize) -> Option<ClickHandler>,
    window: &Window,
    cx: &App,
) -> Vec<Div> {
    let card = CardPreview::of(blocks, most);
    let mut rows: Vec<_> = card.rows.iter().map(|row| block_row(row, ink, tick(row.block), window, cx)).collect();
    if card.hidden_todos > 0 {
        let more = div().role_text(TextRole::Caption).text_color(ink.faint);
        rows.push(more.child(format!("+{} mục", card.hidden_todos)));
    }
    rows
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
