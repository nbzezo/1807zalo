//! Card of a shared place, and of a message known only by its mark.

use std::rc::Rc;

use gpui::{
    canvas, div, img, point, size, AnyElement, App, Bounds, ClipboardItem, Div, Hsla, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, PathBuilder, Pixels, Stateful, Styled, StyledImage, Window,
};

use super::message_media::{photo_corners, reach_out, rounded, Bleed, Ink, MediaAsk};
use super::rich_text::{opens, tell_copied, GAP};
use super::selected_text::MessageTexts;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::paint;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::pictures::{self, Shown};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{pt, pt_px, see_through, shade, soft_tint, solid, white, Palette};
use crate::location::{format_coords, google_maps_url, LocationData};
use crate::ui_core::location_card::{inline_map_key, inline_map_size, location_words, MarkCard};
use crate::ui_core::lucide;
use crate::ui_core::map_viewer::MapView;
use crate::ui_core::tokens::fixed;
use crate::ui_core::type_scale::{self, TextRole};

const MAP: &str = "map";
/// Height of the buttons, and size of their icons.
const ROUND: f32 = 32.0;
const GLYPH: f32 = 14.0;

/// Line of text that starts with an icon.
fn titled(glyph: &'static str, text: String, ink: Hsla, words: &MessageTexts) -> Div {
    let size = type_scale::size(TextRole::Body);
    div()
        .flex()
        .items_start()
        .gap(pt(size * 0.3))
        .role_text(TextRole::Body)
        .text_color(ink)
        .child(icon(glyph, size).mt(pt(2.0)))
        .child(words.written(text).min_w_0())
}

/// Red pin whose tip is that many points right of and below the middle of the map.
pub(super) fn pin((right, down): (f32, f32)) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        const HEAD: f32 = 9.5;
        let unit = pt_px(1.0, window);
        let at = |x: f32, y: f32| bounds.center() + point(unit * (x + right), unit * (y + down));
        let disc = |y: f32, radius: f32, color: Hsla, window: &mut Window| {
            let corner = at(-radius, y - radius);
            let side = unit * (2.0 * radius);
            window.paint_quad(gpui::fill(Bounds::new(corner, size(side, side)), color).corner_radii(unit * radius));
        };
        let (red, edge) = (solid(fixed::MAP_PIN), solid(fixed::MAP_PIN_BORDER));
        disc(1.5, 5.5, shade(72), window);
        let corners = [at(-HEAD * 0.78, HEAD * 0.45 - 16.0), at(HEAD * 0.78, HEAD * 0.45 - 16.0), at(0.0, 0.0)];
        let mut path = PathBuilder::fill();
        path.move_to(corners[0]);
        path.line_to(corners[1]);
        path.line_to(corners[2]);
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, red);
        }
        paint::line(&[corners[0], corners[2], corners[1]], unit, edge, window);
        disc(-16.0, HEAD + 0.6, edge, window);
        disc(-16.0, HEAD - 0.6, red, window);
        disc(-16.0, 3.6, white(), window);
    };
    canvas(|_, _, _| (), paint).absolute().inset_0()
}

