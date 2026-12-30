//! Rows of the conversation list. Texts and marks sit at fixed places.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window,
};

use super::phone_book::second_name;
use super::workspace::Workspace;
use crate::app_core::model::inbox::{is_hidden_locked, is_pinned, locked_threads, MsgHit};
use crate::chat::Thread;
use crate::gpui_ui::components::avatar::{corner_pill, dot_at, heart_pill, photo, pill};
use crate::gpui_ui::components::paint::pencil_icon;
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, sign, text_width, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, solid, white};
use crate::labels::Label;
use crate::login::unix_now;
use crate::member_lookup::{preview_as_saved, saved_name};
use crate::text_norm::{nfc, truncate_chars};
use crate::ui_core::a11y::accessible_row_label;
use crate::ui_core::count_pill::{badge_count_label, badge_pill_width, BADGE_PILL_HEIGHT};
use crate::ui_core::lucide;
use crate::ui_core::thread_row::{reserved_right, row_preview, row_time};
use crate::ui_core::tokens::fixed;
use crate::ui_core::type_scale::{self, TextRole};
use crate::unread::{has_unread_mention, is_thread_muted};

/// Room around a row: left, and right without a scroll bar.
pub(super) const ROW_LEFT: f32 = 3.0;
pub(super) const ROW_RIGHT: f32 = 10.0;
/// Height of a message found by the search.
pub(super) const HIT_HEIGHT: f32 = 52.0;
/// Label dots shown before the rest is a number.
const MAX_DOTS: usize = 4;
const GROUP: &str = "thread-row";

/// Width of a list and how its rows look in it.
#[derive(Clone, Copy)]
pub(super) struct RowShape {
    /// Only avatars.
    pub rail: bool,
    /// Room the scroll bar takes.
    pub bar: f32,
    /// What the fill of the open conversation is over, while it moves to another row.
    pub fill: Option<FillOver>,
}

/// The conversation under the moving fill, if there is one.
#[derive(Clone, Copy)]
pub(super) struct FillOver(pub Option<usize>);

/// Rounding of a conversation row.
pub(super) const ROW_RADIUS: f32 = 16.0;

fn caption_width(text: &str, window: &Window) -> f32 {
    text_width(text.to_owned(), type_scale::size(TextRole::Caption), window)
}

/// Width of a count pill, or 0 without a count. `extra` is what leads the number.
fn pill_width(count: usize, extra: f32, window: &Window) -> f32 {
    if count == 0 {
        return 0.0;
    }
    badge_pill_width(caption_width(&badge_count_label(count, 99), window) + extra)
}

/// Icon centered `right` points from the right edge and `top` from the top.
fn mark(glyph: &'static str, size: f32, right: f32, top: f32) -> Div {
    let place = div().absolute().right(pt(right - size * 0.5)).top(pt(top - size * 0.5));
    place.child(icon(glyph, size))
}

fn line(role: TextRole, top: f32) -> Div {
    div().absolute().top(pt(top)).role_text(role).whitespace_nowrap()
}

fn row(
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    hint: Option<SharedString>,
    radius: f32,
    on_click: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    Press::new(id.into(), name)
        .tooltip(hint)
        .radius(radius)
        .on_click(Some(on_click))
        .render(window, cx)
        .group(GROUP)
        .w_full()
}

fn placed(row: impl IntoElement, shape: RowShape) -> AnyElement {
    div().w_full().pl(pt(ROW_LEFT)).pr(pt(ROW_RIGHT + shape.bar)).child(row).into_any_element()
}

/// Avatar of a row whose marks are placed around it, in the middle of a rail or at the left.
fn avatar_box(rail: bool, radius: f32) -> Div {
    let area = div().relative().flex_none().size(pt(2.0 * radius));
    if rail {
        area.mx_auto()
    } else {
        area.ml(pt(29.0 - radius))
    }
}

impl Workspace {
    pub(super) fn labels_of(&self, thread_id: &str) -> Vec<&Label> {
        let Some(labels) = &self.labels else { return Vec::new() };
        let ids = labels.threads.get(thread_id).map_or(&[][..], Vec::as_slice);
        labels.catalog.iter().filter(|label| ids.contains(&label.id)).collect()
    }

