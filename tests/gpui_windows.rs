//! Centered windows whose size the user can change, on GPUI's test platform.
#![cfg(feature = "gpui-tests")]

use gpui::{
    div, point, px, size, Context, InteractiveElement, IntoElement, Modifiers, MouseButton, ParentElement, Render,
    Styled, TestAppContext, VisualTestContext, Window,
};
use zalo_rust::gpui_ui::components::floating_window::{card_bounds, FloatingWindow};
use zalo_rust::gpui_ui::theme::Palette;

const LEAST: (f32, f32) = (300.0, 200.0);

struct Page;

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let content = div().debug_selector(|| "content".into()).flex_1().min_h_0().child("Nội dung");
        let window = FloatingWindow::new("tried", "Cửa sổ", content, |_, _, _| ());
        div().relative().size_full().child(window.as_wide_as(400.0).resizable(LEAST))
    }
}

/// Left and right edge of the window.
fn card(cx: &mut VisualTestContext) -> (f32, f32) {
    let card = cx.update(|_, cx| card_bounds("tried", cx));
    (card.left().into(), card.right().into())
}

/// Pull an edge from `from` to `to`, halfway down the main window.
fn pull(cx: &mut VisualTestContext, from: f32, to: f32) {
    let at = |x: f32| point(px(x), px(350.0));
    cx.simulate_mouse_down(at(from), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at((from + to) * 0.5), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at(to), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(at(to), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn a_centered_window_is_resized_at_its_edge_and_stays_in_the_middle(cx: &mut TestAppContext) {
    cx.update(|cx| zalo_rust::gpui_ui::init(Palette::built_in(true), "", cx).unwrap());
    let (_, cx) = cx.add_window_view(|_, _| Page);
    cx.simulate_resize(size(px(1000.0), px(700.0)));
    cx.run_until_parked();
    let before = card(cx);
    // Its content is 400 points wide.
    assert_eq!(before, (294.0, 706.0));
    pull(cx, before.1 - 2.0, 800.0);
    assert_eq!(card(cx), (200.0, 800.0));
    let content = cx.debug_bounds("content").expect("drawn");
    assert_eq!((content.left(), content.right()), (px(206.0), px(794.0)));
    pull(cx, 798.0, 510.0);
    assert_eq!(card(cx), (350.0, 650.0), "not below its least size");
}
