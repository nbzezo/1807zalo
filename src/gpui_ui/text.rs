//! Text styles: roles of the shared type scale and icons of the Lucide font.

use std::ops::Range;

use gpui::{
    div, Div, FontWeight, HighlightStyle, Hsla, ParentElement, Pixels, SharedString, Styled, StyledText, TextRun,
    Window,
};

use super::fonts;
use super::theme::{pt, pt_px};
use crate::ui_core::emoji::emoji_ranges;
use crate::ui_core::type_scale::{self, TextRole};

pub trait TextRoleExt: Styled {
    /// Size and line height of a role.
    fn role_text(self, role: TextRole) -> Self {
        self.sized_text(type_scale::size(role))
    }

    /// Text whose size follows another measure, such as an avatar's initials.
    fn sized_text(self, size: f32) -> Self {
        self.text_size(pt(size)).line_height(pt(size * fonts::line_ratio()))
    }

    /// The one emphasis weight of the interface, `Weight::SemiBold` in egui. A colored
    /// `RichText::strong()` there is plain text, not this.
    fn strong(self) -> Self {
        self.font_weight(FontWeight::SEMIBOLD)
    }
}

impl<T: Styled> TextRoleExt for T {}

/// Font that emoji are asked from by name. On Linux GPUI turns down fonts without Latin letters,
/// so there the choice stays with its own fallback.
const EMOJI: Option<&str> = if cfg!(target_os = "windows") {
    Some("Segoe UI Emoji")
} else if cfg!(target_os = "macos") {
    Some("Apple Color Emoji")
} else {
    None
};

/// Parts of `text` that need a font of their own: emoji and the icons of the Lucide font. The text
/// font has other signs in the place of some icons.
fn own_fonts(text: &str) -> Vec<(Range<usize>, SharedString)> {
    let emoji = EMOJI.map(|family| emoji_ranges(text).into_iter().map(move |range| (range, family.into())));
    let icons = text.char_indices().filter(|(_, letter)| is_icon(*letter));
    let icons = icons.map(|(at, letter)| (at..at + letter.len_utf8(), fonts::ICONS.into()));
    let mut parts: Vec<_> = emoji.into_iter().flatten().chain(icons).collect();
    parts.sort_by_key(|(range, _)| range.start);
    parts
}

fn is_icon(letter: char) -> bool {
    ('\u{e000}'..='\u{f8ff}').contains(&letter)
}

/// Text with its emoji in color and its icons.
pub(super) fn written(text: impl Into<SharedString>) -> StyledText {
    written_with(text.into(), 0..0, Hsla::default(), Hsla::default())
}

/// The same with the bytes in `marked` in the color `ink` on `fill`. Highlights may not overlap, so
/// the text is cut at every edge.
pub(super) fn written_with(text: SharedString, marked: Range<usize>, ink: Hsla, fill: Hsla) -> StyledText {
    let own = own_fonts(&text);
    let mark = HighlightStyle { color: Some(ink), background_color: Some(fill), ..HighlightStyle::default() };
    let mut edges: Vec<usize> = own.iter().flat_map(|(range, _)| [range.start, range.end]).collect();
    edges.extend([marked.start, marked.end]);
    edges.sort_unstable();
    edges.dedup();
    let parts = edges.windows(2).map(|edge| {
        let style = if marked.contains(&edge[0]) { mark } else { HighlightStyle::default() };
        (edge[0]..edge[1], style)
    });
    let parts: Vec<_> = parts.collect();
    let styled = StyledText::new(text);
    let styled = if parts.is_empty() { styled } else { styled.with_highlights(parts) };
    if own.is_empty() {
        styled
    } else {
        styled.with_font_family_overrides(own)
    }
}

/// `label` without the icon it may start with.
pub(super) fn spoken(label: &str) -> &str {
    label.trim_start_matches(is_icon).trim_start()
}

