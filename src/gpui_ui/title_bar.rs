//! The window's own title bar.

use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use gpui::accesskit::Action;
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, img, outline, point, px, size, AnyElement, App, BorderStyle, Bounds, ClickEvent, Decorations,
    DispatchPhase, Div, Entity, Hsla, Image, ImageFormat, InteractiveElement, IntoElement, MouseButton, MouseMoveEvent,
    ParentElement, Pixels, Point, RenderOnce, SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
    WindowControlArea,
};

use super::components::paint::line;
use super::components::press::{ClickHandler, Press};
use super::main_window;
use super::text::{icon, TextRoleExt};
use super::theme::{palette, pt, pt_px, shade, soft_stroke, soft_tint, solid, through, view_size, white, Palette};
use crate::app_core::app_icon::APP_ICON_SMALL_PNG;
use crate::text_norm::truncate_chars;
use crate::ui_core::lucide;
use crate::ui_core::title_bar::{
    close_hint, light_hints, lock_hint, maximize_hint, window_controls_on_left, CAPTION_WIDTH, COMPACT_BELOW, HEIGHT,
    MINIMIZE_HINT, THEME_HINT, TOOL_WIDTH,
};
use crate::ui_core::tokens::fixed;
use crate::ui_core::type_scale::{self, TextRole};

const HISTORY: &str = "Xem lịch sử đã lưu";
/// Name of the group of round window buttons.
const LIGHTS: &str = "title-lights";
/// How far the pointer moves with the button down before a click becomes a drag.
const DRAG_START: f32 = 6.0;

static LOGO: LazyLock<Arc<Image>> =
    LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, APP_ICON_SMALL_PNG.to_vec())));

#[derive(IntoElement)]
pub(super) struct TitleBar {
    /// Name of the signed-in account, unless the app is locked.
    pub account: Option<String>,
    /// Whether the close button keeps the app in the tray.
    pub to_tray: bool,
    pub on_theme: ClickHandler,
    /// Whether a passcode is set up, and what the lock button does. `None` hides the button.
    pub lock: Option<(bool, ClickHandler)>,
    pub on_close: ClickHandler,
    /// What the button that shows the stored messages without a login does. `None` hides it.
    pub on_history: Option<ClickHandler>,
    /// Text and hint of the button about a new release, whether it is being downloaded, and what the
    /// button does. `None` hides it.
    pub update: Option<(String, String, bool, ClickHandler)>,
}

impl RenderOnce for TitleBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let edge = div().absolute().inset_0().border_1().border_color(through(&pal, pal.border));
        let theme_glyph = if pal.is_dark { lucide::SUN } else { lucide::MOON };
        let theme = tool("title-theme", THEME_HINT, self.on_theme, window, cx)
            .text_color(pal.text_muted)
            .hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
            .child(icon(theme_glyph, 13.5));
        let lock = self.lock.map(|(ready, on_click)| {
            let (ink, hover) =
                if ready { (pal.primary, pal.primary_hover) } else { (pal.text_muted, pal.text_primary) };
            tool("title-lock", lock_hint(ready), on_click, window, cx)
                .text_color(ink)
                .hover(|style| style.bg(pal.bg_hover).text_color(hover))
                .child(icon(lucide::LOCK, 13.5))
        });
        let history = self.on_history.map(|on_click| {
            Press::new("title-history", HISTORY)
                .radius(5.0)
                .on_click(Some(on_click))
                .render(window, cx)
                .flex_none()
                .mr(pt(8.0))
                .px(pt(10.0))
                .py(pt(4.0))
                .border(pt(1.0))
                .border_color(soft_stroke(&pal, pal.primary))
                .bg(soft_tint(&pal, pal.primary))
                .role_text(TextRole::Label)
                .strong()
                .text_color(pal.primary_hover)
                .child(HISTORY)
        });
        let update = self.update.filter(|_| view_size(window).0 >= COMPACT_BELOW);
        let update = update.map(|(text, hint, busy, on_click)| {
            let size = type_scale::size(TextRole::Label);
            Press::new("title-update", text.clone())
                .tooltip(Some(hint.into()))
                .radius(5.0)
                .on_click(Some(on_click))
                .render(window, cx)
                .flex_none()
                .mr(pt(8.0))
                .px(pt(10.0))
                .py(pt(4.0))
                .gap(pt(size * 0.3))
                .bg(pal.primary)
                .role_text(TextRole::Label)
                .text_color(pal.primary_fg)
                .whitespace_nowrap()
                .child(icon(if busy { lucide::REFRESH } else { lucide::PACKAGE_CHECK }, size))
                .child(text)
        });
        let on_left = draws_buttons(window) && window_controls_on_left();
        let on_right = draws_buttons(window) && !on_left;
        let lights = on_left.then(|| lights(self.to_tray, self.on_close.clone(), window, cx));
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(pt(HEIGHT))
            .bg(through(&pal, pal.bg_app))
            .child(edge)
            .children(lights)
            .child(drag_area(self.account.as_deref(), on_left, &pal, window, cx))
            .children(history)
            .children(update)
            .children(lock)
            .child(theme)
            .when(on_right, |bar| bar.children(window_buttons(self.to_tray, self.on_close, &pal, window, cx)))
    }
}

