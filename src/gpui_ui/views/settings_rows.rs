//! What the pages of the settings window are made of: headings, cards and rows.

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, AnyElement, App, ClickEvent, Context, Div, Entity, Hsla, InteractiveElement, IntoElement,
    ParentElement, SharedString, Stateful, Styled, Window,
};
use gpui_component::input::InputState;

use super::settings::SettingsWindow;
use crate::app_core::model::settings_page::{Choice, Slider as SliderRow, Switch};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::select::Select;
use crate::gpui_ui::components::slider::Slider;
use crate::gpui_ui::components::toggle::Toggle;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::type_scale::TextRole;

/// Least height of a line with a control in it.
pub(super) const LINE: f32 = 30.0;
/// Least width of the text at the left of a control.
const START_LEAST: f32 = 96.0;
/// Between the rows of a card that no line parts.
pub(super) const ROW_GAP: f32 = 6.0;

/// Handler for a component that is given only the window and the app.
pub(super) fn act<A: 'static>(
    cx: &Context<SettingsWindow>,
    action: impl Fn(&mut SettingsWindow, A, &mut Window, &mut Context<SettingsWindow>) + 'static,
) -> impl Fn(A, &mut Window, &mut App) + 'static {
    let view = cx.entity();
    move |value, window, cx| view.update(cx, |view, cx| action(view, value, window, cx))
}

pub(super) fn body(text: impl Into<SharedString>) -> Div {
    div().role_text(TextRole::Body).child(text.into())
}

pub(super) fn label(text: impl Into<SharedString>) -> Div {
    div().role_text(TextRole::Label).child(text.into())
}

pub(super) fn caption(text: impl Into<SharedString>, cx: &App) -> Div {
    div().role_text(TextRole::Caption).text_color(palette(cx).text_muted).child(text.into())
}

/// A title with a line about it below.
pub(super) fn titled(title: impl Into<SharedString>, detail: impl Into<SharedString>, cx: &App) -> Div {
    div().flex().flex_col().flex_1().min_w_0().gap(pt(ROW_GAP)).child(body(title)).child(caption(detail, cx))
}

/// Line with `start` at its left and `end` at its right, or below it when there is no room beside.
pub(super) fn line(start: impl IntoElement, end: impl IntoElement) -> Div {
    let start = div().flex_1().min_w(pt(START_LEAST)).child(start);
    let end = div().flex().items_center().gap(pt(8.0)).max_w_full().child(end);
    div().flex().flex_wrap().items_center().justify_between().gap(pt(8.0)).min_h(pt(LINE)).child(start).child(end)
}

pub(super) fn divider(cx: &App) -> Div {
    let pal = palette(cx);
    div().flex_none().h(pt(1.0)).my(pt(12.0)).bg(pal.border.opacity(if pal.is_dark { 0.50 } else { 0.45 }))
}

/// `rows` in a card, parted by lines.
pub(super) fn rows(rows: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    parted(card(cx), rows, cx)
}

/// `rows` in `body`, parted by lines.
pub(super) fn parted(mut body: Div, rows: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    for (index, row) in rows.into_iter().enumerate() {
        body = body.when(index > 0, |el| el.child(divider(cx))).child(row);
    }
    body
}

pub(super) fn card(cx: &App) -> Div {
    let pal = palette(cx);
    div()
        .flex()
        .flex_col()
        .px(pt(15.0))
        .py(pt(11.0))
        .bg(pal.bg_elevated)
        .border(pt(1.0))
        .border_color(pal.border.opacity(if pal.is_dark { 0.85 } else { 0.78 }))
        .rounded(pt(12.0))
        .text_color(pal.text_primary)
}

pub(super) fn button(id: &'static str, text: impl Into<SharedString>) -> FormButton {
    FormButton::filled(id, text).role(TextRole::Label).height(LINE)
}

pub(super) fn main_button(id: &'static str, text: impl Into<SharedString>) -> FormButton {
    FormButton::primary(id, text, true).role(TextRole::Label).height(LINE)
}

/// Button for something that takes data or a protection away.
pub(super) fn danger_button(id: &'static str, text: &'static str) -> FormButton {
    FormButton::soft_danger(id, text).role(TextRole::Label).height(LINE)
}