/// `runs` of `text` with its emoji in color and its icons.
pub(super) fn color_emoji(text: &str, runs: Vec<TextRun>) -> Vec<TextRun> {
    let own = own_fonts(text);
    if own.is_empty() {
        return runs;
    }
    let mut parts = Vec::with_capacity(runs.len() + 2 * own.len());
    let mut start = 0;
    for run in runs {
        let end = start + run.len;
        let begin = start;
        for (range, family) in own.iter().filter(|(range, _)| range.end > begin && range.start < end) {
            let (from, to) = (range.start.max(start), range.end.min(end));
            if from > start {
                parts.push(TextRun { len: from - start, ..run.clone() });
            }
            let mut picture = TextRun { len: to - from, ..run.clone() };
            picture.font.family = family.clone();
            parts.push(picture);
            start = to;
        }
        if end > start {
            parts.push(TextRun { len: end - start, ..run });
        }
        start = end;
    }
    parts
}

/// Width in points of a line of text, in the font of the element being drawn.
pub(super) fn text_width(text: impl Into<SharedString>, size: f32, window: &Window) -> f32 {
    let text = text.into();
    let runs = color_emoji(&text, vec![window.text_style().to_run(text.len())]);
    let line = window.text_system().shape_line(text, pt_px(size, window), &runs, None);
    line.width / pt_px(1.0, window)
}

/// The same for a line of another weight.
pub(super) fn line_width(text: &str, size: f32, weight: FontWeight, window: &Window) -> f32 {
    let mut run = window.text_style().to_run(text.len());
    run.font.weight = weight;
    let line = window.text_system().shape_line(text.to_owned().into(), pt_px(size, window), &[run], None);
    line.width / pt_px(1.0, window)
}

/// Size in points of a wrapped text.
pub(super) struct Measured {
    pub longest: f32,
    pub last: f32,
}

/// Lay out `text` of `size` points in lines of at most `wrap` points.
pub(super) fn measure(text: &str, size: f32, wrap: f32, window: &Window) -> Measured {
    let runs = color_emoji(text, vec![window.text_style().to_run(text.len())]);
    measure_runs(text, &runs, size, wrap, window)
}

/// Like [`measure`], for text whose parts look different.
pub(super) fn measure_runs(text: &str, runs: &[TextRun], size: f32, wrap: f32, window: &Window) -> Measured {
    let text = SharedString::from(text.to_owned());
    let unit = pt_px(1.0, window);
    let lines = window.text_system().shape_text(text, unit * size, runs, Some(unit * wrap), None);
    let (mut longest, mut last) = (Pixels::ZERO, Pixels::ZERO);
    for line in lines.unwrap_or_default() {
        let mut from = Pixels::ZERO;
        let breaks = line.wrap_boundaries().iter().filter_map(|at| {
            let glyph = line.runs().get(at.run_ix)?.glyphs.get(at.glyph_ix)?;
            Some(glyph.position.x)
        });
        for end in breaks.chain([line.unwrapped_layout.width]) {
            last = end - from;
            longest = longest.max(last);
            from = end;
        }
    }
    Measured { longest: longest / unit, last: last / unit }
}

/// How far icons sit above the middle of their box, relative to their size. egui centers the text
/// line around an icon, not the glyph, and the interface keeps that look.
const ICON_RISE: f32 = 0.1325;

/// A sign of the text font that stands for an icon ("«"), `size` points high.
pub fn sign(text: &'static str, size: f32) -> Div {
    div().sized_text(size).child(text)
}

/// One Lucide glyph, centered in a square of `size` points. It takes the text color around it.
pub fn icon(glyph: impl Into<SharedString>, size: f32) -> Div {
    div()
        .relative()
        .top(pt(-size * ICON_RISE))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(size))
        .font_family(fonts::ICONS)
        .font_weight(FontWeight::NORMAL)
        .text_size(pt(size))
        .line_height(pt(size))
        .child(glyph.into())
}
