//! One row of the message list: a date, a notice or a bubble.

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, Context, Div, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::workspace::Workspace;
use crate::chat::{ChatMessage, Thread, VANISH_EXPIRED_TEXT};
use crate::gpui_ui::components::avatar::photo;
use crate::gpui_ui::components::bubble::{bubble, bubble_palette};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, text_width, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, solid};
use crate::message_model::DeliveryState;
use crate::text_norm::{nfc, truncate_chars};
use crate::ui_core::avatar;
use crate::ui_core::bubble::{
    has_card, max_width, shows_time, spoken_label, spoken_status, time_note, MEASURE_SIZE, TIME_GAP,
};
use crate::ui_core::chat_rows::{
    format_time_divider_label, is_system_notice_message, same_message_cluster, sender_fallback, sender_is_name,
};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::{self, TextRole};

const AVATAR: f32 = 30.0;
/// Between the avatar and the bubble.
const AVATAR_GAP: f32 = 8.0;
/// Right of a bubble sent from here.
const OUTGOING_MARGIN: f32 = 14.0;
const RECALLED: &str = "[Đã thu hồi]";

/// Text of a bubble until its own kind of content moves here.
#[derive(Debug, PartialEq)]
struct Body<'a> {
    /// Leads a line that stands for a message that is gone.
    glyph: Option<&'static str>,
    text: &'a str,
    /// The sender took the message back, but it was kept.
    kept: bool,
}

impl<'a> Body<'a> {
    fn of(msg: &'a ChatMessage) -> Self {
        let text = msg.text.trim();
        if text == VANISH_EXPIRED_TEXT {
            return Self { glyph: Some(lucide::BAN), text: VANISH_EXPIRED_TEXT, kept: false };
        }
        if text == "[Tin nhắn đã thu hồi]" || (msg.is_outgoing && text.starts_with(RECALLED)) {
            return Self { glyph: Some(lucide::BAN), text: "Tin nhắn đã được thu hồi", kept: false };
        }
        match text.strip_prefix(RECALLED) {
            Some(rest) => Self { glyph: None, text: rest.trim_start(), kept: true },
            None => Self { glyph: None, text: &msg.text, kept: false },
        }
    }
}

/// Size in points of a wrapped text.
struct Measured {
    longest: f32,
    last: f32,
    lines: usize,
}

/// Lay out `text` of `size` points in lines of at most `wrap` points.
fn measure(text: &str, size: f32, wrap: f32, window: &Window) -> Measured {
    let text = SharedString::from(text.to_owned());
    let run = window.text_style().to_run(text.len());
    let unit = pt_px(1.0, window);
    let lines = window.text_system().shape_text(text, unit * size, &[run], Some(unit * wrap), None);
    let (mut longest, mut last, mut count) = (Pixels::ZERO, Pixels::ZERO, 0);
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
            count += 1;
        }
    }
    Measured { longest: longest / unit, last: last / unit, lines: count }
}

impl Workspace {
    /// The row at `place` of the list, `width` points wide.
    pub(super) fn message_row(
        &self,
        place: usize,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let thread = self.data.selected()?;
        let row = self.chat.rows.get(place)?;
        let (first, last) = (*row.messages.first()?, *row.messages.last()?);
        let msg = thread.messages.get(first)?;
        let pal = palette(cx);
        let divider = row.divider.then(|| {
            div().w_full().flex().justify_center().pb(pt(10.0)).when(row.pos > 0, |el| el.pt(pt(10.0))).child(
                div()
                    .px(pt(13.0))
                    .py(pt(4.0))
                    .rounded(pt(10.0))
                    .bg(pal.bg_elevated.opacity(230.0 / 255.0))
                    .role_text(TextRole::Label)
                    .text_color(pal.text_secondary)
                    .whitespace_nowrap()
                    .child(format_time_divider_label(msg)),
            )
        });
        let content = if is_system_notice_message(msg) {
            div().w_full().flex().justify_center().pb(pt(6.0)).child(notice(msg, width, cx))
        } else {
            let previous = if row.pos > 0 { first.checked_sub(1) } else { None };
            let previous = previous.and_then(|index| thread.messages.get(index));
            let next = thread.messages.get(last + 1);
            let shape = BubbleShape {
                continues: previous.is_some_and(|other| same_message_cluster(other, msg, thread.is_group)),
                continued: next.is_some_and(|other| same_message_cluster(msg, other, thread.is_group)),
                latest: self.chat.latest_outgoing.is_some_and(|index| row.messages.contains(&index)),
                width,
                others: (first + 1, last + 1),
            };
            let card = has_card(msg);
            let gap = self.settings.read(cx).conversation_density.message_gap(shape.continued, card);
            div().w_full().pb(pt(gap)).child(self.message_bubble(place, thread, msg, shape, window, cx))
        };
        Some(div().w_full().children(divider).child(content))
    }

