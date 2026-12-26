//! Text fields of the Tasks page. The model holds every text; a field shows it and hands back what
//! is typed.

use std::collections::HashMap;

use gpui::{
    div, AppContext, Context, Div, Entity, Focusable, IntoElement, ParentElement, Styled, Subscription, Window,
};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::Sizable;

use super::workspace::Workspace;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::fonts;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::type_scale::{self, TextRole};

/// A text of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TaskField {
    Search,
    ThreadQuery,
    Quick,
    ListName,
    SectionName,
    ViewName,
    SendText,
    SendQuery,
    Title,
    Description,
    Location,
    LabelQuery,
    RelatedQuery,
    AfterQuery,
    /// Minutes of the reminder before the deadline.
    Minutes,
    Subtask,
    Comment,
    /// A line of the checklist, by its place.
    Check(usize),
}

impl TaskField {
    fn is_of_pane(self) -> bool {
        !matches!(
            self,
            Self::Search
                | Self::ThreadQuery
                | Self::Quick
                | Self::ListName
                | Self::SectionName
                | Self::ViewName
                | Self::SendText
                | Self::SendQuery
        )
    }
}

#[derive(Clone)]
enum Kind {
    Line(Entity<InputState>),
    Block(Entity<TextareaState>),
}

struct Held {
    kind: Kind,
    /// What the field shows, as last told to or by it.
    shown: String,
    _typed: Subscription,
}

#[derive(Default)]
pub(super) struct TaskFields {
    held: HashMap<TaskField, Held>,
    /// Opening of the detail pane whose fields are here.
    nonce: u64,
}

impl TaskFields {
    /// The fields of the pane belong to opening `nonce`; those of another one go, with what they
    /// could undo.
    pub fn show_pane(&mut self, nonce: u64) {
        if std::mem::replace(&mut self.nonce, nonce) != nonce {
            self.held.retain(|field, _| !field.is_of_pane());
        }
    }

    pub fn has(&self, field: TaskField) -> bool {
        self.held.contains_key(&field)
    }

    pub fn forget_checks(&mut self) {
        self.held.retain(|field, _| !matches!(field, TaskField::Check(_)));
    }

    pub fn forget(&mut self, field: TaskField) {
        self.held.remove(&field);
    }
}

impl Workspace {
    fn task_text(&mut self, field: TaskField) -> Option<&mut String> {
        let data = &mut self.tasks.data;
        let (view, quick, detail) = (&mut data.view, &mut data.quick, &mut data.detail);
        Some(match field {
            TaskField::Search => &mut view.filter.query,
            TaskField::ThreadQuery => &mut view.thread_query,
            TaskField::Quick => &mut quick.text,
            TaskField::ListName => &mut view.list_name.as_mut()?.1,
            TaskField::SectionName => &mut view.section_name.as_mut()?.1,
            TaskField::ViewName => &mut view.view_name.as_mut()?.1,
            TaskField::SendText => &mut view.send.as_mut()?.text,
            TaskField::SendQuery => &mut view.send.as_mut()?.query,
            TaskField::Title => &mut detail.editor.as_mut()?.task.content.title,
            TaskField::Description => &mut detail.editor.as_mut()?.task.content.description,
            TaskField::Location => &mut detail.editor.as_mut()?.task.content.location,
            TaskField::LabelQuery => &mut detail.label_query,
            TaskField::RelatedQuery => &mut detail.related_query,
            TaskField::AfterQuery => &mut detail.after_query,
            TaskField::Minutes => &mut self.tasks.minutes,
            TaskField::Subtask => &mut quick.subtask_text,
            TaskField::Comment => &mut detail.comment_text,
            TaskField::Check(at) => &mut detail.editor.as_mut()?.task.content.checklist.get_mut(at)?.text,
        })
    }

    fn task_typed(&mut self, field: TaskField, text: String, cx: &mut Context<Self>) {
        if let Some(held) = self.tasks.fields.held.get_mut(&field) {
            held.shown.clone_from(&text);
        }
        if let Some(kept) = self.task_text(field) {
            *kept = text;
        }
        match field {
            TaskField::Search => self.tasks.data.view.page = 0,
            TaskField::Minutes => self.task_minutes_typed(),
            _ => {}
        }
        cx.notify();
    }

    /// Take the words an input method is still putting together: the fields do not report them
    /// before they are done.
    pub(super) fn take_marked_tasks(&mut self, cx: &mut Context<Self>) {
        let marked: Vec<(TaskField, String)> = self
            .tasks
            .fields
            .held
            .iter()
            .filter_map(|(field, held)| {
                let text = match &held.kind {
                    Kind::Line(line) => line.read(cx).is_composing().then(|| line.read(cx).value()),
                    Kind::Block(block) => block.read(cx).is_composing().then(|| block.read(cx).value()),
                }?;
                Some((*field, text.to_string()))
            })
            .collect();
        for (field, text) in marked {
            self.task_typed(field, text, cx);
        }
    }

    /// A field whose text was taken while an input method was still at work is made anew, so that
    /// those words do not come back. Returns whether it had the cursor.
    fn drop_composing(&mut self, field: TaskField, window: &Window, cx: &mut Context<Self>) -> bool {
        let text = self.task_text(field).cloned().unwrap_or_default();
        let replaced = self.tasks.fields.held.get(&field).is_some_and(|held| {
            let composing = match &held.kind {
                Kind::Line(line) => line.read(cx).is_composing(),
                Kind::Block(block) => block.read(cx).is_composing(),
            };
            composing && held.shown != text
        });
        let focused = replaced && self.is_task_field_focused(field, window, cx);
        if replaced {
            self.tasks.fields.forget(field);
        }
        focused
    }

