//! Window that schedules the text of the message box, and lists what waits to be sent.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    div, AppContext, Context, Div, Entity, EventEmitter, FocusHandle, Hsla, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState, Textarea, TextareaState};
use gpui_component::FocusTrapElement;

use super::message_windows::WindowClosed;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, schedule_scrim, view_size, Palette};
use crate::login::unix_now;
use crate::scheduler::{parse_custom_schedule_input, ScheduledMessage};
use crate::text_norm::truncate_chars;
use crate::ui_core::lucide;

use crate::ui_core::schedule;
use crate::ui_core::type_scale::TextRole;

/// Lines of text shown before it scrolls.
const LINES: (usize, usize) = (3, 8);
const LIST_HEIGHT: f32 = 150.0;
const SAVE_WIDTH: f32 = 114.0;

pub struct ScheduleWindow {
    workspace: Entity<Workspace>,
    text: Entity<TextareaState>,
    custom: Entity<InputState>,
    focus: FocusHandle,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<WindowClosed> for ScheduleWindow {}

impl ScheduleWindow {
    /// Takes the focus.
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page = workspace.read(cx);
        let (shown, time) = (page.compose_text().to_owned(), page.planned().custom.clone());
        let text = cx.new(|cx| {
            let field = TextareaState::new(window, cx).auto_grow(LINES.0, LINES.1);
            let mut field = field.placeholder(schedule::TEXT_HINT);
            put_text(&mut field, shown, window, cx);
            field.focus(window, cx);
            field
        });
        let custom = cx.new(|cx| {
            let mut field = InputState::new(window, cx).placeholder(schedule::CUSTOM_HINT);
            field.set_value(time, window, cx);
            field
        });
        let typed = cx.subscribe(&text, |view, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                view.hand_text_over(cx);
            }
        });
        let timed = cx.subscribe(&custom, |view, field, event, cx| match event {
            InputEvent::Change => {
                let time = field.read(cx).value().to_string();
                view.workspace.update(cx, |page, _| page.planned.custom = time);
            }
            InputEvent::PressEnter { .. } => view.save_typed(cx),
            InputEvent::Focus | InputEvent::Blur => {}
        });
        let followed = cx.observe_in(&workspace, window, |view, page, window, cx| view.follow(&page, window, cx));
        Self { workspace, text, custom, focus: cx.focus_handle(), _subscriptions: [typed, timed, followed] }
    }

    /// The box holds what is typed here.
    fn hand_text_over(&self, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value().to_string();
        self.workspace.update(cx, |page, cx| page.type_scheduled(text, cx));
    }

    /// The main screen changed what the fields hold, or closed this window.
    fn follow(&mut self, page: &Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) {
        let page = page.read(cx);
        if !page.planned().scheduling {
            return cx.emit(WindowClosed);
        }
        let (text, time) = (page.compose_text().to_owned(), page.planned().custom.clone());
        if self.text.read(cx).value().as_ref() != text && !self.text.read(cx).is_composing() {
            self.text.update(cx, |field, cx| put_text(field, text, window, cx));
        }
        if self.custom.read(cx).value().as_ref() != time {
            self.custom.update(cx, |field, cx| field.set_value(time, window, cx));
        }
        cx.notify();
    }

    fn save(&self, at: i64, cx: &mut Context<Self>) {
        self.hand_text_over(cx);
        self.workspace.update(cx, |page, cx| page.schedule_for(at, cx));
    }

    fn save_typed(&self, cx: &mut Context<Self>) {
        match parse_custom_schedule_input(&self.custom.read(cx).value(), unix_now()) {
            Ok(at) => self.save(at, cx),
            Err(why) => {
                let told = format!("⚠️ {why}");
                self.workspace.update(cx, |_, cx| cx.emit(WorkspaceEvent::Warned(told)));
            }
        }
    }

    /// Field of the message.
    pub fn text(&self) -> &Entity<TextareaState> {
        &self.text
    }

    /// Field of the time.
    pub fn custom(&self) -> &Entity<InputState> {
        &self.custom
    }

    fn row(&self, item: &ScheduledMessage, cx: &Context<Self>) -> Div {
        let pal = palette(cx);
        let (heading, text) = schedule::waiting_lines(item);
        let button = |name: &'static str, text| FormButton::raised((name, item.id as u64), text).small();
        let id = item.id;
        let send = button("scheduled-send", "Gửi ngay").on_click(cx.listener(move |view, _, _, cx| {
            view.workspace.update(cx, |page, cx| page.send_scheduled_now(id, cx));
        }));
        let edited = item.clone();
        let edit = button("scheduled-edit", "Sửa").on_click(cx.listener(move |view, _, window, cx| {
            view.workspace.update(cx, |page, cx| page.edit_scheduled(&edited, cx));
            view.text.update(cx, |field, cx| field.focus(window, cx));
        }));
        let cancel = button("scheduled-cancel", "Hủy").on_click(cx.listener(move |view, _, _, cx| {
            view.workspace.update(cx, |page, cx| page.cancel_scheduled(id, cx));
        }));
        let line = |text: String| div().w_full().truncate().role_text(TextRole::Label).child(written(text));
        panel(&pal, pal.border)
            .px(pt(9.0))
            .py(pt(6.0))
            .items_center()
            .gap(pt(8.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(pt(6.0))
                    .child(line(heading).text_color(pal.primary_hover))
                    .child(line(text).text_color(pal.text_primary))
                    .children((!item.error_msg.is_empty()).then(|| {
                        let why = div().w_full().role_text(TextRole::Label).text_color(pal.warning_fg);
                        why.child(written(item.error_msg.clone()))
                    })),
            )
            .children([send, edit, cancel])
    }
}

