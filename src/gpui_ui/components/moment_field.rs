//! A day and a time side by side: the day opens a calendar, the time is typed.

use std::rc::Rc;

use gpui::{
    div, AnyElement, App, AppContext, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement,
    Render, RenderOnce, SharedString, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::Selectable;

use super::date_editor::{DateEditor, DatePicked, DATE_EDITOR_WIDTH};
use super::field::TextField;
use super::popup::popover;
use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::date_pick::{compose, default_time, initial_time, parse_field, parse_time};
use crate::ui_core::lucide;
use crate::ui_core::task_words::long_date;
use crate::ui_core::type_scale::TextRole;

/// Height of a field, as that of a text field.
const HEIGHT: f32 = 32.0;
const TIME_WIDTH: f32 = 84.0;
/// Shown while no day is picked.
const NO_DAY: &str = "Chọn ngày";

/// Emits [`DatePicked`] when the moment changes.
pub struct MomentField {
    /// The moment in the format of a date field; empty while none is picked.
    text: String,
    editor: Entity<DateEditor>,
    time: Entity<InputState>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<DatePicked> for MomentField {}

impl MomentField {
    pub fn new(text: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| DateEditor::new(text, None, window, cx));
        let shown = initial_time(text).format("%H:%M").to_string();
        let time = cx.new(|cx| {
            let mut field = InputState::new(window, cx).placeholder("08:30");
            field.set_value(shown, window, cx);
            field
        });
        let picked = cx.subscribe_in(&editor, window, |view, _, DatePicked(text), window, cx| {
            let text = view.at_typed_time(text, cx);
            view.show(text.clone(), window, cx);
            cx.emit(DatePicked(text));
        });
        let typed = cx.subscribe_in(&time, window, |view, field, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                let typed = field.read(cx).value().to_string();
                view.typed(&typed, window, cx);
            }
        });
        Self { text: text.to_owned(), editor, time, _subscriptions: [picked, typed] }
    }

    /// The first day that is picked gets the time that stands beside it, unless one came with it.
    fn at_typed_time(&self, picked: &str, cx: &App) -> String {
        match parse_field(picked) {
            Some(moment) if self.text.is_empty() && moment.time() == default_time() => {
                compose(moment.date(), &self.time.read(cx).value(), default_time())
            }
            _ => picked.to_owned(),
        }
    }

    /// Show the moment `text`, which was picked elsewhere.
    pub fn show(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.follow(&text, window, cx));
        if let Some(moment) = parse_field(&text) {
            let time = self.time.read(cx).value().to_string();
            // What is being typed stays as it is while it means the same.
            if parse_time(&time) != Some(moment.time()) {
                let time = moment.format("%H:%M").to_string();
                self.time.update(cx, |field, cx| field.set_value(time, window, cx));
            }
        }
        self.text = text;
        cx.notify();
    }

    fn typed(&mut self, typed: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(moment), Some(_)) = (parse_field(&self.text), parse_time(typed)) else { return };
        let text = compose(moment.date(), typed, default_time());
        if text != self.text {
            self.text.clone_from(&text);
            self.editor.update(cx, |editor, cx| editor.follow(&text, window, cx));
            cx.emit(DatePicked(text));
            cx.notify();
        }
    }
}

/// The day, which opens the calendar.
#[derive(IntoElement)]
struct Day {
    text: SharedString,
    is_picked: bool,
    open: bool,
}

impl Selectable for Day {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for Day {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let nothing: ClickHandler = Rc::new(|_, _, _| {});
        let ink = if self.is_picked { pal.text_primary } else { pal.text_muted };
        Press::new("moment-day", format!("Ngày: {}", self.text))
            .radius(8.0)
            .expanded(self.open)
            .on_click(Some(nothing))
            .render(window, cx)
            .w_full()
            .h(pt(HEIGHT))
            .px(pt(9.0))
            .gap(pt(8.0))
            .bg(pal.bg_input)
            .border(pt(1.0))
            .border_color(if self.open { pal.primary } else { pal.border })
            .hover(|style| style.border_color(pal.primary))
            .role_text(TextRole::Body)
            .text_color(ink)
            .child(icon(lucide::CALENDAR, 14.0).text_color(pal.text_muted))
            .child(div().min_w_0().truncate().child(self.text))
    }
}

impl Render for MomentField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let moment = parse_field(&self.text);
        let text = moment.map_or_else(|| NO_DAY.to_owned(), |moment| long_date(moment.date()));
        let day = Day { text: text.into(), is_picked: moment.is_some(), open: false };
        let editor = self.editor.clone();
        let rows = move |_: &super::popup::Close, _: &mut Window, _: &mut App| -> Vec<AnyElement> {
            vec![editor.clone().into_any_element()]
        };
        let day = popover("moment-calendar", day, DATE_EDITOR_WIDTH, rows);
        let clock = icon(lucide::CLOCK, 14.0).text_color(pal.text_muted);
        let time = TextField::new(&self.time, "Giờ").height(HEIGHT).tight().suffix(clock);
        div()
            .id("moment-field")
            .flex()
            .items_center()
            .gap(pt(8.0))
            .child(div().flex_1().min_w_0().child(day))
            .child(div().flex_none().w(pt(TIME_WIDTH)).child(time))
    }
}
