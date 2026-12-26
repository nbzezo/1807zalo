//! Shapes that box styles cannot express.

use std::f32::consts::TAU;
use std::time::Duration;

use gpui::{
    canvas, div, outline, point, size, Animation, AnimationExt, App, BorderStyle, Bounds, Div, ElementId, Hsla,
    IntoElement, ParentElement, PathBuilder, Pixels, Point, Styled, Window,
};

use crate::gpui_ui::text::icon;
use crate::gpui_ui::theme::{pt, pt_px, Palette};
use crate::ui_core::bubble::Receipt;
use crate::ui_core::lucide;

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

/// Mark of what became of a message sent from here.
pub(in crate::gpui_ui) fn receipt(mark: Receipt, color: Hsla) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let width = pt_px(Receipt::STROKE, window);
        if let Some(radius) = mark.ring() {
            const POINTS: u8 = 32;
            let radius = pt_px(radius, window);
            let at = |turn: u8| {
                let angle = TAU * f32::from(turn) / f32::from(POINTS);
                bounds.center() + point(radius * angle.cos(), radius * angle.sin())
            };
            line(&(0..=POINTS).map(at).collect::<Vec<_>>(), width, color, window);
        }
        for stroke in mark.lines() {
            let points: Vec<_> =
                stroke.iter().map(|(x, y)| bounds.origin + point(pt_px(*x, window), pt_px(*y, window))).collect();
            line(&points, width, color, window);
        }
    };
    canvas(|_, _, _| (), paint).flex_none().w(pt(mark.width())).h(pt(Receipt::HEIGHT))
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

/// Square of a check box.
pub(in crate::gpui_ui) fn check_box(on: bool, pal: &Palette) -> Div {
    let mark = div().flex().flex_none().items_center().justify_center().size(pt(14.0)).rounded(pt(4.0));
    let mark = mark.bg(pal.bg_input).border(pt(1.0)).border_color(pal.border);
    mark.children(on.then(|| icon(lucide::CHECK, 11.0)))
}

/// Side of the spinner shown while something loads.
pub(in crate::gpui_ui) const SPINNER: f32 = 20.0;
const SPINNER_TURNS: u8 = 6;

/// Turning arc that grows and shrinks, for work whose progress is unknown.
pub(in crate::gpui_ui) fn spinner(id: impl Into<ElementId>, side: f32, color: Hsla) -> impl IntoElement {
    let cycle = Animation::new(Duration::from_secs(SPINNER_TURNS.into())).repeat();
    let area = div().flex_none().size(pt(side));
    area.with_animation(id, cycle, move |area, progress| area.child(arc(progress, side, color)))
}

/// Ring in a box of `side` points of which `percent` is drawn in `color`.
pub(in crate::gpui_ui) fn progress_ring(percent: u8, side: f32, color: Hsla, rest: Hsla) -> impl IntoElement {
    const POINTS: u8 = 40;
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let width = (side * 0.07).max(2.0);
        let (radius, width) = (pt_px(side * 0.5 - width, window), pt_px(width, window));
        for (share, color) in [(1.0, rest), (f32::from(percent) / 100.0, color)] {
            let at = |step: u8| {
                let angle = (share * f32::from(step) / f32::from(POINTS) - 0.25) * TAU;
                bounds.center() + point(radius * angle.cos(), radius * angle.sin())
            };
            if share > 0.0 {
                line(&(0..=POINTS).map(at).collect::<Vec<_>>(), width, color, window);
            }
        }
    };
    canvas(|_, _, _| (), paint).absolute().size_full()
}

fn arc(progress: f32, side: f32, color: Hsla) -> impl IntoElement {
    const POINTS: u8 = 24;
    let start = progress * f32::from(SPINNER_TURNS) * TAU;
    let sweep = 240_f32.to_radians() * (progress * TAU).sin();
    let paint = move |bounds: gpui::Bounds<gpui::Pixels>, (), window: &mut Window, _: &mut gpui::App| {
        let radius = pt_px(side * 0.5 - 2.0, window);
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

/// Pen for an icon drawn by hand, in the text color of the element around it. Lengths are in points
/// from the middle of the icon.
struct Pen<'a> {
    middle: Point<Pixels>,
    window: &'a mut Window,
}

impl Pen<'_> {
    fn at(&self, (x, y): (f32, f32)) -> Point<Pixels> {
        self.middle + point(pt_px(x, self.window), pt_px(y, self.window))
    }

    fn stroke(&mut self, from: (f32, f32), to: (f32, f32), width: f32) {
        let (ends, width) = ([self.at(from), self.at(to)], pt_px(width, self.window));
        let color = self.window.text_style().color;
        line(&ends, width, color, self.window);
    }

    /// Rounded frame whose stroke straddles a box of `width` by `height`.
    fn frame(&mut self, width: f32, height: f32, radius: f32, stroke: f32) {
        let corner = self.at((-0.5 * (width + stroke), -0.5 * (height + stroke)));
        let area = size(pt_px(width + stroke, self.window), pt_px(height + stroke, self.window));
        let color = self.window.text_style().color;
        let frame = outline(Bounds::new(corner, area), color, BorderStyle::Solid)
            .corner_radii(pt_px(radius + 0.5 * stroke, self.window))
            .border_widths(pt_px(stroke, self.window));
        self.window.paint_quad(frame);
    }
}