/// Button that stands out less than [`main_button`].
pub(super) fn accent_button(id: impl Into<gpui::ElementId>, text: &'static str) -> FormButton {
    FormButton::accent(id, text).role(TextRole::Label).height(LINE)
}

/// Button that is one of a few values, tinted while it is the one in use.
pub(super) fn pill(
    name: impl Into<SharedString>,
    chosen: bool,
    hint: Option<&'static str>,
    pick: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let pal = palette(cx);
    let plain = if pal.is_dark { pal.bg_hover } else { pal.bg_input_track };
    let accent = if pal.is_dark { pal.primary_hover } else { pal.primary };
    let name = name.into();
    Press::new(name.clone(), name.clone())
        .toggle(gpui::accesskit::Role::RadioButton, chosen)
        .tooltip(hint.map(Into::into))
        .radius(8.0)
        .on_click(Some(std::rc::Rc::new(pick)))
        .render(window, cx)
        .h(pt(28.0))
        .px(pt(9.0))
        .border(pt(1.0))
        .whitespace_nowrap()
        .role_text(TextRole::Label)
        .map(|el| match chosen {
            true => el.bg(pal.bg_selected).border_color(pal.primary).text_color(accent),
            false => el.bg(plain).border_color(pal.border).text_color(pal.text_primary),
        })
        .child(name)
}

/// Ring of a choice, `radius` points wide, with a dot in it when it is the one in use.
pub(super) fn ring(chosen: bool, radius: f32, cx: &App) -> Div {
    let pal = palette(cx);
    let (width, ink): (f32, Hsla) = if chosen { (1.5, pal.primary) } else { (1.2, pal.border) };
    let dot = div().size(pt(radius)).rounded(pt(radius * 0.5)).bg(pal.primary);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(radius * 2.0 + width))
        .rounded(pt(radius + width * 0.5))
        .border(pt(width))
        .border_color(ink)
        .when(chosen, |el| el.child(dot))
}

impl SettingsWindow {
    /// Mark for the search of the window, which scrolls to the row called `title`.
    pub(super) fn anchor(&self, title: &'static str) -> impl IntoElement {
        let (target, scroll) = (self.target.clone(), self.scroll.clone());
        let find = move |bounds: gpui::Bounds<gpui::Pixels>, window: &mut Window, cx: &mut App| {
            if target.get() != Some(title) {
                return;
            }
            target.set(None);
            let mut offset = scroll.offset();
            offset.y -= bounds.top() - scroll.bounds().top();
            let scroll = scroll.clone();
            window.defer(cx, move |window, _| {
                scroll.set_offset(offset);
                window.refresh();
            });
        };
        canvas(find, |_, _, _, _| ()).absolute().top_0().left_0().size_0()
    }

    /// Heading of a card, with `badge` at its right.
    pub(super) fn heading(
        &self,
        title: &'static str,
        detail: Option<&'static str>,
        badge: Option<&'static str>,
        cx: &App,
    ) -> Div {
        let pal = palette(cx);
        let badge = badge.map(|badge| {
            caption(badge, cx)
                .flex()
                .items_center()
                .h(pt(29.0))
                .my(pt(-6.0))
                .px(pt(6.0))
                .bg(pal.bg_elevated)
                .border(pt(1.0))
                .border_color(pal.border.opacity(0.8))
                .rounded(pt(6.0))
        });
        let top = div().flex().items_center().justify_between().min_h(pt(LINE)).child(label(title)).children(badge);
        div()
            .relative()
            .flex()
            .flex_col()
            .pb(pt(12.0))
            .gap(pt(8.0))
            .text_color(pal.text_primary)
            .child(self.anchor(title))
            .child(top)
            .children(detail.map(|detail| caption(detail, cx)))
    }

    /// Heading and card.
    pub(super) fn section(&self, title: &'static str, detail: Option<&'static str>, card: Div, cx: &App) -> Div {
        div().flex().flex_col().child(self.heading(title, detail, None, cx)).child(card)
    }

    pub(super) fn switch(&self, switch: Switch, cx: &Context<Self>) -> AnyElement {
        let on = switch.is_on(self.settings.read(cx));
        self.toggle_row(switch.title(), switch.detail(), on, move |view, on, _, cx| view.flip(switch, on, cx), cx)
    }

