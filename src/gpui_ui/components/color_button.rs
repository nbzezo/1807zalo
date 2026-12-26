//! Button showing a color, which opens a picker for it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    canvas, div, fill, linear_color_stop, linear_gradient, point, size, Anchor, App, AppContext, Bounds, ClipboardItem,
    Context, DragMoveEvent, ElementId, Empty, Entity, Hsla, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, Pixels, Point, Render, RenderOnce, Rgba, SharedString, StatefulInteractiveElement,
    Styled, Window,
};
use gpui_component::popover::Popover;
use gpui_component::Selectable;

use super::popup::{measure, place_of, popup_anchor, surface, Place};
use super::press::Press;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px, solid, white};
use crate::ui_core::lucide;
use crate::ui_core::tokens::Rgb;
use crate::ui_core::type_scale::TextRole;

/// A color as hue, saturation and value, each from 0 to 1: a dark or gray one keeps its hue while
/// the picker is open.
type Hsv = [f32; 3];
type ChangeHandler = Rc<dyn Fn(Rgb, &mut Window, &mut App)>;

/// Told the place of the pointer in an area.
type PickHandler = Rc<dyn Fn(f32, f32, &mut Window, &mut App)>;

type NumberHandler = Rc<dyn Fn(u8, &mut Window, &mut App)>;

const BUTTON: (f32, f32) = (38.0, 28.0);
const SIDE: f32 = 275.0;
const STRIP: f32 = 20.0;
const PAD: f32 = 6.0;
/// Row of the numbers.
const NUMBERS: f32 = 24.0;
const GAP: f32 = 6.0;
/// Steps of a number for each point the pointer is dragged.
const DRAG_SPEED: f32 = 0.5;
const COPY: &str = "Chép mã màu";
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

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Hue,
    Shade,
    /// Red, green or blue as a number.
    Number(usize),
}

/// Which part of a picker is being dragged.
#[derive(Clone, PartialEq)]
struct Grip(ElementId, Part);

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
    height: f32,
    on_change: ChangeHandler,
}

impl ColorButton {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        color: Hsla,
        on_change: impl Fn(Rgb, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), name: name.into(), color, height: BUTTON.1, on_change: Rc::new(on_change) }
    }

    /// Low enough for a line of small controls.
    pub fn small(mut self) -> Self {
        self.height = 18.0;
        self
    }
}

