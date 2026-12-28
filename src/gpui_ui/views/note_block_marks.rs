//! Look of note text: its inline marks, the style of each block kind and the note paper.

use gpui::{
    App, FontStyle, FontWeight, HighlightStyle, Hsla, StrikethroughStyle, StyledText, TextRun, UnderlineStyle, Window,
};
use gpui_component::input::TextDecoration;
use gpui_component::ActiveTheme;

use crate::gpui_ui::text::color_emoji;
use crate::gpui_ui::theme::{pt_px, solid, Palette};
use crate::note_blocks::{inline_spans, BlockKind, Span};
use crate::personal_notes::NoteColor;
use crate::ui_core::tokens::fixed;

/// Inks of the text of a block.
#[derive(Clone, Copy, PartialEq)]
pub struct MarkInk {
    pub text: Hsla,
    /// The text of a ticked to-do.
    pub faint: Hsla,
    pub code_bg: Hsla,
    pub link: Hsla,
    /// Strike the whole text (a ticked to-do).
    pub done: bool,
}

impl MarkInk {
    pub(super) fn of_page(pal: &Palette, done: bool) -> Self {
        Self { text: pal.text_primary, faint: pal.text_muted, code_bg: pal.code_bg, link: pal.link_text, done }
    }
}

/// Paper behind a block or a note of this color; `None` for the default.
pub(super) fn paper(pal: &Palette, color: NoteColor) -> Option<Hsla> {
    fixed::note_paper(color).map(|paper| solid(if pal.is_dark { paper.dark_bg } else { paper.light_bg }))
}

/// The text of a run between marks.
fn style_of(span: &Span, ink: MarkInk, window: &Window) -> HighlightStyle {
    let marks = span.marks;
    let color = match marks.link {
        _ if ink.done => ink.faint,
        true => ink.link,
        false => ink.text,
    };
    HighlightStyle {
        color: Some(color),
        font_weight: (marks.bold && !marks.code).then_some(FontWeight::SEMIBOLD),
        font_style: marks.italic.then_some(FontStyle::Italic),
        strikethrough: (marks.strike || ink.done)
            .then(|| StrikethroughStyle { thickness: pt_px(1.0, window), color: Some(color) }),
        underline: marks.link.then(|| UnderlineStyle {
            thickness: pt_px(1.0, window),
            color: Some(color),
            wavy: false,
        }),
        background_color: marks.code.then_some(ink.code_bg),
        ..HighlightStyle::default()
    }
}

/// Styles for the text field of a block, which shows its text without the marks.
pub(super) fn typed_marks(text: &str, kind: BlockKind, ink: MarkInk, window: &Window) -> Vec<TextDecoration> {
    if kind == BlockKind::Code {
        return Vec::new();
    }
    let mut at = 0;
    let spans = inline_spans(text).into_iter().filter(|span| !span.marker);
    spans
        .map(|span| {
            let start = at;
            at += span.range.len();
            TextDecoration::new(start..at, style_of(&span, ink, window))
        })
        .collect()
}

/// `text` to read, such as on the card of a note: its marks applied and left out.
pub(super) fn marked_text(text: &str, strong: bool, ink: MarkInk, window: &Window, cx: &App) -> StyledText {
    let mono = &cx.theme().mono_font_family;
    let mut base = window.text_style().to_run(0);
    base.font.weight = if strong { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
    base.color = ink.text;
    let (mut plain, mut runs) = (String::with_capacity(text.len()), Vec::new());
    for span in inline_spans(text).into_iter().filter(|span| !span.marker) {
        let style = style_of(&span, ink, window);
        let mut run = TextRun { len: span.range.len(), ..base.clone() };
        run.color = style.color.unwrap_or(run.color);
        run.font.weight = style.font_weight.unwrap_or(run.font.weight);
        run.font.style = style.font_style.unwrap_or_default();
        run.strikethrough = style.strikethrough;
        run.underline = style.underline;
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