    pub(super) fn toggle_row(
        &self,
        title: &'static str,
        detail: Option<&'static str>,
        on: bool,
        change: impl Fn(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> AnyElement {
        let detail = detail.filter(|detail| !detail.is_empty());
        let text = div().flex().flex_col().flex_1().min_w_0().gap(pt(8.0)).child(body(title));
        let text = text.children(detail.map(|detail| caption(detail, cx)));
        let row = line(text, Toggle::switch(title, title, on, act(cx, change)));
        row.relative().child(self.anchor(title)).into_any_element()
    }

    /// The options of `choice` below each other.
    pub(super) fn options(&self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pal = palette(cx);
        let chosen = choice.chosen(self.settings.read(cx));
        let options = choice.options().into_iter().enumerate();
        let options = options.map(|(option, title)| {
            let detail = choice.option_detail(option).filter(|detail| !detail.is_empty());
            let selected = chosen == Some(option);
            let pick = cx.listener(move |view, _: &ClickEvent, _, cx| view.pick(choice, option, cx));
            let text = div().flex().flex_col().flex_1().min_w_0().gap(pt(2.0)).child(body(title));
            let circle = div().flex().flex_none().items_center().justify_center().w(pt(18.0)).h(pt(20.0));
            Press::new(title, title)
                .toggle(gpui::accesskit::Role::RadioButton, selected)
                .radius(6.0)
                .on_click(Some(std::rc::Rc::new(pick)))
                .render(window, cx)
                .w_full()
                .min_h(pt(LINE))
                .gap(pt(10.0))
                .hover(|style| style.bg(pal.bg_hover))
                .child(self.anchor(title))
                .child(circle.child(ring(selected, 7.0, cx)))
                .child(text.children(detail.map(|detail| caption(detail, cx))))
                .into_any_element()
        });
        options.collect()
    }

    /// `choice` as a dropdown list at the right of its title.
    pub(super) fn dropdown(&self, choice: Choice, width: f32, cx: &Context<Self>) -> AnyElement {
        let chosen = choice.chosen(self.settings.read(cx)).unwrap_or(usize::MAX);
        let pick = act(cx, move |view, option, _, cx| view.pick(choice, option, cx));
        let list =
            Select::new(choice.title(), choice.title(), choice.options(), chosen, width.min(self.card), pick).filled();
        line(body(choice.title()), list).relative().child(self.anchor(choice.title())).into_any_element()
    }

    pub(super) fn slider(&self, slider: SliderRow, enabled: bool, cx: &Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let settings = self.settings.read(cx);
        let (low, high, step) = slider.range();
        let whole = (high - low).max(f32::EPSILON);
        let part = (slider.value(settings) - low) / whole;
        let ink = if enabled { pal.text_secondary } else { pal.text_muted };
        let value = label(slider.text(settings)).text_color(ink);
        let value = div()
            .flex()
            .items_center()
            .justify_center()
            .w(pt(56.0))
            .h(pt(22.0))
            .bg(pal.bg_input_track)
            .border(pt(1.0))
            .border_color(pal.border.opacity(0.75))
            .rounded(pt(6.0))
            .child(value);
        let slide = act(cx, move |view, part, window, cx| view.slide(slider, part, window, cx));
        let control = Slider::new(slider.title(), slider.title(), part, slide).step(step / whole);
        let control = control.enabled(enabled).room(self.card - 66.0);
        let end = div().flex().items_center().gap(pt(10.0)).child(control).child(value);
        line(label(slider.title()), end).relative().child(self.anchor(slider.title())).into_any_element()
    }

    /// Text field below its name.
    pub(super) fn named_field(name: &'static str, field: &Entity<InputState>) -> Div {
        let field = TextField::new(field, name).height(LINE).tight();
        div().flex().flex_col().gap(pt(8.0)).child(label(name)).child(field)
    }

    /// Folder shown in as much room as there is, whole when pointed at.
    pub(super) fn path_line(id: &'static str, path: String, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = caption(path.clone(), cx).id(id).truncate();
        crate::gpui_ui::components::tooltip::attach(text, id.into(), path.into(), window, cx)
    }
}