    pub(super) fn thread_row(
        &self,
        index: usize,
        shape: RowShape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let thread = self.data.threads.get(index)?;
        let (shown, second) = self.shown_names(thread, cx);
        let is_open = index == self.data.selected_thread_index;
        let selected = shape.fill.map_or(is_open, |FillOver(under)| under == Some(index));
        let pal = palette(cx);
        let row_pal = if selected { pal.on_selected_row() } else { pal };
        let density = self.settings.read(cx).conversation_density;
        let unread = self.data.unread_counts.get(&thread.id).copied().unwrap_or(0);
        let reactions = self.data.reaction_unread_counts.get(&thread.id).copied().unwrap_or(0);
        let tagged = thread.is_group && has_unread_mention(&thread.messages, unread, &self.account.uin);
        let radius = density.sidebar_avatar_radius(shape.rail);
        let around = if selected { row_pal.bg_selected } else { row_pal.bg_sidebar };
        let online = !thread.is_group && self.data.user_online_map.get(&thread.id).is_some_and(|(online, _)| *online);
        let locked = {
            let settings = self.settings.read(cx);
            !self.list.pin_entered && is_hidden_locked(settings, &self.unlocked, &thread.id, thread.presentation.hidden)
        };
        let typing = (!locked && self.settings.read(cx).show_typing_indicator)
            .then(|| self.data.typing.label(&thread.id, thread.is_group, cx.background_executor().now()))
            .flatten();
        let badge = typing.is_some().then(|| self.typing_badge(radius, around, cx));
        let picture = avatar_box(shape.rail, radius)
            .child(photo(&shown, thread.is_group, thread.avatar.as_deref(), 2.0 * radius, cx))
            .when(shape.rail && unread > 0, |el| {
                let (x, y) = (radius * 0.28, radius * 0.28);
                el.child(corner_pill(badge_count_label(unread, 9), x, y, row_pal.danger, around))
            })
            .when(online, |el| {
                let at = radius * 1.71;
                el.child(dot_at(at, at, 6.0, around)).child(dot_at(at, at, 4.0, row_pal.accent_online))
            })
            .children(badge)
            .when(reactions > 0, |el| {
                let dot = dot_at(radius * 1.71, radius * 0.29, 5.5, solid(fixed::REACTION_PINK));
                el.child(dot.text_color(white()).child(icon(lucide::HEART, 7.0)))
            });

        let time = row_time(thread.messages.last().map_or(0, |m| m.ts), unix_now(), &thread.time);
        let (call, mut preview) = row_preview(thread, locked);
        if let Some(last) = thread.messages.last().filter(|_| thread.is_group && !locked && preview.contains('@')) {
            let threads = &self.data.threads;
            let hidden = locked_threads(self.settings.read(cx), &self.unlocked, threads);
            preview = preview_as_saved(&preview, last, |id| saved_name(threads, id, &hidden)).into_owned();
        }
        let said = typing.as_deref().unwrap_or(&preview);
        let labels = self.labels_of(&thread.id);
        let label_names = labels.iter().map(|label| label.name.as_str()).collect::<Vec<_>>().join(", ");
        let mut hints = Vec::new();
        if !label_names.is_empty() {
            hints.push(format!("Phân loại: {label_names}"));
        }
        if shape.rail {
            let name = nfc(&shown);
            hints.push(if unread > 0 {
                format!("{name}\n{unread} tin nhắn chưa đọc{}", if tagged { ", có nhắc đến bạn" } else { "" })
            } else {
                name.into_owned()
            });
        }
        let hint = (!hints.is_empty()).then(|| hints.join("\n").into());
        let (said_time, said_preview) = if shape.rail { ("", "") } else { (time.as_str(), said) };
        let name = accessible_row_label(&shown, thread.is_group, unread, tagged, said_time, said_preview);
        let id = format!("thread-{}", thread.id);
        let height = density.sidebar_row_height(shape.rail);
        let open = Self::on_click(cx, move |view, _, cx| view.open_thread(index, cx));
        let base = row(id, name, hint, ROW_RADIUS, open, window, cx).h(pt(height)).map(|el| {
            if is_open {
                el.aria_selected(true).when(shape.fill.is_none(), |el| el.bg(row_pal.bg_selected))
            } else {
                el.hover(|style| style.bg(pal.bg_hover))
            }
        });
        if shape.rail {
            return Some(placed(base.child(picture), shape));
        }

        // Muted text steps up on the hover fill to stay readable.
        let hover_muted = if selected { row_pal.text_muted } else { pal.on_hovered_row().text_muted };
        let muted =
            |el: Div| el.text_color(row_pal.text_muted).group_hover(GROUP, |style| style.text_color(hover_muted));
        let top = density.sidebar_text_offset();
        let settings = self.settings.read(cx);
        let pinned = is_pinned(thread, &settings.pinned_threads);
        let silent = is_thread_muted(&settings.muted_threads, thread, unix_now());
        let time_width = if time.is_empty() { 0.0 } else { caption_width(&time, window) };
        let name_left = if thread.is_group { 76.0 } else { 58.0 };
        let title = line(TextRole::Body, top + 12.0)
            .left(pt(name_left))
            .right(pt(reserved_right(time_width, pinned, silent)))
            .flex()
            .items_center()
            .gap(pt(6.0))
            .text_color(row_pal.text_primary)
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .when(unread > 0 || is_open, |el| el.strong())
                    .child(written(nfc(&shown).into_owned())),
            )
            .children(second.map(|second| second_name(second, row_pal.text_muted)));
        let group = thread.is_group.then(|| {
            let place = div().absolute().left(pt(65.0 - 6.25)).top(pt(top + 19.5 - 6.25));
            place.text_color(row_pal.primary).child(icon(lucide::USERS, 12.5))
        });
        let mut content = vec![title];
        content.extend(group);
        if !time.is_empty() {
            let mut right = 9.0 + time_width + 9.0;
            for (_, glyph) in [(locked, lucide::LOCK), (pinned, lucide::PIN)].into_iter().filter(|(shown, _)| *shown) {
                content.push(muted(mark(glyph, 11.0, right, top + 19.5)));
                right += 14.0;
            }
            if silent {
                let bell = div().absolute().right(pt(right - 4.0)).top(pt(top + 13.5));
                content.push(muted(bell.child(sign("🔕", 10.5))));
            }
            let clock = line(TextRole::Caption, top + 13.5).right(pt(9.0)).child(time);
            content.push(if unread > 0 { clock.text_color(row_pal.primary_text) } else { muted(clock) });
        }

