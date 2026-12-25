//! Shapes that box styles cannot express.

use std::f32::consts::TAU;
use std::time::Duration;

use gpui::{
    canvas, div, point, Animation, AnimationExt, Div, ElementId, Hsla, IntoElement, ParentElement, PathBuilder, Pixels,
    Point, Styled, Window,
};

use crate::gpui_ui::theme::{pt, pt_px};

/// Stroke through `points`.
pub(in crate::gpui_ui) fn line(points: &[Point<Pixels>], width: Pixels, color: Hsla, window: &mut Window) {
    let mut path = PathBuilder::stroke(width);
    if let Some((first, rest)) = points.split_first() {
        path.move_to(*first);
        rest.iter().for_each(|point| path.line_to(*point));
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// "X" that closes a floating window, in the text color of the button around it.
pub(super) fn close_cross() -> impl IntoElement {
    let paint = |bounds: gpui::Bounds<Pixels>, (), window: &mut Window, _: &mut gpui::App| {
        let color = window.text_style().color;
        let (arm, width) = (pt_px(5.0, window), pt_px(1.0, window));
        let at = |x: f32, y: f32| bounds.center() + point(arm * x, arm * y);
        line(&[at(-1.0, -1.0), at(1.0, 1.0)], width, color, window);
        line(&[at(1.0, -1.0), at(-1.0, 1.0)], width, color, window);
    };
    canvas(|_, _, _| (), paint).size_full()
}

/// Filled arrow of a dropdown.
pub(super) fn drop_arrow(color: Hsla) -> impl IntoElement {
    let paint = move |bounds: gpui::Bounds<gpui::Pixels>, (), window: &mut Window, _: &mut gpui::App| {
        let mut path = PathBuilder::fill();
        path.move_to(bounds.origin);
        path.line_to(bounds.top_right());
        path.line_to(point(bounds.center().x, bounds.bottom()));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| (), paint).flex_none().w(pt(9.8)).h(pt(6.3))
}

/// Outline of an empty check mark in a box of `size` points; the stroke straddles the box edge.
/// Its width rounds to 2 pixels on a standard screen.
pub(super) fn check_ring(size: f32, radius: f32) -> Div {
    const WIDTH: f32 = 1.6;
    const OUTSIDE: f32 = 0.75;
    div()
        .absolute()
        .left(pt(-OUTSIDE))
        .top(pt(-OUTSIDE))
        .size(pt(size + 2.0 * OUTSIDE))
        .rounded(pt(radius + OUTSIDE))
        .border(pt(WIDTH))
}

/// Side of the spinner shown while something loads.
const SPINNER: f32 = 20.0;
const SPINNER_TURNS: u8 = 6;

/// Turning arc that grows and shrinks, for work whose progress is unknown.
pub(super) fn spinner(id: impl Into<ElementId>, color: Hsla) -> impl IntoElement {
    let cycle = Animation::new(Duration::from_secs(SPINNER_TURNS.into())).repeat();
    let area = div().flex_none().size(pt(SPINNER));
    area.with_animation(id, cycle, move |area, progress| area.child(arc(progress, color)))
}

fn arc(progress: f32, color: Hsla) -> impl IntoElement {
    const POINTS: u8 = 24;
    let start = progress * f32::from(SPINNER_TURNS) * TAU;
    let sweep = 240_f32.to_radians() * (progress * TAU).sin();
    let paint = move |bounds: gpui::Bounds<gpui::Pixels>, (), window: &mut Window, _: &mut gpui::App| {
        let radius = pt_px(SPINNER * 0.5 - 2.0, window);
        let at = |index: u8| {
            let angle = start + sweep * f32::from(index) / f32::from(POINTS);
            bounds.center() + point(radius * angle.cos(), radius * angle.sin())
        };
        let mut path = PathBuilder::stroke(pt_px(3.0, window));
        path.move_to(at(0));
        (1..POINTS).for_each(|index| path.line_to(at(index)));
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| (), paint).size_full()
}

/// Dashed rounded outline along the edge of the positioned parent.
pub(super) fn dashed_outline(color: Hsla, radius: f32) -> impl IntoElement {
    let paint = move |bounds: gpui::Bounds<gpui::Pixels>, (), window: &mut Window, _: &mut gpui::App| {
        let r = pt_px(radius, window);
        let zero = gpui::px(0.0);
        let corner = point(r, r);
        let dashes = [pt_px(4.0, window), pt_px(3.0, window)];
        let mut path = PathBuilder::stroke(pt_px(1.0, window)).dash_array(&dashes);
        path.move_to(bounds.origin + point(r, zero));
        path.line_to(bounds.top_right() - point(r, zero));
        path.arc_to(corner, zero, false, true, bounds.top_right() + point(zero, r));
        path.line_to(bounds.bottom_right() - point(zero, r));
        path.arc_to(corner, zero, false, true, bounds.bottom_right() - point(r, zero));
        path.line_to(bounds.bottom_left() + point(r, zero));
        path.arc_to(corner, zero, false, true, bounds.bottom_left() - point(zero, r));
        path.line_to(bounds.origin + point(zero, r));
        path.arc_to(corner, zero, false, true, bounds.origin + point(r, zero));
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| (), paint).absolute().inset_0()
}