/// Drawn streets that stand for a map that is not there.
pub(super) fn streets(is_dark: bool) -> impl IntoElement {
    let (minor, major, park) = if is_dark {
        (fixed::MAP_DARK_MINOR_ROAD, fixed::MAP_DARK_MAJOR_ROAD, fixed::MAP_DARK_PARK)
    } else {
        (fixed::MAP_LIGHT_MINOR_ROAD, fixed::MAP_LIGHT_MAJOR_ROAD, fixed::MAP_LIGHT_PARK)
    };
    let (minor, major, park) = (solid(minor), solid(major), see_through(park));
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        const STEP: f32 = 28.0;
        let unit = pt_px(1.0, window);
        let (wide, high) = (bounds.size.width, bounds.size.height);
        let place = Bounds::new(bounds.origin + point(wide * 0.08, high * 0.14), size(wide * 0.24, high * 0.30));
        window.paint_quad(gpui::fill(place, park).corner_radii(unit * 4.0));
        let mut x = bounds.left() + unit * STEP;
        while x < bounds.right() {
            paint::line(&[point(x, bounds.top()), point(x, bounds.bottom())], unit, minor, window);
            x += unit * STEP;
        }
        let mut y = bounds.top() + unit * STEP;
        while y < bounds.bottom() {
            paint::line(&[point(bounds.left(), y), point(bounds.right(), y)], unit, minor, window);
            y += unit * STEP;
        }
        let middle = bounds.center();
        let across = [point(bounds.left(), middle.y + unit * 12.0), point(bounds.right(), middle.y - unit * 16.0)];
        let down = [point(middle.x - unit * 24.0, bounds.top()), point(middle.x + unit * 18.0, bounds.bottom())];
        paint::line(&across, unit * 3.0, major, window);
        paint::line(&down, unit * 2.5, major, window);
    };
    canvas(|_, _, _| (), paint).absolute().inset_0()
}

/// What stands in the box of the map, from the bottom up.
fn map_layers(shown: &Shown, corners: [f32; 4], pal: &Palette) -> Vec<AnyElement> {
    let note = |text: &'static str| div().role_text(TextRole::Caption).whitespace_nowrap().child(text);
    match shown {
        Shown::Ready(map) => {
            let map = rounded(img(map.clone()), corners).absolute().inset_0().size_full();
            let hover = rounded(div(), corners).absolute().inset_0();
            let source = note("© OpenStreetMap")
                .absolute()
                .right(pt(8.0))
                .bottom(pt(6.0))
                .px(pt(6.0))
                .rounded(pt(6.0))
                .bg(white().opacity(0.85))
                .text_color(solid(fixed::MAP_ATTRIBUTION_TEXT));
            let grow = div().absolute().top(pt(10.0)).right(pt(10.0)).size(pt(ROUND)).rounded(pt(ROUND * 0.5));
            let grow = grow.flex().items_center().justify_center().bg(white());
            let grow = grow.text_color(solid(fixed::MAP_ATTRIBUTION_TEXT)).child(icon(lucide::MAXIMIZE_2, GLYPH));
            vec![
                map.object_fit(ObjectFit::Cover).into_any_element(),
                hover.group_hover(MAP, |style| style.bg(shade(24))).into_any_element(),
                pin((0.0, 0.0)).into_any_element(),
                source.into_any_element(),
                grow.into_any_element(),
            ]
        }
        Shown::Missing => vec![streets(pal.is_dark).into_any_element(), pin((0.0, -8.0)).into_any_element()],
        _ => {
            let badge = note("Đang tải bản đồ…").px(pt(7.0)).py(pt(3.0)).rounded(pt(10.0));
            let badge = badge.bg(shade(185)).text_color(white());
            // The middle of the badge is 18 points above the edge.
            let row = div().absolute().left_0().right_0().bottom_0().h(pt(36.0)).flex().items_center();
            vec![
                streets(pal.is_dark).into_any_element(),
                pin((0.0, -8.0)).into_any_element(),
                row.justify_center().child(badge).into_any_element(),
            ]
        }
    }
}

/// Where a card stands in its bubble.
pub(super) struct Placed {
    /// Width of the words.
    pub width: f32,
    /// How far the map goes over the padding of the bubble.
    pub bleed: Bleed,
    /// The time, which shares the row of the buttons.
    pub time: Option<AnyElement>,
}