fn tool(
    id: &'static str,
    hint: &'static str,
    on_click: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    Press::new(id, hint)
        .tooltip(Some(hint.into()))
        .radius(0.0)
        .on_click(Some(on_click))
        .render(window, cx)
        .justify_center()
        .h_full()
        .w(pt(TOOL_WIDTH))
}

/// A window manager that draws its own title bar also draws the window buttons. Those of macOS are
/// hidden.
fn draws_buttons(window: &Window) -> bool {
    cfg!(any(windows, target_os = "macos")) || matches!(window.window_decorations(), Decorations::Client { .. })
}

/// Logo and name; dragging here moves the window and a double click maximizes it. Windows does both
/// itself in an area marked as a caption.
fn drag_area(
    account: Option<&str>,
    after_lights: bool,
    pal: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let compact = view_size(window).0 < COMPACT_BELOW;
    let area = div()
        .id("title-drag")
        .flex()
        .flex_1()
        .items_center()
        .min_w_0()
        .h_full()
        .pl(pt(if after_lights { 17.0 } else { 12.0 }))
        .child(img(LOGO.clone()).flex_none().size(pt(20.0)))
        .child(div().pl(pt(14.0)).flex_none().role_text(TextRole::Body).text_color(pal.text_primary).child("1807zalo"))
        .when(!compact, |area| {
            area.child(
                div()
                    .pl(pt(12.0))
                    .flex_none()
                    .role_text(TextRole::Label)
                    .text_color(pal.text_secondary)
                    .child(concat!("v", env!("CARGO_PKG_VERSION"))),
            )
            .children(account.filter(|name| !name.is_empty()).map(|name| {
                div()
                    .pl(pt(13.0))
                    .min_w_0()
                    .truncate()
                    .role_text(TextRole::Label)
                    .text_color(pal.text_secondary)
                    .child(format!("·  {}", truncate_chars(name, 18)))
            }))
        })
        .window_control_area(WindowControlArea::Drag);
    if cfg!(windows) {
        return area;
    }
    let held = window.use_keyed_state("title-held", cx, |_, _| None::<Point<Pixels>>);
    let pressed = held.clone();
    area.child(move_when_dragged(held)).on_mouse_down(MouseButton::Left, move |event, window, cx| {
        pressed.update(cx, |held, _| *held = (event.click_count == 1).then_some(event.position));
        if event.click_count == 2 {
            main_window::toggle_maximized(window, cx);
        }
    })
}

/// Moves the window once the pointer is dragged away from `held`, where the button went down. It
/// listens on the whole window: a quick drag leaves the bar with its first step.
fn move_when_dragged(held: Entity<Option<Point<Pixels>>>) -> impl IntoElement {
    let follow = canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                let Some(from) = *held.read(cx) else { return };
                let dragging = event.pressed_button == Some(MouseButton::Left);
                if phase != DispatchPhase::Capture || (dragging && !dragged(from, event.position, window)) {
                    return;
                }
                held.update(cx, |held, _| *held = None);
                if dragging {
                    window.start_window_move();
                }
            });
        },
    );
    follow.absolute().size_0()
}

/// Whether the pointer moved further than a click may wobble.
fn dragged(from: Point<Pixels>, to: Point<Pixels>, window: &Window) -> bool {
    (to - from).magnitude() > f64::from(f32::from(pt_px(DRAG_START, window)))
}