/// Show `text` with the text cursor at its end.
fn put_text(field: &mut TextareaState, text: String, window: &mut Window, cx: &mut Context<TextareaState>) {
    let end = text.len();
    field.set_value(text, window, cx);
    field.set_selected_range(end..end, cx);
}

/// Framed row on the card.
fn panel(pal: &Palette, border: Hsla) -> Div {
    div().flex().flex_none().bg(pal.bg_input).border(pt(1.0)).border_color(border).rounded(pt(8.0))
}

impl Render for ScheduleWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let page = self.workspace.read(cx);
        let changing = page.compose.model.scheduled_id().is_some();
        let target = page.data.selected().map(|open| (open.is_group, truncate_chars(&open.name, 38).into_owned()));
        let waiting = page.planned().model.scheduled_items.clone();
        let label = |text: &'static str| {
            div().flex_none().role_text(TextRole::Label).text_color(pal.text_secondary).child(text)
        };
        let line = || div().flex_none().h(pt(1.0)).bg(pal.border);

        let close = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        let cross = Press::new("schedule-close", "Đóng (Esc)").radius(7.0).tooltip(Some("Đóng (Esc)".into()));
        let cross = cross.on_click(Some(Rc::new(close))).render(window, cx);
        let cross = cross
            .flex_none()
            .justify_center()
            .size(pt(28.0))
            .text_color(pal.text_secondary)
            .hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
            .child(icon(lucide::X, 14.0));
        let title = div().flex().flex_1().min_w_0().items_center().gap(pt(5.0)).role_text(TextRole::Title);
        let title = title
            .text_color(pal.text_primary)
            .child(icon(lucide::CALENDAR_CLOCK, crate::ui_core::type_scale::size(TextRole::Title)))
            .child(div().min_w_0().truncate().child(schedule::TITLE));
        let header = div().flex().flex_none().items_center().child(title).child(cross);

        let notice = div()
            .flex_none()
            .px(pt(11.0))
            .py(pt(8.0))
            .bg(pal.warning_bg)
            .border(pt(1.2))
            .border_color(pal.warning_border)
            .rounded(pt(8.0))
            .role_text(TextRole::Label)
            .text_color(pal.warning_fg)
            .child(written(schedule::ONLY_WHILE_RUNNING));
        let target = target.map(|(is_group, name)| {
            let glyph = icon(if is_group { lucide::USERS } else { lucide::USER }, 13.0);
            panel(&pal, pal.border)
                .mb(pt(8.0))
                .px(pt(11.0))
                .h(pt(34.0))
                .items_center()
                .gap(pt(6.0))
                .role_text(TextRole::Label)
                .text_color(pal.text_secondary)
                .child(glyph)
                .child(schedule::target_label(is_group))
                .child(div().min_w_0().truncate().text_color(pal.primary_hover).child(name))
        });
        let text = Textarea::new(&self.text).appearance(false).aria_label("Nội dung tin nhắn hẹn giờ");
        let text = panel(&pal, pal.border)
            .rounded(pt(9.0))
            .px(pt(3.0))
            .child(div().w_full().role_text(TextRole::Body).text_color(pal.text_primary).child(text));
        let quick = schedule::quick_times(unix_now()).into_iter().enumerate().map(|(at, quick)| {
            let button = FormButton::plain(("schedule-quick", at), quick.label).role(TextRole::Label).height(32.0);
            let button = button.tooltip(quick.hint).full_width().on_click(cx.listener(move |view, _, _, cx| {
                let now = schedule::quick_times(unix_now());
                view.save(now[at].at, cx);
            }));
            div().flex_1().min_w_0().child(button)
        });
        let quick: Vec<_> = quick.collect();
        let save = FormButton::primary("schedule-save", schedule::save_text(changing), true);
        let save = save.role(TextRole::Label).width(SAVE_WIDTH).height(34.0);
        let save = if changing { save } else { save.letter(lucide::CALENDAR_CLOCK) };
        let save = save.on_click(cx.listener(|view, _, _, cx| view.save_typed(cx)));
        let time = TextField::new(&self.custom, "Giờ gửi tùy chỉnh").height(34.0);
        let time = div().flex().flex_none().gap(pt(8.0)).child(div().flex_1().min_w_0().child(time));
        let time = time.child(div().flex_none().child(save));

        let list = (!waiting.is_empty()).then(|| {
            let title = div().flex_none().role_text(TextRole::Label).text_color(pal.text_primary);
            let rows = waiting.iter().map(|item| self.row(item, cx));
            let rows: Vec<_> = rows.collect();
            let rows = div().flex().flex_col().gap(pt(10.0)).children(rows);
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(pt(10.0))
                .pt(pt(12.0))
                .child(line())
                .child(title.child(schedule::waiting_title(waiting.len())))
                .child(div().id("scheduled").max_h(pt(LIST_HEIGHT)).overflow_y_scroll().child(rows))
        });

        let view = view_size(window);
        let width = (view.0 - 48.0).clamp(380.0, 520.0);
        let card = div()
            .id("schedule-card")
            .flex()
            .flex_col()
            .w(pt(width))
            .max_h(pt(view.1 - 16.0))
            .overflow_y_scroll()
            .px(pt(19.0))
            .py(pt(15.0))
            .gap(pt(9.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(14.0))
            .shadow(popup_shadow(&pal, window))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(header)
            .child(line())
            .child(notice.my(pt(4.0)))
            .children(target)
            .child(label(schedule::TEXT_LABEL))
            .child(text)
            .child(label(schedule::QUICK_LABEL).mt(pt(6.0)))
            .child(div().flex().flex_none().gap(pt(6.0)).children(quick))
            .child(label(schedule::CUSTOM_LABEL).mt(pt(6.0)))
            .child(time)
            .children(list);
        div()
            .id("schedule-window")
            .role(Role::Dialog)
            .aria_label(schedule::TITLE)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(schedule_scrim(&pal))
            .occlude()
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(WindowClosed)))
            .child(card)
            .focus_trap("schedule-window-focus", &self.focus)
    }
}
