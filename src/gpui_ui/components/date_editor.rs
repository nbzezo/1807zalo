//! Body of a date popover: quick picks, a month of days and a "Giờ" box that also reads "mai 9h"
//! or "20/12 17:00".

use std::rc::Rc;

use chrono::{Datelike, NaiveDate, NaiveDateTime};
use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AppContext, Context, Div, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::button::IconButton;
use super::chip::Chip;
use super::field::TextField;
use super::press::Press;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, transparent};
use crate::ui_core::control_metrics::COMPACT_HEIGHT;
use crate::ui_core::date_pick::{self, DateDraft};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

const DAY_CELL: f32 = 36.0;
/// Width of the whole body.
pub const DATE_EDITOR_WIDTH: f32 = 7.0 * DAY_CELL;

/// The user picked or typed a moment, in the format of the field; empty once cleared.
pub struct DatePicked(pub String);

pub struct DateEditor {
    draft: DateDraft,
    /// Chip that empties the field.
    clear: Option<SharedString>,
    time: Entity<InputState>,
    _typed: Subscription,
}

impl EventEmitter<DatePicked> for DateEditor {}

impl DateEditor {
    /// `text` is the field as it is now.
    pub fn new(text: &str, clear: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let draft = DateDraft::of(text, chrono::Local::now().date_naive());
        let time = cx.new(|cx| {
            let mut field = InputState::new(window, cx).placeholder("17:00");
            field.set_value(draft.time.clone(), window, cx);
            field
        });
        let typed = cx.subscribe(&time, |view: &mut Self, field, event, cx| {
            if matches!(event, InputEvent::Change) {
                let text = field.read(cx).value().to_string();
                if let Some(value) = view.draft.type_time(text, today()) {
                    cx.emit(DatePicked(value));
                }
                cx.notify();
            }
        });
        Self { draft, clear: clear.map(Into::into), time, _typed: typed }
    }

    /// The field was changed from outside, or by what this editor told.
    pub fn follow(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft.source == text {
            return;
        }
        self.draft = DateDraft::of(text, today());
        self.show_time(window, cx);
        cx.notify();
    }

    fn show_time(&self, window: &mut Window, cx: &mut Context<Self>) {
        let time = self.draft.time.clone();
        self.time.update(cx, |field, cx| {
            if field.value() != time.as_str() {
                field.set_value(time, window, cx);
            }
        });
    }

    /// Where the time is typed.
    pub fn time_field(&self) -> &Entity<InputState> {
        &self.time
    }

    fn pick(&mut self, moment: Option<NaiveDateTime>, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.draft.pick(moment);
        self.show_time(window, cx);
        cx.emit(DatePicked(value));
        cx.notify();
    }

    fn day(&self, day: NaiveDate, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let selected = self.draft.day() == Some(day);
        let is_today = day == today();
        let in_month = (day.year(), day.month()) == (self.draft.month.year(), self.draft.month.month());
        let ink = match (selected, is_today, in_month) {
            (true, ..) => pal.primary_fg,
            (_, true, _) => pal.primary_text,
            (.., true) => pal.text_primary,
            _ => pal.text_muted,
        };
        let pick = cx.listener(move |view, _, window, cx| {
            let moment = view.draft.at_typed_time(day);
            view.pick(Some(moment), window, cx);
        });
        let circle = div()
            .flex()
            .items_center()
            .justify_center()
            .size(pt(COMPACT_HEIGHT))
            .rounded(pt(COMPACT_HEIGHT * 0.5))
            .border(pt(1.0))
            .border_color(if is_today && !selected { pal.primary_text } else { transparent() })
            .when(selected, |el| el.bg(pal.primary))
            .when(!selected, |el| el.group_hover("day", |el| el.bg(pal.bg_hover)))
            .when(selected || is_today, |el| el.strong())
            .child(day.day().to_string());
        let name = day.format("%d/%m/%Y").to_string();
        Press::new(SharedString::from(format!("day-{name}")), name)
            .toggle(Role::Button, selected)
            .radius(COMPACT_HEIGHT * 0.5)
            .on_click(Some(Rc::new(pick)))
            .render(window, cx)
            .group("day")
            .justify_center()
            .w(pt(DAY_CELL))
            .h(pt(COMPACT_HEIGHT + 2.0))
            .role_text(TextRole::Label)
            .text_color(ink)
            .child(circle)
    }

    fn month(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let title = |name: &'static str| {
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(pt(DAY_CELL))
                .h(pt(20.0))
                .role_text(TextRole::Caption)
                .text_color(pal.text_muted)
                .child(name)
        };
        let weeks: Vec<Div> = date_pick::month_grid(self.draft.month)
            .chunks(7)
            .map(|week| {
                let days: Vec<_> = week.iter().map(|day| self.day(*day, window, cx).into_any_element()).collect();
                div().flex().children(days)
            })
            .collect();
        div().flex().flex_col().child(div().flex().children(date_pick::WEEKDAYS.map(title))).children(weeks)
    }
}

fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

impl Render for DateEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let mut chips = div().flex().flex_wrap().gap_x(pt(4.0)).gap_y(pt(8.0));
        for (index, (label, date)) in date_pick::quick_picks(today()).into_iter().enumerate() {
            let selected = self.draft.day() == Some(date);
            let pick = cx.listener(move |view, _, window, cx| {
                let moment = view.draft.at_kept_time(date);
                view.pick(Some(moment), window, cx);
            });
            chips = chips.child(Chip::new(("date-quick", index), label, selected).on_click(pick));
        }
        if let Some(clear) = self.clear.clone().filter(|_| self.draft.moment().is_some()) {
            let empty = cx.listener(|view, _, window, cx| view.pick(None, window, cx));
            chips = chips.child(Chip::new("date-clear", clear, false).on_click(empty));
        }
        let turn = |forward: bool| {
            cx.listener(move |view: &mut Self, _: &gpui::ClickEvent, _, cx| {
                view.draft.turn_month(forward);
                cx.notify();
            })
        };
        let title = div().flex_1().text_color(pal.text_primary).child(date_pick::month_title(self.draft.month));
        let header = div()
            .flex()
            .items_center()
            .gap(pt(4.0))
            .role_text(TextRole::Body)
            .child(title)
            .child(IconButton::new("date-before", lucide::CHEVRON_LEFT, "Tháng trước").on_click(turn(false)))
            .child(IconButton::new("date-after", lucide::CHEVRON_RIGHT, "Tháng sau").on_click(turn(true)));
        let clock = div()
            .flex()
            .items_center()
            .gap(pt(4.0))
            .child(div().role_text(TextRole::Label).text_color(pal.text_secondary).child("Giờ"))
            .child(div().flex_1().child(TextField::new(&self.time, "Giờ hoặc ngày giờ").tight()));
        let month = self.month(window, cx);
        div()
            .flex()
            .flex_col()
            .w(pt(DATE_EDITOR_WIDTH))
            .gap(pt(8.0))
            .child(chips)
            .child(header)
            .child(month)
            .child(clock)
            .child(div().role_text(TextRole::Caption).text_color(pal.text_muted).child(self.draft.time_hint(today())))
    }
}