        let dots = labels.len().min(MAX_DOTS);
        let spots = labels.iter().take(dots).enumerate();
        content
            .extend(spots.map(|(place, label)| dot_at(58.0 + place as f32 * 9.0, top + 39.5, 3.5, solid(label.color))));
        let mut labels_width = dots as f32 * 9.0;
        if labels.len() > dots {
            let half = 0.5 * type_scale::size(TextRole::Caption) * crate::gpui_ui::fonts::line_ratio();
            let more = line(TextRole::Caption, top + 39.5 - half).left(pt(58.0 + labels_width));
            content.push(more.text_color(row_pal.text_secondary).child(format!("+{}", labels.len() - dots)));
            labels_width += 28.0;
        }

        let count_width = pill_width(unread, 0.0, window);
        let tag_width = if tagged { badge_pill_width(caption_width("@", window)) + 2.0 } else { 0.0 };
        let unread_width = count_width + tag_width;
        let reaction_width = pill_width(reactions, 10.0, window);
        let taken =
            if unread > 0 { unread_width + 2.0 } else { 0.0 } + if reactions > 0 { reaction_width + 6.0 } else { 0.0 };
        let compose = &self.compose;
        let drafted = compose.drafts.draft_threads.contains(&thread.id) || compose.model.waits_in(&thread.id);
        let ink = if unread > 0 { row_pal.text_primary } else { row_pal.text_secondary };
        let mut preview_left = 58.0 + labels_width;
        if let Some(video) = call {
            let place = div().absolute().left(pt(preview_left + 6.0 - 6.25)).top(pt(top + 40.5 - 6.25));
            let glyph = if video { lucide::VIDEO } else { lucide::PHONE };
            content.push(place.text_color(ink).child(icon(glyph, 12.5)));
            preview_left += 16.0;
        }
        let snippet = line(TextRole::Label, top + 34.5)
            .left(pt(preview_left))
            .right(pt(taken + if drafted { 48.0 } else { 0.0 } + 14.0))
            .truncate()
            .text_color(ink)
            .child(written(one_line(&preview)));
        content.push(snippet);
        if drafted {
            let right = 8.0 + taken + if taken > 0.0 { 4.0 } else { 0.0 };
            let note = line(TextRole::Caption, top + 34.5).right(pt(right)).flex().items_center().gap(pt(2.0));
            content.push(muted(note).child(pencil_icon(10.0)).child("nháp"));
        }
        let pill_at = |right: f32, pill: Div| div().absolute().right(pt(right)).top(pt(top + 31.0)).child(pill);
        if unread > 0 {
            let count = pill(badge_count_label(unread, 99), row_pal.primary, row_pal.primary_fg);
            content.push(pill_at(8.0, count));
            if tagged {
                content.push(pill_at(8.0 + count_width + 2.0, pill("@", row_pal.danger, white())));
            }
        }
        if reactions > 0 {
            let right = if unread > 0 { unread_width + 14.0 } else { 8.0 };
            content.push(pill_at(right, heart_pill(badge_count_label(reactions, 99))));
        }
        Some(placed(base.child(picture).children(content), shape))
    }

    /// Row that opens the box of messages from strangers.
    pub(super) fn stranger_row(&self, shape: RowShape, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        const TITLE: &str = "Tin nhắn từ người lạ";
        let pal = palette(cx);
        let strangers = &self.list.strangers;
        let density = self.settings.read(cx).conversation_density;
        let radius = density.sidebar_avatar_radius(shape.rail);
        let height = density.sidebar_row_height(shape.rail);
        let top = density.sidebar_text_offset();
        let count = if strangers.unread_total > 0 { strangers.unread_total } else { strangers.count };
        let disc = dot_at(radius, radius, radius, pal.primary).text_color(pal.primary_fg);
        let picture = avatar_box(shape.rail, radius)
            .child(disc.child(icon(lucide::USER, if shape.rail { 17.0 } else { 19.0 })))
            .when(shape.rail, |el| {
                let (x, y) = (radius * 0.28, radius * 0.28);
                el.child(corner_pill(badge_count_label(count, 9), x, y, pal.danger, pal.bg_sidebar))
            });
        let open = Self::on_click(cx, |view, _, cx| {
            view.set_filter(crate::app_core::model::inbox::ThreadFilter::Strangers, cx);
        });
        let hint = Some("Xem tin nhắn từ người lạ".into());
        let base = row("thread-strangers", format!("{TITLE}, {count}"), hint, 8.0, open, window, cx)
            .h(pt(height))
            .hover(|style| style.bg(pal.bg_hover))
            .child(picture);
        if shape.rail {
            return placed(base, shape);
        }
        let time = row_time(strangers.latest_ts, unix_now(), &strangers.latest_time);
        let time_width = if time.is_empty() { 0.0 } else { caption_width(&time, window) };
        let has_unread = strangers.unread_total > 0;
        let title = line(TextRole::Body, top + 12.0)
            .left(pt(60.0))
            .right(pt(if time_width > 0.0 { time_width + 20.0 } else { 14.0 }))
            .truncate()
            .text_color(pal.text_primary)
            .when(has_unread, |el| el.strong())
            .child(TITLE);
        let clock = line(TextRole::Caption, top + 13.5)
            .right(pt(9.0))
            .text_color(if has_unread { pal.primary } else { pal.text_muted })
            .child(time);
        let several =
            if strangers.count > 1 { format!(" · {} hội thoại", strangers.count) } else { String::new() };
        let about = line(TextRole::Label, top + 34.5)
            .left(pt(60.0))
            .right(pt(if count >= 10 { 40.0 } else { 34.0 }))
            .truncate()
            .text_color(pal.text_secondary)
            .child(format!("Chưa có trong danh bạ{several}"));
        let (fill, ink) = if has_unread { (pal.danger, white()) } else { (pal.bg_elevated, pal.text_muted) };
        let badge = pill(badge_count_label(count, 99), fill, ink).px(pt(0.0)).h(pt(BADGE_PILL_HEIGHT - 1.0));
        let badge = badge.w(pt(if count >= 10 { 22.0 } else { 18.0 }));
        let badge = div().absolute().right(pt(8.0)).top(pt(top + 31.5)).child(badge);
        placed(base.children([title, clock, about, badge]), shape)
    }

    /// Message found by the search.
    pub(super) fn hit_row(
        &self,
        index: usize,
        shape: RowShape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let MsgHit { thread_id, thread_name, text, time, is_group, .. } = self.list.hits.get(index)?;
        let pal = palette(cx);
        let place = self.data.threads.iter().position(|thread| thread.id == *thread_id)?;
        let url = self.data.threads.get(place).and_then(|thread: &Thread| thread.avatar.as_deref());
        let open = Self::on_click(cx, move |view, window, cx| view.open_hit(index, window, cx));
        let name = format!("{thread_name}, {time}, {text}");
        let id = format!("hit-{index}");
        let base = row(id, name, Some(text.clone().into()), 10.0, open, window, cx).h(pt(HIT_HEIGHT));
        let picture = photo(thread_name, *is_group, url, 32.0, cx).ml(pt(8.0));
        let title = line(TextRole::Label, 9.0).left(pt(50.0)).text_color(pal.text_primary);
        let clock = line(TextRole::Caption, 10.0).right(pt(10.0)).text_color(pal.text_muted);
        let found = line(TextRole::Caption, 28.0).left(pt(50.0)).text_color(pal.primary_hover);
        let content = [
            title.child(written(truncate_chars(thread_name, 20).into_owned())),
            clock.child(time.clone()),
            found.child(one_line(&truncate_chars(text, 30))),
        ];
        let base = base.overflow_hidden().hover(|style| style.bg(pal.bg_hover));
        Some(placed(base.child(picture).children(content), shape))
    }
}

/// `text` without line breaks: a row shows one line.
fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}
