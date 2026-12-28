//! Palette, sizes and shadows of the window.
//!
//! Sizes are written in points at the default zoom. [`pt`] turns them into rems, so the user's
//! text-size setting scales the whole interface.

use gpui::{
    canvas, div, fill, point, px, rems, App, Bounds, BoxShadow, Canvas, Div, Global, Hsla, InteractiveElement,
    ParentElement, Pixels, Rems, Styled, Window,
};
use gpui_component::{window_paddings, Theme, ThemeMode};

use crate::ui_core::palette::{PaletteColor, ThemePalette};
use crate::ui_core::tokens::{fixed, Rgb, Rgba, DEPTH_DARK, DEPTH_LIGHT};
use crate::ui_core::workspace_layout::SHEET_RADIUS;

/// The neutral palette of [`crate::ui_core::palette`] in GPUI colors.
pub type Palette = ThemePalette<Hsla>;

impl PaletteColor for Hsla {
    fn from_rgba(color: Rgba) -> Self {
        let [r, g, b, a] = color.map(|v| f32::from(v) / 255.0);
        gpui::Rgba { r, g, b, a }.into()
    }
}

/// Points per rem at the default zoom.
const REM: f32 = 16.0;

struct ActivePalette(Palette);

impl Global for ActivePalette {}

/// Length of `points` at the current zoom.
pub fn pt(points: f32) -> Rems {
    rems(points / REM)
}

/// [`pt`] for the few GPUI fields that only take pixels.
pub fn pt_px(points: f32, window: &Window) -> Pixels {
    window.rem_size() * (points / REM)
}

/// The color `share` of the way from `from` to `to`.
pub(super) fn mix(from: Hsla, to: Hsla, share: f32) -> Hsla {
    let (from, to, share) = (from.to_rgb(), to.to_rgb(), share.clamp(0.0, 1.0));
    let part = |from: f32, to: f32| from + (to - from) * share;
    let (r, g) = (part(from.r, to.r), part(from.g, to.g));
    gpui::Rgba { r, g, b: part(from.b, to.b), a: part(from.a, to.a) }.into()
}

/// The palette in use.
pub fn palette(cx: &App) -> Palette {
    match cx.try_global::<ActivePalette>() {
        Some(active) => active.0,
        None => Palette::built_in(true),
    }
}

/// Use `pal` from the next frame on, in our components and in the library's.
pub fn apply(pal: Palette, cx: &mut App) {
    cx.set_global(ActivePalette(pal));
    let mode = if pal.is_dark { ThemeMode::Dark } else { ThemeMode::Light };
    let family = Theme::global(cx).font_family.clone();
    Theme::change(mode, None, cx);
    let theme = Theme::global_mut(cx);
    theme.font_family = family;
    theme.background = pal.bg_app;
    theme.foreground = pal.text_primary;
    theme.muted_foreground = pal.text_primary.opacity(0.6);
    theme.border = pal.border;
    theme.input = pal.border;
    theme.ring = pal.primary;
    theme.selection = pal.bg_selected;
    theme.caret = caret(&pal);
    theme.popover = pal.bg_elevated;
    theme.popover_foreground = pal.text_primary;
    cx.refresh_windows();
}

/// Scale the whole interface; `1.0` is the default size.
pub fn set_zoom(zoom: f32, cx: &mut App) {
    Theme::global_mut(cx).font_size = px(REM * zoom);
    cx.refresh_windows();
}

/// The scale in use.
pub(super) fn zoom(cx: &App) -> f32 {
    Theme::global(cx).font_size.as_f32() / REM
}

/// Text cursor.
fn caret(pal: &Palette) -> Hsla {
    Hsla::from_rgba(if pal.is_dark { [192, 222, 255, 255] } else { [0, 83, 125, 255] })
}

/// Shade over the page behind a dialog of the main screen.
pub(super) fn dim(pal: &Palette) -> Hsla {
    Hsla::from_rgba([0, 0, 0, if pal.is_dark { 170 } else { 110 }])
}

/// Opaque color of a fixed token.
pub(super) fn solid([r, g, b]: Rgb) -> Hsla {
    Hsla::from_rgba([r, g, b, u8::MAX])
}

/// Color of a fixed token that may let the background through.
pub(super) fn see_through(color: Rgba) -> Hsla {
    Hsla::from_rgba(color)
}

pub(super) fn white() -> Hsla {
    Hsla::from_rgba([255; 4])
}