fn window_buttons(
    to_tray: bool,
    on_close: ClickHandler,
    pal: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> [AnyElement; 4] {
    let maximized = window.is_maximized();
    let divider =
        div().flex().flex_none().justify_center().w(pt(11.0)).child(div().w(pt(1.0)).h(pt(14.0)).bg(pal.border));
    let minimize = Caption { area: WindowControlArea::Min, hint: MINIMIZE_HINT, maximized };
    let maximize = Caption { area: WindowControlArea::Max, hint: maximize_hint(maximized), maximized };
    let close = Caption { area: WindowControlArea::Close, hint: close_hint(to_tray), maximized };
    [
        divider.into_any_element(),
        minimize.render(Rc::new(|_, window, _| window.minimize_window()), pal, window, cx),
        maximize.render(Rc::new(|_, window, cx| main_window::toggle_maximized(window, cx)), pal, window, cx),
        close.render(on_close, pal, window, cx),
    ]
}

/// The three round buttons of macOS. Their marks appear while the pointer is over any of them. Tab
/// passes them, as it does in other windows there.
fn lights(to_tray: bool, on_close: ClickHandler, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let [close, minimize, zoom] = light_hints(to_tray);
    let on_minimize: ClickHandler = Rc::new(|_, window, _| window.minimize_window());
    let on_zoom: ClickHandler = Rc::new(|_, window, cx| main_window::toggle_maximized(window, cx));
    let buttons = [
        ("title-close", close, fixed::WINDOW_CLOSE_MAC, WindowControlArea::Close, on_close),
        ("title-minimize", minimize, fixed::WINDOW_MINIMIZE_MAC, WindowControlArea::Min, on_minimize),
        ("title-maximize", zoom, fixed::WINDOW_ZOOM_MAC, WindowControlArea::Max, on_zoom),
    ];
    let buttons = buttons.map(|(id, hint, fill, kind, on_click)| {
        let mark = div().absolute().inset_0().invisible().group_hover(LIGHTS, |style| style.visible());
        let light = div()
            .relative()
            .size(pt(12.0))
            .rounded_full()
            .bg(solid(fill))
            .border(pt(0.6))
            .border_color(shade(40))
            .child(mark.child(light_mark(kind)));
        Press::new(id, hint)
            .tooltip(Some(hint.into()))
            .radius(9.0)
            .untabbed()
            .on_click(Some(on_click))
            .render(window, cx)
            .cursor_default()
            .justify_center()
            .size(pt(18.0))
            .child(light)
    });
    div().group(LIGHTS).flex().flex_none().items_center().h_full().ml(pt(11.0)).gap(pt(2.0)).children(buttons)
}

fn light_mark(kind: WindowControlArea) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let unit = pt_px(1.0, window);
        let at = |x: f32, y: f32| bounds.center() + point(unit * x, unit * y);
        let mut stroke = |from, to| line(&[from, to], unit * 1.2, shade(150), window);
        if matches!(kind, WindowControlArea::Close) {
            stroke(at(-2.6, -2.6), at(2.6, 2.6));
            stroke(at(2.6, -2.6), at(-2.6, 2.6));
            return;
        }
        stroke(at(-3.2, 0.0), at(3.2, 0.0));
        if matches!(kind, WindowControlArea::Max) {
            stroke(at(0.0, -3.2), at(0.0, 3.2));
        }
    };
    canvas(|_, _, _| (), paint).size_full()
}

fn close_fill() -> Hsla {
    solid(fixed::WINDOW_CLOSE_HOVER_WIN)
}

struct Caption {
    area: WindowControlArea,
    hint: &'static str,
    maximized: bool,
}

impl Caption {
    /// Windows acts on mouse clicks in these areas by itself. A screen reader's click must not be
    /// taken for one of those.
    fn render(self, run: ClickHandler, pal: &Palette, window: &mut Window, cx: &mut App) -> AnyElement {
        let id = match self.area {
            WindowControlArea::Min => "title-minimize",
            WindowControlArea::Max => "title-maximize",
            _ => "title-close",
        };
        let (fill, ink) = match self.area {
            WindowControlArea::Close => (close_fill(), white()),
            _ => (pal.bg_hover, pal.text_primary),
        };
        let invoke = run.clone();
        let click: ClickHandler = Rc::new(move |event: &ClickEvent, window, cx| {
            let handled_by_windows = cfg!(windows) && matches!(event, ClickEvent::Mouse(_));
            if !handled_by_windows {
                run(event, window, cx);
            }
        });
        let button = Press::new(id, self.hint)
            .tooltip(Some(SharedString::from(self.hint)))
            .radius(0.0)
            .on_click(Some(click))
            .render(window, cx);
        button
            .window_control_area(self.area)
            .on_a11y_action(Action::Click, move |_, window, cx| invoke(&ClickEvent::default(), window, cx))
            .cursor_default()
            .justify_center()
            .h_full()
            .w(pt(CAPTION_WIDTH))
            .text_color(pal.text_secondary)
            .hover(|style| style.bg(fill).text_color(ink))
            .child(glyph(self.area, self.maximized))
            .into_any_element()
    }
}

/// Mark of a window button, in the text color of the button around it.
fn glyph(area: WindowControlArea, maximized: bool) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let color = window.text_style().color;
        let unit = pt_px(1.0, window);
        let at = |x: f32, y: f32| bounds.center() + point(unit * x, unit * y);
        match area {
            WindowControlArea::Min => line(&[at(-5.0, 0.0), at(5.0, 0.0)], unit * 1.4, color, window),
            WindowControlArea::Max if maximized => {
                // The window behind shows only where the one in front does not cover it.
                let behind = [at(-2.7, -2.7), at(-2.7, -5.1), at(5.1, -5.1), at(5.1, 2.7), at(2.7, 2.7)];
                line(&behind, unit * 1.25, color, window);
                square(at(-1.2, 1.2), unit * 7.8, unit * 1.25, color, window);
            }
            WindowControlArea::Max => square(at(0.0, 0.0), unit * 9.5, unit * 1.3, color, window),
            _ => {
                line(&[at(-4.6, -4.6), at(4.6, 4.6)], unit * 1.4, color, window);
                line(&[at(4.6, -4.6), at(-4.6, 4.6)], unit * 1.4, color, window);
            }
        }
    };
    canvas(|_, _, _| (), paint).size_full()
}

/// Outline whose stroke straddles the square's edge.
fn square(center: Point<Pixels>, side: Pixels, width: Pixels, color: Hsla, window: &mut Window) {
    let outer = side + width;
    let bounds = Bounds::centered_at(center, size(outer, outer));
    let frame = outline(bounds, color, BorderStyle::Solid).corner_radii(px(1.0)).border_widths(width);
    window.paint_quad(frame);
}