fn drawn(size: f32, draw: impl Fn(&mut Pen) + 'static) -> Div {
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        draw(&mut Pen { middle: bounds.center(), window });
    };
    div().flex_none().size(pt(size)).child(canvas(|_, _, _| (), paint).size_full())
}

/// Arrows that point out of a panel to widen it, or into it.
pub(in crate::gpui_ui) fn expand_icon(expanded: bool) -> Div {
    drawn(12.0, move |pen| {
        let (tip, tail) = if expanded { (1.5, 5.0) } else { (5.0, 1.5) };
        for side in [1.0, -1.0] {
            let at = |x: f32, y: f32| (side * x, -side * y);
            pen.stroke(at(5.0, 5.0), if expanded { at(1.5, 1.5) } else { at(0.0, 0.0) }, 1.4);
            pen.stroke(at(tip, tip), at(tail, tip), 1.4);
            pen.stroke(at(tip, tip), at(tip, tail), 1.4);
        }
    })
}

/// "Nhật ký": a card with three lines of text.
pub(in crate::gpui_ui) fn feed_icon(size: f32) -> Div {
    drawn(size, move |pen| {
        let (width, height, stroke) =
            ((size * 0.78).max(10.0), (size * 0.82).max(10.0), (size * 0.085).clamp(1.3, 1.8));
        pen.frame(width, height, 3.0, stroke);
        let text = width * 0.6;
        for (down, share) in [(0.30, 1.0), (0.52, 1.0), (0.74, 0.62)] {
            let y = height * (down - 0.5);
            pen.stroke((-0.5 * text, y), (text * (share - 0.5), y), stroke);
        }
    })
}

/// "Công việc": a box with a check mark that leaves it.
pub(in crate::gpui_ui) fn task_icon(size: f32) -> Div {
    drawn(size, move |pen| {
        let half = size * 0.35;
        pen.frame(2.0 * half, 2.0 * half, 2.0, 1.5);
        pen.stroke((-half, 0.0), (0.0, 0.0), 1.5);
        pen.stroke((0.0, 0.0), (half, -half), 1.5);
    })
}

/// Window with a left column, for hiding and showing the navigation.
pub(in crate::gpui_ui) fn sidebar_icon(size: f32) -> Div {
    drawn(size, move |pen| {
        let (half_w, half_h) = (size * 0.5, size * 0.41);
        pen.frame(2.0 * half_w, 2.0 * half_h, size * 0.16, 1.5);
        let split = size * -0.14;
        pen.stroke((split, -half_h), (split, half_h), 1.5);
        let (left, right) = (2.5 - half_w, split - 2.0);
        if right - left > 0.5 {
            let corner = pen.at((left, 2.5 - half_h));
            let area = gpui::size(pt_px(right - left, pen.window), pt_px(2.0 * half_h - 5.0, pen.window));
            let color = pen.window.text_style().color.opacity(0.35);
            pen.window.paint_quad(gpui::fill(Bounds::new(corner, area), color).corner_radii(pt_px(1.0, pen.window)));
        }
    })
}

/// Pencil of an unsent draft.
pub(in crate::gpui_ui) fn pencil_icon(size: f32) -> Div {
    drawn(size, move |pen| {
        let (r, stroke) = ((size * 0.38).max(3.0), (size * 0.13).clamp(1.2, 2.0));
        let grip = (-r * 0.35, r * 0.35);
        pen.stroke(grip, (r * 0.78, -r * 0.78), stroke * 1.35);
        pen.stroke((-r * 0.85, r * 0.85), grip, stroke * 0.9);
        pen.stroke((r * 0.42, -r * 0.95), (r * 0.95, -r * 0.42), stroke * 0.95);
    })
}