/// Black that lets the background through.
pub(super) fn shade(alpha: u8) -> Hsla {
    Hsla::from_rgba([0, 0, 0, alpha])
}

pub(super) fn transparent() -> Hsla {
    Hsla::from_rgba([0; 4])
}

/// `color` of a column, header or line that the depth style leaves out: its backdrop or sheet shows
/// there instead.
pub(super) fn through(pal: &Palette, color: Hsla) -> Hsla {
    if pal.is_deep {
        transparent()
    } else {
        color
    }
}

/// Three colors behind the whole window in the depth style, from the top left to the bottom right.
/// `None` in the other style, and when the user's own `bg_app` replaces them. Nothing has to be
/// painted below it.
///
/// Low rows of solid rectangles, each as long as its color stays the same, so neighbors differ by
/// the smallest step a screen shows. GPUI skips what is hidden behind solid rectangles; a gradient
/// or a picture this large is blended for each pixel, which is slow without a graphics card.
pub(super) fn backdrop(pal: &Palette) -> Option<Canvas<()>> {
    let (stops, stand_in) = if pal.is_dark {
        (fixed::DEPTH_DARK_BACKDROP, DEPTH_DARK.bg_app)
    } else {
        (fixed::DEPTH_LIGHT_BACKDROP, DEPTH_LIGHT.bg_app)
    };
    if !pal.is_deep || pal.bg_app != solid(stand_in) {
        return None;
    }
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let size = bounds.size;
        for row in 0..(size.height / BACKDROP_ROW).ceil() as usize {
            let top = BACKDROP_ROW * row as f32;
            let down = ((top + BACKDROP_ROW / 2.0) / size.height).min(1.0);
            let color_at = |left: Pixels| backdrop_color(stops, down + (left / size.width).min(1.0));
            let (mut from, mut color) = (px(0.0), color_at(px(0.0)));
            let mut paint_to = |right: Pixels, color: Rgb, from: Pixels| {
                let corners = (point(from, top), point(right, top + BACKDROP_ROW));
                let run = Bounds::from_corners(bounds.origin + corners.0, bounds.origin + corners.1);
                window.paint_quad(fill(run, solid(color)));
            };
            for step in 1..(size.width / BACKDROP_STEP).ceil() as usize {
                let left = BACKDROP_STEP * step as f32;
                let next = color_at(left);
                if next != color {
                    paint_to(left, color, from);
                    (from, color) = (left, next);
                }
            }
            paint_to(size.width, color, from);
        }
    };
    Some(canvas(|_, _, _| (), paint).absolute().inset_0())
}

/// Height of the rows of [`backdrop`], and how finely the ends of its rectangles are placed.
const BACKDROP_ROW: Pixels = px(24.0);
const BACKDROP_STEP: Pixels = px(8.0);

/// Color at `along`: 0 is the first of `stops`, 1 the second and 2 the third.
fn backdrop_color(stops: [Rgb; 3], along: f32) -> Rgb {
    let (from, to, part) = if along < 1.0 { (stops[0], stops[1], along) } else { (stops[1], stops[2], along - 1.0) };
    [0, 1, 2].map(|i| (f32::from(from[i]) * (1.0 - part) + f32::from(to[i]) * part).round() as u8)
}

/// The contents of a page beside its navigation and lists. The depth style puts them on a
/// sheet that lets the backdrop through, so both sides look like one page, `gap` away from the edges of the window; the other style changes nothing.
///
/// GPUI does not clip to rounded corners: what fills a corner of the sheet has to be rounded itself
/// or let the sheet show [`through`].
pub(super) fn sheet(contents: Div, gap: f32, pal: &Palette) -> Div {
    if !pal.is_deep {
        return contents;
    }
    let contents = contents.bg(pal.bg_chat_canvas.opacity(sheet_part(pal)));
    if gap <= 0.0 {
        return contents;
    }
    let line = white().opacity(if pal.is_dark { 0.08 } else { 0.9 });
    let edge = div().absolute().inset_0().rounded(pt(SHEET_RADIUS)).border(pt(1.0)).border_color(line);
    let contents = contents.relative().rounded(pt(SHEET_RADIUS)).child(edge);
    let contents = contents.debug_selector(|| "sheet".to_owned());
    div().flex().flex_1().min_w_0().h_full().pr(pt(gap)).pb(pt(gap)).child(contents)
}

/// How much of `bg_chat_canvas` the sheet has.
fn sheet_part(pal: &Palette) -> f32 {
    if pal.is_dark {
        0.45
    } else {
        0.55
    }
}