    fn message_bubble(
        &self,
        place: usize,
        thread: &Thread,
        msg: &ChatMessage,
        shape: BubbleShape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let out = msg.is_outgoing;
        let density = self.settings.read(cx).conversation_density;
        let pal = bubble_palette(out, cx);
        let (pad_x, _) = density.bubble_padding();
        let widest = (max_width(shape.width) - 24.0).max(90.0);
        let body = Body::of(msg);
        let text = match body.glyph {
            Some(_) => format!("{}  {}", lucide::BAN, body.text),
            None => {
                let photos = thread.messages.get(shape.others.0..shape.others.1).unwrap_or_default();
                let texts = std::iter::once(body.text).chain(photos.iter().map(|photo| Body::of(photo).text));
                nfc(&texts.collect::<Vec<_>>().join("\n")).into_owned()
            }
        };
        let size = measure(&text, MEASURE_SIZE, widest, window);

        let time = shows_time(msg, shape.continued, shape.latest, has_card(msg));
        let unsettled =
            matches!(msg.delivery, DeliveryState::Pending | DeliveryState::Failed | DeliveryState::DeliveryUnknown);
        let note = (time || (out && unsettled)).then(|| time_note(msg, shape.latest, &pal));
        let caption = type_scale::size(TextRole::Caption);
        let note_width =
            note.as_ref().map_or(0.0, |(note, _)| text_width(note.clone(), caption, window).ceil() + TIME_GAP);
        let beside = Some(size.last + note_width).filter(|width| *width <= widest);

        let named = sender_is_name(msg);
        let (fallback, picture) = sender_fallback(msg, thread, &self.chat.members);
        let sender = if named { msg.sender.as_str() } else { fallback };
        let shows_sender = !out && !shape.continues && thread.is_group && named;
        let label = truncate_chars(&msg.sender, 22).into_owned();
        let sender_width =
            if shows_sender { text_width(label.clone(), type_scale::size(TextRole::Label), window) + 8.0 } else { 0.0 };
        let least = if time && shape.latest && out { 96.0 } else { 44.0 };
        let content = size.longest.max(beside.unwrap_or(0.0)).max(sender_width).max(least).min(widest).ceil() + 4.0;
        let content = content.max(if body.kept { 160.0 } else { 0.0 }).min(widest);
        let left = if out { 0.0 } else { AVATAR + AVATAR_GAP };
        let content = content.min((shape.width - left - 2.0 * pad_x - 16.0).max(120.0));

        let missing = Self::missing(cx);
        let head = shows_sender.then(|| {
            Press::new(("sender", place), format!("Xem thông tin {sender}"))
                .tooltip(Some(format!("Xem thông tin {sender}").into()))
                .on_click(Some(missing))
                .render(window, cx)
                .self_start()
                .mb(pt(2.0))
                .whitespace_nowrap()
                .role_text(TextRole::Label)
                .text_color(solid(avatar::color(sender, false)))
                .child(label)
        });
        let gone = body.glyph.is_some();
        // The text as it will be drawn, which can break elsewhere than when it was measured.
        let inner = content + 2.0;
        let drawn = measure(&text, type_scale::size(TextRole::Body), inner, window);
        let time_place = if gone {
            TimePlace::Foot
        } else if drawn.last + note_width <= inner {
            TimePlace::Beside
        } else {
            TimePlace::Below
        };
        // egui centers a line with a time in a taller row.
        let lowered = time_place == TimePlace::Beside && note.is_some() && drawn.lines == 1;
        let words = div()
            .w_full()
            .when(lowered, |el| el.pt(pt(3.0)))
            .when(gone, |el| el.flex().items_center().gap(pt(4.0)).italic().text_color(pal.text_secondary))
            .children(body.glyph.map(|glyph| icon(glyph, type_scale::size(TextRole::Body))))
            .child(if gone { body.text.to_owned() } else { text });
        let time = note.map(|(note, color)| time_line(note, color, time_place, out));
        let status = spoken_status(msg, shape.latest);
        let name = spoken_label(msg, thread.is_group, &thread.name, status);
        let bubble = bubble(out, shape.continues, density, window, cx)
            .id(("bubble", place))
            .role(Role::ListItem)
            .aria_label(name)
            .flex_none()
            .w(pt(inner + 2.0 * pad_x))
            .when(body.kept, |el| el.border(pt(1.2)).border_color(pal.warning))
            .children(head)
            .when(body.kept, |el| el.child(kept_badge(cx)))
            .child(words)
            .children(time);

        let line = div().w_full().flex().items_start();
        if out {
            return line.justify_end().pr(pt(OUTGOING_MARGIN)).child(bubble);
        }
        let avatar = div().flex_none().w(pt(AVATAR)).mr(pt(AVATAR_GAP));
        line.child(avatar.when(!shape.continues, |el| el.child(photo(sender, false, picture, AVATAR, cx))))
            .child(bubble)
    }
}