/// Map, name and address of a place.
pub(super) fn location_card(
    place: &LocationData,
    view: MapView,
    placed: Placed,
    meta: Hsla,
    ink: &Ink,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let pal = ink.pal;
    let Placed { width, bleed, time } = placed;
    let [across, down] = inline_map_size(width + 2.0 * bleed.pad.0);
    let corners = photo_corners(Some(bleed));
    let shown = pictures::map(place, cx);
    let ground = if pal.is_dark { fixed::MAP_DARK_BG } else { fixed::MAP_LIGHT_BG };
    let map = Press::new("map", "Mở bản đồ").radius(corners[0]).on_click(Some(ink.asks(MediaAsk::Map(Box::new(view)))));
    let map = rounded(map.render(window, cx), corners)
        .group(MAP)
        .size_full()
        .bg(solid(ground))
        .overflow_hidden()
        .children(map_layers(&shown, corners, pal));
    let again = matches!(shown, Shown::Missing).then(|| {
        let key = inline_map_key(place);
        let again = FormButton::raised("map-again", "Tải lại bản đồ").letter(lucide::REFRESH).role(TextRole::Label);
        let again = again.height(ROUND).radius(ROUND * 0.5);
        let again = again.on_click(move |_, _, cx| pictures::ask_again(&key, cx));
        let row = div().absolute().left_0().right_0().bottom(pt(14.0)).flex().justify_center();
        // The map below would answer the click as well.
        row.child(div().occlude().child(again))
    });
    let map = reach_out(div(), Some(bleed)).relative().flex_none().w(pt(across)).h(pt(down)).child(map).children(again);
    let coords = format_coords(place.lat, place.lon);
    let (name, rest) = location_words(place);
    let rest = rest.map_or_else(|| coords.clone(), str::to_owned);
    let title = div().pt(pt(GAP + 4.0)).role_text(TextRole::Body).strong().text_color(ink.text);
    let title = title.child(ink.words.written(name.to_owned()));
    let rest = div().pt(pt(1.0)).role_text(TextRole::Label).text_color(meta).child(ink.words.written(rest));
    let chip = |el: Stateful<Div>| {
        let el = el.flex_none().h(pt(ROUND)).justify_center().gap(pt(6.0)).whitespace_nowrap();
        el.role_text(TextRole::Label).strong().bg(soft_tint(pal, pal.primary)).text_color(pal.primary_text)
    };
    let google = Press::new("map-google", "Google Maps").radius(ROUND * 0.5);
    let google = google.on_click(Some(opens(&google_maps_url(place.lat, place.lon)))).render(window, cx);
    let google = chip(google).px(pt(12.0)).child(icon(lucide::EXTERNAL_LINK, GLYPH)).child("Google Maps");
    let copied = window.use_keyed_state("map-copied", cx, |_, _| false);
    let is_copied = *copied.read(cx);
    let copy = Press::new("map-copy", "Sao chép tọa độ").radius(ROUND * 0.5);
    let copy = copy.tooltip(Some(if is_copied { "Đã sao chép" } else { "Sao chép tọa độ" }.into()));
    let copy = copy.on_click(Some(Rc::new(move |_, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(coords.clone()));
        tell_copied(&copied, cx);
    })));
    let copy = chip(copy.render(window, cx)).w(pt(ROUND));
    let copy = copy.child(icon(if is_copied { lucide::CHECK } else { lucide::COPY }, GLYPH));
    let buttons = div().w_full().flex().items_center().gap(pt(8.0)).pt(pt(GAP + 3.0)).pb(pt(3.0));
    let time = time.map(|time| div().flex_1().self_end().flex().justify_end().child(time));
    let buttons = buttons.child(google).child(copy).children(time);
    div().w_full().flex().flex_col().child(map).child(title).child(rest).child(buttons)
}

/// Title of a message known only by its mark, and what follows the mark.
pub(super) fn mark_card(card: &MarkCard, ink: Hsla, meta: Hsla, pal: &Palette, words: &MessageTexts) -> Div {
    let detail = (!card.detail.is_empty()).then(|| {
        div().pt(pt(GAP)).role_text(TextRole::Label).text_color(meta).child(words.written(card.detail.clone()))
    });
    let frame = div().flex().flex_col().px(pt(9.0)).py(pt(6.0)).rounded(pt(8.0));
    let frame = frame.bg(pal.bg_elevated).border(pt(1.0)).border_color(pal.border);
    let frame = frame.child(titled(card.glyph, card.title.to_owned(), ink, words).whitespace_nowrap()).children(detail);
    div().flex().child(frame.min_w_0())
}
