//! "Tạo bình chọn": a poll for the open group.

use chrono::Local;
use gpui::{
    div, AppContext, Context, Div, ElementId, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement,
    IntoElement, ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::chat_tools::{ToolAnswer, Waiting};
use super::form_parts::{buttons, chips, cross, field_name, named_field, room_for, switch_row};
use super::message_windows::WindowClosed;
use super::shared_cards::{fault_line, trouble_notice};
use super::workspace::Workspace;
use crate::app_core::model::chat_tools::{PollDraft, PollEnd};
use crate::gpui_ui::components::button::{Button, TextButton};
use crate::gpui_ui::components::chip::Chip;
use crate::gpui_ui::components::date_editor::DatePicked;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::moment_field::MomentField;
use crate::gpui_ui::scrolling;
use crate::gpui_ui::theme::{pt, view_size};
use crate::ui_core::lucide;
use crate::zalo_tools::{Place, ToolJob, Trouble};

const WIDTH: f32 = 420.0;
const OPTION: f32 = 32.0;
/// Room between the form and its scroll bar.
const BAR: f32 = 10.0;

/// Text box of an answer to choose.
struct OptionField {
    /// Stays the same while rows before it leave.
    key: usize,
    state: Entity<InputState>,
    _typed: Subscription,
}

pub struct PollDialog {
    workspace: Entity<Workspace>,
    place: Place,
    draft: PollDraft,
    question: Entity<InputState>,
    options: Vec<OptionField>,
    next_key: usize,
    /// When the poll ends, while that is picked.
    end: Option<(Entity<MomentField>, Subscription)>,
    /// What is wrong with the draft, once the user tried to send it.
    fault: Option<&'static str>,
    trouble: Option<Trouble>,
    waiting: Option<Waiting>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<WindowClosed> for PollDialog {}

impl PollDialog {
    /// Takes the focus. `place` is the group that votes.
    pub fn new(place: Place, workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let question = cx.new(|cx| InputState::new(window, cx).placeholder("Ví dụ: Họp giao ban lúc mấy giờ?"));
        question.focus_handle(cx).focus(window, cx);
        let typed = cx.subscribe(&question, |view, field, event, cx| {
            if matches!(event, InputEvent::Change) {
                view.draft.question = field.read(cx).value().to_string();
                view.changed(cx);
            }
        });
        let answered = cx.subscribe(&workspace, |view, _, answer: &ToolAnswer, cx| view.answered(answer, cx));
        let draft = PollDraft::default();
        let count = draft.options.len();
        let mut dialog = Self {
            workspace,
            place,
            draft,
            question,
            options: Vec::new(),
            next_key: 0,
            end: None,
            fault: None,
            trouble: None,
            waiting: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            _subscriptions: [typed, answered],
        };
        (0..count).for_each(|_| dialog.add_field(window, cx));
        dialog
    }

    pub fn draft(&self) -> &PollDraft {
        &self.draft
    }

    /// The box of the question, and those of the answers.
    pub fn fields(&self) -> (Entity<InputState>, Vec<Entity<InputState>>) {
        (self.question.clone(), self.options.iter().map(|option| option.state.clone()).collect())
    }

    pub fn trouble(&self) -> Option<&Trouble> {
        self.trouble.as_ref()
    }

    /// Change the switches and the end.
    pub fn set(&mut self, change: impl FnOnce(&mut PollDraft), cx: &mut Context<Self>) {
        change(&mut self.draft);
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.fault = None;
        self.trouble = None;
        cx.notify();
    }

    fn add_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.next_key;
        self.next_key += 1;
        let hint = format!("Phương án {}", self.options.len() + 1);
        let state = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let typed = cx.subscribe_in(&state, window, move |view, field, event, window, cx| match event {
            InputEvent::Change => {
                let text = field.read(cx).value().to_string();
                if let Some(place) = view.options.iter().position(|option| option.key == key) {
                    view.draft.options[place] = text;
                    view.changed(cx);
                }
            }
            InputEvent::PressEnter { .. } => view.go_on(key, window, cx),
            _ => {}
        });
        self.options.push(OptionField { key, state, _typed: typed });
    }

    /// Enter in an answer: to the next one, which is added after the last.
    fn go_on(&mut self, key: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.options.iter().position(|option| option.key == key) else { return };
        match self.options.get(place + 1) {
            Some(next) => next.state.focus_handle(cx).focus(window, cx),
            None => self.add_option(window, cx),
        }
    }

    pub fn add_option(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft.takes_more() && self.waiting.is_none() {
            self.draft.options.push(String::new());
            self.add_field(window, cx);
            if let Some(last) = self.options.last() {
                last.state.focus_handle(cx).focus(window, cx);
            }
            self.scroll.scroll_to_bottom();
            self.changed(cx);
        }
    }

    fn drop_option(&mut self, key: usize, cx: &mut Context<Self>) {
        if self.waiting.is_some() || self.options.len() <= crate::poll::LEAST_OPTIONS {
            return;
        }
        if let Some(place) = self.options.iter().position(|option| option.key == key) {
            self.options.remove(place);
            self.draft.options.remove(place);
            self.changed(cx);
        }
    }

    pub fn end_at(&mut self, end: PollEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.end = end;
        if end == PollEnd::Picked && self.end.is_none() {
            let field = cx.new(|cx| MomentField::new("", window, cx));
            let picked = cx.subscribe(&field, |view, _, DatePicked(text), cx| {
                view.draft.at.clone_from(text);
                view.changed(cx);
            });
            self.end = Some((field, picked));
        }
        self.changed(cx);
    }

    /// "Tạo bình chọn".
    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if self.waiting.is_some() {
            return;
        }
        let poll = match self.draft.poll(Local::now().naive_local()) {
            Ok(poll) => poll,
            Err(fault) => {
                self.fault = Some(fault);
                return cx.notify();
            }
        };
        let job = ToolJob::CreatePoll { place: self.place.clone(), poll };
        self.trouble = None;
        self.waiting = self.workspace.update(cx, |page, cx| page.ask_tool(job, Some("Đã tạo bình chọn"), cx));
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

    fn answers(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let can_drop = self.options.len() > crate::poll::LEAST_OPTIONS;
        let mut rows = Vec::new();
        for (place, option) in self.options.iter().enumerate() {
            let key = option.key;
            let field = TextField::new(&option.state, format!("Phương án {}", place + 1)).height(OPTION);
            rows.push(if can_drop {
                let id = ElementId::Name(format!("poll-drop-{key}").into());
                let drop = cx.listener(move |view, _, _, cx| view.drop_option(key, cx));
                field.suffix(cross(id, format!("Bỏ phương án {}", place + 1), drop, window, cx))
            } else {
                field
            });
        }
        let more = self.draft.takes_more().then(|| {
            let add = TextButton::new("poll-add", Some(lucide::PLUS), "Thêm phương án");
            div().flex().child(add.on_click(cx.listener(|view, _, window, cx| view.add_option(window, cx))))
        });
        div().flex().flex_col().gap(pt(6.0)).child(field_name("Phương án", cx)).children(rows).children(more)
    }

    fn end_row(&self, cx: &mut Context<Self>) -> Div {
        let all = PollEnd::ALL.map(|end| {
            let id = ElementId::NamedInteger("poll-end".into(), end as u64);
            let pick = cx.listener(move |view, _, window, cx| view.end_at(end, window, cx));
            Chip::new(id, end.label(), self.draft.end == end).on_click(pick)
        });
        let field = self.end.as_ref().filter(|_| self.draft.end == PollEnd::Picked).map(|(field, _)| field.clone());
        let row = div().flex().flex_col().gap(pt(6.0)).child(field_name("Kết thúc", cx)).child(chips(all));
        row.children(field)
    }

    fn switches(&self, cx: &mut Context<Self>) -> Div {
        let draft = &self.draft;
        let change = |set: fn(&mut PollDraft, bool)| {
            let view = cx.entity();
            move |on: bool, _: &mut Window, cx: &mut gpui::App| {
                view.update(cx, |view, cx| view.set(|draft| set(draft, on), cx));
            }
        };
        let many = change(|draft, on| draft.allow_many = on);
        let adding = change(|draft, on| draft.allow_adding = on);
        let results = change(|draft, on| draft.hide_results = on);
        let names = change(|draft, on| draft.hide_names = on);
        let locked = "Đã bình chọn thì không đổi được nữa";
        div()
            .flex()
            .flex_col()
            .gap(pt(9.0))
            .child(switch_row("poll-many", "Chọn nhiều phương án", None, draft.allow_many, many, cx))
            .child(switch_row("poll-adding", "Thành viên được thêm phương án", None, draft.allow_adding, adding, cx))
            .child(switch_row(
                "poll-results",
                "Ẩn kết quả khi chưa bình chọn",
                Some(locked),
                draft.hide_results,
                results,
                cx,
            ))
            .child(switch_row("poll-names", "Ẩn tên người bình chọn", None, draft.hide_names, names, cx))
    }
}

impl Render for PollDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = view_size(window);
        let width = room_for(WIDTH, window);
        let question = TextField::new(&self.question, "Câu hỏi");
        let form = div()
            .flex()
            .flex_col()
            .gap(pt(12.0))
            .pr(pt(BAR))
            .child(named_field("Câu hỏi", question, cx))
            .child(self.answers(window, cx))
            .child(self.end_row(cx))
            .child(self.switches(cx));
        let form = div()
            .id("poll-form")
            .max_h(pt((view.1 - 190.0).max(160.0)))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(form);
        let form = div().relative().mr(pt(-BAR)).child(form).child(scrolling::bar(&self.scroll, window, cx));
        let is_waiting = self.waiting.is_some();
        let cancel = Button::secondary("poll-close", "Hủy").on_click(cx.listener(|_, _, _, cx| cx.emit(WindowClosed)));
        let make = Button::primary("poll-make", if is_waiting { "Đang tạo…" } else { "Tạo bình chọn" });
        let make = make.enabled(self.draft.is_ready() && !is_waiting);
        let make = make.on_click(cx.listener(|view, _, _, cx| view.submit(cx)));
        let content = div()
            .flex()
            .flex_col()
            .gap(pt(8.0))
            .child(form)
            .children(self.fault.map(|fault| fault_line(fault, cx)))
            .children(self.trouble.as_ref().map(trouble_notice))
            .child(buttons([cancel, make]));
        let close = cx.listener(|_, _, _, cx| cx.emit(WindowClosed));
        FloatingWindow::new("poll-window", "Tạo bình chọn", content, close).for_form(width).track_focus(&self.focus)
    }
}