/// Clock whose hands show four, for sending later.
pub(in crate::gpui_ui) fn clock_icon(size: f32) -> Div {
    drawn(size, move |pen| {
        let (r, stroke) = (size * 0.45, (size * 0.10).clamp(1.2, 1.8));
        pen.frame(2.0 * r, 2.0 * r, r, stroke);
        pen.stroke((0.0, 0.0), (0.0, -r * 0.52), stroke);
        pen.stroke((0.0, 0.0), (r * 0.42, r * 0.18), stroke);
    })
}

/// Triangle with an exclamation mark, in the text color.
pub(in crate::gpui_ui) fn warning_sign(size: f32) -> Div {
    drawn(size, move |pen| {
        let (r, stroke) = ((size * 0.44).max(4.5), (size * 0.11).clamp(1.2, 1.8));
        let (top, left, right) = ((0.0, -r * 0.85), (-r * 0.92, r * 0.78), (r * 0.92, r * 0.78));
        pen.stroke(top, right, stroke);
        pen.stroke(right, left, stroke);
        pen.stroke(left, top, stroke);
        pen.stroke((0.0, -r * 0.25), (0.0, r * 0.26), stroke);
        pen.stroke((0.0, r * 0.42), (0.0, r * 0.58), stroke);
    })
}

/// "…" drawn as three dots.
pub(in crate::gpui_ui) fn dots_icon(size: f32) -> Div {
    drawn(size, |pen| {
        const RADIUS: f32 = 1.7;
        for x in [-5.0, 0.0, 5.0] {
            let corner = pen.at((x - RADIUS, -RADIUS));
            let side = pt_px(2.0 * RADIUS, pen.window);
            let color = pen.window.text_style().color;
            let dot = gpui::fill(Bounds::new(corner, gpui::size(side, side)), color);
            pen.window.paint_quad(dot.corner_radii(pt_px(RADIUS, pen.window)));
        }
    })
}

/// Mark before a part that folds away, in the text color around it: down while open, else right.
pub(in crate::gpui_ui) fn fold_mark(open: bool) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let color = window.text_style().color;
        let (center, half) = (bounds.center(), pt_px(3.0, window));
        let corners =
            if open { [(-1.0, -1.0), (1.0, -1.0), (0.0, 1.0)] } else { [(-1.0, -1.0), (1.0, 0.0), (-1.0, 1.0)] };
        let [first, second, third] = corners.map(|(x, y)| center + point(half * x, half * y));
        let mut path = PathBuilder::fill();
        path.move_to(first);
        path.line_to(second);
        path.line_to(third);
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| (), paint).flex_none().size(pt(14.0))
}

/// Drum that stands for stored data, with a small ring over its corner when `behind`, the color of
/// the card, is given.
pub(in crate::gpui_ui) fn cylinder(color: Hsla, behind: Option<Hsla>) -> impl IntoElement {
    const WIDE: f32 = 7.5;
    const FLAT: f32 = 2.6;
    const HALF: f32 = 5.5;
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let unit = pt_px(1.0, window);
        let at = |x: f32, y: f32| bounds.center() + point(unit * x, unit * y);
        let oval = |middle: f32, turn: f32, steps: u8| -> Vec<Point<Pixels>> {
            let angles = (0..=steps).map(|step| f32::from(step) / f32::from(steps) * turn);
            angles.map(|angle| at(WIDE * angle.cos(), middle + FLAT * angle.sin())).collect()
        };
        let width = unit * 1.4;
        line(&oval(-HALF, TAU, 20), width, color, window);
        for side in [-WIDE, WIDE] {
            line(&[at(side, -HALF), at(side, HALF)], width, color, window);
        }
        for middle in [0.0, HALF] {
            line(&oval(middle, TAU * 0.5, 12), width, color, window);
        }
        if let Some(behind) = behind {
            let disc =
                |radius: f32| Bounds::centered_at(at(HALF, HALF), size(unit * radius * 2.0, unit * radius * 2.0));
            window.paint_quad(gpui::fill(disc(4.2), behind).corner_radii(unit * 4.2));
            let ring = outline(disc(4.05), color, BorderStyle::Solid);
            window.paint_quad(ring.corner_radii(unit * 4.05).border_widths(unit * 1.3));
        }
    };
    canvas(|_, _, _| (), paint).flex_none().size(pt(20.0))
}