#[derive(IntoElement)]
struct Swatch {
    id: ElementId,
    name: SharedString,
    color: Hsla,
    height: f32,
    open: bool,
    place: Place,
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
            .h(pt(self.height))
            .m(pt(1.0))
            .bg(self.color)
            .border(pt(1.0))
            .border_color(if self.open { pal.primary } else { pal.border })
            .hover(|style| style.border_color(pal.primary))
            .child(measure(self.place))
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
        .id((grip.0.clone(), if grip.1 == Part::Hue { "hue" } else { "shade" }))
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

/// One of the three numbers of a color, changed by dragging it or with the arrow keys.
fn number(
    grip: Grip,
    name: &'static str,
    value: u8,
    on_pick: NumberHandler,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let pal = palette(cx);
    let id: ElementId = (grip.0.clone(), name).into();
    let start = window.use_keyed_state((id.clone(), "start"), cx, |_, _| Rc::new(Cell::new((Pixels::ZERO, 0))));
    let start = start.read(cx).clone();
    let (pressed, typed) = (start.clone(), on_pick.clone());
    let unit = pt_px(1.0, window);
    Press::new(id, format!("{name} {value}"))
        .role(Role::SpinButton)
        .radius(8.0)
        .render(window, cx)
        .justify_center()
        .flex_1()
        .h_full()
        .cursor_ew_resize()
        .bg(pal.bg_hover)
        .hover(|style| style.border_color(pal.primary))
        .border(pt(1.0))
        .border_color(pal.border)
        .child(format!("{name} {value}"))
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, _| pressed.set((event.position.x, value)))
        .on_key_down(move |event, window, cx| {
            let next = match event.keystroke.key.as_str() {
                "up" => value.saturating_add(1),
                "down" => value.saturating_sub(1),
                _ => return,
            };
            cx.stop_propagation();
            typed(next, window, cx);
        })
        .on_drag(grip.clone(), |grip, _, _, cx| cx.new(|_| grip.clone()))
        .on_drag_move(move |event: &DragMoveEvent<Grip>, window, cx| {
            if *event.drag(cx) == grip {
                let (from, value) = start.get();
                let moved = (event.event.position.x - from) / unit * DRAG_SPEED;
                on_pick((f32::from(value) + moved).round().clamp(0.0, 255.0) as u8, window, cx);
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
        let Self { id, name, color, height: button, on_change } = self;
        let Rgba { r, g, b, .. } = color.to_rgb();
        let chosen: Entity<Hsv> = window.use_keyed_state((id.clone(), "color"), cx, |_, _| to_hsv([r, g, b]));
        let kept = from_hsv(*chosen.read(cx)).map(|part| f32::from(part) / 255.0);
        if kept.into_iter().zip([r, g, b]).any(|(kept, shown)| (kept - shown).abs() > 1.5 / 255.0) {
            chosen.update(cx, |chosen, _| *chosen = to_hsv([r, g, b]));
        }
        let place = place_of(&id, window, cx);
        let trigger = Swatch {
            id: (id.clone(), "swatch").into(),
            name,
            color,
            height: button,
            open: false,
            place: place.clone(),
        };
        let height = 2.0 * (PAD + 1.0) + NUMBERS + 2.0 * STRIP + SIDE + 3.0 * GAP;
        let anchor = match popup_anchor(&place, height, window) {
            Anchor::BottomLeft => Anchor::BottomRight,
            _ => Anchor::TopRight,
        };
        let popover = Popover::new(id.clone()).appearance(false).offset(gpui::px(0.0)).anchor(anchor).trigger(trigger);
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
            let [r, g, b] = from_hsv(now);
            let copy = Press::new((id.clone(), "copy"), COPY)
                .tooltip(Some(COPY.into()))
                .radius(8.0)
                .on_click(Some(Rc::new(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(format!("{r}, {g}, {b}")));
                })))
                .render(window, cx)
                .justify_center()
                .size(pt(NUMBERS))
                .bg(palette(cx).bg_hover)
                .child(icon(lucide::COPY, 12.5));
            let numbers = [("R", r), ("G", g), ("B", b)].into_iter().enumerate().map(|(index, (name, value))| {
                let (chosen, on_change) = (chosen.clone(), on_change.clone());
                let pick = Rc::new(move |value: u8, window: &mut Window, cx: &mut App| {
                    let color = chosen.update(cx, |color, cx| {
                        let mut parts = from_hsv(*color);
                        parts[index] = value;
                        let [hue, saturation, light] = to_hsv(parts.map(|part| f32::from(part) / 255.0));
                        // Gray has no hue and black no saturation of its own.
                        *color = match (light > 0.0, saturation > 0.0) {
                            (true, true) => [hue, saturation, light],
                            (true, false) => [color[0], saturation, light],
                            (false, _) => [color[0], color[1], light],
                        };
                        cx.notify();
                        parts
                    });
                    on_change(color, window, cx);
                });
                number(Grip(id.clone(), Part::Number(index)), name, value, pick, window, cx).into_any_element()
            });
            let numbers: Vec<_> = numbers.collect();
            let numbers = div()
                .flex()
                .gap(pt(GAP))
                .h(pt(NUMBERS))
                .w(pt(SIDE))
                .role_text(TextRole::Label)
                .child(copy)
                .children(numbers);
            surface(PAD, window, cx)
                .occlude()
                .gap(pt(GAP))
                .child(numbers)
                .child(div().h(pt(STRIP)).w(pt(SIDE)).rounded(pt(4.0)).bg(ink(now)))
                .child(pad(Grip(id.clone(), Part::Shade), SIDE, shade, shades(now)))
                .child(pad(Grip(id.clone(), Part::Hue), STRIP, hue, hues(now)))
        })
    }
}
