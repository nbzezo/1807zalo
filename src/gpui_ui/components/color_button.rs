//! Button showing a color, which opens a picker for it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, fill, linear_color_stop, linear_gradient, point, size, App, AppContext, Bounds, Context,
    DragMoveEvent, ElementId, Empty, Entity, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Point, Render, RenderOnce, Rgba, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::popover::Popover;
use gpui_component::Selectable;

use super::popup::surface;
use super::press::Press;
use crate::gpui_ui::theme::{palette, pt, pt_px, solid, white};
use crate::ui_core::tokens::Rgb;

/// A color as hue, saturation and value, each from 0 to 1: a dark or gray one keeps its hue while
/// the picker is open.
type Hsv = [f32; 3];
type ChangeHandler = Rc<dyn Fn(Rgb, &mut Window, &mut App)>;

/// Told the place of the pointer in an area.
type PickHandler = Rc<dyn Fn(f32, f32, &mut Window, &mut App)>;

const BUTTON: (f32, f32) = (40.0, 30.0);
const SIDE: f32 = 220.0;
const STRIP: f32 = 18.0;
const PAD: f32 = 6.0;
/// Columns the shades are painted in.
const COLUMNS: usize = 44;
const HUES: usize = 6;

fn to_hsv([r, g, b]: [f32; 3]) -> Hsv {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let span = max - min;
    let hue = if span <= f32::EPSILON {
        0.0
    } else if max == r {
        ((g - b) / span).rem_euclid(6.0)
    } else if max == g {
        (b - r) / span + 2.0
    } else {
        (r - g) / span + 4.0
    };
    [hue / 6.0, if max <= 0.0 { 0.0 } else { span / max }, max]
}

fn from_hsv([hue, saturation, value]: Hsv) -> Rgb {
    let part = |shift: f32| {
        let at = (shift + hue * 6.0).rem_euclid(6.0);
        let light = value - value * saturation * at.min(4.0 - at).clamp(0.0, 1.0);
        (light * 255.0).round() as u8
    };
    [part(5.0), part(3.0), part(1.0)]
}

fn ink(color: Hsv) -> Hsla {
    solid(from_hsv(color))
}

/// Which part of a picker is being dragged.
#[derive(Clone, PartialEq)]
struct Grip(ElementId, bool);

impl Render for Grip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[derive(IntoElement)]
pub struct ColorButton {
    id: ElementId,
    name: SharedString,
    color: Hsla,
    on_change: ChangeHandler,
}

impl ColorButton {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        color: Hsla,
        on_change: impl Fn(Rgb, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), name: name.into(), color, on_change: Rc::new(on_change) }
    }
}

#[derive(IntoElement)]
struct Swatch {
    id: ElementId,
    name: SharedString,
    color: Hsla,
    open: bool,
}

impl Selectable for Swatch {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for Swatch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let button = Press::new(self.id, self.name).radius(8.0).render(window, cx);
        button
            .w(pt(BUTTON.0))
            .h(pt(BUTTON.1))
            .bg(self.color)
            .border(pt(1.0))
            .border_color(if self.open { pal.primary } else { pal.border })
            .hover(|style| style.border_color(pal.primary))
    }
}

/// Area of the picker that `on_pick` follows the pointer in, with the place in it from 0 to 1.
fn pad(
    grip: Grip,
    height: f32,
    on_pick: PickHandler,
    paint: impl Fn(Bounds<Pixels>, &mut Window) + 'static,
) -> impl IntoElement {
    let place = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let part = |at: Point<Pixels>, area: Bounds<Pixels>| {
        let along = |distance: Pixels, length: Pixels| (distance / length.max(gpui::px(1.0))).clamp(0.0, 1.0);
        (along(at.x - area.left(), area.size.width), along(at.y - area.top(), area.size.height))
    };
    let (measured, pressed) = (place.clone(), on_pick.clone());
    let picture = canvas(move |bounds, _, _| measured.set(bounds), move |bounds, (), window, _| paint(bounds, window));
    div()
        .id((grip.0.clone(), if grip.1 { "hue" } else { "shade" }))
        .w(pt(SIDE))
        .h(pt(height))
        .cursor_pointer()
        .child(picture.size_full())
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx| {
            let (x, y) = part(event.position, place.get());
            pressed(x, y, window, cx);
        })
        .on_drag(grip.clone(), |grip, _, _, cx| cx.new(|_| grip.clone()))
        .on_drag_move(move |event: &DragMoveEvent<Grip>, window, cx| {
            if *event.drag(cx) == grip {
                let (x, y) = part(event.event.position, event.bounds);
                on_pick(x, y, window, cx);
            }
        })
}

