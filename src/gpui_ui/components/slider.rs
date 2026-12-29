//! Slider of the settings pages.

use std::cell::Cell;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, App, AppContext, Bounds, DragMoveEvent, ElementId, Empty, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, ParentElement, Pixels, Point, Render, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::press::focus_ring;
use crate::gpui_ui::theme::{palette, pt, pt_px, white};
use crate::ui_core::focus::should_show_focus_ring;

type ChangeHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;

const WIDTH: f32 = 164.0;
const STEP: f32 = 0.05;
/// Measures of a slider: its height, the room beside the track for the knob at its ends, the
/// height of the track, and width and height of the knob, also while the pointer is on it.
struct Shape {
    height: f32,
    end: f32,
    track: f32,
    knob: (f32, f32),
    knob_hovered: (f32, f32),
}

const COLORED: Shape =
    Shape { height: 22.0, end: 7.0, track: 4.0, knob: (14.5, 14.5), knob_hovered: (16.5, 16.5) };
const PLAIN: Shape = Shape { height: 20.0, end: 6.0, track: 8.0, knob: (13.0, 17.0), knob_hovered: (15.0, 19.0) };
const GROUP: &str = "slider";

/// What is being dragged: the slider with this id.
struct Grip(ElementId);

impl Render for Grip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    name: SharedString,
    part: f32,
    step: f32,
    width: f32,
    plain: bool,
    on_card: bool,
    enabled: bool,
    on_change: ChangeHandler,
}

impl Slider {
    /// `part` and the argument of `on_change` run from 0 at the left end to 1 at the right one.
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        part: f32,
        on_change: impl Fn(f32, &mut Window, &mut App) + 'static,
    ) -> Self {
        let (id, name, on_change) = (id.into(), name.into(), Rc::new(on_change));
        Self { id, name, part, step: STEP, width: WIDTH, plain: false, on_card: false, enabled: true, on_change }
    }

    /// How much of the way an arrow key moves the knob.
    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    /// Narrower when there is less `room`.
    pub fn room(mut self, room: f32) -> Self {
        self.width = WIDTH.min(room);
        self
    }

    /// In the neutral colors of a field, over the whole width.
    pub fn plain(mut self, width: f32) -> Self {
        (self.plain, self.width) = (true, width);
        self
    }

    /// On a card, whose color the usual track is too close to.
    pub fn on_card(mut self) -> Self {
        self.on_card = true;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let Self { id, name, part, step, width, plain, on_card, enabled, on_change } = self;
        let Shape { height, end, track: thick, knob: usual, knob_hovered } = if plain { PLAIN } else { COLORED };
        let place = window.use_keyed_state((id.clone(), "place"), cx, |_, _| Rc::new(Cell::new(Bounds::default())));
        let place: Rc<Cell<Bounds<Pixels>>> = place.read(cx).clone();
        let part_at = move |at: Point<Pixels>, bounds: Bounds<Pixels>, window: &Window| {
            let end = pt_px(end, window);
            ((at.x - bounds.left() - end) / (bounds.size.width - end * 2.0)).clamp(0.0, 1.0)
        };
        let focus = window.use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let focus = focus.tab_stop(enabled);
        let ring_shown = should_show_focus_ring(focus.is_focused(window), window.last_input_was_keyboard());
        let measured = place.clone();
        let measure = canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| ()).absolute().size_full();
        let (pressed, dragged, dragged_id) = (on_change.clone(), on_change.clone(), id.clone());
        let on_key = move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            let to = match event.keystroke.key.as_str() {
                _ if event.keystroke.modifiers.modified() => return,
                "right" | "up" => part + step,
                "left" | "down" => part - step,
                "home" => 0.0,
                "end" => 1.0,
                _ => return,
            };
            cx.stop_propagation();
            on_change(to.clamp(0.0, 1.0), window, cx);
        };
        let fill = (width - 2.0 * end) * part.clamp(0.0, 1.0);
        let (track, ring) = if enabled { (pal.primary, pal.primary) } else { (pal.border, pal.border) };
        let knob = |(across, down): (f32, f32)| {
            let knob = div().absolute().left(pt(end + fill - across * 0.5)).top(pt((height - down) * 0.5));
            let knob = knob.w(pt(across)).h(pt(down)).rounded(pt(across * 0.5));
            if plain {
                knob.bg(pal.bg_input).border(pt(1.0)).border_color(pal.text_primary)
            } else {
                knob.bg(white()).border(pt(1.5)).border_color(ring)
            }
        };
        let bar = || div().absolute().top(pt((height - thick) * 0.5)).h(pt(thick)).rounded(pt(thick * 0.5));
        let rest = if on_card { pal.text_muted.opacity(0.4) } else { pal.bg_input_track };
        let track_line = match plain {
            true => bar().left_0().w(pt(width)).bg(pal.bg_input),
            false => bar().left(pt(end)).w(pt(width - 2.0 * end)).bg(rest),
        };
        let done = (!plain).then(|| {
            let done = bar().left(pt(end)).w(pt(fill)).bg(track);
            done.when(enabled, |el| el.group_hover(GROUP, |style| style.bg(pal.primary_hover)))
        });
        let hovered = knob(knob_hovered).when(plain, |el| el.bg(pal.bg_hover));
        div()
            .id(id.clone())
            .group(GROUP)
            .role(Role::Slider)
            .debug_selector(|| name.to_string())
            .aria_label(name)
            .aria_numeric_value(f64::from(part * 100.0).round())
            .aria_numeric_value_step(f64::from(step * 100.0))
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(100.0)
            .track_focus(&focus)
            .relative()
            .flex_none()
            .w(pt(width))
            .h(pt(height))
            .child(measure)
            .child(track_line)
            .children(done)
            .child(knob(usual))
            .children(ring_shown.then(|| focus_ring(6.0, (0.0, 0.0), cx)))
            .when(enabled, |el| {
                el.cursor_pointer()
                    .on_key_down(on_key)
                    .child(hovered.invisible().group_hover(GROUP, |style| style.visible()))
                    .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx| {
                        window.prevent_default();
                        pressed(part_at(event.position, place.get(), window), window, cx);
                    })
                    .on_drag(Grip(id.clone()), |grip, _, _, cx| cx.new(|_| Grip(grip.0.clone())))
                    .on_drag_move(move |event: &DragMoveEvent<Grip>, window, cx| {
                        if event.drag(cx).0 == dragged_id {
                            dragged(part_at(event.event.position, event.bounds, window), window, cx);
                        }
                    })
            })
    }
}
