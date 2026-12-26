//! Look of note text: its inline marks, the style of each block kind and the note paper.

use gpui::{App, FontStyle, FontWeight, HighlightStyle, Hsla, StrikethroughStyle, StyledText, TextRun, Window};
use gpui_component::input::TextDecoration;
use gpui_component::ActiveTheme;

use crate::gpui_ui::text::color_emoji;
use crate::gpui_ui::theme::{pt_px, solid, Palette};
use crate::note_blocks::{inline_spans, BlockKind, Span};
use crate::personal_notes::NoteColor;
use crate::ui_core::tokens::fixed;
use crate::ui_core::type_scale::TextRole;

/// Inks of the text of a block.
#[derive(Clone, Copy, PartialEq)]
pub struct MarkInk {
    pub text: Hsla,
    /// Marks shown as typed, and the text of a ticked to-do.
    pub faint: Hsla,
    pub code_bg: Hsla,
    /// Strike the whole text (a ticked to-do).
    pub done: bool,
}

impl MarkInk {
    pub(super) fn of_page(pal: &Palette, done: bool) -> Self {
        Self { text: pal.text_primary, faint: pal.text_muted, code_bg: pal.code_bg, done }
    }
}

/// Paper behind a block or a note of this color; `None` for the default.
pub(super) fn paper(pal: &Palette, color: NoteColor) -> Option<Hsla> {
    fixed::note_paper(color).map(|paper| solid(if pal.is_dark { paper.dark_bg } else { paper.light_bg }))
}

/// The text of a run between marks, or the marks themselves.
fn style_of(span: &Span, ink: MarkInk, window: &Window) -> HighlightStyle {
    let marks = span.marks;
    let color = if span.marker || ink.done { ink.faint } else { ink.text };
    HighlightStyle {
        color: Some(color),
        font_weight: (marks.bold && !marks.code).then_some(FontWeight::SEMIBOLD),
        font_style: marks.italic.then_some(FontStyle::Italic),
        strikethrough: (marks.strike || ink.done)
            .then(|| StrikethroughStyle { thickness: pt_px(1.0, window), color: Some(color) }),
        background_color: (marks.code && !span.marker).then_some(ink.code_bg),
        ..HighlightStyle::default()
    }
}

/// Styles for the text field of a block, which shows the marks as typed.
pub(super) fn typed_marks(text: &str, kind: BlockKind, ink: MarkInk, window: &Window) -> Vec<TextDecoration> {
    if kind == BlockKind::Code {
        return Vec::new();
    }
    inline_spans(text)
        .into_iter()
        .map(|span| TextDecoration::new(span.range.clone(), style_of(&span, ink, window)))
        .collect()
}

/// `text` to read, such as on the card of a note: its marks applied and left out. Weight and role
/// are those of [`crate::ui_core::note_block_edit::kind_role`].
pub fn marked_text(
    text: &str,
    (role, strong): (TextRole, bool),
    ink: MarkInk,
    window: &Window,
    cx: &App,
) -> StyledText {
    let mono = cx.theme().mono_font_family.clone();
    let mut base = window.text_style().to_run(0);
    base.font.weight = if strong { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
    base.color = ink.text;
    if role == TextRole::Mono {
        base.font.family = mono;
        return StyledText::new(text.to_owned()).with_runs(vec![TextRun { len: text.len(), ..base }]);
    }
    let (mut plain, mut runs) = (String::with_capacity(text.len()), Vec::new());
    for span in inline_spans(text).into_iter().filter(|span| !span.marker) {
        let style = style_of(&span, ink, window);
        let mut run = TextRun { len: span.range.len(), ..base.clone() };
        run.color = style.color.unwrap_or(run.color);
        run.font.weight = style.font_weight.unwrap_or(run.font.weight);
        run.font.style = style.font_style.unwrap_or_default();
        run.strikethrough = style.strikethrough;
        run.background_color = style.background_color;
        if span.marks.code {
            run.font.family = mono.clone();
            run.font.weight = FontWeight::NORMAL;
        }
        plain.push_str(&text[span.range]);
        runs.push(run);
    }
    let runs = color_emoji(&plain, runs);
    StyledText::new(plain).with_runs(runs)
}