/// Ring around the chosen place.
fn mark(at: Point<Pixels>, color: Hsla, window: &mut Window) {
    let (outer, inner) = (pt_px(5.0, window), pt_px(3.5, window));
    for (radius, color) in [(outer, white()), (inner, color)] {
        let area = Bounds::new(at - point(radius, radius), size(radius * 2.0, radius * 2.0));
        window.paint_quad(fill(area, color).corner_radii(radius));
    }
}

fn hues(chosen: Hsv) -> impl Fn(Bounds<Pixels>, &mut Window) {
    move |area, window| {
        let step = area.size.width / HUES as f32;
        for part in 0..HUES {
            let hue = |part: usize| ink([part as f32 / HUES as f32, 1.0, 1.0]);
            let origin = point(area.left() + step * part as f32, area.top());
            let across =
                linear_gradient(90.0, linear_color_stop(hue(part), 0.0), linear_color_stop(hue(part + 1), 1.0));
            window.paint_quad(fill(Bounds::new(origin, size(step, area.size.height)), across));
        }
        let at = point(area.left() + area.size.width * chosen[0], area.center().y);
        mark(at, ink([chosen[0], 1.0, 1.0]), window);
    }
}

fn shades(chosen: Hsv) -> impl Fn(Bounds<Pixels>, &mut Window) {
    move |area, window| {
        let step = area.size.width / COLUMNS as f32;
        for column in 0..COLUMNS {
            let top = ink([chosen[0], (column as f32 + 0.5) / COLUMNS as f32, 1.0]);
            let origin = point(area.left() + step * column as f32, area.top());
            let down = linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(ink([0.0; 3]), 1.0));
            window.paint_quad(fill(Bounds::new(origin, size(step, area.size.height)), down));
        }
        let [_, saturation, value] = chosen;
        let at = area.origin + point(area.size.width * saturation, area.size.height * (1.0 - value));
        mark(at, ink(chosen), window);
    }
}

impl RenderOnce for ColorButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, name, color, on_change } = self;
        let Rgba { r, g, b, .. } = color.to_rgb();
        let chosen: Entity<Hsv> = window.use_keyed_state((id.clone(), "color"), cx, |_, _| to_hsv([r, g, b]));
        let kept = from_hsv(*chosen.read(cx)).map(|part| f32::from(part) / 255.0);
        if kept.into_iter().zip([r, g, b]).any(|(kept, shown)| (kept - shown).abs() > 1.5 / 255.0) {
            chosen.update(cx, |chosen, _| *chosen = to_hsv([r, g, b]));
        }
        let trigger = Swatch { id: (id.clone(), "swatch").into(), name, color, open: false };
        let popover = Popover::new(id.clone()).appearance(false).trigger(trigger);
        popover.content(move |_, window, cx| {
            let now = *chosen.read(cx);
            let set = |change: fn(&mut Hsv, f32, f32)| -> PickHandler {
                let (chosen, on_change) = (chosen.clone(), on_change.clone());
                Rc::new(move |x, y, window, cx| {
                    let color = chosen.update(cx, |color, cx| {
                        change(color, x, y);
                        cx.notify();
                        from_hsv(*color)
                    });
                    on_change(color, window, cx);
                })
            };
            let hue = set(|color, x, _| color[0] = x.min(0.9999));
            let shade = set(|color, x, y| [color[1], color[2]] = [x, 1.0 - y]);
            surface(PAD, window, cx)
                .occlude()
                .gap(pt(6.0))
                .child(div().h(pt(STRIP)).w(pt(SIDE)).rounded(pt(4.0)).bg(ink(now)))
                .child(pad(Grip(id.clone(), true), STRIP, hue, hues(now)))
                .child(pad(Grip(id.clone(), false), SIDE, shade, shades(now)))
        })
    }
}
