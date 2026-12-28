//! Hint under a control the pointer rests on.

use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    anchored, deferred, div, point, px, relative, Anchor, AnyElement, AnyView, App, AppContext, Context, Div,
    ElementId, Global, InteractiveElement, IntoElement, MouseButton, ParentElement, Render, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Task, Window,
};

use super::popup::{surface, MENU_PAD, SCREEN_MARGIN, TOOLTIP_PRIORITY};
use crate::gpui_ui::theme::pt_px;

const SHOW_DELAY: Duration = Duration::from_millis(500);
/// Moving on to the next control this soon shows its hint at once.
const GRACE: Duration = Duration::from_millis(200);
const GAP: f32 = 4.0;
/// With less room than this under the pointer, the hint goes above the control.
const ROOM_BELOW: f32 = 70.0;

struct LastHidden(Instant);

impl Global for LastHidden {}

#[derive(Default)]
struct Hint {
    shown: bool,
    waiting: Option<Task<()>>,
}

impl Hint {
    fn hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if !hovered {
            return self.hide(cx);
        }
        if cx.try_global::<LastHidden>().is_some_and(|last| last.0.elapsed() < GRACE) {
            self.shown = true;
            return cx.notify();
        }
        self.wait(cx);
    }

    /// Show the hint after a while.
    fn wait(&mut self, cx: &mut Context<Self>) {
        self.waiting = Some(cx.spawn(async move |hint, cx| {
            cx.background_executor().timer(SHOW_DELAY).await;
            let _ = hint.update(cx, |hint, cx| {
                hint.shown = true;
                cx.notify();
            });
        }));
    }

    /// The control moves under the pointer: the hint would only be in the way.
    fn scrolled(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.shown) {
            cx.notify();
        }
        self.wait(cx);
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        self.waiting = None;
        if std::mem::take(&mut self.shown) {
            cx.set_global(LastHidden(Instant::now()));
            cx.notify();
        }
    }
}

/// The card of a hint, for elements that place it on their own.
pub(in crate::gpui_ui) fn card(content: impl Fn(&mut App) -> AnyElement + 'static, cx: &mut App) -> AnyView {
    cx.new(|_| Card(Box::new(content))).into()
}

struct Card(Box<dyn Fn(&mut App) -> AnyElement>);

impl Render for Card {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        surface(MENU_PAD, window, cx).child((self.0)(cx))
    }
}

/// Show `text` while the pointer rests on `element`. Windows does not tell the element that the
/// pointer left the window, so that is looked at too.
pub(in crate::gpui_ui) fn attach(
    element: Stateful<Div>,
    id: ElementId,
    text: SharedString,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let hint = window.use_keyed_state((id, "hint"), cx, |_, _| Hint::default());
    let shown = hint.read(cx).shown;
    let (pressed, scrolled) = (hint.clone(), hint.clone());
    element
        .on_hover(move |hovered, _, cx| hint.update(cx, |hint, cx| hint.hover(*hovered, cx)))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| pressed.update(cx, |hint, cx| hint.hide(cx)))
        .on_scroll(move |_, _, cx| scrolled.update(cx, |hint, cx| hint.scrolled(cx)))
        .when(shown, |el| {
            let card = surface(MENU_PAD, window, cx).child(text.clone());
            let room_below = window.viewport_size().height - window.mouse_position().y;
            let above = room_below < pt_px(ROOM_BELOW, window);
            let (anchor, gap) = if above { (Anchor::BottomLeft, -GAP) } else { (Anchor::TopLeft, GAP) };
            let popup = anchored()
                .anchor(anchor)
                .offset(point(px(0.0), pt_px(gap, window)))
                .snap_to_window_with_margin(pt_px(SCREEN_MARGIN, window))
                .child(card);
            el.child(
                div()
                    .absolute()
                    .left_0()
                    .top(relative(if above { 0.0 } else { 1.0 }))
                    .debug_selector(|| format!("hint: {text}"))
                    .children(window.is_window_hovered().then(|| deferred(popup).with_priority(TOOLTIP_PRIORITY))),
            )
        })
}