/// Color of the sheet about where the backdrop has `bg_app`, for what must not let through.
pub(super) fn sheet_color(pal: &Palette) -> Hsla {
    pal.bg_app.blend(pal.bg_chat_canvas.opacity(sheet_part(pal)))
}

/// Fill of a solid button under the pointer: a touch lighter in dark mode, darker in light mode,
/// so white text keeps its contrast.
pub(super) fn hovered_fill(pal: &Palette, fill: Hsla) -> Hsla {
    fill.blend(Hsla::from_rgba(if pal.is_dark { [255, 255, 255, 22] } else { [0, 0, 0, 26] }))
}

/// Background tint of a destructive row or a status badge.
pub(super) fn soft_tint(pal: &Palette, accent: Hsla) -> Hsla {
    accent.opacity(if pal.is_dark { 0.14 } else { 0.08 })
}

/// Outline of a tinted chip.
pub(super) fn soft_stroke(pal: &Palette, accent: Hsla) -> Hsla {
    accent.opacity(if pal.is_dark { 0.42 } else { 0.30 })
}

/// Width and height of the window in points, without the shadow it draws around itself on Linux.
pub(super) fn view_size(window: &Window) -> (f32, f32) {
    let (area, edges) = (window.viewport_size(), window_paddings(window));
    let unit = pt_px(1.0, window);
    ((area.width - edges.left - edges.right) / unit, (area.height - edges.top - edges.bottom) / unit)
}

/// Edges of that part in points, from the corner of the window: left, top, right, bottom.
pub(super) fn view_edges(window: &Window) -> (f32, f32, f32, f32) {
    let ((width, height), edges) = (view_size(window), window_paddings(window));
    let unit = pt_px(1.0, window);
    let (left, top) = (edges.left / unit, edges.top / unit);
    (left, top, left + width, top + height)
}

/// A shadow. `blur` is the full width of the soft edge; GPUI takes the standard
/// deviation of the blur instead.
fn shadow(alpha: u8, drop: f32, blur: f32, window: &Window) -> BoxShadow {
    colored_shadow(Hsla::from_rgba([0, 0, 0, alpha]), drop, blur, window)
}

fn colored_shadow(color: Hsla, drop: f32, blur: f32, window: &Window) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.0), pt_px(drop, window)),
        blur_radius: pt_px(blur * 0.25, window),
        spread_radius: px(0.0),
        inset: false,
    }
}

/// Shadows of the depth style: 1 for a chosen segment, 2 for the message box and menus, 3 for the large windows over the page.
pub(super) fn elevation(level: u8, pal: &Palette, window: &Window) -> Vec<BoxShadow> {
    let pick = |dark: (u8, f32, f32), light: (u8, f32, f32)| {
        let (alpha, drop, blur) = if pal.is_dark { dark } else { light };
        shadow(alpha, drop, blur * 2.0, window)
    };
    let contact = pick((102, 1.0, 2.0), (26, 1.0, 2.0));
    match level {
        1 => vec![contact],
        2 => vec![contact, pick((97, 10.0, 28.0), (26, 8.0, 24.0))],
        _ => vec![pick((158, 2.0, 8.0), (77, 2.0, 6.0)), pick((158, 32.0, 80.0), (77, 28.0, 70.0))],
    }
}

/// Elevation of menus, popovers, tooltips and dialogs.
pub(super) fn popup_shadow(pal: &Palette, window: &Window) -> Vec<BoxShadow> {
    if pal.is_deep {
        return elevation(2, pal, window);
    }
    vec![shadow(if pal.is_dark { 130 } else { 32 }, 6.0, 18.0, window)]
}

/// Elevation of the menu of a message.
pub(super) fn message_menu_shadow(pal: &Palette, window: &Window) -> Vec<BoxShadow> {
    if pal.is_deep {
        return elevation(2, pal, window);
    }
    vec![shadow(if pal.is_dark { 130 } else { 45 }, 4.0, 16.0, window)]
}

/// Elevation of the bar of quick actions beside a message, and of the reactions it opens.
pub(super) fn hover_bar_shadow(pal: &Palette, window: &Window) -> Vec<BoxShadow> {
    vec![shadow(if pal.is_dark { 100 } else { 28 }, 2.0, 8.0, window)]
}

pub(super) fn reaction_picker_shadow(pal: &Palette, window: &Window) -> Vec<BoxShadow> {
    vec![shadow(if pal.is_dark { 110 } else { 36 }, 3.0, 12.0, window)]
}

