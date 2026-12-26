//! "Tin gốc": the message that a note or a task was made from.

use gpui::{div, App, ClickEvent, InteractiveElement, IntoElement, ParentElement, Styled, Window};

use crate::chat::Thread;
use crate::gpui_ui::components::avatar::person;
use crate::gpui_ui::components::button::TextButton;
use crate::gpui_ui::text::{written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::personal_notes::MessageSource;
use crate::ui_core::lucide;
use crate::ui_core::note_source::{SourceCard, NOT_LOADED};
use crate::ui_core::type_scale::TextRole;

/// Whose message it is, `quote` from it, and the button that goes there while it can.
pub(super) fn source_card(
    threads: &[Thread],
    source: &MessageSource,
    quote: Option<&str>,
    on_open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let pal = palette(cx);
    let card = SourceCard::of(threads, source);
    let quote = quote
        .filter(|quote| !quote.trim().is_empty())
        .map(|quote| div().role_text(TextRole::Body).text_color(pal.text_primary).child(written(quote.to_owned())));
    let caption = |text: &'static str| div().role_text(TextRole::Caption).text_color(pal.text_muted).child(text);
    let not_loaded = (card.problem.is_none() && !card.loaded).then(|| caption(NOT_LOADED));
    let open = card.problem.is_none().then(|| {
        let open = TextButton::new("source-open", None, "Mở trong hội thoại").trailing(lucide::EXTERNAL_LINK);
        div().flex().items_center().h(pt(20.0)).child(open.on_click(on_open))
    });
    let words = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(pt(3.0))
        .child(div().role_text(TextRole::Label).text_color(pal.text_secondary).child(written(card.line)))
        .children(quote)
        .children(card.problem.map(caption))
        .children(not_loaded)
        .children(open);
    div()
        .id("source-card")
        .flex()
        .items_start()
        .w_full()
        .gap(pt(8.0))
        .px(pt(10.0))
        .py(pt(8.0))
        .rounded(pt(8.0))
        .bg(pal.bg_input_track)
        .child(person(&card.sender, 28.0, pal.bg_elevated))
        .child(words)
}
