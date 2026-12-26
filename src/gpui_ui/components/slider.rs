//! Slider of the settings pages.

use std::cell::Cell;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, App, AppContext, Bounds, DragMoveEvent, ElementId, Empty, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, ParentElement, Pixels, Point, Render, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use crate::gpui_ui::theme::{palette, pt, pt_px, white};

type ChangeHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;

const WIDTH: f32 = 164.0;
const HEIGHT: f32 = 22.0;
/// Room beside the track, for the knob at its ends.
const END: f32 = 7.0;
const TRACK: f32 = 4.0;
const KNOB: f32 = 14.5;
const KNOB_HOVERED: f32 = 16.5;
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
    width: f32,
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
        Self { id: id.into(), name: name.into(), part, width: WIDTH, enabled: true, on_change: Rc::new(on_change) }
    }

    /// Narrower when there is less `room`.
    pub fn room(mut self, room: f32) -> Self {
        self.width = WIDTH.min(room);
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
        let Self { id, name, part, width, enabled, on_change } = self;
        let place = window.use_keyed_state((id.clone(), "place"), cx, |_, _| Rc::new(Cell::new(Bounds::default())));
        let place: Rc<Cell<Bounds<Pixels>>> = place.read(cx).clone();
        let part_at = move |at: Point<Pixels>, bounds: Bounds<Pixels>, window: &Window| {
            let end = pt_px(END, window);
            ((at.x - bounds.left() - end) / (bounds.size.width - end * 2.0)).clamp(0.0, 1.0)
        };
        let measured = place.clone();
        let measure = canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| ()).absolute().size_full();
        let (pressed, dragged, dragged_id) = (on_change.clone(), on_change, id.clone());
        let fill = (width - 2.0 * END) * part.clamp(0.0, 1.0);
        let (track, ring) = if enabled { (pal.primary, pal.primary) } else { (pal.border, pal.border) };
        let knob = |size: f32| {
            let knob = div().absolute().left(pt(END + fill - size * 0.5)).top(pt((HEIGHT - size) * 0.5));
            knob.size(pt(size)).rounded(pt(size * 0.5)).bg(white()).border(pt(1.5)).border_color(ring)
        };
        let bar = || div().absolute().top(pt((HEIGHT - TRACK) * 0.5)).left(pt(END)).h(pt(TRACK)).rounded(pt(2.0));
        div()
            .id(id.clone())
            .group(GROUP)
            .role(Role::Slider)
            .debug_selector(|| name.to_string())
            .aria_label(name)
            .relative()
            .flex_none()
            .w(pt(width))
            .h(pt(HEIGHT))
            .child(measure)
            .child(bar().w(pt(width - 2.0 * END)).bg(pal.bg_input_track))
            .child(
                bar()
                    .w(pt(fill))
                    .bg(track)
                    .when(enabled, |el| el.group_hover(GROUP, |style| style.bg(pal.primary_hover))),
            )
            .child(knob(KNOB))
            .when(enabled, |el| {
                el.cursor_pointer()
                    .child(knob(KNOB_HOVERED).invisible().group_hover(GROUP, |style| style.visible()))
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