    /// The one-line field of `field`, showing its text.
    pub(super) fn task_line(
        &mut self,
        field: TaskField,
        hint: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let had_cursor = self.drop_composing(field, window, cx);
        let text = self.task_text(field).cloned().unwrap_or_default();
        if let Some(Held { kind: Kind::Line(line), shown, .. }) = self.tasks.fields.held.get_mut(&field) {
            if *shown != text {
                shown.clone_from(&text);
                line.update(cx, |line, cx| line.set_value(text, window, cx));
            }
            return line.clone();
        }
        let line = cx.new(|cx| {
            let mut line = InputState::new(window, cx).placeholder(hint);
            line.set_value(text.clone(), window, cx);
            line
        });
        let typed = cx.subscribe_in(&line, window, move |view, line, event, window, cx| match event {
            InputEvent::Change => view.task_typed(field, line.read(cx).value().to_string(), cx),
            InputEvent::PressEnter { shift, .. } => view.task_entered(field, *shift, window, cx),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        });
        if had_cursor {
            line.update(cx, |line, cx| line.focus(window, cx));
        }
        self.tasks.fields.held.insert(field, Held { kind: Kind::Line(line.clone()), shown: text, _typed: typed });
        line
    }

    /// The field of a longer text, between `lines` high.
    pub(super) fn task_block(
        &mut self,
        field: TaskField,
        hint: &'static str,
        lines: (usize, usize),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextareaState> {
        let had_cursor = self.drop_composing(field, window, cx);
        let text = self.task_text(field).cloned().unwrap_or_default();
        if let Some(Held { kind: Kind::Block(block), shown, .. }) = self.tasks.fields.held.get_mut(&field) {
            if *shown != text {
                shown.clone_from(&text);
                block.update(cx, |block, cx| block.set_value(text, window, cx));
            }
            return block.clone();
        }
        let block = cx.new(|cx| {
            let mut block = TextareaState::new(window, cx).auto_grow(lines.0, lines.1).placeholder(hint);
            block.set_value(text.clone(), window, cx);
            block
        });
        let typed = cx.subscribe_in(&block, window, move |view, block, event, window, cx| match event {
            InputEvent::Change => view.task_typed(field, block.read(cx).value().to_string(), cx),
            InputEvent::PressEnter { secondary: true, .. } => view.task_entered(field, false, window, cx),
            InputEvent::PressEnter { .. } => {}
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        });
        if had_cursor {
            block.update(cx, |block, cx| block.focus(window, cx));
        }
        self.tasks.fields.held.insert(field, Held { kind: Kind::Block(block.clone()), shown: text, _typed: typed });
        block
    }

    /// Put the cursor in a field that was drawn before.
    pub(super) fn focus_task_field(&self, field: TaskField, window: &mut Window, cx: &mut Context<Self>) {
        match self.tasks.fields.held.get(&field).map(|held| held.kind.clone()) {
            Some(Kind::Line(line)) => line.update(cx, |line, cx| line.focus(window, cx)),
            Some(Kind::Block(block)) => block.update(cx, |block, cx| block.focus(window, cx)),
            None => {}
        }
    }

    /// Whether the cursor is in `field`.
    pub fn is_task_field_focused(&self, field: TaskField, window: &Window, cx: &gpui::App) -> bool {
        self.tasks.fields.held.get(&field).is_some_and(|held| match &held.kind {
            Kind::Line(line) => line.focus_handle(cx).is_focused(window),
            Kind::Block(block) => block.focus_handle(cx).is_focused(window),
        })
    }

    /// Framed one-line field.
    pub(super) fn task_box(
        &mut self,
        field: TaskField,
        hint: &'static str,
        name: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TextField {
        TextField::new(&self.task_line(field, hint, window, cx), name).tight()
    }

    /// Field without a frame, in the text size of `role`.
    pub(super) fn task_plain(
        &mut self,
        field: TaskField,
        hint: &'static str,
        name: impl Into<gpui::SharedString>,
        role: TextRole,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let line = self.task_line(field, hint, window, cx);
        let height = type_scale::size(role) * fonts::line_ratio() + 4.0;
        let input = Input::new(&line).appearance(false).aria_label(name);
        let input = Styled::h(input, pt(height)).px(pt(2.0)).py(pt(2.0)).role_text(role);
        div().flex_1().min_w_0().text_color(palette(cx).text_primary).child(input)
    }

    /// Framed field of a longer text.
    pub(super) fn task_area(
        &mut self,
        field: TaskField,
        hint: &'static str,
        name: &'static str,
        lines: (usize, usize),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let block = self.task_block(field, hint, lines, window, cx);
        let (pal, focused) = (palette(cx), block.focus_handle(cx).is_focused(window));
        let text = Textarea::new(&block).xsmall().appearance(false).aria_label(name);
        div()
            .w_full()
            .px(pt(3.0))
            .py(pt(4.0))
            .bg(pal.bg_input)
            .border(pt(if focused { 1.4 } else { 1.0 }))
            .border_color(if focused { pal.primary } else { pal.border })
            .rounded(pt(8.0))
            .child(text.role_text(TextRole::Body).text_color(pal.text_primary))
    }
}
