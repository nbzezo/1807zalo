//! Avatars and count pills.

use gpui::{div, img, App, Div, Hsla, ParentElement, SharedString, Styled, StyledImage};

use crate::gpui_ui::pictures;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, solid, white};
use crate::ui_core::avatar::{self, GroupPicture};
use crate::ui_core::count_pill::{BADGE_PILL_HEIGHT, BADGE_PILL_PAD_X};
use crate::ui_core::lucide;
use crate::ui_core::tokens::fixed;
use crate::ui_core::type_scale::TextRole;

/// Disc with the initials of a contact or group that has no photo.
pub fn avatar(name: &str, is_group: bool, diameter: f32) -> Div {
    let radius = diameter * 0.5;
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(diameter))
        .rounded(pt(radius))
        .bg(solid(avatar::color(name, is_group)))
        .sized_text(avatar::label_size(radius))
        .text_color(white())
        .child(avatar::label(name, radius))
}

/// Disc with the initials of somebody a note or task is about. `ring` sets it off from what is behind.
pub fn person(name: &str, diameter: f32, ring: Hsla) -> Div {
    let role = if diameter >= 28.0 { TextRole::Label } else { TextRole::Caption };
    let outer = diameter + 1.5;
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(outer))
        .m(pt(-0.75))
        .rounded(pt(outer * 0.5))
        .border(pt(1.5))
        .border_color(ring)
        .bg(solid(avatar::color(name, false)))
        .role_text(role)
        .strong()
        .text_color(white())
        .child(avatar::initials(name))
}

/// Photo of a contact, or both initials however small it is. `ring` sets it off from what is behind.
pub fn face(name: &str, url: Option<&str>, diameter: f32, ring: Hsla, cx: &mut App) -> Div {
    let inside = match avatar::photo_url(url).and_then(|url| pictures::avatar(url, cx)) {
        Some(picture) => round_picture(picture, diameter),
        None => {
            let disc = div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(pt(diameter));
            let disc = disc
                .rounded(pt(diameter * 0.5))
                .bg(solid(avatar::color(name, false)));
            disc.sized_text(diameter * 0.42)
                .strong()
                .text_color(white())
                .child(avatar::initials(name))
        }
    };
    div()
        .flex_none()
        .p(pt(1.0))
        .rounded(pt(diameter * 0.5 + 1.0))
        .bg(ring)
        .child(inside)
}

/// Photo of a contact or group, or the initials until it is loaded. A group without a photo shows
/// those of its members.
pub fn photo(name: &str, is_group: bool, url: Option<&str>, diameter: f32, cx: &mut App) -> Div {
    let Some(group) = GroupPicture::parse(url).filter(|_| is_group) else {
        return match avatar::photo_url(url).and_then(|url| pictures::avatar(url, cx)) {
            Some(picture) => round_picture(picture, diameter),
            None => avatar(name, is_group, diameter),
        };
    };
    let middle = diameter * 0.5;
    let layout = group.layout(middle);
    let part = layout.radius;
    let place = |inner: Div, (x, y): (f32, f32)| {
        let outer = part + 1.2;
        div()
            .absolute()
            .left(pt(middle + x - outer))
            .top(pt(middle + y - outer))
            .p(pt(1.2))
            .rounded(pt(outer))
            .bg(solid(fixed::GROUP_PICTURE))
            .child(inner)
    };
    let more = layout.more.map(|(text, at)| {
        let count = div()
            .flex()
            .items_center()
            .justify_center()
            .size(pt(part * 2.0))
            .rounded(pt(part))
            .bg(solid(fixed::GROUP_MORE))
            .sized_text((part * 0.76).max(8.0))
            .text_color(solid(fixed::GROUP_MORE_TEXT))
            .child(text);
        place(count, at)
    });
    let members: Vec<_> = layout
        .members
        .into_iter()
        .filter_map(|(index, at)| Some((group.members.get(index)?, at)))
        .map(|((name, url), at)| place(photo(name, false, Some(url), part * 2.0, cx), at))
        .collect();
    div()
        .relative()
        .flex_none()
        .size(pt(diameter))
        .rounded(pt(middle))
        .bg(solid(fixed::GROUP_PICTURE))
        .child(edge(middle, 24.0 / 255.0))
        .children(more)
        .children(members)
}

fn round_picture(picture: std::sync::Arc<gpui::RenderImage>, diameter: f32) -> Div {
    let radius = diameter * 0.5;
    div()
        .relative()
        .flex_none()
        .size(pt(diameter))
        .child(img(picture).size_full().rounded(pt(radius)).object_fit(gpui::ObjectFit::Cover))
        .child(edge(radius, 34.0 / 255.0))
}

/// Faint outline that sets a dark picture off from a dark background.
fn edge(radius: f32, alpha: f32) -> Div {
    let out = pt(-0.5);
    let line = div().absolute().left(out).right(out).top(out).bottom(out);
    line.rounded(pt(radius + 0.5)).border(pt(1.0)).border_color(white().opacity(alpha))
}

/// Unread count ("9+", "99+"), as wide as its label needs.
pub fn count_pill(label: impl Into<SharedString>, cx: &App) -> Div {
    let pal = palette(cx);
    pill(label, pal.primary, pal.primary_fg)
}

/// [`count_pill`] in other colors.
pub fn pill(label: impl Into<SharedString>, fill: Hsla, text: Hsla) -> Div {
    pill_with(fill, text).child(label.into())
}

fn pill_with(fill: Hsla, text: Hsla) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(pt(BADGE_PILL_HEIGHT))
        .min_w(pt(BADGE_PILL_HEIGHT))
        .px(pt(BADGE_PILL_PAD_X))
        .rounded(pt(BADGE_PILL_HEIGHT * 0.5))
        .role_text(TextRole::Caption)
        .bg(fill)
        .text_color(text)
}

/// [`pill`] centered on a point of the parent, `from_right` and `from_top` points from its corner,
/// with a ring in the color of the surface around the parent.
pub fn corner_pill(label: impl Into<SharedString>, from_right: f32, from_top: f32, fill: Hsla, ring: Hsla) -> Div {
    const RING: f32 = 1.5;
    const REACH: f32 = 30.0;
    let height = BADGE_PILL_HEIGHT + 2.0 * RING;
    div()
        .absolute()
        .right(pt(from_right - REACH))
        .top(pt(from_top - height * 0.5))
        .w(pt(2.0 * REACH))
        .flex()
        .justify_center()
        .child(div().p(pt(RING)).rounded(pt(height * 0.5)).bg(ring).child(pill(label, fill, white())))
}

/// Number of new reactions, led by a heart.
pub fn heart_pill(label: impl Into<SharedString>) -> Div {
    let heart = div().flex_none().w(pt(10.0)).child(icon(lucide::HEART, 9.0).ml(pt(-0.5)));
    pill_with(solid(fixed::REACTION_PINK), white()).child(heart).child(label.into())
}

/// Disc centered `x` and `y` points from the top left corner of the parent.
pub fn dot_at(x: f32, y: f32, radius: f32, color: Hsla) -> Div {
    let place = div().absolute().left(pt(x - radius)).top(pt(y - radius));
    place.flex().items_center().justify_center().size(pt(2.0 * radius)).rounded(pt(radius)).bg(color)
}
