//! Small windows about reminders of messages: when to remind, and which there are.

use gpui::{
    div, AppContext, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::message_ops::MessageAsk;
use super::message_windows::WindowClosed;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::text::{written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, view_size};
use crate::login::unix_now;
use crate::scheduler::parse_custom_schedule_input;
use crate::ui_core::lucide;
use crate::ui_core::schedule;
use crate::ui_core::type_scale::TextRole;

const PICKER_WIDTH: f32 = 328.0;
const LIST_WIDTH: f32 = 392.0;
const LIST_HEIGHT: f32 = 320.0;
const LEAST_LIST: (f32, f32) = (380.0, 200.0);

/// Asks when to remind the user of a message.
pub struct ReminderWindow {
    workspace: Entity<Workspace>,
    preview: String,
    custom: Entity<InputState>,
    focus: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<WindowClosed> for ReminderWindow {}

impl ReminderWindow {
    /// Takes the focus.
    pub fn new(preview: String, workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let custom = cx.new(|cx| InputState::new(window, cx).placeholder(schedule::REMINDER_HINT));
        let entered = cx.subscribe(&custom, |view, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                view.save_typed(cx);
            }
        });
        let followed = cx.observe(&workspace, |_, page, cx| {
            if !page.read(cx).asks_reminder() {
                cx.emit(WindowClosed);
            }
        });
        Self { workspace, preview, custom, focus, _subscriptions: [entered, followed] }
    }

    fn save(&self, at: i64, cx: &mut Context<Self>) {
        self.workspace.update(cx, |page, cx| page.remind_at(at, &self.preview, cx));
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

    /// Field of the time.
    pub fn custom(&self) -> &Entity<InputState> {
        &self.custom
    }
}

impl Render for ReminderWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let about = div().role_text(TextRole::Label).italic().text_color(pal.text_primary);
        let quick = schedule::reminder_times(unix_now()).into_iter().enumerate().map(|(at, (label, _))| {
            let button = FormButton::raised(("reminder-quick", at), label).align_left().width(290.0).height(28.0);
            button
                .on_click(cx.listener(move |view, _, _, cx| view.save(schedule::reminder_times(unix_now())[at].1, cx)))
        });
        let quick: Vec<_> = quick.collect();
        let save = FormButton::raised("reminder-save", "Lưu").height(27.0);
        let save = save.on_click(cx.listener(|view, _, _, cx| view.save_typed(cx)));
        let own = div().flex_none().role_text(TextRole::Label).text_color(pal.text_secondary).child("Tuỳ chọn:");
        let field = TextField::new(&self.custom, "Giờ nhắc tuỳ chọn").height(27.0).tight();
        let own = div().flex().items_center().gap(pt(8.0)).child(own);
        let own = own.child(div().w(pt(170.0)).child(field)).child(save);
        let list = FormButton::raised("reminder-list", "Danh sách nhắc").height(27.0);
        let list = list.on_click(cx.listener(|view, _, _, cx| {
            view.workspace.update(cx, |_, cx| cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Reminders)));
        }));
        let close = FormButton::raised("reminder-close", "Đóng").height(27.0);
        let close = close.on_click(cx.listener(|_, _, _, cx| cx.emit(WindowClosed)));
        let content = div()
            .flex()
            .flex_col()
            .gap(pt(6.0))
            .child(about.mb(pt(6.0)).child(written(schedule::quoted(&self.preview))))
            .children(quick)
            .child(own.mt(pt(4.0)))
            .child(div().flex().gap(pt(8.0)).mt(pt(4.0)).child(list).child(close));
        let shut = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        let card = FloatingWindow::new("reminder-window", schedule::REMINDER_TITLE, content, shut);
        card.as_wide_as(PICKER_WIDTH).without_cross().track_focus(&self.focus)
    }
}

/// The reminders of the account.
pub struct RemindersWindow {
    workspace: Entity<Workspace>,
    focus: FocusHandle,
    _followed: Subscription,
}

impl EventEmitter<WindowClosed> for RemindersWindow {}

impl RemindersWindow {
    /// Takes the focus.
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let followed = cx.observe(&workspace, |_, _, cx| cx.notify());
        Self { workspace, focus, _followed: followed }
    }
}

impl Render for RemindersWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let items = self.workspace.read(cx).planned().model.reminder_items.clone();
        let now = unix_now();
        let none = items.is_empty().then(|| {
            let text = div().role_text(TextRole::Label).text_color(pal.text_secondary);
            text.child(schedule::NO_REMINDERS)
        });
        let rows = items.iter().map(|item| {
            let (text, when) = schedule::reminder_lines(item, now);
            let (thread, msg, id) = (item.thread_id.clone(), item.msg_id.clone(), item.id);
            let look = FormButton::raised(("reminder-open", id as u64), "Xem").small();
            let look = look.on_click(cx.listener(move |view, _, _, cx| {
                view.workspace.update(cx, |page, cx| page.open_reminder(&thread, &msg, cx));
                cx.emit(WindowClosed);
            }));
            let drop = FormButton::raised(("reminder-drop", id as u64), "Xoá").small().glyph(lucide::TRASH_2);
            let drop = drop.on_click(cx.listener(move |view, _, _, cx| {
                view.workspace.update(cx, |page, cx| page.drop_reminder(id, cx));
            }));
            let line = |text: String| div().w_full().role_text(TextRole::Label).child(written(text));
            let words = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(pt(6.0))
                .child(line(text).text_color(pal.text_primary))
                .child(line(when).text_color(pal.text_secondary));
            let row = div().flex().items_center().gap(pt(8.0)).child(words).child(look).child(drop);
            div().flex().flex_col().flex_none().gap(pt(8.0)).child(row).child(div().h(pt(1.0)).bg(pal.border))
        });
        let rows: Vec<_> = rows.collect();
        let height = LIST_HEIGHT.min(view_size(window).1 - 140.0);
        let list = div().id("reminders").flex().flex_col().gap(pt(8.0)).max_h(pt(height)).min_h_0().overflow_y_scroll();
        let close = FormButton::raised("reminders-close", "Đóng").height(27.0);
        let close = close.on_click(cx.listener(|_, _, _, cx| cx.emit(WindowClosed)));
        let content = div().flex().flex_col().min_h_0().gap(pt(10.0)).children(none).child(list.children(rows));
        let content = content.child(div().flex().child(close));
        let shut = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        let card = FloatingWindow::new("reminders-window", schedule::reminders_title(items.len()), content, shut);
        card.as_wide_as(LIST_WIDTH).resizable(LEAST_LIST).without_cross().track_focus(&self.focus)
    }
}
