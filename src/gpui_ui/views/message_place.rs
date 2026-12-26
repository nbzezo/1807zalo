//! Card of a shared place, and of a message known only by its mark.

use gpui::{
    canvas, div, img, point, size, AnyElement, App, Bounds, ClipboardItem, Div, Hsla, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, PathBuilder, Pixels, Styled, StyledImage, Window,
};

use super::message_media::{Ink, MediaAsk};
use super::rich_text::{opens, GAP};
use super::selected_text::MessageTexts;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::paint;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::pictures::{self, Shown};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{pt, pt_px, see_through, shade, solid, white, Palette};
use crate::location::{format_coords, google_maps_url, LocationData};
use crate::ui_core::location_card::{inline_map_key, inline_map_size, location_words, MarkCard};
use crate::ui_core::lucide;
use crate::ui_core::map_viewer::MapView;
use crate::ui_core::tokens::fixed;
use crate::ui_core::type_scale::{self, TextRole};

const MAP: &str = "map";
const MAP_RADIUS: f32 = 8.0;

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
fn map_layers(shown: &Shown, pal: &Palette) -> Vec<AnyElement> {
    let note = |text: &'static str| div().role_text(TextRole::Caption).whitespace_nowrap().child(text);
    if let Shown::Ready(map) = shown {
        let map = img(map.clone()).absolute().inset_0().size_full().rounded(pt(MAP_RADIUS));
        let hover = div().absolute().inset_0().rounded(pt(MAP_RADIUS));
        let source = note("© OpenStreetMap")
            .absolute()
            .right(pt(4.0))
            .bottom(pt(4.0))
            .px(pt(4.0))
            .py(pt(2.0))
            .rounded(pt(4.0))
            .bg(white().opacity(205.0 / 255.0))
            .text_color(solid(fixed::MAP_ATTRIBUTION_TEXT));
        return vec![
            map.object_fit(ObjectFit::Fill).into_any_element(),
            hover.group_hover(MAP, |style| style.bg(shade(24))).into_any_element(),
            pin((0.0, 0.0)).into_any_element(),
            source.into_any_element(),
        ];
    }
    let text = if matches!(shown, Shown::Missing) {
        "Không tải được bản đồ"
    } else {
        "Đang tải bản đồ…"
    };
    let badge = note(text).px(pt(7.0)).py(pt(3.0)).rounded(pt(10.0)).bg(shade(185)).text_color(white());
    // The middle of the badge is 18 points above the edge.
    let badge =
        div().absolute().left_0().right_0().bottom_0().h(pt(36.0)).flex().items_center().justify_center().child(badge);
    vec![streets(pal.is_dark).into_any_element(), pin((0.0, -8.0)).into_any_element(), badge.into_any_element()]
}

/// Map, name and address of a place, in a bubble whose content is `width` wide.
pub(super) fn location_card(
    place: &LocationData,
    view: MapView,
    width: f32,
    meta: Hsla,
    ink: &Ink,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let pal = ink.pal;
    let [across, down] = inline_map_size(width);
    let shown = pictures::map(place, cx);
    let failed = matches!(shown, Shown::Missing);
    let ground = if pal.is_dark { fixed::MAP_DARK_BG } else { fixed::MAP_LIGHT_BG };
    let open = ink.asks(MediaAsk::Map(Box::new(view)));
    let map = Press::new("map", "Mở bản đồ")
        .radius(MAP_RADIUS)
        .on_click(Some(open.clone()))
        .render(window, cx)
        .group(MAP)
        .w(pt(across))
        .h(pt(down))
        .bg(solid(ground))
        .overflow_hidden()
        .children(map_layers(&shown, pal))
        .child(div().absolute().inset_0().rounded(pt(MAP_RADIUS)).border(pt(1.0)).border_color(pal.border));
    let (title, address) = location_words(place);
    let coords = format_coords(place.lat, place.lon);
    let detail =
        |text: String| div().pt(pt(GAP)).role_text(TextRole::Label).text_color(meta).child(ink.words.written(text));
    let button =
        |id: &'static str, text: &'static str, glyph: &'static str| FormButton::plain(id, text).small().glyph(glyph);
    let google = opens(&google_maps_url(place.lat, place.lon));
    let copied = coords.clone();
    let again = failed.then(|| {
        let key = inline_map_key(place);
        button("map-again", "Thử tải lại", lucide::REFRESH).on_click(move |_, _, cx| pictures::ask_again(&key, cx))
    });
    let buttons = div()
        .flex()
        .flex_wrap()
        .gap_x(pt(6.0))
        .gap_y(pt(8.0))
        .pt(pt(GAP + 5.0))
        .child(button("map-open", "Mở rộng", lucide::SEARCH).on_click(move |event, window, cx| open(event, window, cx)))
        .child(
            button("map-google", "Google Maps", lucide::EXTERNAL_LINK)
                .on_click(move |event, window, cx| google(event, window, cx)),
        )
        .child(
            button("map-copy", "Sao chép", lucide::COPY)
                .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()))),
        )
        .children(again);
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(map)
        .child(titled(lucide::PIN, title.to_owned(), ink.text, ink.words).pt(pt(GAP + 6.0)))
        .children(address.map(|address| detail(address.to_owned())))
        .child(detail(format!("Tọa độ ({coords})")))
        .child(buttons)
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
