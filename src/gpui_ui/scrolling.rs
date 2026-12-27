//! Applies the scroll speeds of the settings to the whole window and eases wheel notches.

use std::time::Instant;

use gpui::{
    canvas, div, point, px, App, AppContext, DispatchPhase, Div, Entity, IntoElement, ParentElement, Pixels,
    PlatformInput, Point, ScrollDelta, ScrollEvent, ScrollSource as InputSource, Styled, TouchPhase, Window,
};
use gpui_component::scroll::{Scrollbar, ScrollbarHandle, ScrollbarMode, ScrollbarThumbStyle};

use super::theme::{palette, pt_px, through};
use crate::app_core::settings::AppSettings;
use crate::ui_core::scroll_motion::{
    system_wheel_chars, system_wheel_lines, ScrollMotion, ScrollSource, ScrollUnit, DEFAULT_LINES,
};

/// Width of a scroll bar, and of the strip beside the content that it stands in.
const BAR_WIDTH: f32 = 6.0;
pub(super) const BAR_ROOM: f32 = 10.0;

/// Distance of one line, in points.
const LINE: f32 = 40.0;

pub(super) struct Scrolling {
    settings: Entity<AppSettings>,
    motion: ScrollMotion,
    epoch: Instant,
    /// The event under way is one of ours, already scaled.
    passing: bool,
}

impl Scrolling {
    pub fn new(settings: Entity<AppSettings>, cx: &mut App) -> Entity<Self> {
        let epoch = cx.background_executor().now();
        cx.new(|_| Self { settings, motion: ScrollMotion::default(), epoch, passing: false })
    }

    fn time(&self, cx: &App) -> f64 {
        cx.background_executor().now().duration_since(self.epoch).as_secs_f64()
    }
}

/// Wheel notches in `lines`: the platform already multiplied them by the lines or characters the
/// system scrolls per notch, which [`ScrollMotion`] accounts for itself.
fn notches(lines: Point<f32>) -> [f32; 2] {
    let per_notch = |setting: Option<u32>| setting.filter(|n| *n > 0).map_or(DEFAULT_LINES, |n| n as f32);
    [lines.x / per_notch(system_wheel_chars()), lines.y / per_notch(system_wheel_lines())]
}

/// Must be drawn before everything that scrolls, so that it sees each event first.
pub(super) fn follow(scrolling: Entity<Scrolling>) -> impl IntoElement {
    let listen = move |_, (), window: &mut Window, _: &mut App| {
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            let zooms = event.modifiers.control || event.modifiers.platform;
            if phase != DispatchPhase::Capture || zooms || event.source == InputSource::Touch {
                return;
            }
            if !scrolling.read(cx).passing {
                take(&scrolling, event, window, cx);
            }
        });
    };
    canvas(|_, _, _| (), listen).absolute().size_0()
}

fn take(scrolling: &Entity<Scrolling>, event: &ScrollEvent, window: &mut Window, cx: &mut App) {
    let (delta, unit) = match event.delta {
        ScrollDelta::Pixels(delta) => ([f32::from(delta.x), f32::from(delta.y)], ScrollUnit::Point),
        ScrollDelta::Lines(lines) => (notches(lines), ScrollUnit::Line),
    };
    if delta == [0.0; 2] {
        return;
    }
    cx.stop_propagation();
    let line = pt_px(LINE, window);
    let scaled = scrolling.update(cx, |scrolling, cx| {
        let (time, speeds) = (scrolling.time(cx), scrolling.settings.read(cx).scroll_speeds());
        let motion = &mut scrolling.motion;
        if motion.is_trackpad(unit, delta, ScrollSource::Unknown, time) {
            motion.stop_wheel();
            let length = if unit == ScrollUnit::Point { px(1.0) } else { line };
            return Some(delta.map(|v| length * v * speeds.trackpad));
        }
        let starts = !motion.is_easing();
        let first = if starts { motion.begin_frame(time, true) } else { None };
        motion.add_notch(delta, speeds.wheel);
        first.and_then(|secs| motion.ease(secs)).map(|step| step.map(|v| line * v))
    });
    let Some([x, y]) = scaled else { return };
    let event = ScrollEvent { delta: ScrollDelta::Pixels(point(x, y)), ..event.clone() };
    let scrolling = scrolling.clone();
    window.defer(cx, move |window, cx| {
        pass_on(&scrolling, event, window, cx);
        ease_on(scrolling, window, cx);
    });
}

fn pass_on(scrolling: &Entity<Scrolling>, event: ScrollEvent, window: &mut Window, cx: &mut App) {
    scrolling.update(cx, |scrolling, _| scrolling.passing = true);
    window.dispatch_event(PlatformInput::Scroll(event), cx);
    scrolling.update(cx, |scrolling, _| scrolling.passing = false);
}

/// Scroll the rest of a wheel notch over the next frames.
fn ease_on(scrolling: Entity<Scrolling>, window: &mut Window, cx: &mut App) {
    if !scrolling.read(cx).motion.is_easing() {
        return;
    }
    window.on_next_frame(move |window, cx| {
        let step = scrolling.update(cx, |scrolling, cx| {
            let secs = scrolling.motion.begin_frame(scrolling.time(cx), false)?;
            scrolling.motion.ease(secs)
        });
        let Some([x, y]) = step else { return };
        let line: Pixels = pt_px(LINE, window);
        let event = ScrollEvent {
            position: window.mouse_position(),
            delta: ScrollDelta::Pixels(point(line * x, line * y)),
            modifiers: window.modifiers(),
            touch_phase: TouchPhase::Moved,
            source: InputSource::Pointer,
        };
        pass_on(&scrolling, event, window, cx);
        ease_on(scrolling, window, cx);
    });
}

/// The scroll bar of a list, at the right edge of the area around it.
pub(super) fn bar<H: ScrollbarHandle + Clone>(handle: &H, window: &Window, cx: &App) -> Div {
    let bar = dressed(Scrollbar::vertical(handle), window, cx);
    div().absolute().top_0().bottom_0().right_0().w(pt_px(BAR_ROOM, window)).child(bar)
}

/// The scroll bar of something wide, at the lower edge of the area around it.
pub(super) fn bar_below<H: ScrollbarHandle + Clone>(handle: &H, window: &Window, cx: &App) -> Div {
    let bar = dressed(Scrollbar::horizontal(handle), window, cx);
    div().absolute().left_0().right_0().bottom_0().h(pt_px(BAR_ROOM, window)).child(bar)
}

fn dressed(bar: Scrollbar, window: &Window, cx: &App) -> Scrollbar {
    let pal = palette(cx);
    let width = pt_px(BAR_WIDTH, window);
    let [still, hovered, held] = if pal.is_deep {
        [0.35, 0.5, 0.65].map(|strength| pal.text_muted.opacity(strength))
    } else {
        [pal.bg_elevated, pal.bg_hover, pal.bg_selected]
    };
    bar.mode(ScrollbarMode::Always).styles(|styles| {
        let thumb =
            |ink| move |thumb: ScrollbarThumbStyle| thumb.bg(ink).width(width).radius(width * 0.5).inset(px(0.0));
        styles
            .track(|track| track.width(width).bg(through(&pal, pal.bg_input)))
            .thumb(thumb(still))
            .thumb_hover(thumb(hovered))
            .thumb_active(thumb(held))
    })
}
