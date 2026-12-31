//! "Nhắc hẹn chung": a reminder that everybody in the open conversation gets.

use chrono::Local;
use gpui::{
    div, AppContext, Context, ElementId, Entity, EventEmitter, FocusHandle, Focusable, IntoElement,
    ParentElement, Render, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::chat_tools::{ToolAnswer, Waiting};
use super::form_parts::{about, buttons, chips, field_name, named_field, room_for};
use super::message_windows::WindowClosed;
use super::shared_cards::{fault_line, trouble_notice};
use super::workspace::Workspace;
use crate::app_core::model::chat_tools::{moments, ReminderForm};
use crate::gpui_ui::components::button::Button;
use crate::gpui_ui::components::chip::Chip;
use crate::gpui_ui::components::date_editor::DatePicked;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::moment_field::MomentField;
use crate::gpui_ui::theme::pt;
use crate::shared_reminder::Repeat;
use crate::ui_core::date_pick::format_field;
use crate::zalo_tools::{Place, ToolJob, Trouble};

const WIDTH: f32 = 420.0;

pub struct SharedReminderDialog {
    workspace: Entity<Workspace>,
    place: Place,
    form: ReminderForm,
    title: Entity<InputState>,
    at: Entity<MomentField>,
    fault: Option<&'static str>,
    trouble: Option<Trouble>,
    waiting: Option<Waiting>,
    focus: FocusHandle,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<WindowClosed> for SharedReminderDialog {}

impl SharedReminderDialog {
    /// Takes the focus. `form` has what is known already: a reminder that is changed brings its own.
    pub fn new(
        form: ReminderForm,
        place: Place,
        workspace: Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = cx.new(|cx| {
            let mut field = InputState::new(window, cx).placeholder("Ví dụ: Họp giao ban tuần");
            field.set_value(form.title.clone(), window, cx);
            field
        });
        title.focus_handle(cx).focus(window, cx);
        let typed = cx.subscribe(&title, |view, field, event, cx| match event {
            InputEvent::Change => {
                view.form.title = field.read(cx).value().to_string();
                view.changed(cx);
            }
            InputEvent::PressEnter { .. } if view.form.is_ready() => view.submit(cx),
            _ => {}
        });
        let at = cx.new(|cx| MomentField::new(&form.at, window, cx));
        let picked = cx.subscribe(&at, |view, _, DatePicked(text), cx| {
            view.form.at.clone_from(text);
            view.changed(cx);
        });
        let answered = cx.subscribe(&workspace, |view, _, answer: &ToolAnswer, cx| view.answered(answer, cx));
        Self {
            workspace,
            place,
            form,
            title,
            at,
            fault: None,
            trouble: None,
            waiting: None,
            focus: cx.focus_handle(),
            _subscriptions: [typed, picked, answered],
        }
    }

    pub fn form(&self) -> &ReminderForm {
        &self.form
    }

    pub fn title_field(&self) -> &Entity<InputState> {
        &self.title
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.fault = None;
        self.trouble = None;
        cx.notify();
    }

    /// Take the moment `text`, in the format of a date field.
    pub fn set_at(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.at.update(cx, |field, cx| field.show(text.clone(), window, cx));
        self.form.at = text;
        self.changed(cx);
    }

    pub fn set_repeat(&mut self, repeat: Repeat, cx: &mut Context<Self>) {
        self.form.repeat = repeat;
        self.changed(cx);
    }

    /// "Tạo nhắc hẹn", or "Lưu thay đổi" for one that is there already.
    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if self.waiting.is_some() {
            return;
        }
        let draft = match self.form.draft(Local::now().naive_local()) {
            Ok(draft) => draft,
            Err(fault) => {
                self.fault = Some(fault);
                return cx.notify();
            }
        };
        let place = self.place.clone();
        let (job, told) = match self.form.id.clone() {
            Some(id) => (ToolJob::ChangeReminder { place, id, draft }, "Đã sửa nhắc hẹn"),
            None => (ToolJob::CreateReminder { place, draft }, "Đã tạo nhắc hẹn chung"),
        };
        self.trouble = None;
        self.waiting = self.workspace.update(cx, |page, cx| page.ask_tool(job, Some(told), cx));
        cx.notify();
    }

    fn answered(&mut self, answer: &ToolAnswer, cx: &mut Context<Self>) {
        if !self.waiting.as_ref().is_some_and(|waiting| waiting.is_for(answer)) {
            return;
        }
        self.waiting = None;
        match &answer.result {
            Ok(_) => cx.emit(WindowClosed),
            Err(trouble) => self.trouble = Some(trouble.clone()),
        }
        cx.notify();
    }
}

impl Render for SharedReminderDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = room_for(WIDTH, window);
        let is_change = self.form.id.is_some();
        let is_waiting = self.waiting.is_some();
        let offered = moments(Local::now().naive_local());
        let offered = offered.into_iter().enumerate().map(|(place, (name, at))| {
            let text = format_field(at);
            let is_on = self.form.at == text;
            let pick = cx.listener(move |view, _, window, cx| view.set_at(text.clone(), window, cx));
            Chip::new(ElementId::NamedInteger("reminder-at".into(), place as u64), name, is_on).on_click(pick)
        });
        let offered: Vec<_> = offered.collect();
        let at = div()
            .flex()
            .flex_col()
            .gap(pt(6.0))
            .child(field_name("Thời gian", cx))
            .child(self.at.clone())
            .child(chips(offered));
        let repeats = Repeat::ALL.map(|repeat| {
            let pick = cx.listener(move |view, _, _, cx| view.set_repeat(repeat, cx));
            let id = ElementId::NamedInteger("reminder-repeat".into(), repeat as u64);
            Chip::new(id, repeat.label(), self.form.repeat == repeat).on_click(pick)
        });
        let whom = if self.place.is_group { "Cả nhóm" } else { "Cả hai" };
        let note = format!(
            "{whom} thấy nhắc hẹn này và được Zalo báo khi đến giờ. Muốn nhắc riêng mình, dùng nút đồng hồ như trước."
        );
        let cancel =
            Button::secondary("reminder-close", "Hủy").on_click(cx.listener(|_, _, _, cx| cx.emit(WindowClosed)));
        let make = match (is_waiting, is_change) {
            (true, _) => "Đang gửi…",
            (false, true) => "Lưu thay đổi",
            (false, false) => "Tạo nhắc hẹn",
        };
        let make = Button::primary("reminder-make", make).enabled(self.form.is_ready() && !is_waiting);
        let make = make.on_click(cx.listener(|view, _, _, cx| view.submit(cx)));
        let content = div()
            .flex()
            .flex_col()
            .gap(pt(12.0))
            .child(named_field("Nội dung", TextField::new(&self.title, "Nội dung"), cx))
            .child(at)
            .child(named_field("Lặp lại", chips(repeats), cx))
            .child(about(note, cx))
            .children(self.fault.map(|fault| fault_line(fault, cx)))
            .children(self.trouble.as_ref().map(trouble_notice))
            .child(buttons([cancel, make]));
        let title = if is_change { "Sửa nhắc hẹn chung" } else { "Nhắc hẹn chung" };
        let close = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        FloatingWindow::new("shared-reminder-window", title, content, close)
            .for_form(width)
            .track_focus(&self.focus)
    }
}
