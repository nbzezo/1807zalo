//! Short notices in the corner of the window, newest at the edge.

use std::convert::Infallible;
use std::time::{Duration, Instant};

use gpui::{
    deferred, div, Context, HoverListenerMode, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Task, Window,
};

use super::components::popup::TOAST_PRIORITY;
use super::components::toast::ToastCard;
use super::theme::pt;
use crate::ui_core::toast::{ToastEntry, ToastKind, ToastQueue};

/// How often the countdown line under a toast moves.
const TICK: Duration = Duration::from_millis(60);
/// Room above the toasts, for the title bar.
const TOP: f32 = if cfg!(windows) { 46.0 } else { 18.0 };
/// The same above the main screen, whose header stays clear too.
const TOP_SIGNED_IN: f32 = if cfg!(windows) { 112.0 } else { 80.0 };
/// How far a new toast slides into place.
const SLIDE: f32 = 10.0;

pub struct Toasts {
    queue: ToastQueue<Infallible>,
    epoch: Instant,
    hovered: Option<u64>,
    /// How long a toast takes to appear; `None` without animations.
    pub slide: Option<Duration>,
    countdown: Option<Task<()>>,
    /// The main screen is below.
    pub signed_in: bool,
}

fn lifetime(toast: &ToastEntry<Infallible>) -> Option<u64> {
    toast.lifetime_ms(|_| false)
}

impl Toasts {
    /// `slide` is how long a toast takes to appear; `None` without animations.
    pub fn new(slide: Option<Duration>, cx: &Context<Self>) -> Self {
        let epoch = cx.background_executor().now();
        Self { queue: ToastQueue::default(), epoch, hovered: None, slide, countdown: None, signed_in: false }
    }

    /// See [`ToastQueue::push`]; errors stay until dismissed.
    pub fn push(&mut self, text: impl Into<String>, kind: ToastKind, cx: &mut Context<Self>) {
        self.queue.push(text, kind, None, self.now(cx));
        if self.countdown.is_none() && self.counts_down() {
            self.countdown = Some(cx.spawn(async move |toasts, cx| loop {
                cx.background_executor().timer(TICK).await;
                if !toasts.update(cx, Self::tick).unwrap_or(false) {
                    break;
                }
            }));
        }
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.queue = ToastQueue::default();
        self.hovered = None;
        self.countdown = None;
        cx.notify();
    }

    /// Texts on screen, oldest first.
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.queue.entries().iter().map(|toast| toast.text.as_str())
    }

    fn now(&self, cx: &Context<Self>) -> f64 {
        cx.background_executor().now().duration_since(self.epoch).as_secs_f64()
    }

    fn counts_down(&self) -> bool {
        self.queue.entries().iter().any(|toast| lifetime(toast).is_some())
    }

    /// Returns whether a toast is still counting down.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let now = self.now(cx);
        if let Some(id) = self.hovered {
            self.queue.hold(id, now);
        }
        self.queue.expire(now, |_| false);
        cx.notify();
        let more = self.counts_down();
        if !more {
            self.countdown = None;
        }
        more
    }

    fn dismiss(&mut self, id: u64, cx: &mut Context<Self>) {
        self.queue.dismiss(id);
        self.hovered = self.hovered.filter(|hovered| *hovered != id);
        cx.notify();
    }

    fn card(&self, toast: &ToastEntry<Infallible>, now: f64, cx: &Context<Self>) -> impl IntoElement {
        let id = toast.id;
        let left = lifetime(toast).map(|life| 1.0 - toast.elapsed_ms(now) as f32 / life.max(1) as f32);
        let dismiss = cx.listener(move |toasts, _, _, cx| toasts.dismiss(id, cx));
        let card = ToastCard::new(("toast", id), toast.text.clone(), toast.kind, left, dismiss);
        let hover = cx.listener(move |toasts, over, _, _| {
            if *over {
                toasts.hovered = Some(id);
            } else if toasts.hovered == Some(id) {
                toasts.hovered = None;
            }
        });
        let slot = div()
            .id(("toast-slot", id))
            .relative()
            .occlude()
            .child(card)
            .on_hover(hover)
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent);
        slot.top(pt(-SLIDE * (1.0 - self.arrived(toast, now))))
    }

    /// How far the toast has slid into place, from 0 to 1. A repeated toast slides again.
    fn arrived(&self, toast: &ToastEntry<Infallible>, now: f64) -> f32 {
        self.slide.map_or(1.0, |time| ((now - toast.shown_at) / time.as_secs_f64()).min(1.0) as f32)
    }
}

impl Render for Toasts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = self.now(cx);
        if self.queue.entries().iter().any(|toast| self.arrived(toast, now) < 1.0) {
            window.request_animation_frame();
        }
        let cards = self.queue.entries().iter().rev().map(|toast| self.card(toast, now, cx));
        let stack = div().flex().flex_col().items_end().gap(pt(8.0)).children(cards);
        let corner = div()
            .absolute()
            .top(pt(if self.signed_in { TOP_SIGNED_IN } else { TOP }))
            .right(pt(16.0))
            .left(pt(16.0))
            .child(stack);
        deferred(corner).with_priority(TOAST_PRIORITY)
    }
}
