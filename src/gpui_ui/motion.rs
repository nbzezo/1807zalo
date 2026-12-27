//! Motion of the shared controls, at the speed the user chose. Everything is a few filled shapes
//! moved by the graphics card, and asks for frames only while it moves.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    canvas, div, point, size, App, Bounds, Div, ElementId, Global, IntoElement, ParentElement, Pixels, Styled, Window,
};

use crate::chat_motion::{Motion, Travel};

struct ActiveMotion(Motion);

impl Global for ActiveMotion {}

/// Use `motion` from the next frame on.
pub fn apply(motion: Motion, cx: &mut App) {
    cx.set_global(ActiveMotion(motion));
}

/// The animation settings in use; nothing moves before they are known.
pub(super) fn motion(cx: &App) -> Motion {
    cx.try_global::<ActiveMotion>().map_or(Motion::new(false, 1.0), |active| active.0)
}

/// The number `key` on its way to `to`, and whether it still moves. The first frame starts at `to`.
pub(super) fn travel(
    key: impl Into<ElementId>,
    to: f32,
    secs: f32,
    ease: fn(f32) -> f32,
    window: &mut Window,
    cx: &mut App,
) -> (f32, bool) {
    let (now, secs) = (cx.background_executor().now(), motion(cx).secs(secs));
    let state = window.use_keyed_state(key, cx, |_, _| Travel::resting(to));
    let (at, moving) = state.update(cx, |travel, _| travel.toward(to, now, secs, ease));
    if moving {
        window.request_animation_frame();
    }
    (at, moving)
}

/// Bounds between two neighbors: `place` 1.5 is halfway from the second to the third.
fn between(spots: &[Bounds<Pixels>], place: f32) -> Option<Bounds<Pixels>> {
    let place = place.clamp(0.0, spots.len().saturating_sub(1) as f32);
    let first = spots.get(place.floor() as usize)?;
    let next = spots.get(place.ceil() as usize)?;
    let mix = |from: Pixels, to: Pixels| from + (to - from) * place.fract();
    let origin = point(mix(first.origin.x, next.origin.x), mix(first.origin.y, next.origin.y));
    Some(Bounds::new(origin, size(mix(first.size.width, next.size.width), mix(first.size.height, next.size.height))))
}

/// `row` with `items`, over a mark that `paint` draws at `place` among them. `paint` gets the
/// bounds of the mark and those of the items, measured in the same frame.
pub(super) fn over_mark<E: IntoElement>(
    row: Div,
    items: Vec<E>,
    place: f32,
    paint: impl FnOnce(Bounds<Pixels>, &[Bounds<Pixels>], &mut Window) + 'static,
) -> Div {
    let spots = Rc::new(RefCell::new(Vec::new()));
    let (measured, count) = (spots.clone(), items.len());
    let draw = move |_, (), window: &mut Window, _: &mut App| {
        let spots = spots.borrow();
        if let Some(mark) = between(&spots, place) {
            paint(mark, &spots, window);
        }
    };
    let mark = div().absolute().inset_0().child(canvas(|_, _, _| (), draw).size_full());
    row.relative().child(mark).children(items).on_children_prepainted(move |bounds, _, _| {
        *measured.borrow_mut() = bounds.into_iter().skip(1).take(count).collect();
    })
}