/// Elevation of the names over the message box, whose light falls from below.
pub(super) fn mention_shadow(pal: &Palette, window: &Window) -> Vec<BoxShadow> {
    vec![shadow(if pal.is_dark { 120 } else { 35 }, -4.0, 16.0, window)]
}

/// The same for the card of a link there.
pub(super) fn link_card_shadow(pal: &Palette, window: &Window) -> Vec<BoxShadow> {
    vec![shadow(if pal.is_dark { 85 } else { 24 }, -3.0, 12.0, window)]
}

/// The same for the sticker panel and the suggested stickers.
pub(super) fn sticker_shadow(pal: &Palette, window: &Window) -> Vec<BoxShadow> {
    vec![shadow(if pal.is_dark { 100 } else { 32 }, 4.0, 14.0, window)]
}

/// Elevation of floating windows: the light falls from the upper left.
pub(super) fn window_shadow(pal: &Palette, window: &Window) -> Vec<BoxShadow> {
    if pal.is_deep {
        return elevation(3, pal, window);
    }
    let mut shadow = shadow(if pal.is_dark { 96 } else { 25 }, 20.0, 15.0, window);
    shadow.offset.x = pt_px(10.0, window);
    vec![shadow]
}

/// Elevation of the panel that slides over the chat from the right.
pub(super) fn drawer_shadow(window: &Window) -> Vec<BoxShadow> {
    let mut shadow = shadow(64, 2.0, 14.0, window);
    shadow.offset.x = pt_px(-4.0, window);
    vec![shadow]
}

/// Elevation of the settings window, the same in both modes.
pub(super) fn settings_shadow(pal: &Palette, window: &Window) -> Vec<BoxShadow> {
    if pal.is_deep {
        return elevation(3, pal, window);
    }
    let mut shadow = shadow(160, 14.0, 40.0, window);
    shadow.spread_radius = pt_px(6.0, window);
    vec![shadow]
}

/// Elevation of the dialog that shares a message.
pub(super) fn share_shadow(pal: &Palette, window: &Window) -> Vec<BoxShadow> {
    if pal.is_deep {
        return elevation(3, pal, window);
    }
    let mut shadow = shadow(if pal.is_dark { 160 } else { 45 }, 14.0, 36.0, window);
    shadow.spread_radius = pt_px(4.0, window);
    vec![shadow]
}

/// Veil behind that dialog.
pub(super) fn share_scrim(pal: &Palette) -> Hsla {
    Hsla::from_rgba([0, 0, 0, if pal.is_dark { 170 } else { 115 }])
}

/// Elevation of the sheet of a person.
pub(super) fn sheet_shadow(pal: &Palette, window: &Window) -> Vec<BoxShadow> {
    if pal.is_deep {
        return elevation(3, pal, window);
    }
    let mut shadow = shadow(if pal.is_dark { 150 } else { 42 }, 12.0, 32.0, window);
    shadow.spread_radius = pt_px(2.0, window);
    vec![shadow]
}

/// Veil behind that sheet, the same in both modes.
pub(super) fn sheet_scrim() -> Hsla {
    Hsla::from_rgba([0, 0, 0, 125])
}

/// Veil behind the dialog of scheduled messages.
pub(super) fn schedule_scrim(pal: &Palette) -> Hsla {
    Hsla::from_rgba([0, 0, 0, if pal.is_dark { 155 } else { 95 }])
}

/// Elevation of a round button over the messages.
pub(super) fn raised_shadow(pal: &Palette, window: &Window) -> Vec<BoxShadow> {
    vec![shadow(if pal.is_dark { 80 } else { 35 }, 2.0, 8.0, window)]
}

pub(super) fn toast_shadow(pal: &Palette, window: &Window) -> Vec<BoxShadow> {
    vec![shadow(if pal.is_dark { 90 } else { 28 }, 3.0, 10.0, window)]
}

/// Soft elevation under a chat bubble; outgoing bubbles cast an accent-tinted one in light mode.
pub(super) fn bubble_shadow(pal: &Palette, outgoing: bool, window: &Window) -> Vec<BoxShadow> {
    vec![match (pal.is_dark, outgoing) {
        (true, _) => shadow(90, 1.0, 4.0, window),
        (false, true) => colored_shadow(pal.bubble_out_bg.opacity(0.22), 1.0, 6.0, window),
        (false, false) => shadow(20, 1.0, 6.0, window),
    }]
}