/// Place of a bubble among its neighbors.
#[derive(Clone, Copy)]
struct BubbleShape {
    /// The message above is from the same sender, or the one below.
    continues: bool,
    continued: bool,
    /// No newer message was sent from here.
    latest: bool,
    /// Width of the row.
    width: f32,
    /// First and end place of the other messages in the row, the photos of an album.
    others: (usize, usize),
}

/// Where a bubble shows its time.
#[derive(Clone, Copy, PartialEq)]
enum TimePlace {
    /// Over the free end of the last line.
    Beside,
    /// On a line of its own.
    Below,
    /// Apart from a text that stands for a message that is gone.
    Foot,
}

fn time_line(note: String, color: Hsla, place: TimePlace, out: bool) -> Div {
    let role = if place == TimePlace::Foot && out { TextRole::Label } else { TextRole::Caption };
    let line = div().whitespace_nowrap().role_text(role).text_color(color).child(note);
    match place {
        TimePlace::Beside => div().relative().w_full().h_0().child(line.absolute().right_0().bottom(pt(2.0))),
        TimePlace::Below => div().w_full().flex().justify_end().pt(pt(6.0)).child(line),
        TimePlace::Foot => div().w_full().flex().when(out, |el| el.justify_end()).pt(pt(9.5)).child(line),
    }
}

/// Tells that a message was kept although its sender took it back.
fn kept_badge(cx: &Context<Workspace>) -> Div {
    let pal = palette(cx);
    let badge = div()
        .flex()
        .items_center()
        .gap(pt(4.0))
        .px(pt(8.0))
        .py(pt(3.0))
        .rounded(pt(6.0))
        .bg(pal.warning_bg)
        .role_text(TextRole::Label)
        .text_color(pal.warning)
        .whitespace_nowrap()
        .child(icon(lucide::SHIELD_CHECK, type_scale::size(TextRole::Label)))
        .child("Đã thu hồi (giữ lại)");
    div().flex().pb(pt(10.0)).child(badge)
}

/// Something that happened in the conversation, in the middle of the row.
fn notice(msg: &ChatMessage, width: f32, cx: &Context<Workspace>) -> impl IntoElement {
    let pal = palette(cx);
    div()
        .flex()
        .items_start()
        .gap(pt(4.0))
        .max_w(pt((width - 24.0).max(40.0)))
        .px(pt(11.0))
        .py(pt(3.0))
        .rounded(pt(12.0))
        .bg(pal.bg_elevated)
        .border(pt(1.0))
        .border_color(pal.border)
        .role_text(TextRole::Label)
        .text_color(pal.text_secondary)
        .child(icon(lucide::SPARKLES, type_scale::size(TextRole::Label)).mt(pt(1.5)))
        .child(div().min_w_0().child(msg.text.trim().to_owned()))
}
